//! 视频预览解码引擎。
//!
//! 架构要点：
//! - **解码全部在独立的解码工作线程里完成**，UI 线程只做「提交请求 / 取走最新帧」，
//!   任何一次解码、定位、缩放都不会阻塞 GPUI 的渲染线程；
//! - 每次采集由一个 ffmpeg 子进程会话完成：顺序播放复用同一会话，
//!   向后定位则用 `-ss` 重启会话（精确输入定位）；
//! - 帧缓存容量按字节限制，播放时预取少量后续帧，快速拖动时丢弃过期帧并
//!   取消过期的解码任务（请求带自增序号，UI 只接受更新请求的结果）；
//! - 硬件加速只有在**真实解码验证通过**后才会被标记为已启用，失败自动回退 CPU
//!   并把原因记录到状态里。

mod cache;
mod hardware;
mod session;
mod timing;

pub use cache::{FrameCache, FrameKey};
pub use hardware::{list_accels, verify_accel, HwAccel};
pub use timing::{fps_milli, frame_index_at, frame_time_ms, preview_size, step_playhead};

use std::cell::Cell;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender, TryRecvError};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use gpui::RenderImage;

use crate::engine::process::first_line;
use crate::engine::thumbnail::Ffmpeg;
use session::{FrameOutcome, Session, SessionSpec};

/// 预览解码宽度上限：4K 素材降到 1080p 宽度，控制单帧内存与上传带宽。
pub const MAX_PREVIEW_WIDTH: u32 = 1920;
/// 帧缓存上限（字节）。1080p BGRA 单帧约 8MB，可容纳约 8 帧。
pub const MAX_CACHE_BYTES: usize = 64 * 1024 * 1024;
/// 播放时预取的后续帧数。
pub const PREFETCH_FRAMES: usize = 4;
/// 暂停时预取的帧数（方便逐帧前进）。
const PREFETCH_PAUSED: usize = 2;
/// 顺序读取允许的最大跳帧数，超过则重新定位。
const MAX_SEQUENTIAL_SKIP: i64 = 60;
/// 定位时的「安静窗口」：指针停止移动后才重启解码会话。
const SEEK_QUIET_MS: u64 = 30;
/// 连续拖动时的最长等待时间，保证画面仍在持续更新。
const SEEK_MAX_SETTLE_MS: u64 = 140;
/// 同一次解码错误后的重试冷却时间。
const FAILURE_COOLDOWN: Duration = Duration::from_secs(3);
/// 空闲多久后释放 ffmpeg 子进程（帧缓存保留，重新取帧会重启会话）。
const SESSION_IDLE_RELEASE: Duration = Duration::from_secs(8);

/// 一次预览取帧请求。
#[derive(Clone, Debug)]
pub struct Request {
    /// 请求序号（由 `DecoderService` 分配，用于丢弃过期结果）。
    pub id: u64,
    /// 源素材路径。
    pub asset: PathBuf,
    /// 源素材内的时间（毫秒）。
    pub source_ms: i64,
    /// 是否为静态图片。
    pub is_image: bool,
    /// 视频编码（用于按编码验证硬件解码能力）。
    pub codec: Option<String>,
    /// 输出帧率（千分之一单位）。
    pub fps_milli: u32,
    pub src_width: u32,
    pub src_height: u32,
    /// 输出宽度上限。
    pub max_width: u32,
    /// 预取帧数。
    pub prefetch: usize,
    /// 是否为连续播放（播放中的请求不会被定位去抖延迟）。
    pub playback: bool,
}

impl Request {
    /// 构造请求（`id` 由服务分配）。
    pub fn new(asset: PathBuf, source_ms: i64) -> Self {
        Self {
            id: 0,
            asset,
            source_ms: source_ms.max(0),
            is_image: false,
            codec: None,
            fps_milli: 30_000,
            src_width: 0,
            src_height: 0,
            max_width: MAX_PREVIEW_WIDTH,
            prefetch: PREFETCH_FRAMES,
            playback: false,
        }
    }
}

