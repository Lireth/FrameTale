//! 服务层：项目与媒体业务流程。
//!
//! 阻塞型工作（系统文件对话框、ffprobe 子进程）统一放到 Tokio 的阻塞线程池，
//! 避免占用 UI 线程与 GPUI 的前台执行器。

pub mod autosave;
pub mod export_service;
pub mod media_service;
pub mod project_service;
pub mod timeline_service;

use std::sync::OnceLock;

use tokio::runtime::Runtime;

static RUNTIME: OnceLock<Runtime> = OnceLock::new();

/// 初始化后台 Tokio 运行时（在 `main` 中调用一次）。
pub fn init_runtime() {
    RUNTIME.get_or_init(|| {
        tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .thread_name("frametale-worker")
            .enable_all()
            .build()
            .expect("Tokio 运行时创建失败")
    });
}

/// 获取后台运行时。
pub fn runtime() -> &'static Runtime {
    RUNTIME.get_or_init(|| {
        tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .thread_name("frametale-worker")
            .enable_all()
            .build()
            .expect("Tokio 运行时创建失败")
    })
}

/// 发布前的量化性能测试。
///
/// 这些测试只在设置 `FRAMETALE_PERF_REPORT=1` 时执行并打印数据，
/// 常规模块测试不会跑它们（避免拖慢 `cargo test`）。
#[cfg(test)]
mod perf_tests {
    use std::time::Instant;

    use crate::core::state::AppState;
    use crate::engine::render_plan;
    use crate::media::model::{MediaAsset, MediaKind, MediaLibrary};
    use crate::project::model::{Project, ProjectSettings};
    use crate::timeline::model::{Clip, Timeline};

    fn enabled() -> bool {
        std::env::var_os("FRAMETALE_PERF_REPORT").is_some()
    }

    fn build_assets(count: usize) -> MediaLibrary {
        let mut media = MediaLibrary::new();
        // 渲染计划会拒绝「源文件不存在」的素材，因此这里落地同数量的空文件。
        let dir = std::env::temp_dir().join("frametale-perf-media");
        let _ = std::fs::create_dir_all(&dir);
        for index in 0..count {
            let path = dir.join(format!("{index}.mp4"));
            if !path.is_file() {
                let _ = std::fs::write(&path, b"stub");
            }
            media.add_all([MediaAsset {
                id: uuid::Uuid::new_v4(),
                name: format!("素材{index}.mp4"),
                path,
                kind: MediaKind::Video,
                duration_ms: Some(60_000),
                width: Some(1920),
                height: Some(1080),
                fps: Some(30.0),
                video_codec: Some("h264".to_string()),
                audio_codec: Some("aac".to_string()),
                sample_rate: Some(48_000),
                channels: Some(2),
                file_size: 10 * 1024 * 1024,
                source_modified_ms: 0,
                imported_at_ms: 0,
                missing: false,
                thumbnail: None,
                note: None,
            }]);
        }
        media
    }

    fn build_timeline(media: &MediaLibrary, clips: usize) -> Timeline {
        let mut timeline = Timeline::new_default();
        let assets: Vec<_> = media.assets.iter().map(|asset| asset.id).collect();
        for index in 0..clips {
            let clip = Clip::new(
                format!("片段{index}"),
                MediaKind::Video,
                index as i64 * 2_000,
                1_900,
                Some(assets[index % assets.len()]),
                false,
            );
            timeline.tracks[1].clips.push(clip);
        }
        timeline
    }

    #[test]
    fn timeline_operations_scale() {
        if !enabled() {
            return;
        }
        for clips in [100usize, 1_000, 10_000] {
            let media = build_assets(20);
            let timeline = build_timeline(&media, clips);
            let project = Project::new_with("性能", ProjectSettings::default());
            let mut state = AppState::new(
                project,
                None,
                None,
            );
            state.media = media;
            state.timeline = timeline;

            let started = Instant::now();
            let duration = state.playback_duration_ms();
            let duration_us = started.elapsed().as_micros();
            let _ = duration_us;

            let started = Instant::now();
            let _ = state.preview_target();
            let target_us = started.elapsed().as_micros();

            let started = Instant::now();
            let plan = render_plan::build(
                &state.project.settings,
                &state.media,
                &state.timeline,
            )
            .expect("渲染计划");
            let plan_us = started.elapsed().as_micros();

            let started = Instant::now();
            let snapshot = state.snapshot();
            let snapshot_us = started.elapsed().as_micros();
            let snapshot_bytes = crate::core::history::Snapshot::estimated_bytes(&snapshot);

            let started = Instant::now();
            let json = serde_json::to_vec(&crate::project::persistence::build_document(
                &state.project,
                &state.media,
                &state.timeline,
            ))
            .expect("序列化");
            let serialize_us = started.elapsed().as_micros();

            eprintln!(
                "clips={clips} duration={duration}ms preview_target={target_us}us render_plan={plan_us}us(plan_clips={} audio={}) snapshot={snapshot_us}us/~{snapshot_bytes}B json={serialize_us}us/{}B",
                plan.video_clip_count(),
                plan.audio.len(),
                json.len()
            );
        }
    }

    #[test]
    fn project_io_roundtrip() {
        if !enabled() {
            return;
        }
        for clips in [100usize, 1_000, 10_000] {
            let media = build_assets(20);
            let timeline = build_timeline(&media, clips);
            let project = Project::new("IO");
            let dir = std::env::temp_dir().join(format!("frametale-perf-{}", uuid::Uuid::new_v4()));
            std::fs::create_dir_all(&dir).unwrap();
            let path = dir.join("perf.frametale");

            let started = Instant::now();
            crate::project::persistence::save_document(&path, &project, &media, &timeline)
                .expect("保存");
            let save_us = started.elapsed().as_micros();
            let size = std::fs::metadata(&path).map(|meta| meta.len()).unwrap_or(0);

            let started = Instant::now();
            let loaded = crate::project::persistence::load_document(&path).expect("读取");
            let load_us = started.elapsed().as_micros();

            eprintln!(
                "clips={clips} save={save_us}us load={load_us}us size={size}B tracks={}",
                loaded.timeline.track_count()
            );
            let _ = std::fs::remove_dir_all(&dir);
        }
    }
}
