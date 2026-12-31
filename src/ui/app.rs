//! 根视图 `FrameTaleApp`：持有全局应用状态、命令分发、后台任务与播放时钟。

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui::prelude::*;
use gpui::*;

use crate::core::commands::{self, CommandId};
use crate::core::state::{AppState, Dialog, ProjectSettingsDraft, Toast, ToastKind};
use crate::engine::frame_cache::{FrameData, FrameKey};
use crate::engine::playback;
use crate::engine::runtime::PreviewRuntime;
use crate::media::library::{MediaAsset, MediaCategory};
use crate::project::io;
use crate::project::model::Project;
use crate::services::dialog as file_dialog;
use crate::services::ffmpeg::{self, ServiceStatus};
use crate::timeline::TimelineTool;
use crate::timeline::model::TrackKind;
use crate::ui::icons::Icon;
use crate::ui::theme::{Theme, layout};

actions!(
    frametale,
    [
        CmdNewProject,
        CmdOpenProject,
        CmdSaveProject,
        CmdImportMedia,
        CmdExportVideo,
        CmdUndo,
        CmdRedo,
        CmdAddToTimeline,
        CmdDeleteClip,
        CmdSplitAtPlayhead,
        CmdToggleSnapping,
        CmdZoomIn,
        CmdZoomOut,
        CmdZoomFit,
        CmdAddVideoTrack,
        CmdAddAudioTrack,
        CmdToggleMediaPanel,
        CmdToggleInspectorPanel,
        CmdToggleTimelinePanel,
        CmdResetLayout,
        CmdToggleFullscreen,
        CmdSelectTool,
        CmdFocusSearch,
        CmdEscape,
        TogglePlayback,
        FramePrev,
        FrameNext,
    ]
);

/// 注册全局快捷键。
///
/// 仅在 `FrameTale` 上下文中生效；搜索框与对话框输入框聚焦时通过
/// `!SearchInput && !DialogInput` 排除，避免字母/空格键被快捷键抢占。
pub fn register_key_bindings(cx: &mut App) {
    const CTX: Option<&str> = Some("FrameTale && !SearchInput && !DialogInput");
    cx.bind_keys([
        KeyBinding::new("ctrl-n", CmdNewProject, CTX),
        KeyBinding::new("ctrl-o", CmdOpenProject, CTX),
        KeyBinding::new("ctrl-s", CmdSaveProject, CTX),
        KeyBinding::new("ctrl-i", CmdImportMedia, CTX),
        KeyBinding::new("ctrl-e", CmdExportVideo, CTX),
        KeyBinding::new("ctrl-z", CmdUndo, CTX),
        KeyBinding::new("ctrl-y", CmdRedo, CTX),
        KeyBinding::new("ctrl-shift-z", CmdRedo, CTX),
        KeyBinding::new("ctrl-k", CmdSplitAtPlayhead, CTX),
        KeyBinding::new("enter", CmdAddToTimeline, CTX),
        KeyBinding::new("delete", CmdDeleteClip, CTX),
        KeyBinding::new("v", CmdSelectTool, CTX),
        KeyBinding::new("space", TogglePlayback, CTX),
        KeyBinding::new("left", FramePrev, CTX),
        KeyBinding::new("right", FrameNext, CTX),
        KeyBinding::new("ctrl-f", CmdFocusSearch, CTX),
        KeyBinding::new("escape", CmdEscape, CTX),
        KeyBinding::new("ctrl-shift-s", CmdToggleSnapping, CTX),
        KeyBinding::new("ctrl-=", CmdZoomIn, CTX),
        KeyBinding::new("ctrl--", CmdZoomOut, CTX),
        KeyBinding::new("ctrl-0", CmdZoomFit, CTX),
        KeyBinding::new("f11", CmdToggleFullscreen, CTX),
    ]);
}

pub struct FrameTaleApp {
    pub(crate) state: AppState,
    pub(crate) services: ServiceStatus,
    pub(crate) tokio: tokio::runtime::Handle,
    pub(crate) focus_root: FocusHandle,
    pub(crate) focus_search: FocusHandle,
    pub(crate) focus_dialog_input: FocusHandle,
    /// 时间线刻度尺 / 轨道区域在窗口中的边界（每帧由 canvas prepaint 写入）。
    pub(crate) timeline_bounds: Rc<RefCell<Option<Bounds<Pixels>>>>,
    /// 缩放滑杆边界。
    pub(crate) zoom_slider_bounds: Rc<RefCell<Option<Bounds<Pixels>>>>,
    /// 横向滚动条边界。
    pub(crate) hscroll_bounds: Rc<RefCell<Option<Bounds<Pixels>>>>,
    /// 预览运行时（解码、帧缓存、音频），由界面层持有，不进入 AppState。
    pub(crate) preview_runtime: PreviewRuntime,
    /// 当前预览画面（解码帧转换得到的 GPUI 图像）。
    pub(crate) preview_image: Option<Arc<RenderImage>>,
    pub(crate) preview_image_key: Option<FrameKey>,
    /// 当前预览解码错误（用于界面降级提示与状态变化检测）。
    pub(crate) preview_error: Option<String>,
    pub(crate) version: &'static str,
}

