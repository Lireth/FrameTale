//! 媒体导入服务：系统文件对话框 + ffprobe 元数据探测。

use std::path::{Path, PathBuf};

use uuid::Uuid;

use crate::engine::probe::Ffprobe;
use crate::media::model::{MediaAsset, MediaKind};
use crate::utils::clock::now_ms;
use crate::utils::format::{extension, file_name};

/// 一次导入的结果。
#[derive(Clone, Debug, Default)]
pub struct ImportOutcome {
    pub assets: Vec<MediaAsset>,
    pub errors: Vec<String>,
}

/// 打开系统文件选择框（阻塞调用，应放在后台线程执行）。
pub fn pick_media_files() -> Vec<PathBuf> {
    let picked = rfd::FileDialog::new()
        .set_title("导入素材")
        .add_filter(
            "媒体文件",
            &[
                "mp4", "mov", "mkv", "avi", "webm", "m4v", "mts", "mp3", "wav", "flac", "aac",
                "m4a", "ogg", "png", "jpg", "jpeg", "bmp", "webp", "gif",
            ],
        )
        .add_filter("所有文件", &["*"])
        .pick_files();

    picked.unwrap_or_default()
}

/// 在后台线程池中弹出文件选择框。
pub async fn pick_files_async() -> Vec<PathBuf> {
    crate::services::runtime()
        .spawn_blocking(pick_media_files)
        .await
        .unwrap_or_default()
}

/// 在后台线程池中执行导入（含 ffprobe 探测）。
pub async fn import_paths_async(paths: Vec<PathBuf>, ffprobe: Option<Ffprobe>) -> ImportOutcome {
    crate::services::runtime()
        .spawn_blocking(move || import_paths(&paths, ffprobe.as_ref()))
        .await
        .unwrap_or_default()
}

/// 导入一批文件。无 ffprobe 时仍会导入，但元数据留空并在 `note` 中说明。
pub fn import_paths(paths: &[PathBuf], ffprobe: Option<&Ffprobe>) -> ImportOutcome {
    let mut outcome = ImportOutcome::default();

    for path in paths {
        match build_asset(path, ffprobe) {
            Ok(asset) => outcome.assets.push(asset),
            Err(error) => outcome.errors.push(error),
        }
    }

    outcome
}

fn build_asset(path: &Path, ffprobe: Option<&Ffprobe>) -> Result<MediaAsset, String> {
    let name = file_name(path);
    let ext = extension(path).unwrap_or_default();

    let kind_from_ext = MediaKind::from_extension(&ext);
    if kind_from_ext.is_none() {
        return Err(format!("{name}：不支持的文件类型 .{ext}"));
    }

    let file_size = std::fs::metadata(path).map(|meta| meta.len()).unwrap_or(0);

    let mut asset = MediaAsset {
        id: Uuid::new_v4(),
        name,
        path: path.to_path_buf(),
        kind: kind_from_ext.unwrap_or(MediaKind::Video),
        duration_ms: None,
        width: None,
        height: None,
        fps: None,
        video_codec: None,
        audio_codec: None,
        sample_rate: None,
        channels: None,
        file_size,
        imported_at_ms: now_ms(),
        note: None,
    };

    match ffprobe {
        Some(ffprobe) => match ffprobe.probe(path) {
            Ok(data) => {
                if let Some(kind) = data.kind {
                    asset.kind = kind;
                }
                asset.duration_ms = data.duration_ms;
                asset.width = data.width;
                asset.height = data.height;
                asset.fps = data.fps;
                asset.video_codec = data.video_codec;
                asset.audio_codec = data.audio_codec;
                asset.sample_rate = data.sample_rate;
                asset.channels = data.channels;
            }
            Err(error) => {
                asset.note = Some(format!("元数据探测失败：{error}"));
            }
        },
        None => {
            asset.note = Some("未检测到 ffprobe，元数据待补充".to_string());
        }
    }

    // 图片没有时长，补一个默认展示时长
    if asset.kind == MediaKind::Image && asset.duration_ms.is_none() {
        asset.duration_ms = Some(5_000);
    }

    Ok(asset)
}
