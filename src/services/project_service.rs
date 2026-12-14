//! 项目服务：新建 / 示例项目 / 打开 / 保存 / 项目设置。
//!
//! 这些函数是真实的业务实现，失败时返回错误字符串，由 UI 如实提示。

use std::path::PathBuf;

use uuid::Uuid;

use crate::core::state::{AppState, Selection};
use crate::media::model::{MediaAsset, MediaKind};
use crate::project::model::{Project, ProjectSettings, PROJECT_EXTENSION};
use crate::project::persistence::{self, default_project_path};
use crate::services::media_service;
use crate::timeline::model::Clip;
use crate::utils::clock::now_ms;
use crate::utils::paths::{local_app_dir, modified_ms};

/// 重置为全新空项目。
pub fn new_project(state: &mut AppState) {
    new_project_with(state, "未命名项目", ProjectSettings::default());
}

/// 以指定名称与工程参数新建项目。
pub fn new_project_with(state: &mut AppState, name: &str, settings: ProjectSettings) {
    let name = normalize_name(name);
    state.project = Project::new_with(name, settings);
    state.media = crate::media::model::MediaLibrary::new();
    state.timeline = crate::timeline::model::Timeline::new_default();
    state.selection = Selection::None;
    state.dirty = false;
    state.playing = false;
    state.last_saved_at_ms = None;
    state.thumbnail_pending = 0;
    state.history.clear();
    // 切换项目时丢弃旧的导出结果；运行中的任务会被 Drop 取消并清理临时文件。
    state.export = crate::core::state::ExportState::default();
}

/// 校验工程参数（分辨率与帧率的合理范围）。
pub fn validate_settings(width: u32, height: u32, fps: f64) -> Result<(), String> {
    if !(16..=7680).contains(&width) || !(16..=4320).contains(&height) {
        return Err("分辨率需在 16–7680 × 16–4320 之间".to_string());
    }
    if !fps.is_finite() || !(1.0..=240.0).contains(&fps) {
        return Err("帧率需在 1–240 fps 之间".to_string());
    }
    Ok(())
}

/// 应用项目设置（名称 + 工程参数），会记录一次可撤销的修改。
pub fn apply_settings(
    state: &mut AppState,
    name: &str,
    settings: ProjectSettings,
) -> Result<(), String> {
    validate_settings(settings.width, settings.height, settings.fps)?;

    state.begin_change();
    state.project.name = normalize_name(name);
    state.project.settings = settings;
    state.mark_dirty();
    Ok(())
}

/// 保存到项目已有路径；没有路径时保存到默认位置。
pub fn save(state: &mut AppState) -> Result<PathBuf, String> {
    let path = state
        .project
        .path
        .clone()
        .unwrap_or_else(default_project_path);

    persistence::save_document(&path, &state.project, &state.media, &state.timeline)?;

    state.project.path = Some(path.clone());
    state.dirty = false;
    state.last_saved_at_ms = Some(now_ms());
    remember(&mut state.recent, &path, &state.project.name);
    Ok(path)
}

/// 另存为指定路径。
pub fn save_to(state: &mut AppState, path: PathBuf) -> Result<PathBuf, String> {
    let path = normalize_extension(path);
    persistence::save_document(&path, &state.project, &state.media, &state.timeline)?;

    state.project.path = Some(path.clone());
    state.project.name = path
        .file_stem()
        .map(|stem| stem.to_string_lossy().to_string())
        .unwrap_or_else(|| state.project.name.clone());
    state.dirty = false;
    state.last_saved_at_ms = Some(now_ms());
    remember(&mut state.recent, &path, &state.project.name);
    Ok(path)
}

/// 读取项目并替换当前状态。
///
/// 打开后会重新检测素材文件是否存在，并恢复已有的缩略图缓存。
pub fn open_into(state: &mut AppState, path: PathBuf) -> Result<(), String> {
    let document = persistence::load_document(&path)?;

    state.project = document.project;
    state.project.path = Some(path.clone());
    state.media = document.media;
    state.timeline = document.timeline;
    state.selection = Selection::None;
    state.dirty = false;
    state.playing = false;
    state.last_saved_at_ms = Some(modified_ms(&path));
    state.thumbnail_pending = 0;
    state.history.clear();
    state.export = crate::core::state::ExportState::default();

    media_service::restore_thumbnails(&mut state.media.assets);
    let missing = media_service::refresh_missing(&mut state.media);
    if missing > 0 {
        tracing::warn!(missing, "打开项目时发现素材源文件缺失");
    }

    remember(&mut state.recent, &path, &state.project.name);
    Ok(())
}

/// 弹出打开项目对话框。
pub fn pick_open_path() -> Option<PathBuf> {
    rfd::FileDialog::new()
        .set_title("打开 FrameTale 项目")
        .add_filter("FrameTale 项目", &[PROJECT_EXTENSION])
        .set_directory(persistence::default_project_dir())
        .pick_file()
}

