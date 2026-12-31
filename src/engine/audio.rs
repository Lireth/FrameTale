//! 基础音频播放：FFmpeg PCM 管道 + cpal（Windows WASAPI）输出，并对外提供音频主时钟。

use std::collections::VecDeque;
use std::ffi::OsString;
use std::io::Read;
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{FromSample, SampleFormat, SizedSample, Stream, StreamConfig};

use crate::engine::decoder::configure_no_window;

/// 预读缓冲上限（秒），避免长音频整体堆在内存里。
const BUFFER_SECONDS: usize = 2;
const READ_CHUNK_BYTES: usize = 8192;
const SEEK_EPSILON_SECS: f64 = 0.001;

/// 构造音频解码参数：输出 48k/设备采样率兼容的立体声 f32le PCM（纯函数，便于单测）。
pub fn audio_decode_args(path: &Path, sample_rate: u32, seek_secs: f64) -> Vec<OsString> {
    let mut args: Vec<OsString> = vec![
        "-hide_banner".into(),
        "-loglevel".into(),
        "error".into(),
        "-nostdin".into(),
    ];
    if seek_secs > 0.0 {
        let seek = (seek_secs - SEEK_EPSILON_SECS).max(0.0);
        args.push("-ss".into());
        args.push(format!("{seek:.6}").into());
    }
    args.push("-i".into());
    args.push(path.as_os_str().to_os_string());
    args.extend([
        "-vn".into(),
        "-sn".into(),
        "-dn".into(),
        "-ac".into(),
        "2".into(),
        "-ar".into(),
        sample_rate.to_string().into(),
        "-f".into(),
        "f32le".into(),
        "pipe:1".into(),
    ]);
    args
}

struct AudioShared {
    buffer: Mutex<VecDeque<f32>>,
    played_frames: AtomicU64,
    eof: AtomicBool,
    finished: AtomicBool,
    stream_error: AtomicBool,
    muted: AtomicBool,
    stop: AtomicBool,
    sample_rate: u32,
    timeline_origin: f64,
    max_buffer_samples: usize,
    started_at: Instant,
    last_progress_ms: AtomicU64,
}

impl AudioShared {
    /// 当前音频时钟对应的**时间线时间**；音频结束、输出流出错或未就绪时返回 `None`。
    fn timeline_time(&self) -> Option<f64> {
        if self.finished.load(Ordering::Acquire) || self.stream_error.load(Ordering::Acquire) {
            return None;
        }
        let played = self.played_frames.load(Ordering::Acquire);
        Some(self.timeline_origin + played as f64 / self.sample_rate as f64)
    }
}

fn fill_output<T>(data: &mut [T], channels: usize, shared: &AudioShared)
where
    T: SizedSample + FromSample<f32>,
{
    if channels == 0 {
        return;
    }
    let frames = data.len() / channels;
    let muted = shared.muted.load(Ordering::Acquire);
    let silence = T::from_sample(0.0_f32);
    let mut played: u64 = 0;
    {
        let mut buffer = shared.buffer.lock().unwrap();
        for frame_index in 0..frames {
            let base = frame_index * channels;
            let left = buffer.pop_front();
            let right = buffer.pop_front();
            match (left, right) {
                (Some(l), Some(r)) => {
                    played += 1;
                    if muted {
                        for slot in &mut data[base..base + channels] {
                            *slot = silence;
                        }
                    } else if channels == 1 {
                        data[base] = T::from_sample((l + r) * 0.5);
                    } else {
                        data[base] = T::from_sample(l);
                        data[base + 1] = T::from_sample(r);
                        for slot in &mut data[base + 2..base + channels] {
                            *slot = silence;
                        }
                    }
                }
                (left, right) => {
                    if let Some(sample) = left {
                        buffer.push_front(sample);
                    }
                    if let Some(sample) = right {
                        buffer.push_front(sample);
                    }
                    for slot in &mut data[base..base + channels] {
                        *slot = silence;
                    }
                }
            }
        }
        if shared.eof.load(Ordering::Acquire) && buffer.len() < 2 {
            buffer.clear();
            shared.finished.store(true, Ordering::Release);
        }
    }
    if played > 0 {
        shared.played_frames.fetch_add(played, Ordering::AcqRel);
        shared.last_progress_ms.store(
            shared.started_at.elapsed().as_millis() as u64,
            Ordering::Release,
        );
    }
}

