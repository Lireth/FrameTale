//! FFmpeg CLI 解码子进程：视频顺序解码 + 前瞻预取、图片单帧解码，输出固定尺寸 BGRA 帧。

use std::ffi::OsString;
use std::io::{BufReader, Read};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdout, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::thread::{self, JoinHandle};

use uuid::Uuid;

use crate::engine::frame_cache::{FrameCache, FrameData, FrameKey};

/// 目标帧之后额外预取的最大帧数。
pub const LOOKAHEAD_FRAMES: u64 = 8;
/// 目标帧向前跳跃超过该帧数时重新 seek，而不是顺序解码中间所有帧。
pub const MAX_FORWARD_SKIP_FRAMES: u64 = 120;
/// 帧缓存容量上限（帧数 / 字节）。
pub const CACHE_CAPACITY_FRAMES: usize = 24;
pub const CACHE_MAX_BYTES: usize = 96 * 1024 * 1024;

/// 输入 seek 的微小提前量（秒），避免浮点误差把目标帧判为早于 seek 点而丢弃。
const SEEK_EPSILON_SECS: f64 = 0.001;

/// Windows 下隐藏 FFmpeg 子进程的控制台窗口。
pub(crate) fn configure_no_window(cmd: &mut Command) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    #[cfg(not(windows))]
    let _ = cmd;
}

fn decode_args(
    path: &Path,
    width: u32,
    height: u32,
    seek_secs: Option<f64>,
    single_frame: bool,
) -> Vec<OsString> {
    let mut args: Vec<OsString> = vec![
        "-hide_banner".into(),
        "-loglevel".into(),
        "error".into(),
        "-nostdin".into(),
    ];
    if let Some(seek) = seek_secs.filter(|s| *s > 0.0) {
        args.push("-ss".into());
        args.push(format!("{seek:.6}").into());
    }
    args.push("-i".into());
    args.push(path.as_os_str().to_os_string());
    args.extend(["-an".into(), "-sn".into(), "-dn".into()]);
    if single_frame {
        args.push("-frames:v".into());
        args.push("1".into());
    }
    args.extend([
        "-vf".into(),
        format!(
            "scale={width}:{height}:force_original_aspect_ratio=decrease:flags=bilinear,pad={width}:{height}:(ow-iw)/2:(oh-ih)/2:black"
        )
        .into(),
        "-pix_fmt".into(),
        "bgra".into(),
        "-f".into(),
        "rawvideo".into(),
        "pipe:1".into(),
    ]);
    args
}

/// 构造视频解码参数（纯函数，便于单测）。
pub fn video_decode_args(path: &Path, width: u32, height: u32, seek_secs: f64) -> Vec<OsString> {
    decode_args(path, width, height, Some(seek_secs), false)
}

/// 构造图片解码参数（纯函数，便于单测）。
pub fn image_decode_args(path: &Path, width: u32, height: u32) -> Vec<OsString> {
    decode_args(path, width, height, None, true)
}

/// 从字节流读取一帧固定尺寸的 BGRA 数据；流结束返回 `Ok(None)`。
pub fn read_frame(
    reader: &mut impl Read,
    width: u32,
    height: u32,
) -> std::io::Result<Option<Vec<u8>>> {
    let size = FrameData::frame_bytes(width, height);
    let mut buf = vec![0u8; size];
    let mut filled = 0usize;
    while filled < size {
        match reader.read(&mut buf[filled..]) {
            Ok(0) => {
                if filled == 0 {
                    return Ok(None);
                }
                return Err(std::io::Error::new(
                    std::io::ErrorKind::UnexpectedEof,
                    "解码输出帧不完整",
                ));
            }
            Ok(n) => filled += n,
            Err(err) if err.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(err) => return Err(err),
        }
    }
    Ok(Some(buf))
}

struct ActiveStream {
    start_frame: u64,
    next_frame: u64,
    child: Child,
    reader: BufReader<ChildStdout>,
    stderr: Option<std::process::ChildStderr>,
    eof: bool,
}

/// 判断当前解码流是否必须重启（重新 seek）。
///
/// - 流已结束或目标帧早于本次流的起始帧：必须重启；
/// - 目标帧在流已解码区间 `[start_frame, next_frame)` 内：仅当缓存缺失（被淘汰）时重启，
///   否则继续顺序前瞻，避免正常播放时逐帧重启 FFmpeg；
/// - 目标帧超前 `MAX_FORWARD_SKIP_FRAMES` 以上：重启以跳过中间帧。
pub(crate) fn should_restart_stream(
    target: u64,
    start_frame: u64,
    next_frame: u64,
    eof: bool,
    target_cached: bool,
) -> bool {
    if eof || target < start_frame {
        return true;
    }
    if target >= next_frame {
        target > next_frame.saturating_add(MAX_FORWARD_SKIP_FRAMES)
    } else {
        !target_cached
    }
}

