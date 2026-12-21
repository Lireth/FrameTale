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
use crate::utils::paths::modified_ms;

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

/// 保存第一步（UI 线程）：确定目标路径并生成可交给后台线程的文档快照。
///
/// 返回 `(目标路径, 文档, 是否需要用文件名重命名项目)`。
pub fn prepare_save(
    state: &AppState,
    target: Option<PathBuf>,
) -> (PathBuf, persistence::ProjectDocument, bool) {
    let (path, rename) = match target {
        Some(path) => (normalize_extension(path), true),
        None => (
            state
                .project
                .path
                .clone()
                .unwrap_or_else(default_project_path),
            false,
        ),
    };

    let mut project = state.project.clone();
    if rename {
        project.name = project_name_from_path(&path, &state.project.name);
    }

    (
        path.clone(),
        persistence::build_document(&project, &state.media, &state.timeline),
        rename,
    )
}

/// 保存第二步（UI 线程）：把保存结果回写到状态。
///
/// `edit_seq` 是提交保存时的编辑序号：如果保存期间用户又改过内容，
/// 项目保持「未保存」状态，不会出现「显示已保存但内容其实没存」的错误。
pub fn complete_save(
    state: &mut AppState,
    path: PathBuf,
    rename: bool,
    edit_seq: u64,
) -> PathBuf {
    if rename {
        state.project.name = project_name_from_path(&path, &state.project.name);
    }
    state.project.path = Some(path.clone());
    state.dirty = state.edit_seq != edit_seq;
    state.last_saved_at_ms = Some(now_ms());
    state.recent.push(path.clone(), &state.project.name);
    persist_recent_bg(state.recent.clone());
    // 项目已落盘，自动保存的兜底副本没有保留价值。
    crate::services::autosave::discard(state.project.id);
    path
}

/// 在后台线程写回最近项目列表（内容很小，但仍在后台落盘）。
pub fn persist_recent_bg(recent: crate::project::recent::RecentProjects) {
    crate::services::runtime().spawn_blocking(move || recent.persist());
}

/// 从项目路径推导项目名（文件主名）。
fn project_name_from_path(path: &std::path::Path, fallback: &str) -> String {
    path.file_stem()
        .map(|stem| stem.to_string_lossy().to_string())
        .filter(|name| !name.trim().is_empty())
        .unwrap_or_else(|| fallback.to_string())
}

/// 读取一份可打开的项目文档（阻塞 I/O，必须在后台线程调用）。
///
/// 主文件损坏时自动回退到 `.bak` 备份，并对文档结构做一次体检修复。
pub fn load_for_open(
    path: PathBuf,
) -> Result<LoadedProject, String> {
    let (mut document, used_path, warning) = persistence::load_document_with_backup(&path)?;
    let repairs = persistence::repair_document(&mut document);
    let missing = count_missing_media(&document.media);
    Ok(LoadedProject {
        document,
        path: used_path,
        warning,
        repairs,
        missing,
    })
}

/// 打开项目：把后台读到的文档应用到状态（UI 线程）。
pub fn apply_loaded(state: &mut AppState, loaded: LoadedProject) -> AppliedProject {
    let LoadedProject {
        document,
        path,
        warning,
        repairs,
        missing,
    } = loaded;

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
    state.autosaved_at_ms = None;

    media_service::restore_thumbnails(&mut state.media.assets);
    let missing_now = media_service::refresh_missing(&mut state.media);
    if missing_now > 0 {
        tracing::warn!(missing_now, "打开项目时发现素材源文件缺失");
    }

    state.recent.push(path.clone(), &state.project.name);
    persist_recent_bg(state.recent.clone());

    AppliedProject {
        missing: missing_now.max(missing),
        repairs,
        warning,
    }
}

/// 统计文档里已经标记为缺失的素材数量（后台线程使用）。
fn count_missing_media(media: &crate::media::model::MediaLibrary) -> usize {
    media.assets.iter().filter(|asset| asset.missing).count()
}