fn build_stream<T>(
    device: &cpal::Device,
    config: &StreamConfig,
    shared: Arc<AudioShared>,
) -> Result<Stream, String>
where
    T: SizedSample + FromSample<f32>,
{
    let channels = config.channels as usize;
    let error_shared = shared.clone();
    let stream = device
        .build_output_stream(
            *config,
            move |data: &mut [T], _| fill_output(data, channels, &shared),
            move |err| {
                error_shared.stream_error.store(true, Ordering::Release);
                tracing::warn!("音频输出流错误：{err}");
            },
            None,
        )
        .map_err(|err| format!("无法创建音频输出流：{err}"))?;
    Ok(stream)
}

/// 单路音频输出引擎：持有 cpal 流、FFmpeg 子进程与预读线程。
pub struct AudioEngine {
    stream: Option<Stream>,
    child: Child,
    reader: Option<JoinHandle<()>>,
    shared: Arc<AudioShared>,
}

impl AudioEngine {
    /// 从 `source_time_secs` 开始播放，`timeline_origin` 为该源时间对应的时间线时间。
    pub fn new(
        ffmpeg_bin: &str,
        path: &Path,
        source_time_secs: f64,
        timeline_origin: f64,
        muted: bool,
    ) -> Result<Self, String> {
        let host = cpal::default_host();
        let device = host
            .default_output_device()
            .ok_or_else(|| "未找到音频输出设备".to_string())?;
        let supported = device
            .default_output_config()
            .map_err(|err| format!("无法读取音频输出配置：{err}"))?;
        let sample_format = supported.sample_format();
        let config: StreamConfig = supported.config();
        let sample_rate = config.sample_rate;

        let shared = Arc::new(AudioShared {
            buffer: Mutex::new(VecDeque::new()),
            played_frames: AtomicU64::new(0),
            eof: AtomicBool::new(false),
            finished: AtomicBool::new(false),
            stream_error: AtomicBool::new(false),
            muted: AtomicBool::new(muted),
            stop: AtomicBool::new(false),
            sample_rate,
            timeline_origin,
            max_buffer_samples: sample_rate as usize * 2 * BUFFER_SECONDS,
            started_at: Instant::now(),
            last_progress_ms: AtomicU64::new(0),
        });

        let stream = match sample_format {
            SampleFormat::F32 => build_stream::<f32>(&device, &config, shared.clone())?,
            SampleFormat::F64 => build_stream::<f64>(&device, &config, shared.clone())?,
            SampleFormat::I16 => build_stream::<i16>(&device, &config, shared.clone())?,
            SampleFormat::U16 => build_stream::<u16>(&device, &config, shared.clone())?,
            SampleFormat::I32 => build_stream::<i32>(&device, &config, shared.clone())?,
            other => return Err(format!("不支持的音频采样格式：{other:?}")),
        };

        let mut cmd = Command::new(ffmpeg_bin);
        cmd.args(audio_decode_args(path, sample_rate, source_time_secs))
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        configure_no_window(&mut cmd);
        let mut child = cmd
            .spawn()
            .map_err(|err| format!("无法启动 FFmpeg 音频解码（{ffmpeg_bin}）：{err}"))?;
        let Some(stdout) = child.stdout.take() else {
            let _ = child.kill();
            let _ = child.wait();
            return Err("无法获取 FFmpeg 音频 stdout".to_string());
        };

        let reader_shared = shared.clone();
        let reader = thread::Builder::new()
            .name("ft-audio-reader".to_string())
            .spawn(move || audio_reader_loop(stdout, reader_shared))
            .ok();

        if let Err(err) = stream.play() {
            shared.stop.store(true, Ordering::Release);
            let _ = child.kill();
            let _ = child.wait();
            if let Some(handle) = reader {
                let _ = handle.join();
            }
            return Err(format!("无法启动音频输出流：{err}"));
        }

        Ok(Self {
            stream: Some(stream),
            child,
            reader,
            shared,
        })
    }

    /// 音频主时钟（时间线时间）。音频已播完或不可用时返回 `None`。
    pub fn timeline_time(&self) -> Option<f64> {
        self.shared.timeline_time()
    }

