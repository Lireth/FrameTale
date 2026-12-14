//! FFprobe 探测引擎。
//!
//! 只使用系统上真实存在的 ffprobe；找不到时明确返回 `None`，
//! 由 UI 展示“未检测到 ffprobe”，不会伪造元数据。

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::engine::process::{find_in_path, hidden_command};
use crate::media::model::MediaKind;

/// 已检测到的 ffprobe。
#[derive(Clone, Debug)]
pub struct Ffprobe {
    pub path: PathBuf,
    pub version: String,
}

/// 单次探测得到的元数据。
///
/// 可序列化，用于把探测结果写入本地缓存，避免重复启动 ffprobe。
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct ProbeData {
    pub kind: Option<MediaKind>,
    pub duration_ms: Option<i64>,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub fps: Option<f64>,
    pub video_codec: Option<String>,
    pub audio_codec: Option<String>,
    pub sample_rate: Option<u32>,
    pub channels: Option<u32>,
}

impl Ffprobe {
    /// 在常见位置查找 ffprobe。
    pub fn detect() -> Option<Self> {
        let mut candidates: Vec<PathBuf> = Vec::new();

        if let Some(from_env) = std::env::var_os("FRAMETALE_FFPROBE") {
            let path = PathBuf::from(from_env);
            if path.is_file() {
                candidates.push(path);
            } else {
                tracing::warn!(
                    path = %path.display(),
                    "FRAMETALE_FFPROBE 指向的文件不存在，将回退到自动查找"
                );
            }
        }

        if let Ok(exe) = std::env::current_exe() {
            if let Some(dir) = exe.parent() {
                candidates.push(dir.join("ffprobe.exe"));
                candidates.push(dir.join("tools").join("ffprobe.exe"));
            }
        }

        candidates.push(PathBuf::from("ffprobe.exe"));
        candidates.push(PathBuf::from("tools").join("ffprobe.exe"));

        for candidate in candidates {
            if !candidate.is_file() {
                continue;
            }
            if let Some(version) = read_version(&candidate) {
                return Some(Self {
                    path: candidate,
                    version,
                });
            }
        }

        // 最后回退到 PATH
        if let Some(path) = find_in_path("ffprobe") {
            if let Some(version) = read_version(&path) {
                return Some(Self { path, version });
            }
        }

        None
    }

    /// 探测一个媒体文件的元数据。
    pub fn probe(&self, path: &Path) -> Result<ProbeData, String> {
        let output = hidden_command(&self.path)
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
            .map_err(|error| format!("无法运行 ffprobe：{error}"))?;

        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr);
            return Err(format!("ffprobe 返回错误：{}", stderr.trim()));
        }

        let json: Value =
            serde_json::from_slice(&output.stdout).map_err(|error| format!("解析失败：{error}"))?;

        Ok(parse_probe_json(&json, path))
    }
}

/// 解析 ffprobe 的 JSON 输出。
fn parse_probe_json(json: &Value, path: &Path) -> ProbeData {
    let mut data = ProbeData::default();

    let streams = json
        .get("streams")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();

    for stream in &streams {
        let codec_type = stream
            .get("codec_type")
            .and_then(Value::as_str)
            .unwrap_or("");
        match codec_type {
            "video" if data.video_codec.is_none() => {
                data.video_codec = stream
                    .get("codec_name")
                    .and_then(Value::as_str)
                    .map(str::to_string);
                data.width = stream
                    .get("width")
                    .and_then(Value::as_u64)
                    .map(|v| v as u32);
                data.height = stream
                    .get("height")
                    .and_then(Value::as_u64)
                    .map(|v| v as u32);
                data.fps = stream
                    .get("avg_frame_rate")
                    .and_then(Value::as_str)
                    .and_then(parse_rational)
                    .filter(|fps| *fps > 0.0 && *fps < 240.0);
            }
            "audio" if data.audio_codec.is_none() => {
                data.audio_codec = stream
                    .get("codec_name")
                    .and_then(Value::as_str)
                    .map(str::to_string);
                data.sample_rate = stream
                    .get("sample_rate")
                    .and_then(Value::as_str)
                    .and_then(|value| value.parse::<u32>().ok());
                data.channels = stream
                    .get("channels")
                    .and_then(Value::as_u64)
                    .map(|v| v as u32);
            }
            _ => {}
        }
    }

    data.duration_ms = json
        .get("format")
        .and_then(|format| format.get("duration"))
        .and_then(Value::as_str)
        .and_then(|value| value.parse::<f64>().ok())
        .map(|seconds| (seconds * 1000.0).round() as i64)
        .filter(|ms| *ms > 0);

    // 静态图片在 ffprobe 中同样以 video 流出现，必须单独判定，
    // 否则 PNG / JPEG / WebP 会被误判成视频素材。
    if is_still_image(json, path) {
        data.kind = Some(MediaKind::Image);
        data.duration_ms = None;
        data.fps = None;
        data.audio_codec = None;
        return data;
    }

    data.kind = if data.video_codec.is_some() {
        Some(MediaKind::Video)
    } else if data.audio_codec.is_some() {
        Some(MediaKind::Audio)
    } else {
        path.extension()
            .and_then(|ext| ext.to_str())
            .and_then(MediaKind::from_extension)
    };

    data
}

