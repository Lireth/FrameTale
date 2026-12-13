//! 工作台根视图：组合各面板、分发命令、管理浮层与快捷键。

use std::time::{Duration, Instant};

use gpui::prelude::*;
use gpui::{div, px, App, Context, Entity, FocusHandle, Focusable, Render, Window};
use uuid::Uuid;

use crate::core::actions;
use crate::core::commands::{Availability, CommandId, MenuId};
use crate::core::state::{AppState, Selection};
use crate::core::theme::{Theme, FONT_UI};
use crate::engine::playback;
use crate::engine::probe::Ffprobe;
use crate::media::library as media_library;
use crate::project::model::Project;
use crate::services::media_service::ImportOutcome;
use crate::services::{media_service, project_service};
use crate::timeline::view as timeline_view;
use crate::ui::overlays::{self, Modal, Toast};
use crate::ui::widgets::text_field::TextField;
use crate::ui::{inspector, nav, preview, status_bar};

/// 是否使用自绘标题栏（false 时使用 Windows 原生标题栏）。
pub const CUSTOM_TITLEBAR: bool = true;

/// 工作台根视图。
pub struct Workbench {
    state: AppState,
    search: Entity<TextField>,
    open_menu: Option<(MenuId, f32)>,
    modal: Option<Modal>,
    toast: Option<Toast>,
    toast_token: u64,
    focus_handle: FocusHandle,
}

impl Workbench {
    /// 创建工作台。
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let ffprobe = Ffprobe::detect();
        match &ffprobe {
            Some(probe) => tracing::info!(path = %probe.path.display(), "已检测到 ffprobe"),
            None => tracing::warn!("未检测到 ffprobe，素材元数据将保持未知"),
        }

        let state = AppState::new(Project::new("未命名项目"), ffprobe);
        let search = cx.new(|cx| TextField::new("搜索素材", Some("Ctrl F".into()), cx));

        let focus_handle = cx.focus_handle();
        window.focus(&focus_handle, cx);

        let mut workbench = Self {
            state,
            search,
            open_menu: None,
            modal: None,
            toast: None,
            toast_token: 0,
            focus_handle,
        };

        // 开发预览：`cargo run -- --sample` 直接载入示例项目
        if std::env::args().any(|arg| arg == "--sample") {
            project_service::load_sample_project(&mut workbench.state);
        }

