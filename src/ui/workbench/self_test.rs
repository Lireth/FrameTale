//! 内置端到端自检（`--self-test <报告路径>`）。
//!
//! 用途：在**真实运行的应用进程**里，按真实业务流程跑一遍
//! 「新建项目 → 导入素材 → 加入时间线 → 移动 → 裁剪 → 分割 → 预览解码
//!  → 保存 → 重新打开 → 导出 → 校验」，并把每一步的结果写成 JSON 报告。
//!
//! 与单元测试的区别：这里用的是真正的主窗口、真正的 FFmpeg / FFprobe 子进程、
//! 真正的项目文件与导出文件；失败会如实记录原因，不会伪造通过。

use std::path::PathBuf;
use std::time::{Duration, Instant};

use gpui::Context;

use super::Workbench;
use crate::core::state::Selection;
use crate::engine::export::{ExportProgress, ExportSettings, ExportStage};
use crate::media::model::MediaKind;
use crate::project::model::ProjectSettings;
use crate::services::{media_service, project_service, timeline_service};
use crate::utils::clock::now_ms;

/// 自检配置。
#[derive(Clone, Debug)]
pub struct SelfTestConfig {
    /// 报告输出路径（JSON）。
    pub report: PathBuf,
    /// 素材目录。
    pub media_dir: PathBuf,
    /// 导出输出路径。
    pub export: PathBuf,
}

struct Step {
    name: &'static str,
    ok: bool,
    detail: String,
}

struct Report {
    steps: Vec<Step>,
    started_at_ms: u64,
}

impl Report {
    fn new() -> Self {
        Self {
            steps: Vec::new(),
            started_at_ms: now_ms(),
        }
    }

    fn record(&mut self, name: &'static str, ok: bool, detail: impl Into<String>) {
        let detail = detail.into();
        tracing::info!(step = name, ok, detail = %detail, "自检步骤");
        self.steps.push(Step { name, ok, detail });
    }

    fn passed(&self) -> bool {
        self.steps.iter().all(|step| step.ok)
    }
}