impl ActiveStream {
    fn kill(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
        self.eof = true;
    }

    /// 读取进程退出后的 stderr，用于向界面反馈解码失败原因。
    fn finish_eof(&mut self) -> Option<String> {
        self.eof = true;
        let mut stderr_text = String::new();
        if let Some(mut stderr) = self.stderr.take() {
            let _ = stderr.read_to_string(&mut stderr_text);
        }
        let status = self.child.wait().ok();
        let trimmed = stderr_text.trim().to_string();
        if !trimmed.is_empty() {
            Some(trimmed)
        } else if let Some(status) = status
            && !status.success()
        {
            Some(format!("FFmpeg 退出码 {:?}", status.code()))
        } else {
            None
        }
    }
}

impl Drop for ActiveStream {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn spawn_stream(
    ffmpeg_bin: &str,
    path: &Path,
    width: u32,
    height: u32,
    seek_secs: f64,
    start_frame: u64,
) -> std::io::Result<ActiveStream> {
    let mut cmd = Command::new(ffmpeg_bin);
    cmd.args(video_decode_args(path, width, height, seek_secs))
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    configure_no_window(&mut cmd);
    let mut child = cmd.spawn()?;
    let Some(stdout) = child.stdout.take() else {
        let _ = child.kill();
        let _ = child.wait();
        return Err(std::io::Error::other("无法获取 FFmpeg stdout"));
    };
    let stderr = child.stderr.take();
    Ok(ActiveStream {
        start_frame,
        next_frame: start_frame,
        child,
        reader: BufReader::new(stdout),
        stderr,
        eof: false,
    })
}

fn decode_image_frame(
    ffmpeg_bin: &str,
    path: &Path,
    width: u32,
    height: u32,
) -> Result<Vec<u8>, String> {
    let mut cmd = Command::new(ffmpeg_bin);
    cmd.args(image_decode_args(path, width, height))
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    configure_no_window(&mut cmd);
    let mut child = cmd
        .spawn()
        .map_err(|err| format!("无法启动 FFmpeg（{ffmpeg_bin}）：{err}"))?;
    let Some(stdout) = child.stdout.take() else {
        let _ = child.kill();
        let _ = child.wait();
        return Err("无法获取 FFmpeg stdout".to_string());
    };
    let mut reader = BufReader::new(stdout);
    let frame = read_frame(&mut reader, width, height);
    drop(reader);
    let mut stderr_text = String::new();
    if let Some(mut stderr) = child.stderr.take() {
        let _ = stderr.read_to_string(&mut stderr_text);
    }
    let _ = child.wait();
    match frame {
        Ok(Some(bytes)) => Ok(bytes),
        Ok(None) => {
            let detail = stderr_text.trim();
            Err(if detail.is_empty() {
                "FFmpeg 未输出图像帧".to_string()
            } else {
                format!("FFmpeg 解码失败：{detail}")
            })
        }
        Err(err) => Err(format!("读取图像帧失败：{err}")),
    }
}

struct WorkerShared {
    state: Mutex<WorkerState>,
    cv: Condvar,
    cache: Arc<Mutex<FrameCache>>,
    last_error: Arc<Mutex<Option<String>>>,
    dirty: Arc<AtomicBool>,
    asset_id: Uuid,
}

struct WorkerState {
    target: Option<u64>,
    generation: u64,
    stop: bool,
}

impl WorkerShared {
    fn insert_frame(&self, frame_index: u64, width: u32, height: u32, bgra: Vec<u8>) {
        let data = Arc::new(FrameData {
            width,
            height,
            bgra,
        });
        if let Ok(mut cache) = self.cache.lock() {
            cache.insert(
                FrameKey {
                    asset_id: self.asset_id,
                    frame_index,
                },
                data,
            );
        }
        if let Ok(mut error) = self.last_error.lock()
            && error.is_some()
        {
            *error = None;
        }
        self.dirty.store(true, Ordering::Release);
    }