/// 解码完成、等待 UI 取走的一帧。
pub struct Delivered {
    /// 对应请求序号。
    pub request_id: u64,
    pub asset: PathBuf,
    /// 绝对帧序号。
    pub frame_index: i64,
    /// 帧对应的源素材时间。
    pub source_ms: i64,
    /// 可直接交给 GPUI 绘制的图像。
    pub image: Arc<RenderImage>,
    pub width: u32,
    pub height: u32,
    /// 本次解码耗时（毫秒）；缓存命中为 0。
    pub decode_ms: u64,
    pub from_cache: bool,
}

/// 解码器状态（供预览角标与状态栏展示）。
#[derive(Clone, Debug, Default)]
pub struct DecoderStatus {
    /// ffmpeg 声称支持的硬件加速方式。
    pub advertised: Vec<String>,
    /// 已通过真实解码验证的加速方式。
    pub verified: Vec<String>,
    /// 当前会话已确认使用的加速方式 id。
    pub accel: Option<String>,
    /// 当前会话已确认使用的加速方式名称。
    pub accel_label: Option<String>,
    /// 验证证据（例如 `pix_fmt: cuda`）。
    pub evidence: Option<String>,
    /// 当前会话是否已经产出过一帧（用于区分「已选择」与「已生效」）。
    pub confirmed: bool,
    /// 回退说明。
    pub fallback: Option<String>,
    /// 当前请求素材的编码。
    pub codec: Option<String>,
    /// 是否正在做硬件能力检测。
    pub probing: bool,
    /// 最近一次解码错误。
    pub error: Option<String>,
    /// 错误序号（UI 用于只提示一次）。
    pub error_seq: u64,
    /// 已交付帧数。
    pub frames: u64,
    /// 最近一次解码耗时（毫秒）。
    pub last_decode_ms: u64,
    /// 会话重启（定位）次数。
    pub restarts: u64,
    /// 帧缓存占用字节。
    pub cache_bytes: usize,
    /// 帧缓存帧数。
    pub cache_frames: usize,
}

impl DecoderStatus {
    /// 简短解码方式文案。
    pub fn summary(&self) -> String {
        match (&self.accel_label, self.confirmed) {
            (Some(label), true) => format!("{label} 硬解"),
            (Some(label), false) => format!("{label} 启动中"),
            (None, _) => "CPU 软解".to_string(),
        }
    }
}

enum Command {
    Request(Request),
    /// 停止当前会话并清空待展示帧（例如播放头离开所有视频片段）。
    Clear,
    Shutdown,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Control {
    Continue,
    Shutdown,
}

struct Shared {
    cache: Mutex<FrameCache>,
    delivered: Mutex<Option<Delivered>>,
    status: Mutex<DecoderStatus>,
}

impl Default for Shared {
    fn default() -> Self {
        Self {
            cache: Mutex::new(FrameCache::default()),
            delivered: Mutex::new(None),
            status: Mutex::new(DecoderStatus::default()),
        }
    }
}

/// 解码服务：UI 侧句柄。
pub struct DecoderService {
    tx: Sender<Command>,
    shared: Arc<Shared>,
    next_id: Cell<u64>,
}

impl DecoderService {
    /// 创建解码服务（会立即启动解码工作线程）。
    pub fn new(ffmpeg: Option<Ffmpeg>) -> Self {
        let (tx, rx) = mpsc::channel();
        let shared = Arc::new(Shared::default());

        match ffmpeg {
            Some(binary) => {
                let path = binary.path;
                let worker_shared = shared.clone();
                if let Err(error) = thread::Builder::new()
                    .name("frametale-decoder".to_string())
                    .spawn(move || worker_loop(path, worker_shared, rx))
                {
                    if let Ok(mut status) = shared.status.lock() {
                        status.error = Some(format!("无法启动解码线程：{error}"));
                    }
                }
            }
            None => {
                if let Ok(mut status) = shared.status.lock() {
                    status.error = Some("未检测到 ffmpeg，视频预览不可用".to_string());
                }
            }
        }

        Self {
            tx,
            shared,
            next_id: Cell::new(1),
        }
    }

    /// 提交一个取帧请求，返回请求序号。
    pub fn request(&self, mut request: Request) -> u64 {
        let id = self.next_id.get();
        self.next_id.set(id.wrapping_add(1).max(1));
        request.id = id;
        let _ = self.tx.send(Command::Request(request));
        id
    }

    /// 取消当前解码会话。
    pub fn clear(&self) {
        let _ = self.tx.send(Command::Clear);
    }