    pub fn is_finished(&self) -> bool {
        self.shared.finished.load(Ordering::Acquire)
    }

    /// 音频输出流是否报告过错误（回调异常时时钟应失效并回退墙钟）。
    pub fn is_failed(&self) -> bool {
        self.shared.stream_error.load(Ordering::Acquire)
    }

    /// 音频时钟长时间没有推进（启动后无数据，或播放中途输出流停滞）。
    pub fn is_stalled(&self) -> bool {
        if self.shared.stream_error.load(Ordering::Acquire) {
            return true;
        }
        let played = self.shared.played_frames.load(Ordering::Acquire);
        let elapsed_ms = self.shared.started_at.elapsed().as_millis() as u64;
        if played == 0 {
            elapsed_ms > 1000 && !self.shared.eof.load(Ordering::Acquire)
        } else {
            let last_progress = self.shared.last_progress_ms.load(Ordering::Acquire);
            elapsed_ms.saturating_sub(last_progress) > 1000
        }
    }

    pub fn set_muted(&self, muted: bool) {
        self.shared.muted.store(muted, Ordering::Release);
    }
}

impl Drop for AudioEngine {
    fn drop(&mut self) {
        self.shared.stop.store(true, Ordering::Release);
        // 先停 cpal 回调，再结束 FFmpeg 子进程与预读线程。
        drop(self.stream.take());
        let _ = self.child.kill();
        let _ = self.child.wait();
        if let Some(reader) = self.reader.take() {
            let _ = reader.join();
        }
    }
}

fn audio_reader_loop(mut stdout: std::process::ChildStdout, shared: Arc<AudioShared>) {
    let mut carry: Vec<u8> = Vec::with_capacity(4);
    let mut chunk = [0u8; READ_CHUNK_BYTES];
    while !shared.stop.load(Ordering::Acquire) {
        let buffer_full = shared
            .buffer
            .lock()
            .map(|buffer| buffer.len() >= shared.max_buffer_samples)
            .unwrap_or(true);
        if buffer_full {
            thread::sleep(Duration::from_millis(5));
            continue;
        }
        let read = match stdout.read(&mut chunk) {
            Ok(0) => break,
            Ok(n) => n,
            Err(err) if err.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(_) => break,
        };
        let mut bytes = &chunk[..read];
        let mut samples: Vec<f32> = Vec::with_capacity(read / 4 + 1);
        if !carry.is_empty() {
            let need = 4 - carry.len();
            let take = need.min(bytes.len());
            carry.extend_from_slice(&bytes[..take]);
            bytes = &bytes[take..];
            if carry.len() == 4 {
                samples.push(f32::from_le_bytes([carry[0], carry[1], carry[2], carry[3]]));
                carry.clear();
            }
        }
        while bytes.len() >= 4 {
            samples.push(f32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]));
            bytes = &bytes[4..];
        }
        carry.extend_from_slice(bytes);
        if !samples.is_empty()
            && let Ok(mut buffer) = shared.buffer.lock()
        {
            for sample in samples {
                buffer.push_back(sample);
            }
        }
    }
    shared.eof.store(true, Ordering::Release);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn audio_args_output_stereo_f32le_at_device_rate() {
        let args = audio_decode_args(Path::new("music.mp3"), 48000, 2.5);
        let text: Vec<String> = args
            .iter()
            .map(|arg| arg.to_string_lossy().to_string())
            .collect();
        assert!(text.contains(&"music.mp3".to_string()));
        assert!(text.windows(2).any(|w| w[0] == "-ss" && w[1] == "2.499000"));
        assert!(text.windows(2).any(|w| w[0] == "-ac" && w[1] == "2"));
        assert!(text.windows(2).any(|w| w[0] == "-ar" && w[1] == "48000"));
        assert!(text.windows(2).any(|w| w[0] == "-f" && w[1] == "f32le"));
    }

    #[test]
    fn audio_args_omit_seek_at_start() {
        let args = audio_decode_args(Path::new("music.mp3"), 44100, 0.0);
        let text: Vec<String> = args
            .iter()
            .map(|arg| arg.to_string_lossy().to_string())
            .collect();
        assert!(!text.contains(&"-ss".to_string()));
        assert!(text.windows(2).any(|w| w[0] == "-ar" && w[1] == "44100"));
    }
}