    fn set_error(&self, message: impl Into<String>) {
        if let Ok(mut error) = self.last_error.lock() {
            *error = Some(message.into());
        }
    }
}

/// 解码工作线程配置。
pub struct WorkerConfig {
    pub ffmpeg_bin: String,
    pub asset_id: Uuid,
    pub path: PathBuf,
    pub width: u32,
    pub height: u32,
    pub fps: f64,
    pub is_image: bool,
}

/// 单个素材的解码工作线程：按请求 seek/顺序解码并前瞻预取到共享帧缓存。
pub struct DecodeWorker {
    shared: Arc<WorkerShared>,
    handle: Option<JoinHandle<()>>,
}

impl DecodeWorker {
    pub fn spawn(
        config: WorkerConfig,
        cache: Arc<Mutex<FrameCache>>,
        last_error: Arc<Mutex<Option<String>>>,
        dirty: Arc<AtomicBool>,
    ) -> Self {
        let shared = Arc::new(WorkerShared {
            state: Mutex::new(WorkerState {
                target: None,
                generation: 0,
                stop: false,
            }),
            cv: Condvar::new(),
            cache,
            last_error,
            dirty,
            asset_id: config.asset_id,
        });
        let thread_shared = shared.clone();
        let handle = thread::Builder::new()
            .name(format!("ft-decode-{}", config.asset_id.simple()))
            .spawn(move || worker_loop(config, thread_shared))
            .ok();
        Self { shared, handle }
    }

    /// 请求解码指定源帧（最新请求覆盖旧请求）。
    pub fn request(&self, frame_index: u64) {
        if let Ok(mut state) = self.shared.state.lock() {
            state.target = Some(frame_index);
            state.generation = state.generation.wrapping_add(1);
        }
        self.shared.cv.notify_all();
    }