    /// 取走最近一次解码结果（已被取走则返回 `None`）。
    pub fn take_delivered(&self) -> Option<Delivered> {
        self.shared
            .delivered
            .lock()
            .ok()
            .and_then(|mut slot| slot.take())
    }

    /// 读取状态快照（含缓存占用）。
    pub fn status(&self) -> DecoderStatus {
        let mut status = self
            .shared
            .status
            .lock()
            .map(|status| status.clone())
            .unwrap_or_default();
        if let Ok(cache) = self.shared.cache.lock() {
            status.cache_bytes = cache.used_bytes();
            status.cache_frames = cache.len();
        }
        status
    }
}

impl Drop for DecoderService {
    fn drop(&mut self) {
        // 通知工作线程退出：会话会被释放，ffmpeg 子进程随之结束。
        let _ = self.tx.send(Command::Shutdown);
    }
}

/// 强制解码方式（通过环境变量 `FRAMETALE_DECODER` 控制，便于验证 CPU 回退）。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Forced {
    Auto,
    Cpu,
    Accel(HwAccel),
}

fn forced_from_env() -> Forced {
    match std::env::var("FRAMETALE_DECODER") {
        Ok(value) => parse_forced(&value),
        Err(_) => Forced::Auto,
    }
}

/// 解析 `FRAMETALE_DECODER` 的取值。
fn parse_forced(value: &str) -> Forced {
    match value.trim().to_ascii_lowercase().as_str() {
        "" | "auto" => Forced::Auto,
        "cpu" | "software" => Forced::Cpu,
        other => HwAccel::from_id(other)
            .map(Forced::Accel)
            .unwrap_or(Forced::Auto),
    }
}

struct Worker {
    ffmpeg: PathBuf,
    shared: Arc<Shared>,
    session: Option<Session>,
    pending: Option<Request>,
    /// 本会话选用的加速方式（首帧到达后才确认）。
    session_accel: Option<HwAccel>,
    accel_evidence: Option<String>,
    accel_confirmed: bool,
    /// 每个「编码 + 加速方式」的真实解码验证结果。
    accel_checks: HashMap<(String, &'static str), Result<String, String>>,
    advertised: Vec<String>,
    forced: Forced,
    failed_asset: Option<(PathBuf, Instant)>,
    /// 最近一次成功交付的帧，用于「素材刚好到头」时继续显示最后一帧。
    last_frame: Option<(PathBuf, Arc<RenderImage>, i64)>,
}

fn worker_loop(ffmpeg: PathBuf, shared: Arc<Shared>, rx: Receiver<Command>) {
    let mut worker = Worker {
        ffmpeg,
        shared,
        session: None,
        pending: None,
        session_accel: None,
        accel_evidence: None,
        accel_confirmed: true,
        accel_checks: HashMap::new(),
        advertised: Vec::new(),
        forced: forced_from_env(),
        failed_asset: None,
        last_frame: None,
    };
    worker.init_advertised();

    loop {
        match rx.recv_timeout(SESSION_IDLE_RELEASE) {
            Ok(Command::Shutdown) => break,
            Ok(Command::Clear) => worker.begin_idle(),
            Ok(Command::Request(request)) => {
                if worker.serve(request, &rx) == Control::Shutdown {
                    break;
                }
            }
            Err(RecvTimeoutError::Timeout) => {
                // 长时间没有取帧请求：结束 ffmpeg 子进程，只保留帧缓存。
                // 这样「打开素材看一眼再放着不动」不会一直占着一个解码进程。
                worker.release_session();
            }
            Err(RecvTimeoutError::Disconnected) => break,
        }
    }
    // 释放会话会结束 ffmpeg 子进程。
    worker.session = None;
}

impl Worker {
    fn init_advertised(&mut self) {
        match list_accels(&self.ffmpeg) {
            Ok(list) => {
                tracing::info!(?list, "ffmpeg 报告的硬件加速方式");
                self.advertised = list;
                let advertised = self.advertised.clone();
                self.status_update(|status| status.advertised = advertised);
            }
            Err(error) => tracing::warn!(%error, "无法读取 ffmpeg 硬件加速列表"),
        }
    }

    fn status_update(&self, update: impl FnOnce(&mut DecoderStatus)) {
        if let Ok(mut status) = self.shared.status.lock() {
            update(&mut status);
        }
    }

