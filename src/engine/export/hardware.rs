//! 硬件编码器检测。
//!
//! 仅仅在 `ffmpeg -encoders` 里出现名字并不代表可用（驱动缺失、显卡不支持、
//! 会话数占满都会导致初始化失败），因此检测方式是**真实编码 6 帧并检查产物**。
//! 检测结果按 ffmpeg 路径缓存，同一次运行内只检测一次。

use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};

use crate::engine::export::VideoEncoder;
use crate::engine::process::{first_line, hidden_command};
use crate::engine::thumbnail::Ffmpeg;

/// 单个编码器的检测结果。
#[derive(Clone, Debug)]
pub struct EncoderProbe {
    pub encoder: VideoEncoder,
    pub usable: bool,
    pub detail: String,
}

/// 执行一次真实检测（不使用缓存）。
pub fn detect(ffmpeg: &Ffmpeg) -> Vec<EncoderProbe> {
    VideoEncoder::ALL
        .iter()
        .copied()
        .map(|encoder| probe_one(ffmpeg, encoder))
        .collect()
}

/// 检测结果缓存：ffmpeg 路径 + 编码器列表。
type ProbeCache = Mutex<Option<(String, Vec<EncoderProbe>)>>;

/// 带缓存的检测：同一 ffmpeg 只检测一次。
pub fn detect_cached(ffmpeg: &Ffmpeg) -> Vec<EncoderProbe> {
    static CACHE: OnceLock<ProbeCache> = OnceLock::new();
    let cache = CACHE.get_or_init(|| Mutex::new(None));
    let key = ffmpeg.path.to_string_lossy().to_string();

    let mut guard = cache.lock().unwrap_or_else(|poison| poison.into_inner());
    if let Some((cached_key, probes)) = guard.as_ref() {
        if cached_key == &key {
            return probes.clone();
        }
    }

    let probes = detect(ffmpeg);
    *guard = Some((key, probes.clone()));
    probes
}

/// 依据检测结果给出编码器尝试顺序：可用的硬件编码器优先，软件编码兜底。
pub fn select(probes: &[EncoderProbe], prefer_hardware: bool) -> Vec<VideoEncoder> {
    let usable = |encoder: VideoEncoder| {
        probes
            .iter()
            .any(|probe| probe.encoder == encoder && probe.usable)
    };

    let mut order = Vec::new();
    if prefer_hardware {
        for encoder in VideoEncoder::HARDWARE {
            if usable(encoder) {
                order.push(encoder);
            }
        }
    }
    if usable(VideoEncoder::X264) {
        order.push(VideoEncoder::X264);
    }
    order
}

/// 检测结果的简短说明，用于界面展示。
pub fn summary(probes: &[EncoderProbe]) -> String {
    let mut parts = Vec::new();
    for probe in probes {
        if probe.usable {
            parts.push(probe.encoder.label().to_string());
        }
    }
    if parts.is_empty() {
        "没有可用的 H.264 编码器".to_string()
    } else {
        parts.join(" · ")
    }
}

fn probe_one(ffmpeg: &Ffmpeg, encoder: VideoEncoder) -> EncoderProbe {
    let target = probe_path(encoder);
    let _ = std::fs::remove_file(&target);

    let output = hidden_command(&ffmpeg.path)
        .args([
            "-hide_banner",
            "-loglevel",
            "error",
            "-y",
            "-f",
            "lavfi",
            "-i",
            "color=c=black:s=256x144:r=30:d=0.2",
            "-frames:v",
            "6",
            "-c:v",
            encoder.ffmpeg_name(),
            "-b:v",
            "1000k",
        ])
        .arg(&target)
        .output();

    let usable = output
        .as_ref()
        .map(|output| {
            output.status.success()
                && std::fs::metadata(&target)
                    .map(|meta| meta.len() > 0)
                    .unwrap_or(false)
        })
        .unwrap_or(false);

    let detail = if usable {
        "可用".to_string()
    } else {
        let stderr = output
            .as_ref()
            .map(|output| String::from_utf8_lossy(&output.stderr).to_string())
            .unwrap_or_default();
        let line = first_line(&stderr);
        if line.is_empty() {
            format!("{} 初始化失败", encoder.ffmpeg_name())
        } else {
            line
        }
    };

    let _ = std::fs::remove_file(&target);
    EncoderProbe {
        encoder,
        usable,
        detail,
    }
}

fn probe_path(encoder: VideoEncoder) -> PathBuf {
    std::env::temp_dir().join(format!(
        "frametale-encprobe-{}-{}.mp4",
        std::process::id(),
        encoder.ffmpeg_name()
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn probe(encoder: VideoEncoder, usable: bool) -> EncoderProbe {
        EncoderProbe {
            encoder,
            usable,
            detail: String::new(),
        }
    }

    #[test]
    fn hardware_order_prefers_nvenc_then_amf_then_qsv() {
        let probes = vec![
            probe(VideoEncoder::Nvenc, false),
            probe(VideoEncoder::Amf, true),
            probe(VideoEncoder::Qsv, true),
            probe(VideoEncoder::X264, true),
        ];
        assert_eq!(
            select(&probes, true),
            vec![VideoEncoder::Amf, VideoEncoder::Qsv, VideoEncoder::X264]
        );
    }

    #[test]
    fn software_only_when_hardware_disabled() {
        let probes = vec![
            probe(VideoEncoder::Nvenc, true),
            probe(VideoEncoder::X264, true),
        ];
        assert_eq!(select(&probes, false), vec![VideoEncoder::X264]);
    }

    #[test]
    fn unavailable_x264_leaves_no_encoder() {
        let probes = vec![
            probe(VideoEncoder::Nvenc, false),
            probe(VideoEncoder::X264, false),
        ];
        assert!(select(&probes, true).is_empty());
    }

    #[test]
    fn summary_lists_only_usable_encoders() {
        let probes = vec![
            probe(VideoEncoder::Nvenc, true),
            probe(VideoEncoder::Qsv, false),
            probe(VideoEncoder::X264, true),
        ];
        let text = summary(&probes);
        assert!(text.contains("NVIDIA NVENC"));
        assert!(text.contains("libx264"));
        assert!(!text.contains("Intel QSV"));
    }
}
