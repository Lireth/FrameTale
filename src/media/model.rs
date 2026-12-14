//! 媒体素材数据模型。

use std::collections::HashSet;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::core::icons::Icon;
use crate::utils::format::{format_fps, format_resolution};
use crate::utils::paths::normalize_key;
use crate::utils::timecode::format_duration;

/// 素材类型。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum MediaKind {
    Video,
    Audio,
    Image,
}

impl MediaKind {
    /// 中文标签。
    pub fn label(self) -> &'static str {
        match self {
            MediaKind::Video => "视频",
            MediaKind::Audio => "音频",
            MediaKind::Image => "图片",
        }
    }

    /// 图标。
    pub fn icon(self) -> Icon {
        match self {
            MediaKind::Video => Icon::Video,
            MediaKind::Audio => Icon::Audio,
            MediaKind::Image => Icon::Image,
        }
    }

    /// 依据扩展名推断素材类型。
    pub fn from_extension(ext: &str) -> Option<Self> {
        match ext.to_ascii_lowercase().as_str() {
            "mp4" | "mov" | "mkv" | "avi" | "webm" | "m4v" | "mts" | "m2ts" | "flv" | "wmv" => {
                Some(MediaKind::Video)
            }
            "mp3" | "wav" | "flac" | "aac" | "m4a" | "ogg" | "opus" | "wma" => {
                Some(MediaKind::Audio)
            }
            "png" | "jpg" | "jpeg" | "bmp" | "webp" | "gif" | "tif" | "tiff" => {
                Some(MediaKind::Image)
            }
            _ => None,
        }
    }
}

/// 一块素材。元数据来自 ffprobe；探测不可用时字段保持为空，`note` 记录原因。
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct MediaAsset {
    pub id: Uuid,
    pub name: String,
    pub path: PathBuf,
    pub kind: MediaKind,
    pub duration_ms: Option<i64>,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub fps: Option<f64>,
    pub video_codec: Option<String>,
    pub audio_codec: Option<String>,
    pub sample_rate: Option<u32>,
    pub channels: Option<u32>,
    pub file_size: u64,
    /// 源文件修改时间（Unix 毫秒），与大小一起用于缓存校验。
    #[serde(default)]
    pub source_modified_ms: u64,
    pub imported_at_ms: u64,
    /// 源文件是否缺失，打开项目或重新检查时更新。
    #[serde(default)]
    pub missing: bool,
    /// 缩略图缓存路径（运行期派生，不写入项目 JSON）。
    #[serde(skip)]
    pub thumbnail: Option<PathBuf>,
    /// 元数据缺失或文件不存在时的说明，供 UI 真实展示。
    pub note: Option<String>,
}

impl MediaAsset {
    /// 素材元信息行，例如 `00:12 · 1080p`。
    pub fn meta_line(&self) -> String {
        let mut parts = Vec::new();
        match self.kind {
            MediaKind::Image => parts.push("图片".to_string()),
            _ => parts.push(format_duration(self.duration_ms.unwrap_or(0))),
        }
        if let (Some(width), Some(height)) = (self.width, self.height) {
            parts.push(short_resolution(width, height));
        }
        if self.kind == MediaKind::Audio {
            if let Some(channels) = self.channels {
                parts.push(match channels {
                    1 => "单声道".to_string(),
                    2 => "立体声".to_string(),
                    n => format!("{n} 声道"),
                });
            }
        }
        parts.join(" · ")
    }

    /// 分辨率标签，未知时返回 `未知`。
    pub fn resolution_label(&self) -> String {
        match (self.width, self.height) {
            (Some(width), Some(height)) => format_resolution(width, height),
            _ => "未知".to_string(),
        }
    }

    /// 帧率标签。
    pub fn fps_label(&self) -> String {
        self.fps
            .map(format_fps)
            .unwrap_or_else(|| "未知".to_string())
    }

    /// 编码标签。
    pub fn codec_label(&self) -> String {
        match (&self.video_codec, &self.audio_codec) {
            (Some(video), Some(audio)) => format!("{video} / {audio}"),
            (Some(video), None) => video.clone(),
            (None, Some(audio)) => audio.clone(),
            (None, None) => "未知".to_string(),
        }
    }

    /// 素材文件是否仍然存在。
    pub fn file_exists(&self) -> bool {
        self.path.is_file()
    }

    /// 刷新源文件缺失状态（占位素材没有路径，不算缺失）。
    pub fn refresh_file_state(&mut self) {
        if self.path.as_os_str().is_empty() {
            self.missing = false;
        } else {
            self.missing = !self.path.is_file();
        }
    }

    /// 是否已有可用的缩略图缓存。
    pub fn has_thumbnail(&self) -> bool {
        self.thumbnail
            .as_ref()
            .map(|path| path.is_file())
            .unwrap_or(false)
    }
}

/// 1080p / 4K 这类简称。
fn short_resolution(width: u32, height: u32) -> String {
    match height {
        2160 => "4K".to_string(),
        1440 => "2K".to_string(),
        1080 => "1080p".to_string(),
        720 => "720p".to_string(),
        _ => format!("{width}×{height}"),
    }
}

/// 媒体库筛选分类。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MediaFilter {
    All,
    Video,
    Audio,
    Image,
}

impl Default for MediaFilter {
    fn default() -> Self {
        MediaFilter::All
    }
}

impl MediaFilter {
    /// 标签。
    pub fn label(self) -> &'static str {
        match self {
            MediaFilter::All => "全部",
            MediaFilter::Video => "视频",
            MediaFilter::Audio => "音频",
            MediaFilter::Image => "图片",
        }
    }

    /// 是否匹配素材类型。
    pub fn matches(self, kind: MediaKind) -> bool {
        match self {
            MediaFilter::All => true,
            MediaFilter::Video => kind == MediaKind::Video,
            MediaFilter::Audio => kind == MediaKind::Audio,
            MediaFilter::Image => kind == MediaKind::Image,
        }
    }
}