/// 弹出另存为对话框。
pub fn pick_save_path(default_name: &str) -> Option<PathBuf> {
    rfd::FileDialog::new()
        .set_title("保存 FrameTale 项目")
        .add_filter("FrameTale 项目", &[PROJECT_EXTENSION])
        .set_directory(persistence::default_project_dir())
        .set_file_name(format!("{default_name}.{PROJECT_EXTENSION}"))
        .save_file()
}

/// 自动保存预留接口：把当前项目写入恢复目录，不改动项目主文件。
///
/// 后续接入自动保存调度器时，只需在合适的时机调用本函数，
/// 读取端按 `autosave_path` 提示用户恢复即可。
#[allow(dead_code)]
pub fn autosave(state: &AppState) -> Result<Option<PathBuf>, String> {
    if !state.dirty {
        return Ok(None);
    }
    let path = autosave_path(&state.project);
    persistence::save_document(&path, &state.project, &state.media, &state.timeline)?;
    Ok(Some(path))
}

/// 自动保存文件位置（按项目 ID 区分，互不覆盖）。
#[allow(dead_code)]
pub fn autosave_path(project: &Project) -> PathBuf {
    local_app_dir()
        .join("autosave")
        .join(format!("{}.{PROJECT_EXTENSION}", project.id))
}

fn remember(recent: &mut crate::project::recent::RecentProjects, path: &PathBuf, name: &str) {
    recent.push(path.clone(), name);
    recent.persist();
}

fn normalize_name(name: &str) -> String {
    let trimmed = name.trim();
    if trimmed.is_empty() {
        "未命名项目".to_string()
    } else {
        trimmed.to_string()
    }
}

fn normalize_extension(path: PathBuf) -> PathBuf {
    match path.extension() {
        Some(ext) if ext.eq_ignore_ascii_case(PROJECT_EXTENSION) => path,
        _ => {
            let mut value = path.into_os_string();
            value.push(format!(".{PROJECT_EXTENSION}"));
            PathBuf::from(value)
        }
    }
}