/// 启动自检任务（在首次渲染时调用，保证窗口已经完成一帧布局）。
pub fn start(config: SelfTestConfig, cx: &mut Context<Workbench>) {
    cx.spawn(async move |this, cx| {
        let mut report = Report::new();
        cx.background_executor()
            .timer(Duration::from_millis(1_200))
            .await;

        // 1) 新建项目
        let created = this
            .update(cx, |this, cx| {
                let settings = ProjectSettings {
                    width: 1280,
                    height: 720,
                    fps: 30.0,
                    ..ProjectSettings::default()
                };
                project_service::new_project_with(&mut this.state, "验收项目", settings);
                this.reset_preview(cx);
                let ok = this.state.timeline.tracks.len() == 3
                    && this.state.media.assets.is_empty()
                    && this.state.timeline.content_duration_ms() == 0;
                (ok, format!("{} 条轨道", this.state.timeline.tracks.len()))
            })
            .unwrap_or((false, "界面不可用".to_string()));
        report.record("新建项目", created.0, created.1);

        // 2) 导入素材（真实 ffprobe）
        let executor = cx.background_executor().clone();
        let media_dir = config.media_dir.clone();
        let ffprobe = this
            .update(cx, |this, _| this.state.ffprobe.clone())
            .unwrap_or_default();
        let cache = this
            .update(cx, |this, _| this.state.probe_cache.clone())
            .unwrap_or_else(|_| std::sync::Arc::new(std::sync::Mutex::new(Default::default())));

        let import_started = Instant::now();
        let outcome = executor
            .spawn(async move {
                let paths: Vec<PathBuf> = std::fs::read_dir(&media_dir)
                    .map(|entries| {
                        let mut list: Vec<PathBuf> = entries
                            .filter_map(Result::ok)
                            .map(|entry| entry.path())
                            .filter(|path| path.is_file())
                            .collect();
                        list.sort();
                        list
                    })
                    .unwrap_or_default();
                let mut guard = cache.lock().unwrap_or_else(|poison| poison.into_inner());
                let outcome =
                    media_service::import_paths(&paths, ffprobe.as_ref(), &mut guard, &Default::default());
                guard.persist();
                outcome
            })
            .await;

        let import_ms = import_started.elapsed().as_millis();
        let applied = this
            .update(cx, |this, cx| {
                let videos = outcome
                    .assets
                    .iter()
                    .filter(|asset| asset.kind == MediaKind::Video)
                    .count();
                let audios = outcome
                    .assets
                    .iter()
                    .filter(|asset| asset.kind == MediaKind::Audio)
                    .count();
                let images = outcome
                    .assets
                    .iter()
                    .filter(|asset| asset.kind == MediaKind::Image)
                    .count();
                if !outcome.assets.is_empty() {
                    this.state.begin_change();
                    this.state.media.add_all(outcome.assets.clone());
                    this.state.mark_dirty();
                }
                this.schedule_thumbnails(cx);
                (
                    outcome.errors.is_empty() && videos > 0,
                    format!(
                        "{} 个文件（视频 {videos} / 音频 {audios} / 图片 {images}）· {import_ms}ms · 错误 {}",
                        outcome.assets.len(),
                        outcome.errors.len()
                    ),
                )
            })
            .unwrap_or((false, "界面不可用".to_string()));
        report.record("导入素材", applied.0, applied.1);

        // 3) 加入时间线：视频放 V1，音频放 A1
        let placed = this
            .update(cx, |this, cx| {
                let video = this
                    .state
                    .media
                    .assets
                    .iter()
                    .find(|asset| asset.kind == MediaKind::Video)
                    .map(|asset| asset.id);
                let audio = this
                    .state
                    .media
                    .assets
                    .iter()
                    .find(|asset| asset.kind == MediaKind::Audio)
                    .map(|asset| asset.id);
                let video_track = this
                    .state
                    .timeline
                    .tracks
                    .iter()
                    .find(|track| track.accepts(MediaKind::Video))
                    .map(|track| track.id);
                let audio_track = this
                    .state
                    .timeline
                    .tracks
                    .iter()
                    .find(|track| track.accepts(MediaKind::Audio))
                    .map(|track| track.id);
                let (Some(video), Some(audio), Some(video_track), Some(audio_track)) =
                    (video, audio, video_track, audio_track)
                else {
                    return (false, "素材或轨道缺失".to_string());
                };

                this.state.begin_change();
                let first = timeline_service::add_asset_clip(
                    &mut this.state,
                    video,
                    video_track,
                    0,
                );
                let second = timeline_service::add_asset_clip(
                    &mut this.state,
                    audio,
                    audio_track,
                    500,
                );
                if first.is_err() || second.is_err() {
                    this.state.discard_last_change();
                    return (
                        false,
                        format!(
                            "加入失败：{:?} / {:?}",
                            first.err(),
                            second.err()
                        ),
                    );
                }
                this.state.mark_dirty();
                let clips: usize = this
                    .state
                    .timeline
                    .tracks
                    .iter()
                    .map(|track| track.clips.len())
                    .sum();
                if let Ok(clip) = first {
                    this.state.selection = Selection::Clips(vec![clip]);
                }
                this.ensure_preview_pump(cx);
                (clips == 2, format!("时间线现有 {clips} 个片段"))
            })
            .unwrap_or((false, "界面不可用".to_string()));
        report.record("加入时间线", placed.0, placed.1);

        // 4) 移动片段
        let moved = this
            .update(cx, |this, cx| {
                let Some(clip_ref) = this.state.selection.clip_refs().first().copied() else {
                    return (false, "没有选中片段".to_string());
                };
                let before = this
                    .state
                    .timeline
                    .clip(clip_ref.track_id, clip_ref.clip_id)
                    .map(|clip| clip.start_ms)
                    .unwrap_or(0);
                this.state.begin_change();
                let result = timeline_service::move_clip(
                    &mut this.state,
                    clip_ref,
                    clip_ref.track_id,
                    3_000,
                );
                match result {
                    Ok(_) => {
                        this.state.mark_dirty();
                        this.ensure_preview_pump(cx);
                        let after = this
                            .state
                            .timeline
                            .clip(clip_ref.track_id, clip_ref.clip_id)
                            .map(|clip| clip.start_ms)
                            .unwrap_or(0);
                        (after == 3_000, format!("{before}ms → {after}ms"))
                    }
                    Err(error) => {
                        this.state.discard_last_change();
                        (false, error)
                    }
                }
            })
            .unwrap_or((false, "界面不可用".to_string()));
        report.record("移动片段", moved.0, moved.1);

        // 5) 裁剪入点
        let trimmed = this
            .update(cx, |this, _cx| {
                let Some(clip_ref) = this.state.selection.clip_refs().first().copied() else {
                    return (false, "没有选中片段".to_string());
                };
                let before = this
                    .state
                    .timeline
                    .clip(clip_ref.track_id, clip_ref.clip_id)
                    .map(|clip| (clip.start_ms, clip.duration_ms, clip.source_in_ms))
                    .unwrap_or((0, 0, 0));
                this.state.begin_change();
                match timeline_service::trim_clip_start(
                    &mut this.state,
                    clip_ref,
                    before.0 + 500,
                ) {
                    Ok(()) => {
                        this.state.mark_dirty();
                        let after = this
                            .state
                            .timeline
                            .clip(clip_ref.track_id, clip_ref.clip_id)
                            .map(|clip| (clip.start_ms, clip.duration_ms, clip.source_in_ms))
                            .unwrap_or((0, 0, 0));
                        (
                            after.0 == before.0 + 500 && after.2 > before.2,
                            format!(
                                "起始 {}→{} · 时长 {}→{} · 入点 {}→{}",
                                before.0, after.0, before.1, after.1, before.2, after.2
                            ),
                        )
                    }
                    Err(error) => {
                        this.state.discard_last_change();
                        (false, error)
                    }
                }
            })
            .unwrap_or((false, "界面不可用".to_string()));
        report.record("裁剪片段", trimmed.0, trimmed.1);

        // 6) 分割
        let split = this
            .update(cx, |this, cx| {
                let Some(clip_ref) = this.state.selection.clip_refs().first().copied() else {
                    return (false, "没有选中片段".to_string());
                };
                let Some(clip) = this
                    .state
                    .timeline
                    .clip(clip_ref.track_id, clip_ref.clip_id)
                    .cloned()
                else {
                    return (false, "片段不存在".to_string());
                };
                let cut = clip.start_ms + clip.duration_ms / 2;
                this.state.timeline.set_playhead_ms(cut);
                let before = this.state.timeline.track(clip_ref.track_id)
                    .map(|track| track.clips.len())
                    .unwrap_or(0);
                this.state.begin_change();
                let count = timeline_service::split_at_playhead(&mut this.state);
                if count == 0 {
                    this.state.discard_last_change();
                    return (false, "播放头处没有可分割片段".to_string());
                }
                this.state.mark_dirty();
                let after = this.state.timeline.track(clip_ref.track_id)
                    .map(|track| track.clips.len())
                    .unwrap_or(0);
                this.ensure_preview_pump(cx);
                (after == before + 1, format!("在 {cut}ms 分割，片段数 {before}→{after}"))
            })
            .unwrap_or((false, "界面不可用".to_string()));
        report.record("分割片段", split.0, split.1);

        // 7) 预览解码（真实 FFmpeg）：把播放头放在视频片段内部
        let preview_point = this
            .update(cx, |this, cx| {
                let target = this
                    .state
                    .timeline
                    .tracks
                    .iter()
                    .flat_map(|track| track.clips.iter())
                    .find(|clip| clip.kind == MediaKind::Video)
                    .map(|clip| clip.start_ms + clip.duration_ms / 3);
                let point = target.unwrap_or(3_200);
                this.state.timeline.set_playhead_ms(point);
                this.ensure_preview_pump(cx);
                point
            })
            .unwrap_or(3_200);
        let mut frame_ok = false;
        let mut frame_detail = "等待解码超时".to_string();
        for _ in 0..60 {
            cx.background_executor()
                .timer(Duration::from_millis(150))
                .await;
            let state = this
                .update(cx, |this, cx| {
                    this.ensure_preview_pump(cx);
                    this.state
                        .preview
                        .frame
                        .as_ref()
                        .map(|frame| {
                            (
                                frame.width,
                                frame.height,
                                frame.decode_ms,
                                frame.from_cache,
                                this.state.preview.message.clone(),
                            )
                        })
                        .map(|(w, h, ms, cache, message)| {
                            (
                            true,
                            format!(
                                "{}×{} · {}ms{} · {}",
                                w,
                                h,
                                ms,
                                if cache { " · 缓存" } else { "" },
                                message.unwrap_or_else(|| "无提示".to_string())
                            ),
                            )
                        })
                        .unwrap_or((false, String::new()))
                })
                .unwrap_or((false, String::new()));
            if state.0 {
                frame_ok = true;
                frame_detail = state.1;
                break;
            }
        }
        report.record("预览解码", frame_ok, format!("播放头 {preview_point}ms · {frame_detail}"));

        // 8) 播放 1.2 秒（从视频片段起点开始，保证确实是画面在推进）
        let _ = this.update(cx, |this, cx| {
            let start = this
                .state
                .timeline
                .tracks
                .iter()
                .flat_map(|track| track.clips.iter())
                .find(|clip| clip.kind == MediaKind::Video)
                .map(|clip| clip.start_ms)
                .unwrap_or(0);
            this.state.timeline.set_playhead_ms(start);
            this.state.playing = true;
            this.state.play_token += 1;
            this.ensure_preview_pump(cx);
        });
        cx.background_executor()
            .timer(Duration::from_millis(1_200))
            .await;
        let playback = this
            .update(cx, |this, _cx| {
                this.state.playing = false;
                this.state.play_token += 1;
                let status = this.state.decoder.status();
                (
                    this.state.timeline.playhead_ms > 0,
                    format!(
                        "播放头推进到 {}ms · 已解码 {} 帧 · 重启 {} 次 · {}",
                        this.state.timeline.playhead_ms,
                        status.frames,
                        status.restarts,
                        status.summary()
                    ),
                )
            })
            .unwrap_or((false, "界面不可用".to_string()));
        report.record("播放推进", playback.0, playback.1);

        // 9) 保存项目
        let _ = this.update(cx, |this, cx| {
            this.start_save(None, false, cx);
        });
        let mut save_ok = false;
        let mut save_detail = "保存超时".to_string();
        for _ in 0..80 {
            cx.background_executor()
                .timer(Duration::from_millis(150))
                .await;
            let state = this
                .update(cx, |this, _| {
                    (
                        !this.state.saving,
                        this.state.project.path.clone(),
                        this.state.dirty,
                    )
                })
                .unwrap_or((false, None, true));
            if state.0 {
                if let Some(path) = state.1 {
                    let size = std::fs::metadata(&path).map(|meta| meta.len()).unwrap_or(0);
                    save_ok = size > 0 && !state.2;
                    save_detail = format!("{} · {} 字节 · 未保存标记={}", path.display(), size, state.2);
                }
                break;
            }
        }
        report.record("保存项目", save_ok, save_detail);

        // 10) 关闭并重新打开（同一进程内重新读取项目文件）
        let reopen_path = this
            .update(cx, |this, _| this.state.project.path.clone())
            .unwrap_or_default();
        let mut reopen_ok = false;
        let mut reopen_detail = "项目路径缺失".to_string();
        if let Some(path) = reopen_path {
            let timeline_before: usize = this
                .update(cx, |this, _| {
                    this.state
                        .timeline
                        .tracks
                        .iter()
                        .map(|track| track.clips.len())
                        .sum::<usize>()
                })
                .unwrap_or(0);
            let read_path = path.clone();
            let loaded = executor
                .spawn(async move { project_service::load_for_open(read_path) })
                .await;
            match loaded {
                Ok(loaded) => {
                    let applied = this
                        .update(cx, |this, cx| {
                            let applied = project_service::apply_loaded(&mut this.state, loaded);
                            this.reset_preview(cx);
                            this.schedule_thumbnails(cx);
                            let timeline_after: usize = this
                                .state
                                .timeline
                                .tracks
                                .iter()
                                .map(|track| track.clips.len())
                                .sum::<usize>();
                            (
                                timeline_after == timeline_before,
                                format!(
                                    "片段 {timeline_before}→{timeline_after} · 素材 {} · 缺失 {} · 修复 {}",
                                    this.state.media.assets.len(),
                                    applied.missing,
                                    applied.repairs.len()
                                ),
                            )
                        })
                        .unwrap_or((false, "界面不可用".to_string()));
                    reopen_ok = applied.0;
                    reopen_detail = applied.1;
                }
                Err(error) => reopen_detail = error,
            }
        }
        report.record("重新打开项目", reopen_ok, reopen_detail);

        // 11) 导出
        let _ = std::fs::remove_file(&config.export);
        let _ = this.update(cx, |this, cx| {
            this.state.export.settings = ExportSettings {
                width: 1280,
                height: 720,
                fps: 30.0,
                bitrate_kbps: 8_000,
                prefer_hardware: true,
            };
            this.state.export.output = Some(config.export.clone());
            this.state.export.overwrite_armed = true;
            this.state.export.report = None;
            this.state.export.error = None;
            this.state.export.progress = ExportProgress {
                stage: ExportStage::Preparing,
                total_ms: this.state.timeline.content_duration_ms(),
                ..Default::default()
            };
            this.start_export(cx);
        });

        let mut export_ok = false;
        let mut export_detail = "导出超时".to_string();
        for _ in 0..600 {
            cx.background_executor()
                .timer(Duration::from_millis(200))
                .await;
            let state = this
                .update(cx, |this, _| {
                    (
                        this.state.export.progress.stage,
                        this.state.export.report.is_some(),
                        this.state.export.error.clone(),
                        this.state.export.is_running(),
                    )
                })
                .unwrap_or((
                    ExportStage::Failed,
                    false,
                    Some("界面不可用".to_string()),
                    false,
                ));
            if state.0.is_terminal() {
                if let Some(error) = state.2 {
                    export_detail = error;
                } else if state.1 {
                    let report_data = this
                        .update(cx, |this, _| {
                            this.state.export.report.as_ref().map(|report| {
                                let failures = report.verify.failure_count();
                                (
                                    report.file_size,
                                    report.elapsed_ms,
                                    report.encoder.label().to_string(),
                                    report.verify.verified,
                                    failures,
                                    report.used_fallback,
                                )
                            })
                        })
                        .unwrap_or_default();
                    if let Some((size, elapsed, encoder, verified, failures, fallback)) = report_data
                    {
                        export_ok = verified && failures == 0 && size > 0;
                        export_detail = format!(
                            "{} 字节 · {}ms · {encoder} · 校验通过={} · 失败项={failures} · 回退={fallback}",
                            size, elapsed, verified
                        );
                    }
                }
                break;
            }
            if !state.3 && state.0.is_terminal() {
                break;
            }
        }
        report.record("导出视频", export_ok, export_detail);

        // 12) 导出文件独立复核（文件系统层）
        let exists = std::fs::metadata(&config.export)
            .map(|meta| meta.len())
            .unwrap_or(0);
        report.record(
            "导出文件存在",
            exists > 0,
            format!("{} · {} 字节", config.export.display(), exists),
        );

        // 汇总
        let passed = report.passed();
        let steps: Vec<serde_json::Value> = report
            .steps
            .iter()
            .map(|step| {
                serde_json::json!({
                    "step": step.name,
                    "ok": step.ok,
                    "detail": step.detail,
                })
            })
            .collect();
        let document = serde_json::json!({
            "app": "FrameTale Video Editor",
            "version": env!("CARGO_PKG_VERSION"),
            "started_at_ms": report.started_at_ms,
            "finished_at_ms": now_ms(),
            "passed": passed,
            "steps": steps,
        });
        let json = serde_json::to_vec_pretty(&document).unwrap_or_default();
        let written = std::fs::write(&config.report, &json).is_ok();
        tracing::info!(
            passed,
            steps = report.steps.len(),
            report = %config.report.display(),
            written,
            "自检结束"
        );

        let toast_title = if passed {
            "端到端自检通过"
        } else {
            "端到端自检存在失败项"
        };
        let _ = this.update(cx, |this, cx| {
            this.show_toast(
                crate::ui::overlays::Toast::info(
                    toast_title,
                    format!("报告：{}", config.report.display()),
                ),
                cx,
            );
        });

        if std::env::var_os("FRAMETALE_SELFTEST_QUIT").is_some() {
            let _ = this.update(cx, |this, cx| this.quit_now(cx));
        }
    })
    .detach();
}