/// 媒体库：素材集合 + 分类筛选状态。
///
/// 搜索关键词由界面的输入框持有，这里只负责按关键词过滤，
/// 避免同一份状态出现两个来源。
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct MediaLibrary {
    pub assets: Vec<MediaAsset>,
    #[serde(skip)]
    pub filter: MediaFilter,
}

impl MediaLibrary {
    /// 空媒体库。
    pub fn new() -> Self {
        Self {
            assets: Vec::new(),
            filter: MediaFilter::All,
        }
    }

    /// 加入一批素材。
    pub fn add_all(&mut self, assets: impl IntoIterator<Item = MediaAsset>) {
        self.assets.extend(assets);
    }

    /// 按 id 查找素材。
    pub fn find(&self, id: Uuid) -> Option<&MediaAsset> {
        self.assets.iter().find(|asset| asset.id == id)
    }

    /// 当前筛选分类 + 关键词下命中的素材。
    pub fn filtered(&self, query: &str) -> Vec<&MediaAsset> {
        let keyword = query.trim().to_lowercase();
        self.assets
            .iter()
            .filter(|asset| self.filter.matches(asset.kind))
            .filter(|asset| keyword.is_empty() || asset.name.to_lowercase().contains(&keyword))
            .collect()
    }

    /// 某个分类下的素材数量（用于标签页计数）。
    pub fn count_of(&self, filter: MediaFilter) -> usize {
        self.assets
            .iter()
            .filter(|asset| filter.matches(asset.kind))
            .count()
    }

    /// 已存在素材的源路径键集合，用于导入去重。
    pub fn source_keys(&self) -> HashSet<String> {
        self.assets
            .iter()
            .filter(|asset| !asset.path.as_os_str().is_empty())
            .map(|asset| normalize_key(&asset.path))
            .collect()
    }

    /// 重新检测所有素材的源文件，返回缺失数量。
    pub fn check_files(&mut self) -> usize {
        let mut missing = 0;
        for asset in &mut self.assets {
            asset.refresh_file_state();
            if asset.missing {
                missing += 1;
            }
        }
        missing
    }

    /// 缺失源文件的素材数量。
    pub fn missing_count(&self) -> usize {
        self.assets.iter().filter(|asset| asset.missing).count()
    }

    /// 已有缩略图的素材数量。
    pub fn thumbnail_count(&self) -> usize {
        self.assets
            .iter()
            .filter(|asset| asset.has_thumbnail())
            .count()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample(name: &str, kind: MediaKind) -> MediaAsset {
        MediaAsset {
            id: Uuid::new_v4(),
            name: name.to_string(),
            path: PathBuf::from(name),
            kind,
            duration_ms: Some(12_000),
            width: Some(1920),
            height: Some(1080),
            fps: Some(30.0),
            video_codec: Some("h264".into()),
            audio_codec: None,
            sample_rate: Some(48_000),
            channels: Some(2),
            file_size: 1024,
            source_modified_ms: 0,
            imported_at_ms: 0,
            missing: false,
            thumbnail: None,
            note: None,
        }
    }

    #[test]
    fn search_filters_by_name() {
        let mut library = MediaLibrary::new();
        library.add_all([
            sample("海边日落.mp4", MediaKind::Video),
            sample("氛围音.wav", MediaKind::Audio),
        ]);
        let hits = library.filtered("日落");
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].name, "海边日落.mp4");
        assert_eq!(library.filtered("").len(), 2);
    }

    #[test]
    fn category_filter_counts() {
        let mut library = MediaLibrary::new();
        library.add_all([
            sample("a.mp4", MediaKind::Video),
            sample("b.wav", MediaKind::Audio),
        ]);
        assert_eq!(library.count_of(MediaFilter::Video), 1);
        assert_eq!(library.count_of(MediaFilter::All), 2);
    }

    #[test]
    fn extension_mapping() {
        assert_eq!(MediaKind::from_extension("MP4"), Some(MediaKind::Video));
        assert_eq!(MediaKind::from_extension("png"), Some(MediaKind::Image));
        assert_eq!(MediaKind::from_extension("txt"), None);
    }

    #[test]
    fn duplicate_source_is_detected() {
        let mut library = MediaLibrary::new();
        library.add_all([sample(r"D:\素材\海边日落.MP4", MediaKind::Video)]);

        let keys = library.source_keys();
        assert!(keys.contains(&normalize_key(std::path::Path::new("d:/素材/海边日落.mp4"))));
        assert!(!keys.contains(&normalize_key(std::path::Path::new(
            r"D:\素材\城市航拍.mp4"
        ))));
    }

    #[test]
    fn missing_files_are_flagged() {
        let mut asset = sample("缺失素材.mp4", MediaKind::Video);
        asset.path =
            std::env::temp_dir().join(format!("frametale-missing-{}.mp4", uuid::Uuid::new_v4()));

        let mut library = MediaLibrary::new();
        library.add_all([asset]);
        assert_eq!(library.check_files(), 1);
        assert_eq!(library.missing_count(), 1);
        assert!(library.assets[0].missing);
    }

    #[test]
    fn placeholder_asset_is_not_missing() {
        let mut library = MediaLibrary::new();
        library.add_all([sample("占位素材.mp4", MediaKind::Video)]);
        // sample() 的 path 不是真实文件，但这里只验证空路径的占位素材
        library.assets[0].path = PathBuf::new();
        assert_eq!(library.check_files(), 0);
        assert!(!library.assets[0].missing);
    }
}