    fn begin_idle(&mut self) {
        self.session = None;
        self.pending = None;
        if let Ok(mut slot) = self.shared.delivered.lock() {
            *slot = None;
        }
    }

    /// 空闲释放：只关掉子进程，保留帧缓存与最后画面。
    fn release_session(&mut self) {
        if self.session.is_some() {
            tracing::debug!("解码会话空闲，已释放 ffmpeg 子进程");
        }
        self.session = None;
        self.pending = None;
    }

    fn is_asset_failed(&self, asset: &std::path::Path) -> bool {
        self.failed_asset
            .as_ref()
            .map(|(path, at)| path == asset && at.elapsed() < FAILURE_COOLDOWN)
            .unwrap_or(false)
    }

    /// 处理一次取帧请求。
    fn serve(&mut self, mut request: Request, cmd_rx: &Receiver<Command>) -> Control {
        let mut skip_settle = false;

        loop {
            let target = if request.is_image {
                0
            } else {
                frame_index_at(request.source_ms, request.fps_milli)
            };
            let (out_width, out_height) = preview_size(
                request.src_width,
                request.src_height,
                request.max_width.max(2),
            );
            let key = FrameKey::new(request.asset.clone(), request.fps_milli, target);

            // 1) 缓存命中：立刻交付，不重启解码进程。
            let cached = self
                .shared
                .cache
                .lock()
                .ok()
                .and_then(|mut cache| cache.get(&key));
            if let Some(cached) = cached {
                // 缓存帧记录了它真实的解码方式，这里同步到状态，避免显示成别的素材的硬解。
                self.apply_frame_accel(cached.accel.as_deref());
                self.deliver(&request, target, cached.image, 0, true);
                return Control::Continue;
            }

            // 2) 已知失败 / 文件缺失：快速失败，避免反复拉起 ffmpeg。
            if self.is_asset_failed(&request.asset) {
                return Control::Continue;
            }
            if !request.asset.is_file() {
                self.report_error(&request, "素材文件缺失，无法解码预览");
                return Control::Continue;
            }

            // 3) 判断是否需要重启会话（换素材 / 换了输出参数 / 目标帧在会话之前）。
            let restart = match self.session.as_ref() {
                Some(session) => !session.matches(
                    &request.asset,
                    request.fps_milli,
                    (out_width, out_height),
                    request.is_image,
                    target,
                    MAX_SEQUENTIAL_SKIP,
                ),
                None => true,
            };

            // 4) 暂停状态下的定位先去抖：快速拖动时不为每一个位置重启 ffmpeg。
            if restart && !request.playback && !skip_settle {
                match self.settle(&mut request, cmd_rx) {
                    Settle::Replaced { timed_out } => {
                        skip_settle = timed_out;
                        continue;
                    }
                    Settle::Ready => {}
                    Settle::Stop(control) => return control,
                }
            }

            if restart {
                if let Err(error) = self.restart(&request, out_width, out_height, target) {
                    self.report_error(&request, &error);
                    return Control::Continue;
                }
            }

            // 5) 顺序读帧 + 预取。
            match self.pump(&request, target, cmd_rx) {
                Pump::Done => {
                    if let Some(next) = self.pending.take() {
                        request = next;
                        skip_settle = false;
                        continue;
                    }
                    return Control::Continue;
                }
                Pump::Restart => {
                    // 目标帧位于当前会话之前：丢弃会话并重新定位。
                    self.session = None;
                    skip_settle = true;
                    continue;
                }
                Pump::NewRequest(next) => {
                    request = next;
                    skip_settle = false;
                }
                Pump::Stop(control) => return control,
            }
        }
    }

    /// 等待指针 / 播放头安静下来，期间用最新请求覆盖旧请求。
    fn settle(&mut self, request: &mut Request, cmd_rx: &Receiver<Command>) -> Settle {
        let started = Instant::now();
        loop {
            match cmd_rx.recv_timeout(Duration::from_millis(SEEK_QUIET_MS)) {
                Ok(Command::Request(next)) => {
                    *request = next;
                    if started.elapsed() >= Duration::from_millis(SEEK_MAX_SETTLE_MS) {
                        return Settle::Replaced { timed_out: true };
                    }
                }
                Ok(Command::Clear) => {
                    self.begin_idle();
                    return Settle::Stop(Control::Continue);
                }
                Ok(Command::Shutdown) => return Settle::Stop(Control::Shutdown),
                Err(RecvTimeoutError::Timeout) => return Settle::Ready,
                Err(RecvTimeoutError::Disconnected) => return Settle::Stop(Control::Shutdown),
            }
        }
    }