impl FrameTaleApp {
    pub fn new(
        services: ServiceStatus,
        tokio: tokio::runtime::Handle,
        cx: &mut Context<Self>,
    ) -> Self {
        let app = Self {
            state: AppState::new(),
            services,
            tokio,
            focus_root: cx.focus_handle(),
            focus_search: cx.focus_handle(),
            focus_dialog_input: cx.focus_handle(),
            timeline_bounds: Rc::new(RefCell::new(None)),
            zoom_slider_bounds: Rc::new(RefCell::new(None)),
            hscroll_bounds: Rc::new(RefCell::new(None)),
            preview_runtime: PreviewRuntime::new(),
            preview_image: None,
            preview_image_key: None,
            preview_error: None,
            version: env!("CARGO_PKG_VERSION"),
        };
        // 预览轮询：后台解码线程把新帧写入缓存后，这里将最新帧转换为 RenderImage 并触发重绘。
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(16))
                    .await;
                let alive = this
                    .update(cx, |this, cx| {
                        if this.sync_preview_frame() {
                            cx.notify();
                        }
                    })
                    .is_ok();
                if !alive {
                    break;
                }
            }
        })
        .detach();
        app
    }

    /// 同步当前播放头对应的预览帧与音频源，并在画面变化时刷新 `preview_image`。
    pub(crate) fn sync_preview_frame(&mut self) -> bool {
        if !self.state.ui.show_timeline {
            return false;
        }
        {
            let Self {
                preview_runtime,
                state,
                services,
                ..
            } = self;
            preview_runtime.sync(
                &state.project,
                state.timeline.playhead_secs,
                state.playback.playing,
                services.ffmpeg_binary(),
            );
        }
        self.update_preview_image()
    }

    /// 将运行时当前显示的帧转换为 GPUI 图像；返回画面是否变化。
    pub(crate) fn update_preview_image(&mut self) -> bool {
        let mut changed = false;
        let error = self.preview_runtime.last_error();
        if self.preview_error != error {
            self.preview_error = error;
            changed = true;
        }
        if self.preview_runtime.frame_should_clear() {
            if self.preview_image.is_some() {
                self.preview_image = None;
                self.preview_image_key = None;
                return true;
            }
            return changed;
        }
        let Some(key) = self.preview_runtime.displayed_key() else {
            return changed;
        };
        let Some(frame) = self.preview_runtime.displayed_frame() else {
            return changed;
        };
        if self.preview_image_key == Some(key)
            && let Some(existing) = &self.preview_image
        {
            let size = existing.size(0);
            if size.width.0 as u32 == frame.width && size.height.0 as u32 == frame.height {
                return changed;
            }
        }
        self.preview_image = Some(frame_to_render_image(&frame));
        self.preview_image_key = Some(key);
        true
    }

    /// 切换预览静音（MVP 仅支持静音开关，不做音量调节）。
    pub(crate) fn toggle_preview_mute(&mut self, cx: &mut Context<Self>) {
        let muted = !self.preview_runtime.is_muted();
        self.preview_runtime.set_muted(muted);
        cx.notify();
    }

    /// 切换项目时释放预览解码与缓存资源。
    fn reset_preview_resources(&mut self) {
        self.preview_runtime.release_all();
        self.preview_image = None;
        self.preview_image_key = None;
        self.preview_error = None;
    }

    // ------------------------------------------------------------------
    // 命令可用性
    // ------------------------------------------------------------------

    pub(crate) fn command_enabled(&self, cmd: CommandId) -> bool {
        match cmd {
            CommandId::Undo => self.state.can_undo(),
            CommandId::Redo => self.state.can_redo(),
            CommandId::AddSelectedAssetToTimeline => self.state.selected_asset.is_some(),
            CommandId::DeleteSelectedClip => self.state.timeline.selected_clip.is_some(),
            CommandId::ZoomIn => self.state.timeline.px_per_sec < layout::MAX_PX_PER_SEC - 0.01,
            CommandId::ZoomOut => self.state.timeline.px_per_sec > layout::MIN_PX_PER_SEC + 0.01,
            _ => true,
        }
    }

    // ------------------------------------------------------------------
    // 提示
    // ------------------------------------------------------------------

    /// 提示某个功能尚未实现（不伪造成功）。
    pub(crate) fn notify_unimplemented(
        &mut self,
        feature: &str,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let label = feature.trim_end_matches('…');
        self.push_and_dismiss_toast(
            ToastKind::Warning,
            format!("「{label}」尚未实现"),
            "本轮仅完成界面与基础架构，该功能已列入后续版本计划。",
            cx,
        );
    }

    /// 追加 Toast 并在约 3.6 秒后自动移除。
    pub(crate) fn push_and_dismiss_toast(
        &mut self,
        kind: ToastKind,
        title: impl Into<String>,
        detail: impl Into<String>,
        cx: &mut Context<Self>,
    ) {
        let id = self.state.push_toast(kind, title, detail);
        cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(3600))
                .await;
            this.update(cx, |this, cx| {
                this.state.dismiss_toast(id);
                cx.notify();
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    // ------------------------------------------------------------------
    // 命令分发
    // ------------------------------------------------------------------

    pub(crate) fn dispatch(&mut self, cmd: CommandId, window: &mut Window, cx: &mut Context<Self>) {
        self.state.ui.open_menu = None;
        let spec = commands::spec(cmd);

        if !spec.status.is_implemented() {
            let label = spec.label.trim_end_matches('…');
            self.push_and_dismiss_toast(
                ToastKind::Warning,
                format!("「{label}」尚未实现"),
                format!("{}。本轮仅提供入口与状态反馈。", spec.description),
                cx,
            );
            return;
        }

        match cmd {
            CommandId::NewProject => self.action_new_project(cx),
            CommandId::OpenProject => self.action_open_project(cx),
            CommandId::SaveProject => self.action_save_project(false, cx),
            CommandId::SaveProjectAs => self.action_save_project(true, cx),
            CommandId::ImportMedia => self.action_import_media(cx),
            CommandId::Exit => cx.quit(),
            CommandId::Undo => {
                if self.state.undo() {
                    self.push_and_dismiss_toast(
                        ToastKind::Info,
                        "已撤销",
                        "项目已回退到上一步状态。",
                        cx,
                    );
                } else {
                    self.push_and_dismiss_toast(
                        ToastKind::Info,
                        "没有可撤销的操作",
                        "撤销历史为空。",
                        cx,
                    );
                }
            }
            CommandId::Redo => {
                if self.state.redo() {
                    self.push_and_dismiss_toast(
                        ToastKind::Info,
                        "已重做",
                        "已恢复被撤销的修改。",
                        cx,
                    );
                } else {
                    self.push_and_dismiss_toast(
                        ToastKind::Info,
                        "没有可重做的操作",
                        "重做历史为空。",
                        cx,
                    );
                }
            }
            CommandId::AddSelectedAssetToTimeline => self.action_add_selected_asset_to_timeline(cx),
            CommandId::DeleteSelectedClip => self.action_delete_selected_clip(cx),
            CommandId::ProjectSettings => {
                self.state.ui.dialog = Some(Dialog::ProjectSettings(
                    ProjectSettingsDraft::from_settings(
                        &self.state.project.name,
                        &self.state.project.settings,
                    ),
                ));
                window.focus(&self.focus_dialog_input, cx);
            }
            CommandId::ToolSelect => {
                self.state.timeline.tool = TimelineTool::Select;
            }
            CommandId::ToggleSnapping => {
                self.state.timeline.snapping = !self.state.timeline.snapping;
            }
            CommandId::ZoomIn => {
                let pps = self.state.timeline.px_per_sec * 1.25;
                self.set_zoom(pps, window);
            }
            CommandId::ZoomOut => {
                let pps = self.state.timeline.px_per_sec / 1.25;
                self.set_zoom(pps, window);
            }
            CommandId::ZoomFit => self.zoom_fit(window),
            CommandId::AddVideoTrack => self.action_add_track(TrackKind::Video, cx),
            CommandId::AddAudioTrack => self.action_add_track(TrackKind::Audio, cx),
            CommandId::ToggleMediaPanel => {
                self.state.ui.show_media = !self.state.ui.show_media;
            }
            CommandId::ToggleInspectorPanel => {
                self.state.ui.show_inspector = !self.state.ui.show_inspector;
            }
            CommandId::ToggleTimelinePanel => {
                self.state.ui.show_timeline = !self.state.ui.show_timeline;
                if !self.state.ui.show_timeline {
                    self.pause_playback(cx);
                    // 释放解码与音频资源；界面保留最后一帧继续显示。
                    self.preview_runtime.release_decoders();
                    self.preview_error = None;
                }
            }
            CommandId::ResetLayout => self.reset_layout(cx),
            CommandId::ToggleFullscreen => window.toggle_fullscreen(),
            CommandId::ShowShortcuts => {
                self.state.ui.dialog = Some(Dialog::Shortcuts);
            }
            CommandId::ShowAbout => {
                self.state.ui.dialog = Some(Dialog::About);
            }
            // 规划中的命令已在函数开头统一处理
            CommandId::ExportVideo | CommandId::ToolSplit | CommandId::SplitAtPlayhead => {}
        }
        cx.notify();
    }

    pub(crate) fn close_dialog(&mut self, cx: &mut Context<Self>) {
        self.state.ui.dialog = None;
        cx.notify();
    }

    // ------------------------------------------------------------------
    // 文件 / 项目动作
    // ------------------------------------------------------------------

    fn action_new_project(&mut self, cx: &mut Context<Self>) {
        if self.state.dirty {
            self.push_and_dismiss_toast(
                ToastKind::Warning,
                "当前项目有未保存的修改",
                "请先保存项目（Ctrl+S），再新建项目。",
                cx,
            );
            return;
        }
        self.state.replace_project(Project::new(), None);
        self.reset_preview_resources();
        self.state.ui.search_query.clear();
        self.state.ui.category = MediaCategory::All;
        self.push_and_dismiss_toast(
            ToastKind::Success,
            "已新建项目",
            "已创建一个空白项目与默认轨道（V2 / V1 / A1）。",
            cx,
        );
    }

    fn action_open_project(&mut self, cx: &mut Context<Self>) {
        let tokio = self.tokio.clone();
        cx.spawn(async move |this, cx| {
            let picked = tokio
                .spawn_blocking(file_dialog::pick_project_open)
                .await
                .ok()
                .flatten();
            let Some(path) = picked else {
                return;
            };
            let path_for_load = path.clone();
            let loaded = tokio
                .spawn_blocking(move || io::load_project_from(&path_for_load))
                .await;
            this.update(cx, |this, cx| {
                match loaded {
                    Ok(Ok(project)) => {
                        let name = project.name.clone();
                        this.state.replace_project(project, Some(path.clone()));
                        this.reset_preview_resources();
                        this.state.ui.search_query.clear();
                        this.state.ui.category = MediaCategory::All;
                        this.push_and_dismiss_toast(
                            ToastKind::Success,
                            format!("已打开项目「{name}」"),
                            path.display().to_string(),
                            cx,
                        );
                    }
                    Ok(Err(err)) => {
                        this.push_and_dismiss_toast(
                            ToastKind::Danger,
                            "打开项目失败",
                            err.to_string(),
                            cx,
                        );
                    }
                    Err(join_err) => {
                        this.push_and_dismiss_toast(
                            ToastKind::Danger,
                            "打开项目失败",
                            format!("后台任务异常：{join_err}"),
                            cx,
                        );
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn action_save_project(&mut self, save_as: bool, cx: &mut Context<Self>) {
        if self.state.ui.saving {
            return;
        }
        if !save_as && let Some(path) = self.state.project_path.clone() {
            self.spawn_save(path, cx);
            return;
        }
        let tokio = self.tokio.clone();
        let default_name = self.state.project.name.clone();
        cx.spawn(async move |this, cx| {
            let picked = tokio
                .spawn_blocking(move || file_dialog::pick_project_save(&default_name))
                .await
                .ok()
                .flatten();
            let Some(path) = picked else {
                return;
            };
            this.update(cx, |this, cx| {
                this.spawn_save(path, cx);
            })
            .ok();
        })
        .detach();
    }

    fn spawn_save(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        if self.state.ui.saving {
            return;
        }
        self.state.ui.saving = true;
        let project = self.state.project.clone();
        let tokio = self.tokio.clone();
        let path_for_task = path.clone();
        cx.spawn(async move |this, cx| {
            let result = tokio
                .spawn_blocking(move || io::save_project_to(&path_for_task, &project))
                .await;
            this.update(cx, |this, cx| {
                this.state.ui.saving = false;
                match result {
                    Ok(Ok(())) => {
                        this.state.project_path = Some(path.clone());
                        this.state.dirty = false;
                        this.push_and_dismiss_toast(
                            ToastKind::Success,
                            "项目已保存",
                            path.display().to_string(),
                            cx,
                        );
                    }
                    Ok(Err(err)) => {
                        this.push_and_dismiss_toast(
                            ToastKind::Danger,
                            "保存失败",
                            err.to_string(),
                            cx,
                        );
                    }
                    Err(join_err) => {
                        this.push_and_dismiss_toast(
                            ToastKind::Danger,
                            "保存失败",
                            format!("后台任务异常：{join_err}"),
                            cx,
                        );
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    fn action_import_media(&mut self, cx: &mut Context<Self>) {
        let tokio = self.tokio.clone();
        cx.spawn(async move |this, cx| {
            let picked = tokio
                .spawn_blocking(file_dialog::pick_media_files)
                .await
                .unwrap_or_default();
            if picked.is_empty() {
                return;
            }
            let total = picked.len();
            let ffprobe_bin = this
                .update(cx, |this, _| this.services.ffprobe_binary().to_string())
                .unwrap_or_else(|_| "ffprobe".to_string());

            this.update(cx, |this, cx| {
                this.state.ui.pending_probes += total;
                cx.notify();
            })
            .ok();

            let mut ok_count = 0usize;
            let mut failed: Vec<String> = Vec::new();

            for path in picked {
                let path_for_probe = path.clone();
                let bin = ffprobe_bin.clone();
                let probe = tokio
                    .spawn(async move { ffmpeg::probe_media(&bin, &path_for_probe).await })
                    .await;
                let probe_result = match probe {
                    Ok(Ok(p)) => Ok(p),
                    Ok(Err(err)) => Err(err.to_string()),
                    Err(join_err) => Err(format!("后台任务异常：{join_err}")),
                };
                if let Err(err) = &probe_result {
                    failed.push(format!("{}：{err}", path.display()));
                }
                let asset = MediaAsset::from_probe(path, probe_result);
                let asset_id = asset.id;
                let added = this
                    .update(cx, |this, cx| {
                        this.state.ui.pending_probes =
                            this.state.ui.pending_probes.saturating_sub(1);
                        this.state.import_media_asset(asset);
                        this.state.select_asset(Some(asset_id));
                        this.state.clear_timeline_selection();
                        cx.notify();
                        true
                    })
                    .unwrap_or(false);
                if added {
                    ok_count += 1;
                }
            }

            this.update(cx, |this, cx| {
                if ok_count > 0 && failed.is_empty() {
                    this.push_and_dismiss_toast(
                        ToastKind::Success,
                        format!("已导入 {ok_count} 个素材"),
                        "已通过 FFprobe 读取真实元数据；双击素材可添加到时间线。",
                        cx,
                    );
                } else if ok_count > 0 {
                    this.push_and_dismiss_toast(
                        ToastKind::Warning,
                        format!("已导入 {ok_count} 个素材，{} 个探测失败", failed.len()),
                        failed.first().cloned().unwrap_or_default(),
                        cx,
                    );
                } else if !failed.is_empty() {
                    this.push_and_dismiss_toast(
                        ToastKind::Danger,
                        "素材导入失败",
                        failed.first().cloned().unwrap_or_default(),
                        cx,
                    );
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    // ------------------------------------------------------------------
    // 编辑 / 时间线动作
    // ------------------------------------------------------------------

    fn action_add_selected_asset_to_timeline(&mut self, cx: &mut Context<Self>) {
        let Some(asset_id) = self.state.selected_asset else {
            self.push_and_dismiss_toast(
                ToastKind::Info,
                "未选择素材",
                "请先在媒体库中选择一个素材，再添加到时间线。",
                cx,
            );
            return;
        };
        let asset_name = self
            .state
            .project
            .asset(asset_id)
            .map(|a| a.name.clone())
            .unwrap_or_default();
        let result = self
            .state
            .try_mutate_project(|project| project.add_clip_from_asset(asset_id));
        match result {
            Ok((track_id, clip_id)) => {
                self.state.select_clip(Some(clip_id));
                let track_name = self
                    .state
                    .project
                    .track(track_id)
                    .map(|t| t.name.clone())
                    .unwrap_or_default();
                self.push_and_dismiss_toast(
                    ToastKind::Success,
                    "已添加到时间线",
                    format!("{asset_name} → {track_name}"),
                    cx,
                );
            }
            Err(err) => {
                self.push_and_dismiss_toast(ToastKind::Warning, "无法添加到时间线", err, cx);
            }
        }
    }

    fn action_delete_selected_clip(&mut self, cx: &mut Context<Self>) {
        let Some(clip_id) = self.state.timeline.selected_clip else {
            self.push_and_dismiss_toast(
                ToastKind::Info,
                "未选中片段",
                "请先在时间线上选择一个片段。",
                cx,
            );
            return;
        };
        let locked = self
            .state
            .project
            .find_clip(clip_id)
            .map(|(track, _)| track.locked)
            .unwrap_or(false);
        if locked {
            self.push_and_dismiss_toast(
                ToastKind::Warning,
                "轨道已锁定",
                "请先解锁所在轨道，再删除片段。",
                cx,
            );
            return;
        }
        let removed = self.state.try_mutate_project(|p| {
            p.remove_clip(clip_id)
                .ok_or_else(|| "片段不存在".to_string())
        });
        match removed {
            Ok(clip) => {
                self.push_and_dismiss_toast(
                    ToastKind::Info,
                    "已删除片段",
                    format!("「{}」已从时间线移除，可使用撤销恢复。", clip.name),
                    cx,
                );
            }
            Err(err) => {
                self.push_and_dismiss_toast(ToastKind::Warning, "无法删除片段", err, cx);
            }
        }
    }

    fn action_add_track(&mut self, kind: TrackKind, cx: &mut Context<Self>) {
        let track_id = self.state.mutate_project(|p| p.add_track(kind));
        self.state.timeline.selected_track = Some(track_id);
        self.state.clear_timeline_selection();
        self.state.selected_asset = None;
        let name = self
            .state
            .project
            .track(track_id)
            .map(|t| t.name.clone())
            .unwrap_or_default();
        self.push_and_dismiss_toast(
            ToastKind::Success,
            format!("已添加{}轨道", kind.label()),
            format!("新轨道「{name}」已创建。"),
            cx,
        );
    }

    fn zoom_fit(&mut self, window: &mut Window) {
        let lanes_w = (window.viewport_size().width.as_f32() - layout::TRACK_HEAD_W).max(120.0);
        let duration = self.state.duration_secs();
        if duration <= 0.0 {
            self.state.timeline.px_per_sec = layout::BASE_PX_PER_SEC;
            self.state.timeline.scroll_x = 0.0;
            return;
        }
        let pps = ((lanes_w - 24.0) as f64 / duration)
            .clamp(layout::MIN_PX_PER_SEC, layout::MAX_PX_PER_SEC);
        self.state.timeline.px_per_sec = pps;
        self.state.timeline.scroll_x = 0.0;
    }

    fn reset_layout(&mut self, cx: &mut Context<Self>) {
        self.state.ui.show_media = true;
        self.state.ui.show_inspector = true;
        self.state.ui.show_timeline = true;
        self.state.timeline.px_per_sec = layout::BASE_PX_PER_SEC;
        self.state.timeline.scroll_x = 0.0;
        self.state.timeline.snapping = true;
        self.state.timeline.tool = TimelineTool::Select;
        self.state.ui.open_menu = None;
        cx.notify();
    }

    // ------------------------------------------------------------------
    // 播放控制
    // ------------------------------------------------------------------

    pub(crate) fn toggle_playback(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        if self.state.playback.playing {
            self.pause_playback(cx);
            return;
        }
        let duration = self.state.duration_secs();
        if duration <= 0.0 {
            self.push_and_dismiss_toast(
                ToastKind::Warning,
                "时间线为空，无法开始播放",
                "请先导入素材并「添加到时间线」，播放时钟才有可走的时间范围。",
                cx,
            );
            return;
        }
        if self.state.timeline.playhead_secs >= duration {
            self.state.timeline.playhead_secs = 0.0;
        }
        self.state.playback.playing = true;
        self.state.playback.session = self.state.playback.session.wrapping_add(1);
        let session = self.state.playback.session;
        // 立即同步当前帧并启动音频（若播放头处有音频源）。
        self.sync_preview_frame();

        cx.spawn(async move |this, cx| {
            let mut last = Instant::now();
            loop {
                cx.background_executor()
                    .timer(playback::TICK_INTERVAL)
                    .await;
                let now = Instant::now();
                let delta = (now - last).as_secs_f64().min(0.25);
                last = now;

                let keep_going = this
                    .update(cx, |this, cx| {
                        if !this.state.playback.playing || this.state.playback.session != session {
                            return false;
                        }
                        let duration = this.state.duration_secs();
                        if duration <= 0.0 {
                            this.state.playback.playing = false;
                            this.preview_runtime.stop_audio();
                            return false;
                        }
                        // 同步画面与音频源：播放中跨入/跨出音频片段时切换音频输出。
                        this.sync_preview_frame();
                        let current = this.state.timeline.playhead_secs;
                        // 有音频时以音频时钟为主，否则回退到墙钟。
                        let (next, still_playing) = match this.preview_runtime.audio_clock() {
                            Some(clock) => {
                                let next = playback::clamp_time(clock, duration);
                                (next, next < duration - 1e-6)
                            }
                            None => playback::advance(current, delta, duration),
                        };
                        this.state.timeline.playhead_secs = next;
                        if !still_playing {
                            this.state.playback.playing = false;
                            this.preview_runtime.stop_audio();
                            // 停在最后一帧。
                            this.sync_preview_frame();
                        }
                        cx.notify();
                        still_playing
                    })
                    .unwrap_or(false);

                if !keep_going {
                    break;
                }
            }
        })
        .detach();
        cx.notify();
    }

    pub(crate) fn pause_playback(&mut self, cx: &mut Context<Self>) {
        if self.state.playback.playing {
            self.state.playback.playing = false;
            self.state.playback.session = self.state.playback.session.wrapping_add(1);
            self.preview_runtime.stop_audio();
            cx.notify();
        }
    }

    // ------------------------------------------------------------------
    // 根级鼠标拖动
    // ------------------------------------------------------------------

    pub(crate) fn on_root_mouse_move(
        &mut self,
        event: &MouseMoveEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if event.pressed_button != Some(MouseButton::Left) {
            let any_drag = self.state.timeline.scrubbing
                || self.state.timeline.dragging_scrollbar
                || self.state.timeline.dragging_zoom;
            if any_drag {
                self.end_pointer_drags();
                cx.notify();
            }
            return;
        }
        if self.state.timeline.scrubbing {
            self.seek_from_window_x(event.position.x);
            cx.notify();
        } else if self.state.timeline.dragging_scrollbar {
            self.update_scrollbar_from_x(event.position.x, window);
            cx.notify();
        } else if self.state.timeline.dragging_zoom {
            self.update_zoom_from_x(event.position.x, window);
            cx.notify();
        }
    }

    pub(crate) fn on_root_mouse_up(
        &mut self,
        _event: &MouseUpEvent,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let any_drag = self.state.timeline.scrubbing
            || self.state.timeline.dragging_scrollbar
            || self.state.timeline.dragging_zoom;
        if any_drag {
            self.end_pointer_drags();
            cx.notify();
        }
    }

    fn on_cmd_escape(&mut self, _: &CmdEscape, window: &mut Window, cx: &mut Context<Self>) {
        if self.state.ui.dialog.is_some() {
            self.close_dialog(cx);
            window.focus(&self.focus_root, cx);
        } else if self.state.ui.open_menu.is_some() {
            self.state.ui.open_menu = None;
            cx.notify();
        } else if self.focus_search.is_focused(window) {
            self.state.ui.search_query.clear();
            window.focus(&self.focus_root, cx);
            cx.notify();
        }
    }

    fn on_cmd_focus_search(
        &mut self,
        _: &CmdFocusSearch,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.focus_search(window, cx);
    }

    fn on_toggle_playback(
        &mut self,
        _: &TogglePlayback,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.toggle_playback(window, cx);
    }

    fn on_frame_prev(&mut self, _: &FramePrev, window: &mut Window, cx: &mut Context<Self>) {
        self.step_frame(-1, window, cx);
    }

    fn on_frame_next(&mut self, _: &FrameNext, window: &mut Window, cx: &mut Context<Self>) {
        self.step_frame(1, window, cx);
    }

    // ------------------------------------------------------------------
    // Toast 渲染
    // ------------------------------------------------------------------

    fn render_toasts(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        div()
            .absolute()
            .right(px(16.0))
            .bottom(px(layout::STATUS_H + 12.0))
            .flex()
            .flex_col()
            .gap(px(8.0))
            .children(
                self.state
                    .ui
                    .toasts
                    .iter()
                    .cloned()
                    .map(|toast| self.render_toast(toast, cx)),
            )
    }

    fn render_toast(&self, toast: Toast, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let (icon, color) = match toast.kind {
            ToastKind::Info => (Icon::Info, Theme::info()),
            ToastKind::Success => (Icon::Check, Theme::success()),
            ToastKind::Warning => (Icon::Warning, Theme::warning()),
            ToastKind::Danger => (Icon::Error, Theme::danger()),
        };
        let id = toast.id;
        div()
            .id(("toast", id as usize))
            .occlude()
            .w(px(320.0))
            .p(px(10.0))
            .rounded(px(8.0))
            .bg(Theme::bg_panel_2())
            .border_1()
            .border_color(if toast.kind == ToastKind::Danger {
                Theme::danger()
            } else {
                Theme::border()
            })
            .shadow_lg()
            .flex()
            .items_center()
            .gap(px(10.0))
            .child(icon.render(16.0, color))
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.0))
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .text_size(px(12.0))
                            .line_height(px(17.0))
                            .font_weight(Theme::WEIGHT_MEDIUM)
                            .text_color(Theme::text_primary())
                            .child(toast.title),
                    )
                    .child(
                        div()
                            .text_size(px(11.0))
                            .line_height(px(15.0))
                            .text_color(Theme::text_secondary())
                            .child(toast.detail),
                    ),
            )
            .child(
                div()
                    .id(("toast-close", id as usize))
                    .flex_none()
                    .size(px(20.0))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(4.0))
                    .cursor_pointer()
                    .hover(|s| s.bg(Theme::bg_hover()))
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                        this.state.dismiss_toast(id);
                        cx.notify();
                    }))
                    .child(Icon::Close.render(12.0, Theme::text_secondary())),
            )
    }
}

/// 将解码得到的 BGRA 帧转换为 GPUI 可渲染图像（GPUI 的 `RenderImage` 内部即为 BGRA 布局）。
fn frame_to_render_image(frame: &FrameData) -> Arc<RenderImage> {
    let expected = FrameData::frame_bytes(frame.width, frame.height);
    let buffer = if frame.bgra.len() == expected {
        image::RgbaImage::from_raw(frame.width, frame.height, frame.bgra.clone())
    } else {
        None
    }
    .unwrap_or_else(|| image::RgbaImage::new(1, 1));
    Arc::new(RenderImage::new([image::Frame::new(buffer)]))
}

impl Focusable for FrameTaleApp {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus_root.clone()
    }
}

/// 为每个命令动作生成对应的处理函数。
macro_rules! command_action_handlers {
    ($($method:ident => $action:ident => $cmd:expr;)*) => {
        impl FrameTaleApp {
            $(
                fn $method(&mut self, _: &$action, window: &mut Window, cx: &mut Context<Self>) {
                    self.dispatch($cmd, window, cx);
                }
            )*
        }
    };
}

command_action_handlers! {
    on_cmd_new_project => CmdNewProject => CommandId::NewProject;
    on_cmd_open_project => CmdOpenProject => CommandId::OpenProject;
    on_cmd_save_project => CmdSaveProject => CommandId::SaveProject;
    on_cmd_import_media => CmdImportMedia => CommandId::ImportMedia;
    on_cmd_export_video => CmdExportVideo => CommandId::ExportVideo;
    on_cmd_undo => CmdUndo => CommandId::Undo;
    on_cmd_redo => CmdRedo => CommandId::Redo;
    on_cmd_add_to_timeline => CmdAddToTimeline => CommandId::AddSelectedAssetToTimeline;
    on_cmd_delete_clip => CmdDeleteClip => CommandId::DeleteSelectedClip;
    on_cmd_split => CmdSplitAtPlayhead => CommandId::SplitAtPlayhead;
    on_cmd_toggle_snapping => CmdToggleSnapping => CommandId::ToggleSnapping;
    on_cmd_zoom_in => CmdZoomIn => CommandId::ZoomIn;
    on_cmd_zoom_out => CmdZoomOut => CommandId::ZoomOut;
    on_cmd_zoom_fit => CmdZoomFit => CommandId::ZoomFit;
    on_cmd_add_video_track => CmdAddVideoTrack => CommandId::AddVideoTrack;
    on_cmd_add_audio_track => CmdAddAudioTrack => CommandId::AddAudioTrack;
    on_cmd_toggle_media => CmdToggleMediaPanel => CommandId::ToggleMediaPanel;
    on_cmd_toggle_inspector => CmdToggleInspectorPanel => CommandId::ToggleInspectorPanel;
    on_cmd_toggle_timeline => CmdToggleTimelinePanel => CommandId::ToggleTimelinePanel;
    on_cmd_reset_layout => CmdResetLayout => CommandId::ResetLayout;
    on_cmd_toggle_fullscreen => CmdToggleFullscreen => CommandId::ToggleFullscreen;
    on_cmd_select_tool => CmdSelectTool => CommandId::ToolSelect;
}

impl Render for FrameTaleApp {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let viewport = window.viewport_size();
        let timeline_h = if self.state.ui.show_timeline {
            self.timeline_height(viewport)
        } else {
            0.0
        };

        div()
            .id("frametale-root")
            .key_context("FrameTale")
            .track_focus(&self.focus_root)
            .size_full()
            .flex()
            .flex_col()
            .relative()
            .bg(Theme::bg_primary())
            .text_color(Theme::text_primary())
            .text_size(px(13.0))
            .font_family(Theme::FONT_UI)
            .overflow_hidden()
            .on_mouse_move(cx.listener(Self::on_root_mouse_move))
            .on_mouse_up(MouseButton::Left, cx.listener(Self::on_root_mouse_up))
            .on_action(cx.listener(Self::on_cmd_new_project))
            .on_action(cx.listener(Self::on_cmd_open_project))
            .on_action(cx.listener(Self::on_cmd_save_project))
            .on_action(cx.listener(Self::on_cmd_import_media))
            .on_action(cx.listener(Self::on_cmd_export_video))
            .on_action(cx.listener(Self::on_cmd_undo))
            .on_action(cx.listener(Self::on_cmd_redo))
            .on_action(cx.listener(Self::on_cmd_add_to_timeline))
            .on_action(cx.listener(Self::on_cmd_delete_clip))
            .on_action(cx.listener(Self::on_cmd_split))
            .on_action(cx.listener(Self::on_cmd_toggle_snapping))
            .on_action(cx.listener(Self::on_cmd_zoom_in))
            .on_action(cx.listener(Self::on_cmd_zoom_out))
            .on_action(cx.listener(Self::on_cmd_zoom_fit))
            .on_action(cx.listener(Self::on_cmd_add_video_track))
            .on_action(cx.listener(Self::on_cmd_add_audio_track))
            .on_action(cx.listener(Self::on_cmd_toggle_media))
            .on_action(cx.listener(Self::on_cmd_toggle_inspector))
            .on_action(cx.listener(Self::on_cmd_toggle_timeline))
            .on_action(cx.listener(Self::on_cmd_reset_layout))
            .on_action(cx.listener(Self::on_cmd_toggle_fullscreen))
            .on_action(cx.listener(Self::on_cmd_select_tool))
            .on_action(cx.listener(Self::on_cmd_focus_search))
            .on_action(cx.listener(Self::on_cmd_escape))
            .on_action(cx.listener(Self::on_toggle_playback))
            .on_action(cx.listener(Self::on_frame_prev))
            .on_action(cx.listener(Self::on_frame_next))
            .child(self.render_top_bar(cx))
            .child(
                div()
                    .flex()
                    .flex_row()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .overflow_hidden()
                    .when(self.state.ui.show_media, |d| {
                        d.child(self.render_media_library(window, cx))
                    })
                    .child(self.render_preview(viewport, timeline_h, cx))
                    .when(self.state.ui.show_inspector, |d| {
                        d.child(self.render_inspector(cx))
                    }),
            )
            .when(self.state.ui.show_timeline, |d| {
                d.child(self.render_timeline(viewport, cx))
            })
            .child(self.render_status_bar())
            .children(
                self.state
                    .ui
                    .open_menu
                    .map(|menu| self.render_menu_popup(menu, cx)),
            )
            .children(
                self.state
                    .ui
                    .dialog
                    .clone()
                    .map(|dialog| self.render_dialog(dialog, window, cx)),
            )
            .child(self.render_toasts(cx))
    }
}