        workbench
    }

    // ------------------------------------------------------------------
    // 命令分发
    // ------------------------------------------------------------------

    /// 分发一个命令。未实现 / 不可用的命令会给出明确提示，绝不伪装成功。
    pub fn dispatch(&mut self, command: CommandId, window: &mut Window, cx: &mut Context<Self>) {
        match command.availability(&self.state) {
            Availability::Ready => {}
            Availability::Disabled(reason) => {
                self.show_toast(
                    Toast::warning(format!("{}不可用", command.label()), reason),
                    cx,
                );
                return;
            }
            Availability::NotImplemented(reason) => {
                self.show_toast(
                    Toast::warning(format!("{}尚未实现", command.label()), reason),
                    cx,
                );
                return;
            }
        }

        match command {
            CommandId::NewProject => {
                project_service::new_project(&mut self.state);
                self.show_toast(
                    Toast::info("已新建项目", "未命名项目 · 1920×1080 · 30 fps"),
                    cx,
                );
            }
            CommandId::OpenProject => {
                self.pick_and_open_project(cx);
                return;
            }
            CommandId::LoadSampleProject => {
                project_service::load_sample_project(&mut self.state);
                self.show_toast(
                    Toast::info("已载入示例项目", "素材为示例占位数据，未关联本地文件"),
                    cx,
                );
            }
            CommandId::SaveProject => self.save_project(cx),
            CommandId::SaveProjectAs => {
                self.save_project_as(cx);
                return;
            }
            CommandId::ImportMedia => {
                self.start_import(cx);
                return;
            }
            CommandId::ExportVideo => {}
            CommandId::Quit => {
                cx.quit();
                return;
            }
            CommandId::Undo => {
                if self.state.undo() {
                    self.show_toast(Toast::info("已撤销", "恢复到上一步状态"), cx);
                }
            }
            CommandId::Redo => {
                if self.state.redo() {
                    self.show_toast(Toast::info("已重做", "已恢复下一步状态"), cx);
                }
            }
            CommandId::FocusSearch => {
                self.search
                    .update(cx, |field, cx| field.focus_and_select_all(window, cx));
            }
            CommandId::SplitClip => {}
            CommandId::DeleteClip => {
                self.delete_selected_clip(cx);
            }
            CommandId::ProjectSettings => {}
            CommandId::ProjectInfo => {
                self.modal = Some(Modal::ProjectInfo);
            }
            CommandId::ZoomIn => self.state.timeline.zoom_in(),
            CommandId::ZoomOut => self.state.timeline.zoom_out(),
            CommandId::ZoomReset => self.state.timeline.zoom_reset(),
            CommandId::AddTrack => {}
            CommandId::ToggleSnap => {}
            CommandId::ToggleMediaPanel => {
                self.state.panes.media = !self.state.panes.media;
            }
            CommandId::ToggleInspector => {
                self.state.panes.inspector = !self.state.panes.inspector;
            }
            CommandId::ToggleTimeline => {
                self.state.panes.timeline = !self.state.panes.timeline;
            }
            CommandId::ToggleStatusBar => {
                self.state.panes.status_bar = !self.state.panes.status_bar;
            }
            CommandId::Shortcuts => {
                self.modal = Some(Modal::Shortcuts);
            }
            CommandId::About => {
                self.modal = Some(Modal::About);
            }
        }

        cx.notify();
    }

    fn save_project(&mut self, cx: &mut Context<Self>) {
        match project_service::save(&mut self.state) {
            Ok(path) => self.show_toast(
                Toast::info("已保存项目", path.to_string_lossy().to_string()),
                cx,
            ),
            Err(error) => self.show_toast(Toast::warning("保存失败", error), cx),
        }
    }

    fn save_project_as(&mut self, cx: &mut Context<Self>) {
        let default_name = self.state.project.name.clone();
        let executor = cx.background_executor().clone();

        cx.spawn(async move |this, cx| {
            let picked = executor
                .spawn(async move { project_service::pick_save_path(&default_name) })
                .await;

            let Some(path) = picked else {
                return;
            };

            this.update(cx, |this, cx| {
                match project_service::save_to(&mut this.state, path) {
                    Ok(path) => this.show_toast(
                        Toast::info("已保存项目", path.to_string_lossy().to_string()),
                        cx,
                    ),
                    Err(error) => this.show_toast(Toast::warning("保存失败", error), cx),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn pick_and_open_project(&mut self, cx: &mut Context<Self>) {
        let executor = cx.background_executor().clone();

        cx.spawn(async move |this, cx| {
            let picked = executor
                .spawn(async move { project_service::pick_open_path() })
                .await;

            let Some(path) = picked else {
                return;
            };

            this.update(cx, |this, cx| {
                match project_service::open_into(&mut this.state, path.clone()) {
                    Ok(()) => this.show_toast(
                        Toast::info("已打开项目", path.to_string_lossy().to_string()),
                        cx,
                    ),
                    Err(error) => this.show_toast(Toast::warning("打开失败", error), cx),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn start_import(&mut self, cx: &mut Context<Self>) {
        let ffprobe = self.state.ffprobe.clone();
        let executor = cx.background_executor().clone();

        cx.spawn(async move |this, cx| {
            let paths = executor
                .spawn(async move { media_service::pick_files_async().await })
                .await;

            if paths.is_empty() {
                return;
            }

            let outcome = executor
                .spawn(async move { media_service::import_paths_async(paths, ffprobe).await })
                .await;

            this.update(cx, |this, cx| {
                this.apply_import(outcome, cx);
            })
            .ok();
        })
        .detach();
    }

    fn apply_import(&mut self, outcome: ImportOutcome, cx: &mut Context<Self>) {
        let imported = outcome.assets.len();

        if imported > 0 {
            self.state.begin_change();
            let first_id = outcome.assets.first().map(|asset| asset.id);
            self.state.media.add_all(outcome.assets);
            self.state.mark_dirty();
            if let Some(id) = first_id {
                self.state.selection = Selection::Asset(id);
            }
        }

        if !outcome.errors.is_empty() {
            let detail = if outcome.errors.len() == 1 {
                outcome.errors[0].clone()
            } else {
                format!(
                    "{} 个文件导入失败，首个错误：{}",
                    outcome.errors.len(),
                    outcome.errors[0]
                )
            };
            self.show_toast(Toast::warning("部分文件未导入", detail), cx);
        } else if imported > 0 {
            self.show_toast(
                Toast::info(
                    format!("已导入 {imported} 个素材"),
                    "可在媒体库中查看与搜索",
                ),
                cx,
            );
        } else {
            self.show_toast(Toast::warning("未导入任何文件", "已取消选择"), cx);
        }

        cx.notify();
    }

    fn delete_selected_clip(&mut self, cx: &mut Context<Self>) {
        let Some(clip_id) = self.state.selection.clip_id() else {
            return;
        };

        let exists = self
            .state
            .timeline
            .tracks
            .iter()
            .any(|track| track.clips.iter().any(|clip| clip.id == clip_id));
        if !exists {
            return;
        }

        self.state.begin_change();
        let mut removed = None;
        for track in &mut self.state.timeline.tracks {
            if let Some(index) = track.clips.iter().position(|clip| clip.id == clip_id) {
                removed = Some(track.clips.remove(index).name);
                break;
            }
        }

        if let Some(name) = removed {
            self.state.selection = Selection::None;
            self.state.mark_dirty();
            self.show_toast(Toast::info("已删除片段", name), cx);
        }
        cx.notify();
    }

    // ------------------------------------------------------------------
    // 交互状态
    // ------------------------------------------------------------------

    /// 切换菜单展开状态。
    pub fn toggle_menu(&mut self, menu: MenuId, x: f32, cx: &mut Context<Self>) {
        self.open_menu = match self.open_menu {
            Some((open, _)) if open == menu => None,
            _ => Some((menu, x)),
        };
        cx.notify();
    }

    /// 关闭菜单。
    pub fn close_menu(&mut self, cx: &mut Context<Self>) {
        if self.open_menu.is_some() {
            self.open_menu = None;
            cx.notify();
        }
    }

    /// 关闭模态面板。
    pub fn close_modal(&mut self, cx: &mut Context<Self>) {
        if self.modal.is_some() {
            self.modal = None;
            cx.notify();
        }
    }

    /// 关闭浮层提示。
    pub fn dismiss_toast(&mut self, cx: &mut Context<Self>) {
        self.toast = None;
        cx.notify();
    }

    /// 显示浮层提示并在数秒后自动消失。
    pub fn show_toast(&mut self, toast: Toast, cx: &mut Context<Self>) {
        self.toast = Some(toast);
        self.toast_token += 1;
        let token = self.toast_token;

        cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(4_600))
                .await;
            this.update(cx, |this, cx| {
                if this.toast_token == token {
                    this.toast = None;
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();

        cx.notify();
    }

    /// 选中素材。
    pub fn select_asset(&mut self, id: Uuid, cx: &mut Context<Self>) {
        self.state.selection = Selection::Asset(id);
        cx.notify();
    }

    /// 选中片段。
    pub fn select_clip(&mut self, track_id: Uuid, clip_id: Uuid, cx: &mut Context<Self>) {
        self.state.selection = Selection::Clip { track_id, clip_id };
        cx.notify();
    }

    /// 选中轨道。
    pub fn select_track(&mut self, id: Uuid, cx: &mut Context<Self>) {
        self.state.selection = Selection::Track(id);
        cx.notify();
    }

    /// 清空选择。
    pub fn clear_selection(&mut self, cx: &mut Context<Self>) {
        if self.state.selection != Selection::None {
            self.state.selection = Selection::None;
            cx.notify();
        }
    }

    /// 设置媒体库分类。
    pub fn set_filter(&mut self, filter: crate::media::model::MediaFilter, cx: &mut Context<Self>) {
        self.state.media.filter = filter;
        cx.notify();
    }

    /// 设置时间线缩放。
    pub fn set_timeline_zoom(&mut self, pps: f32, cx: &mut Context<Self>) {
        self.state.timeline.pixels_per_second = pps.clamp(
            crate::timeline::model::MIN_PPS,
            crate::timeline::model::MAX_PPS,
        );
        cx.notify();
    }

    /// 按时间线像素位置移动播放头。
    pub fn set_playhead_px(&mut self, px: f32, cx: &mut Context<Self>) {
        let ms = self.state.timeline.px_to_ms(px.max(0.0));
        self.state.timeline.set_playhead_ms(ms);
        cx.notify();
    }

    /// 相对移动播放头。
    pub fn seek_by(&mut self, delta_ms: i64, cx: &mut Context<Self>) {
        let next = self.state.timeline.playhead_ms + delta_ms;
        self.state.timeline.set_playhead_ms(next);
        cx.notify();
    }

    /// 切换轨道静音。
    pub fn toggle_track_muted(&mut self, id: Uuid, cx: &mut Context<Self>) {
        self.state.begin_change();
        if let Some(track) = self.state.timeline.tracks.iter_mut().find(|t| t.id == id) {
            track.muted = !track.muted;
        }
        self.state.mark_dirty();
        cx.notify();
    }

    /// 切换轨道锁定。
    pub fn toggle_track_locked(&mut self, id: Uuid, cx: &mut Context<Self>) {
        self.state.begin_change();
        if let Some(track) = self.state.timeline.tracks.iter_mut().find(|t| t.id == id) {
            track.locked = !track.locked;
        }
        self.state.mark_dirty();
        cx.notify();
    }

    /// 切换轨道可见性。
    pub fn toggle_track_hidden(&mut self, id: Uuid, cx: &mut Context<Self>) {
        self.state.begin_change();
        if let Some(track) = self.state.timeline.tracks.iter_mut().find(|t| t.id == id) {
            track.hidden = !track.hidden;
        }
        self.state.mark_dirty();
        cx.notify();
    }

    /// 播放 / 暂停。
    pub fn toggle_playback(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        let duration = self.state.playback_duration_ms();

        if self.state.playing {
            self.state.playing = false;
            self.state.play_token += 1;
            cx.notify();
            return;
        }

        if duration <= 0 {
            self.show_toast(
                Toast::warning(
                    "无法播放",
                    "时间线为空：导入素材或从「文件 → 载入示例项目」开始",
                ),
                cx,
            );
            return;
        }

        if self.state.timeline.playhead_ms >= duration {
            self.state.timeline.playhead_ms = 0;
        }

        self.state.playing = true;
        self.state.play_token += 1;
        let token = self.state.play_token;

        cx.spawn(async move |this, cx| {
            let mut last = Instant::now();
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(33))
                    .await;

                let now = Instant::now();
                let delta = (now - last).as_millis() as i64;
                last = now;

                let keep_going = this
                    .update(cx, |this, cx| {
                        if !this.state.playing || this.state.play_token != token {
                            return false;
                        }

                        let duration = this.state.playback_duration_ms();
                        let step =
                            playback::advance(this.state.timeline.playhead_ms, delta, duration);
                        this.state.timeline.playhead_ms = step.playhead_ms;
                        this.state.playing = step.playing;
                        cx.notify();
                        step.playing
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

    /// 搜索框是否持有焦点（用于屏蔽单键快捷键）。
    fn search_focused(&self, window: &Window, cx: &App) -> bool {
        self.search.read(cx).focus_handle(cx).is_focused(window)
    }

    /// 关闭最上层浮层。
    fn close_top_layer(&mut self, cx: &mut Context<Self>) {
        if self.open_menu.is_some() {
            self.close_menu(cx);
        } else if self.modal.is_some() {
            self.close_modal(cx);
        } else if self.toast.is_some() {
            self.dismiss_toast(cx);
        }
    }
}

impl Render for Workbench {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = Theme::global(cx).clone();
        window.set_window_title(&format!("{} · 帧语 FrameTale", self.state.project_title()));

        let mut middle = div().flex().flex_1().min_h_0().w_full();
        if self.state.panes.media {
            middle = middle.child(media_library::render(&self.state, &theme, &self.search, cx));
        }
        middle = middle.child(preview::render(&self.state, &theme, cx));
        if self.state.panes.inspector {
            middle = middle.child(inspector::render(&self.state, &theme, cx));
        }

        let mut root = div()
            .size_full()
            .flex()
            .flex_col()
            .bg(theme.bg_primary)
            .text_color(theme.text_primary)
            .font_family(FONT_UI)
            .text_size(px(13.0))
            .track_focus(&self.focus_handle)
            .on_action(cx.listener(|this, _: &actions::NewProject, window, cx| {
                this.dispatch(CommandId::NewProject, window, cx);
            }))
            .on_action(cx.listener(|this, _: &actions::OpenProject, window, cx| {
                this.dispatch(CommandId::OpenProject, window, cx);
            }))
            .on_action(cx.listener(|this, _: &actions::SaveProject, window, cx| {
                this.dispatch(CommandId::SaveProject, window, cx);
            }))
            .on_action(cx.listener(|this, _: &actions::ImportMedia, window, cx| {
                this.dispatch(CommandId::ImportMedia, window, cx);
            }))
            .on_action(cx.listener(|this, _: &actions::ExportVideo, window, cx| {
                this.dispatch(CommandId::ExportVideo, window, cx);
            }))
            .on_action(cx.listener(|this, _: &actions::Undo, window, cx| {
                this.dispatch(CommandId::Undo, window, cx);
            }))
            .on_action(cx.listener(|this, _: &actions::Redo, window, cx| {
                this.dispatch(CommandId::Redo, window, cx);
            }))
            .on_action(
                cx.listener(|this, _: &actions::TogglePlayback, window, cx| {
                    if this.search_focused(window, cx) {
                        return;
                    }
                    this.toggle_playback(window, cx);
                }),
            )
            .on_action(cx.listener(|this, _: &actions::FocusSearch, window, cx| {
                this.dispatch(CommandId::FocusSearch, window, cx);
            }))
            .on_action(
                cx.listener(|this, _: &actions::PreviousFrame, _window, cx| {
                    this.seek_by(-33, cx);
                }),
            )
            .on_action(cx.listener(|this, _: &actions::NextFrame, _window, cx| {
                this.seek_by(33, cx);
            }))
            .on_action(cx.listener(|this, _: &actions::DeleteClip, window, cx| {
                if this.search_focused(window, cx) {
                    return;
                }
                this.dispatch(CommandId::DeleteClip, window, cx);
            }))
            .on_action(cx.listener(|this, _: &actions::ZoomIn, window, cx| {
                this.dispatch(CommandId::ZoomIn, window, cx);
            }))
            .on_action(cx.listener(|this, _: &actions::ZoomOut, window, cx| {
                this.dispatch(CommandId::ZoomOut, window, cx);
            }))
            .on_action(cx.listener(|this, _: &actions::ZoomReset, window, cx| {
                this.dispatch(CommandId::ZoomReset, window, cx);
            }))
            .on_action(cx.listener(|this, _: &actions::CloseOverlay, _window, cx| {
                this.close_top_layer(cx);
            }))
            .child(nav::render(
                &self.state,
                &theme,
                self.open_menu,
                CUSTOM_TITLEBAR,
                cx,
            ))
            .child(middle);

        if self.state.panes.timeline {
            root = root.child(timeline_view::render(&self.state, &theme, cx));
        }

        if self.state.panes.status_bar {
            root = root.child(status_bar::render(&self.state, &theme));
        }

        if let Some((menu, x)) = self.open_menu {
            root = root.child(overlays::menu_overlay(menu, x, &self.state, &theme, cx));
        }

        if let Some(modal) = self.modal {
            root = root.child(overlays::modal_view(modal, &self.state, &theme, cx));
        }

        if let Some(toast) = self.toast.clone() {
            root = root.child(overlays::toast_view(&toast, &theme, cx));
        }

        root
    }
}

/// 面板最小宽度约束（供窗口最小尺寸使用）。
pub const MIN_WINDOW_WIDTH: f32 = 1120.0;
/// 面板最小高度约束。
pub const MIN_WINDOW_HEIGHT: f32 = 720.0;