    /// 顺序读取直到目标帧，并预取后续若干帧。
    fn pump(&mut self, request: &Request, target: i64, cmd_rx: &Receiver<Command>) -> Pump {
        let prefetch = if request.playback {
            request.prefetch
        } else {
            PREFETCH_PAUSED
        };
        let mut extra = 0usize;
        let mut delivered = false;
        let mut skips = 0u32;

        loop {
            if let Some(control) = self.drain(cmd_rx) {
                return Pump::Stop(control);
            }
            if let Some(next) = self.pending.take() {
                return Pump::NewRequest(next);
            }
            if skips > 600 {
                // 防御：目标帧长期不可达时交给外层重新定位，避免死循环。
                return Pump::Restart;
            }

            let read = {
                let Some(session) = self.session.as_mut() else {
                    return Pump::Done;
                };
                if session.next_index > target && !delivered {
                    return Pump::Restart;
                }
                let started = Instant::now();
                match session.next_frame(Duration::from_millis(20)) {
                    FrameOutcome::Frame(raw) => Read::Frame {
                        raw,
                        index: session.next_index - 1,
                        elapsed_ms: started.elapsed().as_millis() as u64,
                    },
                    FrameOutcome::Timeout => Read::Timeout,
                    FrameOutcome::Eof => Read::Eof,
                    FrameOutcome::Error(error) => Read::Error(error),
                }
            };

            match read {
                Read::Timeout => continue,
                Read::Frame {
                    raw,
                    index,
                    elapsed_ms,
                } => {
                    if index < target {
                        // 过期帧：直接回收缓冲，不构造图像，避免无效分配。
                        skips += 1;
                        if let Some(session) = self.session.as_ref() {
                            session.recycle(raw.pixels);
                        }
                        continue;
                    }

                    let bytes = raw.pixels.len();
                    let Some(image) = raw.into_render_image() else {
                        self.session = None;
                        self.report_error(request, "解码帧尺寸无效");
                        return Pump::Done;
                    };
                    let frame_key = FrameKey::new(request.asset.clone(), request.fps_milli, index);
                    let accel = self.session_accel.map(|accel| accel.id().to_string());
                    self.cache_put(frame_key, image.clone(), bytes, accel);

                    if index == target {
                        // 首帧成功产出，此刻才能确认当前会话的解码路径真的在工作。
                        self.confirm_accel();
                        self.deliver(request, target, image, elapsed_ms, false);
                        delivered = true;
                        if prefetch == 0 {
                            return Pump::Done;
                        }
                    } else {
                        extra += 1;
                        if extra >= prefetch.max(1) {
                            return Pump::Done;
                        }
                    }
                }
                Read::Eof => {
                    if delivered {
                        // 预取到素材结尾属于正常情况。
                        return Pump::Done;
                    }
                    let success = self
                        .session
                        .as_mut()
                        .and_then(|session| session.exit_success());
                    let log = self
                        .session
                        .as_ref()
                        .map(|session| session.log_text())
                        .unwrap_or_default();
                    self.session = None;

                    // 正常结束（退出码 0）说明只是素材到头：继续显示最后一帧，
                    // 不要把它当成解码错误，更不能因此中断播放。
                    if success == Some(true) {
                        if let Some((asset, image, index)) = self.last_frame.clone() {
                            if asset == request.asset {
                                self.deliver(request, index, image, 0, true);
                                return Pump::Done;
                            }
                        }
                    }

                    let detail = first_line(&log);
                    let message = if !detail.is_empty() {
                        format!("解码失败：{detail}")
                    } else if success == Some(false) {
                        "解码进程异常退出".to_string()
                    } else {
                        "已到达素材结尾，这里没有画面".to_string()
                    };
                    self.report_error(request, &message);
                    return Pump::Done;
                }
                Read::Error(error) => {
                    self.session = None;
                    self.report_error(request, &error);
                    return Pump::Done;
                }
            }
        }
    }