    pub fn stop(&mut self) {
        if let Ok(mut state) = self.shared.state.lock() {
            state.stop = true;
        }
        self.shared.cv.notify_all();
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}

impl Drop for DecodeWorker {
    fn drop(&mut self) {
        self.stop();
    }
}

fn worker_loop(config: WorkerConfig, shared: Arc<WorkerShared>) {
    let mut active_generation: u64 = 0;
    let mut stream: Option<ActiveStream> = None;
    let mut image_done = false;

    loop {
        // 等待新的请求（generation 变化）或停止信号。
        let mut target = {
            let mut state = shared.state.lock().unwrap();
            loop {
                if state.stop {
                    return;
                }
                if let Some(target) = state.target
                    && state.generation != active_generation
                {
                    active_generation = state.generation;
                    break target;
                }
                state = shared.cv.wait(state).unwrap();
            }
        };

        if config.is_image {
            if !image_done {
                match decode_image_frame(
                    &config.ffmpeg_bin,
                    &config.path,
                    config.width,
                    config.height,
                ) {
                    Ok(bytes) => shared.insert_frame(0, config.width, config.height, bytes),
                    Err(err) => shared.set_error(err),
                }
                image_done = true;
            }
            continue;
        }

        // 持续服务当前请求，直到目标帧前瞻完成或收到新请求。
        loop {
            {
                let state = shared.state.lock().unwrap();
                if state.stop {
                    return;
                }
                if let Some(latest) = state.target
                    && state.generation != active_generation
                {
                    active_generation = state.generation;
                    target = latest;
                }
            }

            let need_restart = match &stream {
                None => true,
                Some(active) => {
                    let target_cached = (active.start_frame..active.next_frame).contains(&target)
                        && shared
                            .cache
                            .lock()
                            .map(|cache| {
                                cache.contains(&FrameKey {
                                    asset_id: shared.asset_id,
                                    frame_index: target,
                                })
                            })
                            .unwrap_or(false);
                    should_restart_stream(
                        target,
                        active.start_frame,
                        active.next_frame,
                        active.eof,
                        target_cached,
                    )
                }
            };
            if need_restart {
                stream = None;
                let seek = (target as f64 / config.fps - SEEK_EPSILON_SECS).max(0.0);
                match spawn_stream(
                    &config.ffmpeg_bin,
                    &config.path,
                    config.width,
                    config.height,
                    seek,
                    target,
                ) {
                    Ok(active) => stream = Some(active),
                    Err(err) => {
                        shared
                            .set_error(format!("无法启动 FFmpeg（{}）：{err}", config.ffmpeg_bin));
                        break;
                    }
                }
            }

            let mut hit_new_request = false;
            while let Some(active) = stream.as_mut() {
                if active.eof || active.next_frame > target.saturating_add(LOOKAHEAD_FRAMES) {
                    break;
                }
                {
                    let state = shared.state.lock().unwrap();
                    if state.stop {
                        return;
                    }
                    if let Some(latest) = state.target
                        && state.generation != active_generation
                    {
                        active_generation = state.generation;
                        target = latest;
                        hit_new_request = true;
                        break;
                    }
                }
                match read_frame(&mut active.reader, config.width, config.height) {
                    Ok(Some(bytes)) => {
                        let frame_index = active.next_frame;
                        shared.insert_frame(frame_index, config.width, config.height, bytes);
                        active.next_frame += 1;
                    }
                    Ok(None) => {
                        if let Some(err) = active.finish_eof() {
                            shared.set_error(format!("FFmpeg 解码失败：{err}"));
                        }
                        break;
                    }
                    Err(err) => {
                        shared.set_error(format!("读取解码帧失败：{err}"));
                        active.kill();
                        break;
                    }
                }
            }

            if hit_new_request {
                continue;
            }
            // 前瞻完成或流结束，回到外层等待新请求。
            break;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn video_args_include_accurate_seek_scale_and_bgra_pipe() {
        let args = video_decode_args(Path::new("clip.mp4"), 960, 540, 1.5);
        let text: Vec<String> = args
            .iter()
            .map(|arg| arg.to_string_lossy().to_string())
            .collect();
        assert!(text.windows(2).any(|w| w[0] == "-ss" && w[1] == "1.500000"));
        assert!(text.contains(&"clip.mp4".to_string()));
        assert!(text.contains(&"bgra".to_string()));
        assert!(text.contains(&"rawvideo".to_string()));
        let filter = text
            .windows(2)
            .find(|w| w[0] == "-vf")
            .map(|w| w[1].clone())
            .unwrap();
        assert!(filter.contains("scale=960:540"));
        assert!(filter.contains("pad=960:540"));
        assert!(!text.contains(&"-frames:v".to_string()));
    }

    #[test]
    fn video_args_omit_non_positive_seek() {
        let args = video_decode_args(Path::new("clip.mp4"), 640, 360, 0.0);
        let text: Vec<String> = args
            .iter()
            .map(|arg| arg.to_string_lossy().to_string())
            .collect();
        assert!(!text.contains(&"-ss".to_string()));
    }

    #[test]
    fn image_args_limit_single_frame() {
        let args = image_decode_args(Path::new("still.png"), 640, 360);
        let text: Vec<String> = args
            .iter()
            .map(|arg| arg.to_string_lossy().to_string())
            .collect();
        assert!(text.windows(2).any(|w| w[0] == "-frames:v" && w[1] == "1"));
        assert!(!text.contains(&"-ss".to_string()));
        assert!(text.contains(&"bgra".to_string()));
    }

    #[test]
    fn stream_restart_policy_keeps_sequential_playback_alive() {
        // 前瞻把 next_frame 推进到 9 后，顺序播放到第 1 帧不应重启。
        assert!(!should_restart_stream(1, 0, 9, false, true));
        // 目标仍在已解码区间且缓存命中：不重启。
        assert!(!should_restart_stream(5, 0, 9, false, true));
        // 目标在已解码区间但缓存缺失（被淘汰）：需要重启补帧。
        assert!(should_restart_stream(5, 0, 9, false, false));
        // 回退到本次流起始帧之前：重启。
        assert!(should_restart_stream(3, 5, 12, false, false));
        // 流结束：重启。
        assert!(should_restart_stream(5, 0, 9, true, true));
        // 向前跳跃不超过阈值：继续顺序解码；超过阈值：重启。
        assert!(!should_restart_stream(100, 0, 9, false, false));
        assert!(should_restart_stream(200, 0, 9, false, false));
        // 目标正好是下一待解码帧：继续顺序解码。
        assert!(!should_restart_stream(9, 0, 9, false, false));
    }

    #[test]
    fn read_frame_handles_eof_and_partial_frames() {
        let data = vec![7u8; FrameData::frame_bytes(2, 2)];
        let mut cursor = std::io::Cursor::new(data.clone());
        assert_eq!(read_frame(&mut cursor, 2, 2).unwrap(), Some(data));

        let mut empty = std::io::Cursor::new(Vec::<u8>::new());
        assert_eq!(read_frame(&mut empty, 2, 2).unwrap(), None);

        let mut partial = std::io::Cursor::new(vec![1u8; 5]);
        assert!(read_frame(&mut partial, 2, 2).is_err());
    }
}
