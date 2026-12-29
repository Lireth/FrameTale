//! FFprobe 媒体探测：解析真实文件的容器、视频流与音频流信息。

use std::path::Path;

use anyhow::{Context as _, Result, anyhow};
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// FFprobe 探测结果（与具体文件路径无关的元数据）。
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct MediaProbe {
    pub format_name: Option<String>,
    pub duration_secs: Option<f64>,
    pub size_bytes: Option<u64>,
    pub bit_rate: Option<u64>,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub frame_rate: Option<f64>,
    pub video_codec: Option<String>,
    pub audio_codec: Option<String>,
    pub channels: Option<u32>,
    pub channel_layout: Option<String>,
    pub sample_rate: Option<u32>,
    pub has_video_stream: bool,
    pub has_audio_stream: bool,
}

/// 调用 `ffprobe -print_format json -show_format -show_streams` 探测文件。
///
/// 必须在 Tokio 运行时上下文中执行。
pub async fn probe_file(ffprobe_bin: &str, path: &Path) -> Result<MediaProbe> {
    let output = tokio::process::Command::new(ffprobe_bin)
        .args([
            "-v",
            "error",
            "-print_format",
            "json",
            "-show_format",
            "-show_streams",
        ])
        .arg(path)
        .output()
        .await
        .with_context(|| format!("无法启动 ffprobe（{ffprobe_bin}）"))?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(anyhow!("ffprobe 返回错误：{}", stderr.trim()));
    }

    let value: Value =
        serde_json::from_slice(&output.stdout).context("无法解析 ffprobe 的 JSON 输出")?;
    let file_size = std::fs::metadata(path).map(|m| m.len()).unwrap_or(0);
    Ok(MediaProbe::from_ffprobe_json(&value, file_size))
}

impl MediaProbe {
    /// 从 ffprobe JSON 提取所需字段。对缺失字段保持宽容（返回 `None`）。
    pub fn from_ffprobe_json(value: &Value, file_size: u64) -> MediaProbe {
        let format = value.get("format");
        let streams = value
            .get("streams")
            .and_then(|s| s.as_array())
            .cloned()
            .unwrap_or_default();

        let video_stream = streams.iter().find(|s| {
            s.get("codec_type").and_then(|v| v.as_str()) == Some("video")
                && s.get("disposition")
                    .and_then(|d| d.get("attached_pic"))
                    .and_then(|v| v.as_i64())
                    .unwrap_or(0)
                    == 0
        });
        let audio_stream = streams
            .iter()
            .find(|s| s.get("codec_type").and_then(|v| v.as_str()) == Some("audio"));

        let mut probe = MediaProbe {
            has_video_stream: video_stream.is_some(),
            has_audio_stream: audio_stream.is_some(),
            ..Default::default()
        };

        if let Some(fmt) = format {
            probe.format_name = fmt
                .get("format_name")
                .and_then(|v| v.as_str())
                .map(str::to_string);
            probe.duration_secs = fmt
                .get("duration")
                .and_then(|v| v.as_str())
                .and_then(|s| s.parse::<f64>().ok());
            probe.bit_rate = fmt
                .get("bit_rate")
                .and_then(|v| v.as_str())
                .and_then(|s| s.parse::<u64>().ok());
            probe.size_bytes = fmt
                .get("size")
                .and_then(|v| v.as_str())
                .and_then(|s| s.parse::<u64>().ok());
        }

        if let Some(vs) = video_stream {
            probe.video_codec = vs
                .get("codec_name")
                .and_then(|v| v.as_str())
                .map(str::to_string);
            probe.width = vs.get("width").and_then(|v| v.as_u64()).map(|v| v as u32);
            probe.height = vs.get("height").and_then(|v| v.as_u64()).map(|v| v as u32);
            probe.frame_rate = vs
                .get("avg_frame_rate")
                .and_then(|v| v.as_str())
                .and_then(parse_rational)
                .or_else(|| {
                    vs.get("r_frame_rate")
                        .and_then(|v| v.as_str())
                        .and_then(parse_rational)
                });
            if probe.duration_secs.is_none() {
                probe.duration_secs = vs
                    .get("duration")
                    .and_then(|v| v.as_str())
                    .and_then(|s| s.parse::<f64>().ok());
            }
        }

        if let Some(audio) = audio_stream {
            probe.audio_codec = audio
                .get("codec_name")
                .and_then(|v| v.as_str())
                .map(str::to_string);
            probe.channels = audio
                .get("channels")
                .and_then(|v| v.as_u64())
                .map(|v| v as u32);
            probe.channel_layout = audio
                .get("channel_layout")
                .and_then(|v| v.as_str())
                .map(str::to_string);
            probe.sample_rate = audio
                .get("sample_rate")
                .and_then(|v| v.as_str())
                .and_then(|s| s.parse::<u32>().ok());
            if probe.duration_secs.is_none() {
                probe.duration_secs = audio
                    .get("duration")
                    .and_then(|v| v.as_str())
                    .and_then(|s| s.parse::<f64>().ok());
            }
        }

        if probe.size_bytes.unwrap_or(0) == 0 {
            probe.size_bytes = Some(file_size);
        }

        probe
    }
}