    /// 非阻塞地排空命令队列。
    fn drain(&mut self, cmd_rx: &Receiver<Command>) -> Option<Control> {
        loop {
            match cmd_rx.try_recv() {
                Ok(Command::Request(request)) => {
                    self.pending = Some(request);
                }
                Ok(Command::Clear) => {
                    self.begin_idle();
                }
                Ok(Command::Shutdown) => return Some(Control::Shutdown),
                Err(TryRecvError::Empty) => return None,
                Err(TryRecvError::Disconnected) => return Some(Control::Shutdown),
            }
        }
    }

    /// (重新) 启动解码会话。
    fn restart(
        &mut self,
        request: &Request,
        out_width: u32,
        out_height: u32,
        target: i64,
    ) -> Result<(), String> {
        self.session = None;
        let accel = if request.is_image {
            None
        } else {
            self.resolve_accel(request)
        };

        let spec = SessionSpec {
            asset: request.asset.clone(),
            fps_milli: request.fps_milli,
            start_index: target,
            start_ms: frame_time_ms(target, request.fps_milli),
            src_width: request.src_width,
            src_height: request.src_height,
            out_width,
            out_height,
            is_image: request.is_image,
            accel: accel.map(|accel| accel.id()),
        };

        let session = Session::open(&self.ffmpeg, spec)?;
        self.session = Some(session);
        self.session_accel = accel;

        let codec = request.codec.clone();
        self.status_update(|status| {
            status.restarts += 1;
            status.codec = codec;
            status.confirmed = false;
        });
        Ok(())
    }

    /// 解析当前素材应使用的加速方式（带真实解码验证与 CPU 回退）。
    fn resolve_accel(&mut self, request: &Request) -> Option<HwAccel> {
        let codec = request
            .codec
            .clone()
            .unwrap_or_else(|| "unknown".to_string());

        if self.forced == Forced::Cpu {
            self.status_update(|status| {
                status.probing = false;
                status.accel = None;
                status.accel_label = None;
                status.evidence = None;
                status.confirmed = true;
                status.fallback = Some("已通过 FRAMETALE_DECODER=cpu 强制软件解码".to_string());
            });
            self.accel_evidence = None;
            self.accel_confirmed = true;
            return None;
        }

        let mut candidates: Vec<HwAccel> = match self.forced {
            Forced::Accel(accel) => vec![accel],
            _ => HwAccel::PRIORITY.to_vec(),
        };
        if self.forced == Forced::Auto {
            // 只尝试 ffmpeg 明确报告支持的加速方式，减少无意义的探测。
            candidates.retain(|accel| self.advertised.iter().any(|id| id == accel.id()));
        }

        if candidates.is_empty() {
            self.status_update(|status| {
                status.probing = false;
                status.accel = None;
                status.accel_label = None;
                status.evidence = None;
                status.confirmed = true;
                status.fallback = Some(if self.advertised.is_empty() {
                    "ffmpeg 未报告任何硬件加速方式，使用 CPU 软件解码".to_string()
                } else {
                    "没有可用的硬件解码器，使用 CPU 软件解码".to_string()
                });
            });
            self.accel_evidence = None;
            self.accel_confirmed = true;
            return None;
        }

        self.status_update(|status| status.probing = true);
        let mut failures: Vec<String> = Vec::new();

        for accel in candidates {
            let check_key = (codec.clone(), accel.id());
            let result = match self.accel_checks.get(&check_key) {
                Some(result) => result.clone(),
                None => {
                    let result = verify_accel(&self.ffmpeg, accel, &request.asset);
                    match &result {
                        Ok(evidence) => tracing::info!(
                            accel = accel.id(),
                            codec = %codec,
                            evidence = %evidence,
                            "硬件解码验证通过"
                        ),
                        Err(reason) => tracing::info!(
                            accel = accel.id(),
                            codec = %codec,
                            reason = %reason,
                            "硬件解码验证失败，继续尝试下一个"
                        ),
                    }
                    self.accel_checks.insert(check_key, result.clone());
                    result
                }
            };

            match result {
                Ok(evidence) => {
                    self.status_update(|status| {
                        status.probing = false;
                        status.fallback = None;
                        status.verified = vec![accel.id().to_string()];
                        status.evidence = Some(evidence.clone());
                        // 加速方式只是「已选定」，等第一帧真正解出来才标记为已启用。
                        status.accel = None;
                        status.accel_label = None;
                        status.confirmed = false;
                    });
                    self.accel_evidence = Some(evidence);
                    self.accel_confirmed = false;
                    return Some(accel);
                }
                Err(reason) => failures.push(format!("{}：{reason}", accel.label())),
            }
        }

        self.status_update(|status| {
            status.probing = false;
            status.accel = None;
            status.accel_label = None;
            status.evidence = None;
            status.confirmed = true;
            status.fallback = Some(format!(
                "硬件解码不可用，已回退 CPU：{}",
                failures.join("；")
            ));
        });
        self.accel_evidence = None;
        self.accel_confirmed = true;
        None
    }

