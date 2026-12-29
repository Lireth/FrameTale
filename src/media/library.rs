//! 媒体素材模型与媒体库筛选逻辑。

use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::media::probe::MediaProbe;
use crate::ui::icons::Icon;
use crate::utils::format;
use crate::utils::time::format_duration_short;

/// 素材类型。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum MediaKind {
    Video,
    Audio,
    Image,
}

impl MediaKind {
    pub fn label(self) -> &'static str {
        match self {
            MediaKind::Video => "视频",
            MediaKind::Audio => "音频",
            MediaKind::Image => "图片",
        }
    }

    pub fn icon(self) -> Icon {
        match self {
            MediaKind::Video => Icon::Film,
            MediaKind::Audio => Icon::Audio,
            MediaKind::Image => Icon::Image,
        }
    }

    /// 根据扩展名推断素材类型；未知扩展名返回 `None`。
    pub fn from_path(path: &Path) -> Option<MediaKind> {
        let ext = path.extension()?.to_str()?.to_ascii_lowercase();
        match ext.as_str() {
            "mp4" | "mov" | "mkv" | "avi" | "webm" | "m4v" | "flv" | "wmv" | "mpg" | "mpeg"
            | "ts" | "3gp" => Some(MediaKind::Video),
            "mp3" | "wav" | "flac" | "aac" | "ogg" | "m4a" | "opus" | "wma" => {
                Some(MediaKind::Audio)
            }
            "png" | "jpg" | "jpeg" | "webp" | "bmp" | "gif" | "tif" | "tiff" | "ico" | "avif" => {
                Some(MediaKind::Image)
            }
            _ => None,
        }
    }
}

/// 导入到项目中的媒体素材（元数据来自真实文件探测）。
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MediaAsset {
    pub id: Uuid,
    /// 展示名（文件名，含扩展名）。
    pub name: String,
    /// 原始文件绝对路径。
    pub path: PathBuf,
    pub kind: MediaKind,
    pub file_size: u64,
    pub duration_secs: Option<f64>,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub frame_rate: Option<f64>,
    pub video_codec: Option<String>,
    pub audio_codec: Option<String>,
    pub channels: Option<u32>,
    pub channel_layout: Option<String>,
    pub sample_rate: Option<u32>,
    pub bit_rate: Option<u64>,
    pub container: Option<String>,
    /// 导入时间（Unix 秒）。
    pub imported_at: u64,
    /// 若 ffprobe 探测失败，这里保留真实错误信息。
    pub probe_error: Option<String>,
}

impl MediaAsset {
    /// 由探测结果构建素材；探测失败时仍保留基础文件信息并记录错误。
    pub fn from_probe(path: PathBuf, probe: Result<MediaProbe, String>) -> MediaAsset {
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_else(|| path.to_string_lossy().to_string());
        let file_size = std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
        let imported_at = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);

        let mut kind = MediaKind::from_path(&path).unwrap_or(MediaKind::Video);

        match probe {
            Ok(p) => {
                if MediaKind::from_path(&path).is_none() {
                    kind = if p.has_video_stream {
                        MediaKind::Video
                    } else if p.has_audio_stream {
                        MediaKind::Audio
                    } else {
                        MediaKind::Video
                    };
                }
                MediaAsset {
                    id: Uuid::new_v4(),
                    name,
                    path,
                    kind,
                    file_size: p.size_bytes.filter(|s| *s > 0).unwrap_or(file_size),
                    duration_secs: p.duration_secs,
                    width: p.width,
                    height: p.height,
                    frame_rate: p.frame_rate,
                    video_codec: p.video_codec,
                    audio_codec: p.audio_codec,
                    channels: p.channels,
                    channel_layout: p.channel_layout,
                    sample_rate: p.sample_rate,
                    bit_rate: p.bit_rate,
                    container: p.format_name,
                    imported_at,
                    probe_error: None,
                }
            }
            Err(err) => MediaAsset {
                id: Uuid::new_v4(),
                name,
                path,
                kind,
                file_size,
                duration_secs: None,
                width: None,
                height: None,
                frame_rate: None,
                video_codec: None,
                audio_codec: None,
                channels: None,
                channel_layout: None,
                sample_rate: None,
                bit_rate: None,
                container: None,
                imported_at,
                probe_error: Some(err),
            },
        }
    }

    /// 素材卡片上的元信息：`00:12 · 1080p`、`图片 · 1080p`、`01:12 · 立体声`。
    pub fn card_meta(&self) -> String {
        match self.kind {
            MediaKind::Video => {
                let duration = self
                    .duration_secs
                    .map(format_duration_short)
                    .unwrap_or_else(|| "--:--".to_string());
                let tier = match (self.width, self.height) {
                    (Some(w), Some(h)) => format::resolution_tier(w, h),
                    _ => "未知".to_string(),
                };
                format!("{duration} · {tier}")
            }
            MediaKind::Audio => {
                let duration = self
                    .duration_secs
                    .map(format_duration_short)
                    .unwrap_or_else(|| "--:--".to_string());
                let layout = format::format_channels(
                    self.channel_layout.as_deref(),
                    self.channels.unwrap_or(0),
                );
                // 卡片只展示声道主名称，避免过长
                let short = layout.split(' ').next().unwrap_or("音频").to_string();
                format!("{duration} · {short}")
            }
            MediaKind::Image => {
                let tier = match (self.width, self.height) {
                    (Some(w), Some(h)) => format::resolution_tier(w, h),
                    _ => "图片".to_string(),
                };
                format!("图片 · {tier}")
            }
        }
    }

    /// 时间线默认时长：图片为 5 秒，其余取探测时长（至少 0.1 秒）。
    pub fn timeline_duration(&self) -> f64 {
        match self.kind {
            MediaKind::Image => 5.0,
            _ => self.duration_secs.unwrap_or(5.0).max(0.1),
        }
    }
}