/// 后台读到的项目。
pub struct LoadedProject {
    pub document: persistence::ProjectDocument,
    /// 实际使用的路径（正常情况就是主文件）。
    pub path: PathBuf,
    /// 使用备份等需要告知用户的情况。
    pub warning: Option<String>,
    /// 结构体检的修复说明。
    pub repairs: Vec<String>,
    /// 文档中已标记缺失的素材数。
    pub missing: usize,
}

/// 打开后的结果摘要（用于界面提示）。
pub struct AppliedProject {
    pub missing: usize,
    pub repairs: Vec<String>,
    pub warning: Option<String>,
}

/// 读取项目并替换当前状态。
///
/// 同步版本，只用于启动参数等无法等待异步结果的场景。
pub fn open_into(state: &mut AppState, path: PathBuf) -> Result<AppliedProject, String> {
    let loaded = load_for_open(path)?;
    Ok(apply_loaded(state, loaded))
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

    /// 生成一份「大量片段」的性能验收项目。
    ///
    /// `FRAMETALE_PERF_PROJECT_OUT=<路径>` 与 `FRAMETALE_PERF_PROJECT_CLIPS=<数量>`：
    /// 用于在主线程渲染性能上做 A/B 对比，属于测试专用辅助，不影响发布行为。
    #[test]
    fn writes_perf_project() {
        let Ok(output) = std::env::var("FRAMETALE_PERF_PROJECT_OUT") else {
            return;
        };
        let clips: usize = std::env::var("FRAMETALE_PERF_PROJECT_CLIPS")
            .ok()
            .and_then(|value| value.parse().ok())
            .unwrap_or(1_000);
        let fixture = std::env::var("FRAMETALE_ACCEPTANCE_MEDIA")
            .ok()
            .map(PathBuf::from)
            .and_then(|dir| {
                std::fs::read_dir(dir)
                    .ok()
                    .and_then(|entries| {
                        entries
                            .filter_map(Result::ok)
                            .map(|entry| entry.path())
                            .find(|path| {
                                crate::utils::format::extension(path).as_deref() == Some("mp4")
                            })
                    })
            });
        let Some(video) = fixture else {
            eprintln!("跳过性能项目生成：未提供 mp4 素材");
            return;
        };

        let probe = crate::engine::probe::Ffprobe::detect();
        let data = probe.as_ref().and_then(|probe| probe.probe(&video).ok());
        let asset = MediaAsset {
            id: Uuid::new_v4(),
            name: crate::utils::format::file_name(&video),
            path: video.clone(),
            kind: MediaKind::Video,
            duration_ms: data.as_ref().and_then(|data| data.duration_ms),
            width: data.as_ref().and_then(|data| data.width),
            height: data.as_ref().and_then(|data| data.height),
            fps: data.as_ref().and_then(|data| data.fps),
            video_codec: data.as_ref().and_then(|data| data.video_codec.clone()),
            audio_codec: data.as_ref().and_then(|data| data.audio_codec.clone()),
            sample_rate: data.as_ref().and_then(|data| data.sample_rate),
            channels: data.as_ref().and_then(|data| data.channels),
            file_size: crate::utils::paths::file_size(&video),
            source_modified_ms: crate::utils::paths::modified_ms(&video),
            imported_at_ms: 0,
            missing: false,
            thumbnail: None,
            note: None,
        };

        let mut media = crate::media::model::MediaLibrary::new();
        media.add_all([asset.clone()]);

        let mut project = Project::new("性能验收");
        project.settings.width = 1280;
        project.settings.height = 720;
        project.settings.fps = 30.0;

        let mut timeline = crate::timeline::model::Timeline::new_default();
        for index in 0..clips {
            let mut clip = Clip::new(
                format!("片段 {:04}", index + 1),
                MediaKind::Video,
                index as i64 * 2_000,
                1_900,
                Some(asset.id),
                false,
            );
            clip.source_in_ms = (index as i64 * 400) % 2_000;
            timeline.tracks[1].clips.push(clip);
        }

        let path = PathBuf::from(output);
        crate::project::persistence::save_document(&path, &project, &media, &timeline)
            .expect("保存性能验收项目");
        eprintln!(
            "性能验收项目已写入：{}（{} 个片段，约 {} 秒）",
            path.display(),
            clips,
            timeline.content_duration_ms() / 1000
        );
    }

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