/// 判断探测对象是否为静态图片。
///
/// 依据扩展名与 ffprobe 的 `format_name`（图片解码器输出形如 `png_pipe`）。
fn is_still_image(json: &Value, path: &Path) -> bool {
    let by_extension = path
        .extension()
        .and_then(|ext| ext.to_str())
        .and_then(MediaKind::from_extension)
        == Some(MediaKind::Image);
    if by_extension {
        return true;
    }

    let format_name = json
        .get("format")
        .and_then(|format| format.get("format_name"))
        .and_then(Value::as_str)
        .unwrap_or("");

    format_name.split(',').any(|name| {
        matches!(
            name.trim(),
            "image2"
                | "image2pipe"
                | "png_pipe"
                | "jpeg_pipe"
                | "webp_pipe"
                | "bmp_pipe"
                | "tiff_pipe"
                | "gif_pipe"
                | "apng"
        )
    })
}

/// 解析 `30000/1001` 形式的有理数。
fn parse_rational(value: &str) -> Option<f64> {
    if let Some((num, den)) = value.split_once('/') {
        let num: f64 = num.parse().ok()?;
        let den: f64 = den.parse().ok()?;
        if den == 0.0 {
            return None;
        }
        Some(num / den)
    } else {
        value.parse().ok()
    }
}

fn read_version(binary: &Path) -> Option<String> {
    let output = hidden_command(binary).arg("-version").output().ok()?;
    if !output.status.success() {
        return None;
    }
    let stdout = String::from_utf8_lossy(&output.stdout);
    stdout.lines().next().map(|line| line.trim().to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rational_parsing() {
        assert!((parse_rational("30000/1001").unwrap() - 29.970).abs() < 0.001);
        assert_eq!(parse_rational("25/1"), Some(25.0));
        assert_eq!(parse_rational("0/0"), None);
    }

    #[test]
    fn probe_json_maps_streams() {
        let json: Value = serde_json::from_str(
            r#"{
              "streams": [
                {"codec_type":"video","codec_name":"h264","width":1920,"height":1080,"avg_frame_rate":"30/1"},
                {"codec_type":"audio","codec_name":"aac","sample_rate":"48000","channels":2}
              ],
              "format": {"duration": "12.500000"}
            }"#,
        )
        .unwrap();

        let data = parse_probe_json(&json, Path::new("clip.mp4"));
        assert_eq!(data.kind, Some(MediaKind::Video));
        assert_eq!(data.duration_ms, Some(12_500));
        assert_eq!(data.width, Some(1920));
        assert_eq!(data.fps, Some(30.0));
        assert_eq!(data.audio_codec.as_deref(), Some("aac"));
        assert_eq!(data.channels, Some(2));
    }

    #[test]
    fn still_image_stream_is_not_a_video() {
        let json: Value = serde_json::from_str(
            r#"{
              "streams": [
                {"codec_type":"video","codec_name":"png","width":640,"height":360,"avg_frame_rate":"25/1"}
              ],
              "format": {"format_name": "png_pipe", "duration": "0.040000"}
            }"#,
        )
        .unwrap();

        let data = parse_probe_json(&json, Path::new("片尾标题.png"));
        assert_eq!(data.kind, Some(MediaKind::Image));
        assert_eq!(data.width, Some(640));
        assert_eq!(data.height, Some(360));
        assert_eq!(data.duration_ms, None);
        assert_eq!(data.fps, None);
    }
}