/// 解析 `30000/1001` 形式的帧率。
pub fn parse_rational(text: &str) -> Option<f64> {
    if let Some((num, den)) = text.split_once('/') {
        let num: f64 = num.parse().ok()?;
        let den: f64 = den.parse().ok()?;
        if den == 0.0 {
            return None;
        }
        let value = num / den;
        (value.is_finite() && value > 0.0).then_some(value)
    } else {
        let value: f64 = text.parse().ok()?;
        (value.is_finite() && value > 0.0).then_some(value)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn rational_parsing() {
        assert_eq!(parse_rational("30/1"), Some(30.0));
        assert!((parse_rational("30000/1001").unwrap() - 29.97002997).abs() < 1e-5);
        assert_eq!(parse_rational("0/0"), None);
        assert_eq!(parse_rational("abc"), None);
    }

    #[test]
    fn parses_video_with_audio() {
        let json = json!({
            "format": {
                "format_name": "mov,mp4,m4a",
                "duration": "12.480000",
                "size": "2048000",
                "bit_rate": "1310000"
            },
            "streams": [
                {
                    "codec_type": "video",
                    "codec_name": "h264",
                    "width": 1920,
                    "height": 1080,
                    "avg_frame_rate": "30000/1001",
                    "duration": "12.48"
                },
                {
                    "codec_type": "audio",
                    "codec_name": "aac",
                    "channels": 2,
                    "channel_layout": "stereo",
                    "sample_rate": "48000"
                }
            ]
        });
        let probe = MediaProbe::from_ffprobe_json(&json, 0);
        assert!(probe.has_video_stream && probe.has_audio_stream);
        assert_eq!(probe.width, Some(1920));
        assert_eq!(probe.height, Some(1080));
        assert_eq!(probe.video_codec.as_deref(), Some("h264"));
        assert_eq!(probe.audio_codec.as_deref(), Some("aac"));
        assert_eq!(probe.channels, Some(2));
        assert_eq!(probe.sample_rate, Some(48000));
        assert_eq!(probe.size_bytes, Some(2048000));
        assert!((probe.frame_rate.unwrap() - 29.97).abs() < 0.01);
        assert!((probe.duration_secs.unwrap() - 12.48).abs() < 1e-6);
    }

    #[test]
    fn audio_only_file() {
        let json = json!({
            "format": { "format_name": "mp3", "duration": "72.0" },
            "streams": [
                { "codec_type": "audio", "codec_name": "mp3", "channels": 2, "sample_rate": "44100" }
            ]
        });
        let probe = MediaProbe::from_ffprobe_json(&json, 1024);
        assert!(!probe.has_video_stream);
        assert!(probe.has_audio_stream);
        assert_eq!(probe.duration_secs, Some(72.0));
        assert_eq!(probe.size_bytes, Some(1024));
    }
}