    /// 首帧产出后确认解码方式。
    fn confirm_accel(&mut self) {
        if self.accel_confirmed {
            return;
        }
        self.accel_confirmed = true;
        let accel = self.session_accel;
        let evidence = self.accel_evidence.clone();
        self.status_update(|status| {
            status.confirmed = true;
            status.accel = accel.map(|accel| accel.id().to_string());
            status.accel_label = accel.map(|accel| accel.label().to_string());
            status.evidence = evidence;
        });
    }

    fn cache_put(
        &self,
        key: FrameKey,
        image: Arc<RenderImage>,
        bytes: usize,
        accel: Option<String>,
    ) {
        if let Ok(mut cache) = self.shared.cache.lock() {
            cache.insert(key, image, bytes, accel);
        }
    }

    /// 把某一帧的实际解码方式同步到状态（缓存帧也要如实显示）。
    fn apply_frame_accel(&mut self, accel: Option<&str>) {
        let parsed = accel.and_then(HwAccel::from_id);
        self.session_accel = parsed;
        self.accel_confirmed = true;
        self.status_update(|status| {
            status.confirmed = true;
            status.accel = parsed.map(|accel| accel.id().to_string());
            status.accel_label = parsed.map(|accel| accel.label().to_string());
            status.evidence = None;
        });
    }

    fn deliver(
        &mut self,
        request: &Request,
        frame_index: i64,
        image: Arc<RenderImage>,
        decode_ms: u64,
        from_cache: bool,
    ) {
        let size = image.size(0);
        let delivered = Delivered {
            request_id: request.id,
            asset: request.asset.clone(),
            frame_index,
            source_ms: frame_time_ms(frame_index, request.fps_milli),
            image: image.clone(),
            width: size.width.0.max(0) as u32,
            height: size.height.0.max(0) as u32,
            decode_ms,
            from_cache,
        };
        self.last_frame = Some((request.asset.clone(), image, frame_index));
        if let Ok(mut slot) = self.shared.delivered.lock() {
            *slot = Some(delivered);
        }
        self.status_update(|status| {
            status.frames += 1;
            status.last_decode_ms = decode_ms;
            status.error = None;
        });
    }

    fn report_error(&mut self, request: &Request, message: &str) {
        let name = request
            .asset
            .file_name()
            .map(|name| name.to_string_lossy().to_string())
            .unwrap_or_else(|| request.asset.display().to_string());
        let text = format!("{name}：{message}");
        tracing::warn!(asset = %request.asset.display(), message, "预览解码失败");
        self.failed_asset = Some((request.asset.clone(), Instant::now()));
        self.status_update(|status| {
            status.error = Some(text);
            status.error_seq += 1;
            status.probing = false;
        });
    }
}

enum Settle {
    Ready,
    Replaced { timed_out: bool },
    Stop(Control),
}

enum Pump {
    Done,
    Restart,
    NewRequest(Request),
    Stop(Control),
}

enum Read {
    Frame {
        raw: session::RawFrame,
        index: i64,
        elapsed_ms: u64,
    },
    Timeout,
    Eof,
    Error(String),
}

#[cfg(test)]
mod tests {
    use super::*;

    fn request() -> Request {
        let mut request = Request::new(PathBuf::from(r"D:\素材\海边日落.mp4"), 1_000);
        request.fps_milli = fps_milli(30.0);
        request.src_width = 640;
        request.src_height = 360;
        request.codec = Some("h264".to_string());
        request
    }

    #[test]
    fn request_defaults_to_preview_limits() {
        let request = request();
        assert_eq!(request.max_width, MAX_PREVIEW_WIDTH);
        assert_eq!(request.prefetch, PREFETCH_FRAMES);
        assert!(!request.playback);
        assert_eq!(request.source_ms, 1_000);
    }

