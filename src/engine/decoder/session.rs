//! 单个 ffmpeg 解码会话。
//!
//! 会话 = 一个常驻的 ffmpeg 子进程 + 一个顺序读帧线程：
//! - ffmpeg 把解码结果以 `bgra` 原始像素写入 stdout 管道；
//! - 读帧线程按「输出宽 × 高 × 4」精确读取每一帧，通过有界通道交给工作线程；
//! - 通道容量为 2，管道背压会让 ffmpeg 自然停在预取位置，不会无限解码；
//! - stderr 由独立线程持续排空，避免日志写满导致 ffmpeg 阻塞。

use std::io::{BufRead, BufReader, ErrorKind, Read};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdout, Command, Stdio};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, SyncSender};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use crate::engine::process::hidden_command;

/// 一个会话的解码参数。
#[derive(Clone, Debug)]
pub struct SessionSpec {
    pub asset: PathBuf,
    /// 输出帧率（千分之一单位）。
    pub fps_milli: u32,
    /// 会话首帧对应的绝对帧序号。
    pub start_index: i64,
    /// 输入定位时间（毫秒）。
    pub start_ms: i64,
    pub src_width: u32,
    pub src_height: u32,
    pub out_width: u32,
    pub out_height: u32,
    pub is_image: bool,
    /// 用于 `-hwaccel` 的加速方式 id；`None` 表示 CPU 软件解码。
    pub accel: Option<&'static str>,
}

impl SessionSpec {
    /// 每帧字节数（BGRA）。
    pub fn frame_bytes(&self) -> usize {
        self.out_width as usize * self.out_height as usize * 4
    }
}

/// 读帧线程发给工作线程的消息。
enum FrameMsg {
    Frame(Vec<u8>),
    Eof,
    Error(String),
}

/// 一帧原始 BGRA 数据。
pub struct RawFrame {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
}

impl RawFrame {
    /// 包装成 GPUI 可直接绘制的图像（零拷贝：像素缓冲直接交给图像）。
    pub fn into_render_image(self) -> Option<Arc<gpui::RenderImage>> {
        let buffer = image::RgbaImage::from_raw(self.width, self.height, self.pixels)?;
        Some(Arc::new(gpui::RenderImage::new(vec![image::Frame::new(
            buffer,
        )])))
    }
}

/// 读取一帧的结果。
pub enum FrameOutcome {
    Frame(RawFrame),
    Timeout,
    Eof,
    Error(String),
}

/// 一个解码会话。
pub struct Session {
    child: Child,
    rx: Receiver<FrameMsg>,
    recycle: SyncSender<Vec<u8>>,
    log: Arc<Mutex<String>>,
    /// 下一个将从管道读出的帧的绝对帧序号。
    pub next_index: i64,
    /// 是否已经读到结尾 / 出错。
    pub finished: bool,
    pub spec: SessionSpec,
}

impl Session {
    /// 启动 ffmpeg 并准备读帧。
    pub fn open(ffmpeg: &Path, spec: SessionSpec) -> Result<Self, String> {
        let frame_bytes = spec.frame_bytes();
        if frame_bytes == 0 {
            return Err("输出尺寸无效".to_string());
        }

        let mut command = build_command(ffmpeg, &spec);
        command
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());