/// 媒体库分类标签。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MediaCategory {
    All,
    Video,
    Audio,
    Image,
}

impl MediaCategory {
    pub const ALL: [MediaCategory; 4] = [
        MediaCategory::All,
        MediaCategory::Video,
        MediaCategory::Audio,
        MediaCategory::Image,
    ];

    pub fn label(self) -> &'static str {
        match self {
            MediaCategory::All => "全部",
            MediaCategory::Video => "视频",
            MediaCategory::Audio => "音频",
            MediaCategory::Image => "图片",
        }
    }

    pub fn matches(self, kind: MediaKind) -> bool {
        match self {
            MediaCategory::All => true,
            MediaCategory::Video => kind == MediaKind::Video,
            MediaCategory::Audio => kind == MediaKind::Audio,
            MediaCategory::Image => kind == MediaKind::Image,
        }
    }
}

/// 按分类与搜索关键词过滤素材（不区分大小写的子串匹配）。
pub fn filter_assets<'a>(
    assets: &'a [MediaAsset],
    category: MediaCategory,
    query: &str,
) -> Vec<&'a MediaAsset> {
    let needle = query.trim().to_lowercase();
    assets
        .iter()
        .filter(|asset| category.matches(asset.kind))
        .filter(|asset| {
            if needle.is_empty() {
                true
            } else {
                asset.name.to_lowercase().contains(&needle)
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn asset(name: &str, kind: MediaKind) -> MediaAsset {
        MediaAsset {
            id: Uuid::new_v4(),
            name: name.to_string(),
            path: PathBuf::from(name),
            kind,
            file_size: 100,
            duration_secs: Some(12.0),
            width: Some(1920),
            height: Some(1080),
            frame_rate: Some(30.0),
            video_codec: Some("h264".into()),
            audio_codec: Some("aac".into()),
            channels: Some(2),
            channel_layout: Some("stereo".into()),
            sample_rate: Some(48000),
            bit_rate: None,
            container: Some("mp4".into()),
            imported_at: 0,
            probe_error: None,
        }
    }

    #[test]
    fn kind_from_extension() {
        assert_eq!(
            MediaKind::from_path(Path::new("a.MP4")),
            Some(MediaKind::Video)
        );
        assert_eq!(
            MediaKind::from_path(Path::new("b.flac")),
            Some(MediaKind::Audio)
        );
        assert_eq!(
            MediaKind::from_path(Path::new("c.png")),
            Some(MediaKind::Image)
        );
        assert_eq!(MediaKind::from_path(Path::new("d.xyz")), None);
    }

    #[test]
    fn filter_by_category_and_query() {
        let assets = vec![
            asset("海边日落.mp4", MediaKind::Video),
            asset("城市航拍.mp4", MediaKind::Video),
            asset("背景音乐.mp3", MediaKind::Audio),
            asset("片尾标题.png", MediaKind::Image),
        ];
        assert_eq!(filter_assets(&assets, MediaCategory::All, "").len(), 4);
        assert_eq!(filter_assets(&assets, MediaCategory::Video, "").len(), 2);
        assert_eq!(
            filter_assets(&assets, MediaCategory::Audio, "音乐").len(),
            1
        );
        assert_eq!(filter_assets(&assets, MediaCategory::All, "mp4").len(), 2);
        assert_eq!(
            filter_assets(&assets, MediaCategory::All, "不存在").len(),
            0
        );
    }

    #[test]
    fn card_meta_formats() {
        let video = asset("a.mp4", MediaKind::Video);
        assert_eq!(video.card_meta(), "00:12 · 1080p");
        let image = asset("b.png", MediaKind::Image);
        assert_eq!(image.card_meta(), "图片 · 1080p");
        let audio = asset("c.mp3", MediaKind::Audio);
        assert_eq!(audio.card_meta(), "00:12 · 立体声");
    }

    #[test]
    fn image_default_duration() {
        let mut image = asset("b.png", MediaKind::Image);
        image.duration_secs = None;
        assert_eq!(image.timeline_duration(), 5.0);
    }
}