/// 载入示例项目：用于展示时间线结构，素材为明确的占位数据。
pub fn load_sample_project(state: &mut AppState) {
    new_project(state);
    state.project.name = "示例项目".to_string();

    let mut assets: Vec<MediaAsset> = Vec::new();
    let mut asset = |name: &str,
                     kind: MediaKind,
                     duration_ms: i64,
                     width: u32,
                     height: u32,
                     fps: f64,
                     note: &str|
     -> Uuid {
        let id = Uuid::new_v4();
        assets.push(MediaAsset {
            id,
            name: name.to_string(),
            path: PathBuf::new(),
            kind,
            duration_ms: Some(duration_ms),
            width: Some(width),
            height: Some(height),
            fps: Some(fps),
            video_codec: if kind == MediaKind::Audio {
                None
            } else {
                Some("h264".to_string())
            },
            audio_codec: if kind == MediaKind::Image {
                None
            } else {
                Some("aac".to_string())
            },
            sample_rate: Some(48_000),
            channels: Some(2),
            file_size: (duration_ms.max(1) as u64) * 1_024,
            source_modified_ms: 0,
            imported_at_ms: now_ms(),
            missing: false,
            thumbnail: None,
            note: Some(note.to_string()),
        });
        id
    };

    let sunset = asset(
        "海边日落.mp4",
        MediaKind::Video,
        12_000,
        1920,
        1080,
        30.0,
        "示例占位素材",
    );
    let aerial = asset(
        "城市航拍.mp4",
        MediaKind::Video,
        19_000,
        3840,
        2160,
        30.0,
        "示例占位素材",
    );
    let portrait = asset(
        "人物特写.mp4",
        MediaKind::Video,
        27_000,
        1920,
        1080,
        30.0,
        "示例占位素材",
    );
    let outro = asset(
        "片尾标题.png",
        MediaKind::Image,
        0,
        1920,
        1080,
        30.0,
        "示例占位素材",
    );
    let music = asset(
        "背景音乐.mp3",
        MediaKind::Audio,
        72_000,
        0,
        0,
        0.0,
        "示例占位素材",
    );
    let ambience = asset(
        "环境音.wav",
        MediaKind::Audio,
        8_000,
        0,
        0,
        0.0,
        "示例占位素材",
    );
    let subtitle = asset(
        "字幕条.png",
        MediaKind::Image,
        0,
        1920,
        1080,
        30.0,
        "示例占位素材",
    );
    let watermark = asset(
        "水印.png",
        MediaKind::Image,
        0,
        1920,
        1080,
        30.0,
        "示例占位素材",
    );

    state.media.add_all(assets);

    let tracks = &mut state.timeline.tracks;
    // V2 叠加
    tracks[0].clips = vec![
        Clip {
            id: Uuid::new_v4(),
            name: "水印.png".into(),
            kind: MediaKind::Image,
            start_ms: 0,
            duration_ms: 70_000,
            asset_id: Some(watermark),
            source_in_ms: 0,
            missing: false,
            audio_enabled: true,
            volume: crate::timeline::model::DEFAULT_CLIP_VOLUME,
        },
        Clip {
            id: Uuid::new_v4(),
            name: "字幕条.png".into(),
            kind: MediaKind::Image,
            start_ms: 31_000,
            duration_ms: 12_000,
            asset_id: Some(subtitle),
            source_in_ms: 0,
            missing: false,
            audio_enabled: true,
            volume: crate::timeline::model::DEFAULT_CLIP_VOLUME,
        },
    ];
    // V1 主视频
    tracks[1].clips = vec![
        Clip {
            id: Uuid::new_v4(),
            name: "海边日落.mp4".into(),
            kind: MediaKind::Video,
            start_ms: 0,
            duration_ms: 12_000,
            asset_id: Some(sunset),
            source_in_ms: 0,
            missing: false,
            audio_enabled: true,
            volume: crate::timeline::model::DEFAULT_CLIP_VOLUME,
        },
        Clip {
            id: Uuid::new_v4(),
            name: "城市航拍.mp4".into(),
            kind: MediaKind::Video,
            start_ms: 12_000,
            duration_ms: 19_000,
            asset_id: Some(aerial),
            source_in_ms: 0,
            missing: false,
            audio_enabled: true,
            volume: crate::timeline::model::DEFAULT_CLIP_VOLUME,
        },
        Clip {
            id: Uuid::new_v4(),
            name: "人物特写.mp4".into(),
            kind: MediaKind::Video,
            start_ms: 43_000,
            duration_ms: 27_000,
            asset_id: Some(portrait),
            source_in_ms: 0,
            missing: false,
            audio_enabled: true,
            volume: crate::timeline::model::DEFAULT_CLIP_VOLUME,
        },
        Clip {
            id: Uuid::new_v4(),
            name: "片尾标题.png".into(),
            kind: MediaKind::Image,
            start_ms: 70_000,
            duration_ms: 8_000,
            asset_id: Some(outro),
            source_in_ms: 0,
            missing: false,
            audio_enabled: true,
            volume: crate::timeline::model::DEFAULT_CLIP_VOLUME,
        },
    ];
    // A1 音频
    tracks[2].clips = vec![
        Clip {
            id: Uuid::new_v4(),
            name: "背景音乐.mp3".into(),
            kind: MediaKind::Audio,
            start_ms: 0,
            duration_ms: 72_000,
            asset_id: Some(music),
            source_in_ms: 0,
            missing: false,
            audio_enabled: true,
            volume: crate::timeline::model::DEFAULT_CLIP_VOLUME,
        },
        Clip {
            id: Uuid::new_v4(),
            name: "环境音.wav".into(),
            kind: MediaKind::Audio,
            start_ms: 12_000,
            duration_ms: 8_000,
            asset_id: Some(ambience),
            source_in_ms: 0,
            missing: false,
            audio_enabled: true,
            volume: crate::timeline::model::DEFAULT_CLIP_VOLUME,
        },
    ];

    state.timeline.playhead_ms = 36_400;
    state.selection = Selection::Clips(vec![crate::core::state::ClipRef::new(
        tracks[1].id,
        tracks[1].clips[2].id,
    )]);
    state.dirty = false;
    state.history.clear();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_validation_bounds() {
        assert!(validate_settings(1920, 1080, 30.0).is_ok());
        assert!(validate_settings(8, 1080, 30.0).is_err());
        assert!(validate_settings(1920, 1080, 0.0).is_err());
        assert!(validate_settings(1920, 1080, f64::NAN).is_err());
    }

    #[test]
    fn empty_name_falls_back() {
        assert_eq!(normalize_name("   "), "未命名项目");
        assert_eq!(normalize_name("海边日落"), "海边日落");
    }

    #[test]
    fn extension_is_appended_once() {
        let once = normalize_extension(PathBuf::from(r"D:\项目\海边.frametale"));
        assert_eq!(once, PathBuf::from(r"D:\项目\海边.frametale"));

        let added = normalize_extension(PathBuf::from(r"D:\项目\海边"));
        assert_eq!(added, PathBuf::from(r"D:\项目\海边.frametale"));

        let upper = normalize_extension(PathBuf::from(r"D:\项目\海边.FRAMETALE"));
        assert_eq!(upper, PathBuf::from(r"D:\项目\海边.FRAMETALE"));
    }
}