        let mut child = command
            .spawn()
            .map_err(|error| format!("无法启动 ffmpeg：{error}"))?;
        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| "无法读取 ffmpeg 输出管道".to_string())?;
        let stderr = child
            .stderr
            .take()
            .ok_or_else(|| "无法读取 ffmpeg 日志管道".to_string())?;

        let log = Arc::new(Mutex::new(String::new()));
        spawn_log_reader(stderr, log.clone());

        let (tx, rx) = mpsc::sync_channel::<FrameMsg>(2);
        let (recycle_tx, recycle_rx) = mpsc::sync_channel::<Vec<u8>>(2);
        spawn_frame_reader(stdout, frame_bytes, tx, recycle_rx)?;

        Ok(Self {
            child,
            rx,
            recycle: recycle_tx,
            log,
            next_index: spec.start_index,
            finished: false,
            spec,
        })
    }

    /// 会话是否可以直接服务该请求（素材 / 输出参数一致且目标帧在顺序范围之内）。
    pub fn matches(
        &self,
        asset: &Path,
        fps_milli: u32,
        out_size: (u32, u32),
        is_image: bool,
        target_index: i64,
        max_skip: i64,
    ) -> bool {
        self.spec.asset == asset
            && self.spec.fps_milli == fps_milli
            && (self.spec.out_width, self.spec.out_height) == out_size
            && self.spec.is_image == is_image
            && !self.finished
            && target_index >= self.next_index
            && target_index - self.next_index <= max_skip
    }

    /// 读取下一帧；超时只是表示暂时还没有数据，不代表失败。
    pub fn next_frame(&mut self, timeout: Duration) -> FrameOutcome {
        if self.finished {
            return FrameOutcome::Eof;
        }
        match self.rx.recv_timeout(timeout) {
            Ok(FrameMsg::Frame(pixels)) => {
                let expected = self.spec.frame_bytes();
                if pixels.len() != expected {
                    self.finished = true;
                    return FrameOutcome::Error(format!(
                        "帧数据长度异常：期望 {expected} 字节，实际 {} 字节",
                        pixels.len()
                    ));
                }
                let index = self.next_index;
                self.next_index = index + 1;
                FrameOutcome::Frame(RawFrame {
                    width: self.spec.out_width,
                    height: self.spec.out_height,
                    pixels,
                })
            }
            Ok(FrameMsg::Eof) => {
                self.finished = true;
                FrameOutcome::Eof
            }
            Ok(FrameMsg::Error(error)) => {
                self.finished = true;
                FrameOutcome::Error(error)
            }
            Err(RecvTimeoutError::Timeout) => FrameOutcome::Timeout,
            Err(RecvTimeoutError::Disconnected) => {
                self.finished = true;
                FrameOutcome::Eof
            }
        }
    }

    /// 归还不再需要的像素缓冲，减少大对象分配。
    pub fn recycle(&self, pixels: Vec<u8>) {
        let _ = self.recycle.try_send(pixels);
    }

    /// 最近的 ffmpeg 日志（用于错误提示）。
    pub fn log_text(&self) -> String {
        self.log.lock().map(|log| log.clone()).unwrap_or_default()
    }

    /// ffmpeg 是否已经退出；`Some(true)` 表示正常结束（素材到头）。
    pub fn exit_success(&mut self) -> Option<bool> {
        match self.child.try_wait() {
            Ok(Some(status)) => Some(status.success()),
            _ => None,
        }
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        // 关闭进程与管道：读帧线程与日志线程随之退出。
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// 构造 ffmpeg 命令行。
fn build_command(ffmpeg: &Path, spec: &SessionSpec) -> Command {
    let mut command = hidden_command(ffmpeg);
    command
        .arg("-nostdin")
        .arg("-hide_banner")
        .arg("-loglevel")
        .arg("error")
        .arg("-nostats");

    if let Some(accel) = spec.accel {
        command.arg("-hwaccel").arg(accel);
    }

    // 输入定位：ffmpeg 会解码到关键帧后精确丢弃到目标时间点。
    if !spec.is_image && spec.start_ms > 0 {
        command
            .arg("-ss")
            .arg(format!("{:.3}", spec.start_ms as f64 / 1000.0));
    }

    command.arg("-i").arg(&spec.asset);
    command
        .arg("-map")
        .arg("0:v:0")
        .arg("-an")
        .arg("-sn")
        .arg("-dn");

    // 视频统一重采样到项目帧率，保证「帧序号 ↔ 时间」一一对应；
    // 图片只有一帧，不需要 fps 滤镜。
    let mut filters: Vec<String> = Vec::new();
    if !spec.is_image {
        filters.push(format!("fps={:.3}", spec.fps_milli as f64 / 1000.0));
    }
    if spec.out_width != spec.src_width || spec.out_height != spec.src_height {
        filters.push(format!("scale={}:{}", spec.out_width, spec.out_height));
    }
    if !filters.is_empty() {
        command.arg("-vf").arg(filters.join(","));
    }

    if spec.is_image {
        command.arg("-frames:v").arg("1");
    }

    command
        .arg("-pix_fmt")
        .arg("bgra")
        // 预览缩放使用双线性即可，避免每帧额外的高质量缩放开销。
        .arg("-sws_flags")
        .arg("bilinear")
        // 限制 ffmpeg 解码线程数，避免抢满 CPU。
        .arg("-threads")
        .arg("4")
        .arg("-f")
        .arg("rawvideo")
        .arg("pipe:1");
    command
}

fn spawn_log_reader(stderr: impl Read + Send + 'static, log: Arc<Mutex<String>>) {
    let _ = thread::Builder::new()
        .name("frametale-ffmpeg-log".to_string())
        .spawn(move || {
            let mut reader = BufReader::new(stderr);
            let mut line = String::new();
            loop {
                line.clear();
                match reader.read_line(&mut line) {
                    Ok(0) | Err(_) => break,
                    Ok(_) => {
                        if let Ok(mut guard) = log.lock() {
                            if guard.len() > 8 * 1024 {
                                guard.drain(..4 * 1024);
                            }
                            guard.push_str(&line);
                        }
                    }
                }
            }
        });
}

fn spawn_frame_reader(
    mut stdout: ChildStdout,
    frame_bytes: usize,
    tx: SyncSender<FrameMsg>,
    recycle: Receiver<Vec<u8>>,
) -> Result<(), String> {
    thread::Builder::new()
        .name("frametale-decode-read".to_string())
        .spawn(move || loop {
            let mut buffer = match recycle.try_recv() {
                Ok(mut reused) => {
                    reused.resize(frame_bytes, 0);
                    reused
                }
                Err(_) => vec![0u8; frame_bytes],
            };

            match read_exact_or_eof(&mut stdout, &mut buffer) {
                Ok(true) => {
                    if tx.send(FrameMsg::Frame(buffer)).is_err() {
                        break;
                    }
                }
                Ok(false) => {
                    let _ = tx.send(FrameMsg::Eof);
                    break;
                }
                Err(error) => {
                    let _ = tx.send(FrameMsg::Error(format!("读取解码数据失败：{error}")));
                    break;
                }
            }
        })
        .map(|_| ())
        .map_err(|error| format!("无法创建解码读帧线程：{error}"))
}

/// 读满整个缓冲区；中途遇到 EOF 返回 `false`。
fn read_exact_or_eof(reader: &mut impl Read, buffer: &mut [u8]) -> std::io::Result<bool> {
    let mut filled = 0;
    while filled < buffer.len() {
        match reader.read(&mut buffer[filled..]) {
            Ok(0) => return Ok(false),
            Ok(read) => filled += read,
            Err(error) if error.kind() == ErrorKind::Interrupted => continue,
            Err(error) => return Err(error),
        }
    }
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spec() -> SessionSpec {
        SessionSpec {
            asset: PathBuf::from(r"D:\素材\测试.mp4"),
            fps_milli: 30_000,
            start_index: 30,
            start_ms: 1_000,
            src_width: 640,
            src_height: 360,
            out_width: 640,
            out_height: 360,
            is_image: false,
            accel: None,
        }
    }

    #[test]
    fn frame_bytes_matches_bgra_size() {
        assert_eq!(spec().frame_bytes(), 640 * 360 * 4);
    }

    #[test]
    fn command_contains_critical_arguments() {
        let command = build_command(Path::new(r"C:\ffmpeg\bin\ffmpeg.exe"), &spec());
        let args: Vec<String> = command
            .get_args()
            .map(|arg| arg.to_string_lossy().to_string())
            .collect();
        assert!(args.iter().any(|arg| arg == "-ss"));
        assert!(args.iter().any(|arg| arg == "1.000"));
        assert!(args.iter().any(|arg| arg == "fps=30.000"));
        assert!(args.iter().any(|arg| arg == "rawvideo"));
        assert!(args.iter().any(|arg| arg == "bgra"));
        assert!(args.iter().any(|arg| arg == "pipe:1"));
        // 未指定加速方式时不应出现 -hwaccel
        assert!(!args.iter().any(|arg| arg == "-hwaccel"));
    }

    #[test]
    fn image_command_skips_seek_and_fps_filter() {
        let mut spec = spec();
        spec.is_image = true;
        spec.start_ms = 5_000;
        let command = build_command(Path::new(r"C:\ffmpeg\bin\ffmpeg.exe"), &spec);
        let args: Vec<String> = command
            .get_args()
            .map(|arg| arg.to_string_lossy().to_string())
            .collect();
        assert!(!args.iter().any(|arg| arg == "-ss"));
        assert!(!args.iter().any(|arg| arg.starts_with("fps=")));
        assert!(args.iter().any(|arg| arg == "-frames:v"));
    }

    #[test]
    fn hwaccel_argument_is_forwarded() {
        let mut spec = spec();
        spec.accel = Some("cuda");
        let command = build_command(Path::new(r"C:\ffmpeg\bin\ffmpeg.exe"), &spec);
        let args: Vec<String> = command
            .get_args()
            .map(|arg| arg.to_string_lossy().to_string())
            .collect();
        let position = args.iter().position(|arg| arg == "-hwaccel");
        assert_eq!(position.map(|index| args[index + 1].as_str()), Some("cuda"));
    }
}