    #[test]
    fn negative_source_time_is_clamped() {
        let request = Request::new(PathBuf::from("x.mp4"), -200);
        assert_eq!(request.source_ms, 0);
    }

    #[test]
    fn decodes_forced_mode_values() {
        assert_eq!(parse_forced("cpu"), Forced::Cpu);
        assert_eq!(parse_forced("AUTO"), Forced::Auto);
        assert_eq!(parse_forced(""), Forced::Auto);
        assert_eq!(parse_forced("cuda"), Forced::Accel(HwAccel::Nvdec));
        assert_eq!(parse_forced("d3d11va"), Forced::Accel(HwAccel::D3d11va));
        assert_eq!(parse_forced("nonsense"), Forced::Auto);
    }

    #[test]
    fn status_summary_reports_cpu_and_gpu() {
        let mut status = DecoderStatus::default();
        assert_eq!(status.summary(), "CPU 软解");

        status.accel_label = Some("NVDEC (CUDA)".to_string());
        status.confirmed = false;
        assert_eq!(status.summary(), "NVDEC (CUDA) 启动中");

        status.confirmed = true;
        assert_eq!(status.summary(), "NVDEC (CUDA) 硬解");
    }

    /// 真实解码验收测试。
    ///
    /// 需要环境变量 `FRAMETALE_DECODE_FIXTURE` 指向一个真实视频文件；
    /// 未设置时直接跳过，保证普通 `cargo test` 不依赖素材。
    #[test]
    fn decodes_real_media_and_reuses_session() {
        let Ok(fixture) = std::env::var("FRAMETALE_DECODE_FIXTURE") else {
            eprintln!("跳过真实解码验收：未设置 FRAMETALE_DECODE_FIXTURE");
            return;
        };
        let path = PathBuf::from(&fixture);
        assert!(path.is_file(), "素材不存在：{fixture}");

        let ffmpeg = Ffmpeg::detect().expect("需要可用的 ffmpeg");
        let probe = crate::engine::probe::Ffprobe::detect();
        let (src_width, src_height, codec) = probe
            .as_ref()
            .and_then(|probe| probe.probe(&path).ok())
            .map(|data| {
                (
                    data.width.unwrap_or(640),
                    data.height.unwrap_or(360),
                    data.video_codec,
                )
            })
            .unwrap_or((640, 360, None));

        let service = DecoderService::new(Some(ffmpeg));
        let mut decoded = Vec::new();

        // 模拟连续播放：三个相邻时间点应当只启动一次会话
        for offset in [0_i64, 34, 67] {
            let mut request = Request::new(path.clone(), 500 + offset);
            request.fps_milli = fps_milli(30.0);
            request.src_width = src_width;
            request.src_height = src_height;
            request.codec = codec.clone();
            request.playback = true;
            let id = service.request(request);

            let deadline = Instant::now() + Duration::from_secs(20);
            loop {
                if let Some(delivered) = service.take_delivered() {
                    eprintln!(
                        "取到帧：请求 {}（期望 {}）· 帧 {} · 缓存 {}",
                        delivered.request_id, id, delivered.frame_index, delivered.from_cache
                    );
                    assert_eq!(delivered.request_id, id, "请求序号必须匹配");
                    assert!(delivered.width > 0 && delivered.height > 0);
                    decoded.push(delivered);
                    break;
                }
                assert!(Instant::now() < deadline, "解码超时：{fixture}");
                std::thread::sleep(Duration::from_millis(10));
            }
        }

        assert_eq!(decoded.len(), 3);
        // 同一素材连续取帧不应反复重启会话
        let status = service.status();
        assert!(
            status.restarts <= 2,
            "连续取帧重启了 {} 次会话，未复用解码进程",
            status.restarts
        );
        eprintln!(
            "真实解码通过：{}x{} · {} 帧 · 重启 {} 次 · 解码方式 {}（证据：{}，回退：{}）",
            decoded[0].width,
            decoded[0].height,
            status.frames,
            status.restarts,
            status.summary(),
            status.evidence.clone().unwrap_or_else(|| "-".to_string()),
            status.fallback.clone().unwrap_or_else(|| "-".to_string()),
        );
    }
}
