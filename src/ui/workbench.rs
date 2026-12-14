//! 工作台根视图：组合各面板、分发命令、管理浮层与快捷键。

use std::cell::Cell;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui::prelude::*;
use gpui::{
    div, px, App, Bounds, Context, Entity, FocusHandle, Focusable, MouseMoveEvent, Pixels, Point,
    Render, ScrollDelta, ScrollEvent, Subscription, Window,
};
use uuid::Uuid;

use crate::core::actions;
use crate::core::commands::{Availability, CommandId, MenuId};
use crate::core::icons::Icon;
use crate::core::state::{AppState, ClipRef, PreviewFrame, PreviewState, PreviewTarget, Selection};
use crate::core::theme::{metrics, Theme, FONT_UI};
use crate::engine::decoder::{self, FrameKey, Request};
use crate::engine::export::job::{self, ExportEvent, ExportRequest};
use crate::engine::export::{ExportProgress, ExportSettings, ExportStage};
use crate::engine::playback;
use crate::engine::probe::Ffprobe;
use crate::engine::render_plan;
use crate::engine::thumbnail::Ffmpeg;
use crate::media::library as media_library;
use crate::project::model::{Project, ProjectSettings};
use crate::services::export_service;
use crate::services::media_service::{self, ImportOutcome, ThumbnailUpdate};
use crate::services::{project_service, timeline_service};
use crate::timeline::model::TrackKind;
use crate::timeline::view as timeline_view;
use crate::ui::overlays::{self, Modal, ProjectFormMode, Toast};
use crate::ui::widgets::text_field::TextField;
use crate::ui::{inspector, nav, preview, status_bar};

mod self_test;

/// 是否使用自绘标题栏（false 时使用 Windows 原生标题栏）。
pub const CUSTOM_TITLEBAR: bool = true;

/// 片段裁剪的边界。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TrimEdge {
    Start,
    End,
}

/// 时间线上的拖拽状态。
#[derive(Clone, Debug, Default)]
pub enum TimelineDrag {
    #[default]
    None,
    /// 拖动播放头。
    Playhead,
    /// 移动一个或多个片段。
    Clips {
        /// 每个片段：当前引用 + 拖拽开始时的原始起始时间。
        origin: Vec<(ClipRef, i64)>,
        /// 按下时指针对应的时间（毫秒）。
        grab_ms: i64,
        /// 本次拖拽是否已经产生过实际修改（用于只记录一次历史）。
        changed: bool,
    },
    /// 拖动片段左边界。
    TrimStart {
        clip: ClipRef,
        origin_start: i64,
        grab_ms: i64,
        changed: bool,
    },
    /// 拖动片段右边界。
    TrimEnd {
        clip: ClipRef,
        origin_start: i64,
        origin_end: i64,
        grab_ms: i64,
        changed: bool,
    },
    /// 拖动预览进度条。
    Scrub,
    /// 从媒体库拖拽素材到时间线。
    Library {
        asset_id: Uuid,
        time_ms: i64,
        track_id: Option<Uuid>,
    },
}

/// 新建 / 编辑项目表单的当前草稿。
pub struct ProjectForm {
    pub name: Entity<TextField>,
    pub width: u32,
    pub height: u32,
    pub fps: f64,
}

/// 工作台根视图。
pub struct Workbench {
    state: AppState,
    search: Entity<TextField>,
    form: ProjectForm,
    open_menu: Option<(MenuId, f32)>,
    modal: Option<Modal>,
    toast: Option<Toast>,
    toast_token: u64,
    focus_handle: FocusHandle,
    /// 时间线视口（刻度区域）的窗口坐标，用于把指针位置换算成时间 / 轨道。
    timeline_ruler: Rc<Cell<Option<Bounds<Pixels>>>>,
    /// 预览进度条的窗口坐标。
    scrub_bounds: Rc<Cell<Option<Bounds<Pixels>>>>,
    /// 当前拖拽状态。
    drag: TimelineDrag,
    /// 预览泵是否在运行（播放或等待解码结果）。
    preview_pump: bool,
    /// 导出进度泵是否在运行。
    export_pump: bool,
    /// 自动保存泵是否在运行。
    autosave_pump: bool,
    /// 上一帧的时间，用于按墙钟推进播放头。
    last_tick: Option<Instant>,
    /// 最近一次预览请求对应的帧键。
    preview_requested_key: Option<FrameKey>,
    /// 同一帧的重试次数（超时保护）。
    preview_retries: u32,
    /// 输入框内容变化时驱动父视图重绘。
    _search_watch: Subscription,
    _form_watch: Subscription,
    /// 端到端自检配置（`--self-test` 启动参数）。
    self_test: Option<self_test::SelfTestConfig>,
    /// 自检是否已经启动（首帧渲染后启动一次）。
    self_test_started: bool,
}

impl Workbench {
    /// 创建工作台。
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let ffprobe = Ffprobe::detect();
        match &ffprobe {
            Some(probe) => tracing::info!(path = %probe.path.display(), "已检测到 ffprobe"),
            None => tracing::warn!("未检测到 ffprobe，素材元数据将保持未知"),
        }

        let ffmpeg = Ffmpeg::detect();
        match &ffmpeg {
            Some(binary) => tracing::info!(path = %binary.path.display(), "已检测到 ffmpeg"),
            None => tracing::warn!("未检测到 ffmpeg，缩略图将不可用"),
        }

        let state = AppState::new(Project::new("未命名项目"), ffprobe, ffmpeg);
        let search = cx.new(|cx| {
            TextField::new("搜索素材", Some("Ctrl F".into()), cx)
                .with_id("media-search")
                .with_icon(Icon::Search)
        });
        let name = cx.new(|cx| {
            TextField::new("项目名称", None, cx)
                .with_id("project-name")
                .with_icon(Icon::Folder)
        });

        let search_watch = cx.observe(&search, |_, _, cx| cx.notify());
        let form_watch = cx.observe(&name, |_, _, cx| cx.notify());

        let focus_handle = cx.focus_handle();
        window.focus(&focus_handle, cx);

        let mut workbench = Self {
            state,
            search,
            form: ProjectForm {
                name,
                width: 1920,
                height: 1080,
                fps: 30.0,
            },
            open_menu: None,
            modal: None,
            toast: None,
            toast_token: 0,
            focus_handle,
            timeline_ruler: Rc::new(Cell::new(None)),
            scrub_bounds: Rc::new(Cell::new(None)),
            drag: TimelineDrag::None,
            preview_pump: false,
            export_pump: false,
            autosave_pump: false,
            last_tick: None,
            preview_requested_key: None,
            preview_retries: 0,
            _search_watch: search_watch,
            _form_watch: form_watch,
            self_test: None,
            self_test_started: false,
        };

        workbench.apply_launch_args(cx);
        workbench.ensure_preview_pump(cx);
        workbench.start_session(cx);
        workbench.ensure_autosave_pump(cx);
        workbench
    }

    /// 处理启动参数：`--sample` / `--open <项目>` / `--import <文件…>`。
    fn apply_launch_args(&mut self, cx: &mut Context<Self>) {
        let args: Vec<String> = std::env::args().skip(1).collect();

        if args.iter().any(|arg| arg == "--sample") {
            project_service::load_sample_project(&mut self.state);
        }

        if let Some(index) = args.iter().position(|arg| arg == "--open") {
            if let Some(path) = args.get(index + 1) {
                let path = PathBuf::from(path);
                match project_service::open_into(&mut self.state, path.clone()) {
                    Ok(applied) => {
                        tracing::info!(path = %path.display(), "启动时已打开项目");
                        self.schedule_thumbnails(cx);
                        // 与界面内打开保持一致：缺失 / 备份恢复 / 自动修复都要如实告知。
                        self.announce_open(path, applied, cx);
                    }
                    Err(error) => {
                        tracing::error!(%error, "启动时打开项目失败");
                        self.show_toast(Toast::warning("打开项目失败", error), cx);
                    }
                }
            }
        }

        if let Some(index) = args.iter().position(|arg| arg == "--import") {
            let paths: Vec<PathBuf> = args
                .iter()
                .skip(index + 1)
                .take_while(|arg| !arg.starts_with("--"))
                .map(PathBuf::from)
                .collect();
            if !paths.is_empty() {
                self.import_paths(paths, cx);
            }
        }

        self.apply_self_test_args(&args);
    }

    /// 解析端到端自检参数（`--self-test` / `--self-test-media` / `--self-test-export`）。
    fn apply_self_test_args(&mut self, args: &[String]) {
        let value = |flag: &str| -> Option<PathBuf> {
            args.iter()
                .position(|arg| arg == flag)
                .and_then(|index| args.get(index + 1))
                .map(PathBuf::from)
        };

        let Some(report) = value("--self-test") else {
            return;
        };
        self.self_test = Some(self_test::SelfTestConfig {
            report,
            media_dir: value("--self-test-media")
                .unwrap_or_else(|| std::env::temp_dir()),
            export: value("--self-test-export").unwrap_or_else(|| {
                std::env::temp_dir().join("frametale-self-test.mp4")
            }),
        });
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
                self.open_project_form(ProjectFormMode::Create, cx);
            }
            CommandId::OpenProject => {
                self.pick_and_open_project(cx);
                return;
            }
            CommandId::RecentProjects => {
                self.modal = Some(Modal::RecentProjects);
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
            CommandId::ExportVideo => {
                self.open_export(cx);
                return;
            }
            CommandId::Quit => {
                self.request_quit(cx);
                return;
            }
            CommandId::RecoverAutosave => {
                self.modal = Some(Modal::Recovery);
            }
            CommandId::Undo => {
                self.drag = TimelineDrag::None;
                if self.state.undo() {
                    self.show_toast(Toast::info("已撤销", "恢复到上一步状态"), cx);
                }
            }
            CommandId::Redo => {
                self.drag = TimelineDrag::None;
                if self.state.redo() {
                    self.show_toast(Toast::info("已重做", "已恢复下一步状态"), cx);
                }
            }
            CommandId::CopyClips => {
                let count = timeline_service::copy_selection(&mut self.state);
                if count > 0 {
                    self.show_toast(
                        Toast::info(
                            format!("已复制 {count} 个片段"),
                            "按 Ctrl V 粘贴到播放头位置",
                        ),
                        cx,
                    );
                }
            }
            CommandId::PasteClips => {
                let playhead = self.state.timeline.playhead_ms;
                self.state.begin_change();
                match timeline_service::paste(&mut self.state, playhead) {
                    Ok(count) => {
                        self.state.mark_dirty();
                        self.show_toast(
                            Toast::info(format!("已粘贴 {count} 个片段"), "粘贴结果已选中"),
                            cx,
                        );
                    }
                    Err(error) => {
                        self.state.discard_last_change();
                        self.show_toast(Toast::warning("粘贴失败", error), cx);
                    }
                }
            }
            CommandId::DuplicateClips => {
                self.state.begin_change();
                match timeline_service::duplicate_selection(&mut self.state) {
                    Ok(count) => {
                        self.state.mark_dirty();
                        self.show_toast(
                            Toast::info(format!("已复制 {count} 个片段"), "副本已紧接在原片段之后"),
                            cx,
                        );
                    }
                    Err(error) => {
                        self.state.discard_last_change();
                        self.show_toast(Toast::warning("复制失败", error), cx);
                    }
                }
            }
            CommandId::ConcatClips => {
                self.state.begin_change();
                match timeline_service::concat_selected(&mut self.state) {
                    Ok(count) => {
                        self.state.mark_dirty();
                        self.show_toast(
                            Toast::info(
                                format!("已拼接 {count} 个片段"),
                                "片段已按当前顺序首尾相接，入点与时长保持不变",
                            ),
                            cx,
                        );
                    }
                    Err(error) => {
                        self.state.discard_last_change();
                        self.show_toast(Toast::warning("无法拼接", error), cx);
                    }
                }
            }
            CommandId::SeparateAudio => {
                self.separate_selected_audio(cx);
            }
            CommandId::FocusSearch => {
                self.search
                    .update(cx, |field, cx| field.focus_and_select_all(window, cx));
            }
            CommandId::SplitClip => {
                self.split_at_playhead(cx);
            }
            CommandId::DeleteClip => {
                self.delete_selected_clips(cx);
            }
            CommandId::ProjectSettings => {
                self.open_project_form(ProjectFormMode::Edit, cx);
            }
            CommandId::ProjectInfo => {
                self.modal = Some(Modal::ProjectInfo);
            }
            CommandId::ZoomIn => self.state.timeline.zoom_in(),
            CommandId::ZoomOut => self.state.timeline.zoom_out(),
            CommandId::ZoomReset => self.state.timeline.zoom_reset(),
            CommandId::ToggleSnap => {
                self.state.timeline.snap_enabled = !self.state.timeline.snap_enabled;
                let enabled = self.state.timeline.snap_enabled;
                self.show_toast(
                    Toast::info(
                        if enabled { "已开启吸附" } else { "已关闭吸附" },
                        if enabled {
                            "拖动与裁剪会对齐到 10ms 网格"
                        } else {
                            "拖动与裁剪使用精确时间"
                        },
                    ),
                    cx,
                );
            }
            CommandId::TogglePlayback => {
                self.toggle_playback(window, cx);
                return;
            }
            CommandId::PreviousFrame => {
                self.step_frame(-1, cx);
                return;
            }
            CommandId::NextFrame => {
                self.step_frame(1, cx);
                return;
            }
            CommandId::AddVideoTrack => self.add_track(TrackKind::Video, cx),
            CommandId::AddAudioTrack => self.add_track(TrackKind::Audio, cx),
            CommandId::RemoveTrack => self.remove_selected_track(cx),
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

        // 这些命令可能改变播放头处的画面，需要刷新预览。
        if matches!(
            command,
            CommandId::Undo
                | CommandId::Redo
                | CommandId::PasteClips
                | CommandId::DuplicateClips
                | CommandId::ConcatClips
                | CommandId::SeparateAudio
                | CommandId::DeleteClip
                | CommandId::SplitClip
                | CommandId::AddVideoTrack
                | CommandId::AddAudioTrack
                | CommandId::RemoveTrack
        ) {
            self.ensure_preview_pump(cx);
        }

        cx.notify();
    }

    fn save_project(&mut self, cx: &mut Context<Self>) {
        self.start_save(None, false, cx);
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
                this.start_save(Some(path), false, cx);
            })
            .ok();
        })
        .detach();
    }

    /// 后台保存（序列化 + 写盘 + fsync 全部不占用 UI 线程）。
    ///
    /// `quit_after` 为真时，保存成功后立即退出应用（「保存并退出」）。
    fn start_save(&mut self, target: Option<PathBuf>, quit_after: bool, cx: &mut Context<Self>) {
        if self.state.saving {
            self.show_toast(Toast::info("正在保存", "上一次保存尚未完成"), cx);
            return;
        }

        let edit_seq = self.state.edit_seq;
        let (path, document, rename) = project_service::prepare_save(&self.state, target);
        self.state.saving = true;
        cx.notify();

        let executor = cx.background_executor().clone();
        let write_path = path.clone();

        cx.spawn(async move |this, cx| {
            let result = executor
                .spawn(async move {
                    crate::project::persistence::save(&document, &write_path)
                })
                .await;

            this.update(cx, |this, cx| {
                this.state.saving = false;
                match result {
                    Ok(()) => {
                        let saved = project_service::complete_save(
                            &mut this.state,
                            path,
                            rename,
                            edit_seq,
                        );
                        let display = saved.to_string_lossy().to_string();
                        if quit_after {
                            this.show_toast(Toast::info("已保存项目", display), cx);
                            this.quit_now(cx);
                        } else {
                            this.show_toast(Toast::info("已保存项目", display), cx);
                        }
                    }
                    Err(error) => {
                        this.show_toast(Toast::warning("保存失败", error), cx);
                        if quit_after {
                            this.modal = Some(Modal::ConfirmQuit);
                        }
                    }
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
                this.open_project_path(path, cx);
            })
            .ok();
        })
        .detach();
    }

    /// 后台读取项目并在完成后替换当前状态。
    fn open_project_path(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        if self.state.opening {
            self.show_toast(Toast::info("正在打开项目", "上一次打开尚未完成"), cx);
            return;
        }

        self.state.opening = true;
        let executor = cx.background_executor().clone();
        let read_path = path.clone();

        cx.spawn(async move |this, cx| {
            let loaded = executor
                .spawn(async move { project_service::load_for_open(read_path) })
                .await;

            this.update(cx, |this, cx| {
                this.state.opening = false;
                match loaded {
                    Ok(loaded) => this.finish_open(loaded, path, cx),
                    Err(error) => this.show_toast(Toast::warning("打开失败", error), cx),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// 打开成功后的统一处理：应用状态、刷新缩略图、如实提示问题。
    fn finish_open(
        &mut self,
        loaded: project_service::LoadedProject,
        path: PathBuf,
        cx: &mut Context<Self>,
    ) {
        let applied = project_service::apply_loaded(&mut self.state, loaded);
        self.schedule_thumbnails(cx);
        self.reset_preview(cx);
        self.announce_open(path, applied, cx);
    }

    /// 打开项目后用一条提示如实说明结果（备份恢复 / 素材缺失 / 自动修复 / 正常）。
    fn announce_open(
        &mut self,
        path: PathBuf,
        applied: project_service::AppliedProject,
        cx: &mut Context<Self>,
    ) {
        let display = path.to_string_lossy().to_string();
        if let Some(warning) = applied.warning {
            self.show_toast(Toast::warning("已从备份恢复项目", warning), cx);
            return;
        }
        if applied.missing > 0 {
            self.show_toast(
                Toast::warning(
                    "项目已打开，但有素材缺失",
                    format!(
                        "{} 个素材的源文件找不到，缺失片段在时间线上以橙色标记；请把文件放回原位置后重新打开项目",
                        applied.missing
                    ),
                ),
                cx,
            );
            return;
        }
        if !applied.repairs.is_empty() {
            let detail = if applied.repairs.len() == 1 {
                applied.repairs[0].clone()
            } else {
                format!(
                    "{} 处结构问题已自动修复，首个：{}",
                    applied.repairs.len(),
                    applied.repairs[0]
                )
            };
            self.show_toast(Toast::warning("项目已打开（自动修复）", detail), cx);
            return;
        }
        self.show_toast(Toast::info("已打开项目", display), cx);
    }

    /// 退出应用前清理会话标记，避免下次启动误判为崩溃。
    fn quit_now(&mut self, cx: &mut Context<Self>) {
        crate::services::autosave::clear_session_marker();
        cx.quit();
    }

    /// 请求退出：有未保存修改时先确认。
    pub fn request_quit(&mut self, cx: &mut Context<Self>) {
        if self.state.dirty {
            self.modal = Some(Modal::ConfirmQuit);
            cx.notify();
            return;
        }
        self.quit_now(cx);
    }

    /// 「保存并退出」：关闭模态后开始保存，成功后自动退出。
    pub fn confirm_quit_save(&mut self, cx: &mut Context<Self>) {
        self.modal = None;
        self.start_save(None, true, cx);
    }

    /// 「不保存退出」：丢弃未保存内容并退出。
    pub fn confirm_quit_discard(&mut self, cx: &mut Context<Self>) {
        self.modal = None;
        self.quit_now(cx);
    }

    /// 启动时的会话与恢复检查：后台扫描自动保存目录，不开阻塞 UI。
    fn start_session(&mut self, cx: &mut Context<Self>) {        let crashed = crate::services::autosave::previous_session_crashed();
        self.state.crashed_last_run = crashed;
        crate::services::autosave::mark_session_start();

        let executor = cx.background_executor().clone();
        cx.spawn(async move |this, cx| {
            let entries = executor
                .spawn(async move {
                    let mut entries = crate::services::autosave::scan();
                    crate::services::autosave::purge_stale(&entries);
                    entries.retain(|entry| entry.document_path.is_file());
                    entries
                })
                .await;

            this.update(cx, |this, cx| {
                this.state.recovery = entries;
                if this.state.crashed_last_run && !this.state.recovery.is_empty() {
                    this.modal = Some(Modal::Recovery);
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// 恢复一份自动保存：后台读取，成功后作为「未保存的项目」载入。
    pub fn restore_autosave(
        &mut self,
        entry: crate::services::autosave::AutosaveEntry,
        cx: &mut Context<Self>,
    ) {
        let executor = cx.background_executor().clone();
        let read = entry.clone();

        cx.spawn(async move |this, cx| {
            let loaded = executor
                .spawn(async move { crate::services::autosave::load(&read) })
                .await;

            this.update(cx, |this, cx| {
                match loaded {
                    Ok(document) => {
                        this.state.project = document.project;
                        this.state.project.path = entry.project_path.clone();
                        this.state.media = document.media;
                        this.state.timeline = document.timeline;
                        this.state.selection = Selection::None;
                        this.state.playing = false;
                        // 恢复出来的内容还没写回项目文件，必须保持「未保存」。
                        this.state.dirty = true;
                        this.state.edit_seq += 1;
                        this.state.last_saved_at_ms = None;
                        this.state.history.clear();
                        this.state.export = crate::core::state::ExportState::default();
                        crate::services::media_service::restore_thumbnails(
                            &mut this.state.media.assets,
                        );
                        let missing = crate::services::media_service::refresh_missing(
                            &mut this.state.media,
                        );

                        this.modal = None;
                        this.state.recovery.retain(|item| {
                            item.project_id != entry.project_id
                        });
                        this.schedule_thumbnails(cx);
                        this.reset_preview(cx);

                        let title = "已恢复自动保存";
                        let mut detail = format!(
                            "恢复自 {}的自动保存，请另存为正式项目",
                            crate::utils::clock::format_relative_time(entry.saved_at_ms)
                        );
                        if missing > 0 {
                            detail = format!("{detail}；其中 {missing} 个素材源文件缺失");
                        }
                        this.show_toast(Toast::warning(title, detail), cx);
                    }
                    Err(error) => {
                        this.show_toast(Toast::warning("恢复失败", error), cx);
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// 丢弃一份自动保存。
    pub fn discard_autosave(
        &mut self,
        entry: crate::services::autosave::AutosaveEntry,
        cx: &mut Context<Self>,
    ) {
        crate::services::autosave::discard(entry.project_id);
        self.state
            .recovery
            .retain(|item| item.project_id != entry.project_id);
        if self.state.recovery.is_empty() {
            self.modal = None;
        }
        self.show_toast(Toast::info("已丢弃自动保存", entry.project_name), cx);
    }

    /// 自动保存泵：每 5 秒检查一次，满足条件才真正写盘。
    fn ensure_autosave_pump(&mut self, cx: &mut Context<Self>) {
        if self.autosave_pump {
            return;
        }
        self.autosave_pump = true;

        cx.spawn(async move |this, cx| loop {
            cx.background_executor().timer(Duration::from_secs(5)).await;
            let keep_going = this
                .update(cx, |this, cx| this.autosave_tick(cx))
                .unwrap_or(false);
            if !keep_going {
                this.update(cx, |this, _cx| this.autosave_pump = false).ok();
                break;
            }
        })
        .detach();
    }

    /// 自动保存判定：有未保存修改、内容已停止变化、距上次自动保存足够久。
    fn autosave_tick(&mut self, cx: &mut Context<Self>) -> bool {
        use crate::services::autosave;

        if !self.state.dirty || self.state.saving || self.state.autosave_inflight {
            return true;
        }
        // 空项目（既没有素材也没有片段）没有保存价值。
        if self.state.media.assets.is_empty() && self.state.timeline.content_duration_ms() == 0 {
            return true;
        }

        let now = crate::utils::clock::now_ms();
        if now.saturating_sub(self.state.project.modified_at_ms) < autosave::AUTOSAVE_QUIET_MS {
            return true;
        }
        if let Some(last) = self.state.autosaved_at_ms {
            if now.saturating_sub(last) < autosave::AUTOSAVE_INTERVAL_MS {
                return true;
            }
        }

        let document = crate::project::persistence::build_document(
            &self.state.project,
            &self.state.media,
            &self.state.timeline,
        );

        self.state.autosave_inflight = true;
        let executor = cx.background_executor().clone();

        cx.spawn(async move |this, cx| {
            let result = executor
                .spawn(async move { autosave::write_document(&document) })
                .await;

            this.update(cx, |this, cx| {
                this.state.autosave_inflight = false;
                match result {
                    Ok(entry) => {
                        this.state.autosaved_at_ms = Some(entry.saved_at_ms);
                        this.state.autosave_error = None;
                        this.state.crashed_last_run = false;
                        tracing::debug!(path = %entry.document_path.display(), "已自动保存");
                    }
                    Err(error) => {
                        this.state.autosave_error = Some(error.clone());
                        tracing::warn!(%error, "自动保存失败");
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();

        true
    }

    // ------------------------------------------------------------------
    // 项目表单（新建 / 设置）
    // ------------------------------------------------------------------

    fn open_project_form(&mut self, mode: ProjectFormMode, cx: &mut Context<Self>) {
        self.form.width = self.state.project.settings.width;
        self.form.height = self.state.project.settings.height;
        self.form.fps = self.state.project.settings.fps;

        let name = self.state.project.name.clone();
        self.form
            .name
            .update(cx, |field, cx| field.set_text(name, cx));

        self.modal = Some(match mode {
            ProjectFormMode::Create => Modal::NewProject,
            ProjectFormMode::Edit => Modal::ProjectSettings,
        });
        cx.notify();
    }

    /// 选择分辨率预设。
    pub fn set_project_resolution(&mut self, width: u32, height: u32, cx: &mut Context<Self>) {
        self.form.width = width;
        self.form.height = height;
        cx.notify();
    }

    /// 选择帧率预设。
    pub fn set_project_fps(&mut self, fps: f64, cx: &mut Context<Self>) {
        self.form.fps = fps;
        cx.notify();
    }

    /// 提交项目表单。
    pub fn submit_project_form(&mut self, mode: ProjectFormMode, cx: &mut Context<Self>) {
        let name = self.form.name.read(cx).text().to_string();
        let settings = ProjectSettings {
            width: self.form.width,
            height: self.form.height,
            fps: self.form.fps,
            sample_rate: self.state.project.settings.sample_rate,
            channels: self.state.project.settings.channels,
        };

        match mode {
            ProjectFormMode::Create => {
                if let Err(error) = project_service::validate_settings(
                    settings.width,
                    settings.height,
                    settings.fps,
                ) {
                    self.show_toast(Toast::warning("无法新建项目", error), cx);
                    return;
                }

                project_service::new_project_with(&mut self.state, &name, settings);
                self.modal = None;
                self.form.width = self.state.project.settings.width;
                self.form.height = self.state.project.settings.height;
                self.form.fps = self.state.project.settings.fps;
                self.reset_preview(cx);
                self.show_toast(
                    Toast::info(
                        "已新建项目",
                        format!(
                            "{} · {} × {} · {:.0} fps",
                            self.state.project.name,
                            self.state.project.settings.width,
                            self.state.project.settings.height,
                            self.state.project.settings.fps
                        ),
                    ),
                    cx,
                );
            }
            ProjectFormMode::Edit => {
                match project_service::apply_settings(&mut self.state, &name, settings) {
                    Ok(()) => {
                        self.modal = None;
                        // 帧率 / 分辨率变化会改变帧网格与输出尺寸，重新取帧。
                        self.reset_preview(cx);
                        self.show_toast(
                            Toast::info(
                                "已更新项目设置",
                                format!(
                                    "{} · {} × {} · {:.0} fps",
                                    self.state.project.name,
                                    self.state.project.settings.width,
                                    self.state.project.settings.height,
                                    self.state.project.settings.fps
                                ),
                            ),
                            cx,
                        );
                    }
                    Err(error) => self.show_toast(Toast::warning("设置未生效", error), cx),
                }
            }
        }

        cx.notify();
    }

    /// 从最近打开列表中打开项目。
    pub fn open_recent_project(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        self.modal = None;
        self.open_project_path(path, cx);
    }

    // ------------------------------------------------------------------
    // 媒体导入
    // ------------------------------------------------------------------

    fn start_import(&mut self, cx: &mut Context<Self>) {
        let executor = cx.background_executor().clone();

        cx.spawn(async move |this, cx| {
            let paths = executor
                .spawn(async move { media_service::pick_files_async().await })
                .await;

            if paths.is_empty() {
                return;
            }

            this.update(cx, |this, cx| {
                this.import_paths(paths, cx);
            })
            .ok();
        })
        .detach();
    }

    /// 在后台导入一批路径（探测 + 去重 + 缓存）。
    fn import_paths(&mut self, paths: Vec<PathBuf>, cx: &mut Context<Self>) {
        let ffprobe = self.state.ffprobe.clone();
        let cache = self.state.probe_cache.clone();
        let existing = self.state.media.source_keys();
        let executor = cx.background_executor().clone();

        self.state.import_total = paths.len();
        self.state.importing = paths.len();
        cx.notify();

        cx.spawn(async move |this, cx| {
            let outcome = executor
                .spawn(async move {
                    media_service::import_paths_async(paths, ffprobe, cache, existing).await
                })
                .await;

            this.update(cx, |this, cx| {
                this.state.importing = 0;
                this.state.import_total = 0;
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
            let title = if imported > 0 {
                "部分文件未导入"
            } else {
                "导入失败"
            };
            self.show_toast(Toast::warning(title, detail), cx);
        } else if imported > 0 {
            let mut detail = "可在媒体库中查看与搜索".to_string();
            if !outcome.duplicates.is_empty() {
                detail = format!("{}；{} 个重复文件已跳过", detail, outcome.duplicates.len());
            }
            if outcome.cache_hits > 0 {
                detail = format!("{detail}；{} 项元数据来自缓存", outcome.cache_hits);
            }
            self.show_toast(Toast::info(format!("已导入 {imported} 个素材"), detail), cx);
        } else if !outcome.duplicates.is_empty() {
            self.show_toast(
                Toast::warning(
                    "未导入新素材",
                    format!("{} 个文件已在媒体库中", outcome.duplicates.len()),
                ),
                cx,
            );
        } else {
            self.show_toast(Toast::warning("未导入任何文件", "已取消选择"), cx);
        }

        if imported > 0 {
            self.schedule_thumbnails(cx);
        }

        cx.notify();
    }

    // ------------------------------------------------------------------
    // 缩略图
    // ------------------------------------------------------------------

    /// 为缺少缩略图的素材安排后台生成任务。
    fn schedule_thumbnails(&mut self, cx: &mut Context<Self>) {
        let jobs = media_service::plan_thumbnails(&self.state.media.assets);
        if jobs.is_empty() {
            return;
        }

        self.state.thumbnail_pending = jobs.len();
        let ffmpeg = self.state.ffmpeg.clone();

        cx.spawn(async move |this, cx| {
            let updates = media_service::generate_thumbnails_async(jobs, ffmpeg).await;
            this.update(cx, |this, cx| this.apply_thumbnails(updates, cx))
                .ok();
        })
        .detach();

        cx.notify();
    }

    fn apply_thumbnails(&mut self, updates: Vec<ThumbnailUpdate>, cx: &mut Context<Self>) {
        let mut applied = 0;
        for update in &updates {
            if let Some(error) = &update.error {
                tracing::debug!(error = %error, "缩略图生成失败");
                continue;
            }

            let Some(asset) = self
                .state
                .media
                .assets
                .iter_mut()
                .find(|asset| asset.id == update.asset_id)
            else {
                continue;
            };
            if let Some(thumbnail) = update.thumbnail.clone() {
                asset.thumbnail = Some(thumbnail);
                applied += 1;
            }
        }

        self.state.thumbnail_pending = self.state.thumbnail_pending.saturating_sub(updates.len());

        if applied > 0 {
            tracing::info!(applied, "缩略图生成完成");
        }
        // 即使全部失败也要重绘：待处理计数与状态栏需要更新
        cx.notify();
    }

    /// 删除所有选中的、且所在轨道未锁定的片段。
    fn delete_selected_clips(&mut self, cx: &mut Context<Self>) {
        let refs: Vec<ClipRef> = self
            .state
            .selection
            .clip_refs()
            .iter()
            .copied()
            .filter(|clip_ref| {
                self.state
                    .timeline
                    .track(clip_ref.track_id)
                    .map(|track| !track.locked && track.clip(clip_ref.clip_id).is_some())
                    .unwrap_or(false)
            })
            .collect();

        if refs.is_empty() {
            self.show_toast(
                Toast::warning("没有可删除的片段", "选中的片段可能位于锁定轨道上"),
                cx,
            );
            return;
        }

        self.state.begin_change();
        let removed = timeline_service::delete_clips(&mut self.state, &refs);
        if removed == 0 {
            self.state.discard_last_change();
            self.show_toast(Toast::warning("未删除任何片段", "片段可能已不存在"), cx);
            return;
        }

        self.state.selection = Selection::None;
        self.state.mark_dirty();
        self.show_toast(
            Toast::info(format!("已删除 {removed} 个片段"), "可撤销"),
            cx,
        );
        cx.notify();
    }

    /// 在播放头处分割片段。
    fn split_at_playhead(&mut self, cx: &mut Context<Self>) {
        if timeline_service::split_targets(&self.state).is_empty() {
            self.show_toast(
                Toast::warning("无法分割", "请把播放头放在片段内部，或先选中要分割的片段"),
                cx,
            );
            return;
        }

        self.state.begin_change();
        let count = timeline_service::split_at_playhead(&mut self.state);
        if count == 0 {
            self.state.discard_last_change();
            self.show_toast(Toast::warning("未分割任何片段", "播放头太靠近片段边缘"), cx);
            return;
        }

        self.state.mark_dirty();
        self.show_toast(
            Toast::info(format!("已分割 {count} 个片段"), "分割点位于播放头"),
            cx,
        );
        cx.notify();
    }

    /// 新增一条轨道。
    fn add_track(&mut self, kind: TrackKind, cx: &mut Context<Self>) {
        self.state.begin_change();
        let track_id = timeline_service::add_track(&mut self.state, kind);
        let visible = self.lanes_visible_height();
        self.state.timeline.clamp_scroll_y(visible);
        let name = self
            .state
            .timeline
            .track(track_id)
            .map(|track| track.name.clone())
            .unwrap_or_default();
        self.state.mark_dirty();
        self.show_toast(
            Toast::info(format!("已添加轨道 {name}"), "可在轨道头调整静音与锁定"),
            cx,
        );
        cx.notify();
    }

    /// 删除当前选中的轨道。
    fn remove_selected_track(&mut self, cx: &mut Context<Self>) {
        let Selection::Track(track_id) = self.state.selection.clone() else {
            return;
        };
        self.state.begin_change();
        match timeline_service::remove_track(&mut self.state, track_id) {
            Ok(()) => {
                let visible = self.lanes_visible_height();
                self.state.timeline.clamp_scroll_y(visible);
                self.state.mark_dirty();
                self.show_toast(
                    Toast::info("已删除轨道", "轨道上的片段一并移除，可撤销"),
                    cx,
                );
            }
            Err(error) => {
                self.state.discard_last_change();
                self.show_toast(Toast::warning("删除轨道失败", error), cx);
            }
        }
        cx.notify();
    }

    // ------------------------------------------------------------------
    // 导出
    // ------------------------------------------------------------------

    /// 打开导出面板（正在导出时显示进度，已有结果时显示校验结果）。
    fn open_export(&mut self, cx: &mut Context<Self>) {
        let fresh = !self.state.export.is_running()
            && self.state.export.report.is_none()
            && self.state.export.error.is_none()
            && !self.state.export.is_finished();
        if fresh {
            // 首次打开：用当前项目参数初始化一次；输出路径若已选择则保留。
            self.state.export.settings = ExportSettings::for_project(&self.state.project.settings);
            if self.state.export.output.is_none() {
                self.state.export.output =
                    Some(export_service::default_output_path(&self.state.project));
            }
            self.state.export.overwrite_armed = false;
            self.state.export.progress = ExportProgress {
                stage: ExportStage::Preparing,
                total_ms: self.state.timeline.content_duration_ms(),
                ..Default::default()
            };
        }
        self.modal = Some(Modal::Export);
        self.ensure_encoder_detection(cx);
        self.ensure_export_summary(cx);
        cx.notify();
    }

    /// 后台生成导出面板的时间线摘要（编辑过就重新计算）。
    fn ensure_export_summary(&mut self, cx: &mut Context<Self>) {
        if self.state.export.summary_pending {
            return;
        }
        let edit_seq = self.state.edit_seq;
        if let Some(summary) = &self.state.export.summary {
            if summary.edit_seq == edit_seq {
                return;
            }
        }

        self.state.export.summary_pending = true;
        let settings = self.state.project.settings.clone();
        let media = self.state.media.clone();
        let timeline = self.state.timeline.clone();
        let executor = cx.background_executor().clone();

        cx.spawn(async move |this, cx| {
            let summary = executor
                .spawn(async move {
                    export_service::summarize(&settings, &media, &timeline, edit_seq)
                })
                .await;
            this.update(cx, |this, cx| {
                this.state.export.summary_pending = false;
                this.state.export.summary = Some(summary);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// 后台检测可用编码器（真实编码验证，结果会缓存）。
    fn ensure_encoder_detection(&mut self, cx: &mut Context<Self>) {
        if self.state.export.probes.is_some() || self.state.export.probing {
            return;
        }
        if self.state.ffmpeg.is_none() {
            return;
        }

        self.state.export.probing = true;
        let ffmpeg = self.state.ffmpeg.clone();
        let executor = cx.background_executor().clone();

        cx.spawn(async move |this, cx| {
            let result = executor
                .spawn(async move { export_service::detect_encoders(ffmpeg) })
                .await;
            this.update(cx, |this, cx| {
                this.state.export.probing = false;
                match result {
                    Ok(probes) => this.state.export.probes = Some(probes),
                    Err(error) => this.state.export.error = Some(error),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();

        cx.notify();
    }

    /// 选择导出分辨率档位（短边像素）。
    pub fn set_export_resolution(&mut self, short_edge: u32, cx: &mut Context<Self>) {
        self.state.export.settings.apply_short_edge(short_edge);
        cx.notify();
    }

    /// 选择导出帧率。
    pub fn set_export_fps(&mut self, fps: f64, cx: &mut Context<Self>) {
        self.state.export.settings.fps = fps;
        cx.notify();
    }

    /// 选择视频码率。
    pub fn set_export_bitrate(&mut self, kbps: u32, cx: &mut Context<Self>) {
        self.state.export.settings.bitrate_kbps = kbps;
        cx.notify();
    }

    /// 设置输出路径（自动补 `.mp4`），并重置覆盖确认。
    pub fn set_export_output(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        self.state.export.output = Some(export_service::ensure_mp4_extension(path));
        self.state.export.overwrite_armed = false;
        self.state.export.error = None;
        cx.notify();
    }

    /// 弹出系统保存对话框选择输出位置。
    pub fn pick_export_output(&mut self, cx: &mut Context<Self>) {
        let current = self
            .state
            .export
            .output
            .clone()
            .unwrap_or_else(|| export_service::default_output_path(&self.state.project));
        let default_name = current
            .file_stem()
            .map(|stem| stem.to_string_lossy().to_string())
            .unwrap_or_else(|| export_service::sanitize_file_name(&self.state.project.name));
        let start_dir = current
            .parent()
            .map(|parent| parent.to_path_buf())
            .unwrap_or_else(crate::project::persistence::default_project_dir);
        let executor = cx.background_executor().clone();

        cx.spawn(async move |this, cx| {
            let picked = executor
                .spawn(async move { export_service::pick_output_path(&default_name, &start_dir) })
                .await;
            let Some(path) = picked else {
                return;
            };
            this.update(cx, |this, cx| this.set_export_output(path, cx))
                .ok();
        })
        .detach();
    }

    /// 开始导出。
    ///
    /// 输出文件已存在时，第一次点击只做覆盖确认，不会启动任务。
    pub fn start_export(&mut self, cx: &mut Context<Self>) {
        if self.state.export.is_running() {
            return;
        }
        let Some(ffmpeg) = self.state.ffmpeg.clone() else {
            self.show_toast(
                Toast::warning("无法导出", "未检测到 ffmpeg，请先安装或在设置中指定路径"),
                cx,
            );
            return;
        };
        let Some(output) = self.state.export.output.clone() else {
            self.state.export.error = Some("请先选择输出位置".to_string());
            cx.notify();
            return;
        };
        let output = export_service::ensure_mp4_extension(output);
        self.state.export.output = Some(output.clone());

        if output.exists() && !self.state.export.overwrite_armed {
            self.state.export.overwrite_armed = true;
            self.state.export.error = Some(format!(
                "文件已存在：{}；再次点击「开始导出」将覆盖该文件",
                output.to_string_lossy()
            ));
            cx.notify();
            return;
        }

        let settings = self.state.export.settings.clone();
        if let Err(error) = settings.validate() {
            self.state.export.error = Some(error.clone());
            self.show_toast(Toast::warning("导出参数无效", error), cx);
            cx.notify();
            return;
        }

        // 渲染计划的构建成本随片段数增长（1 万片段约 0.4 秒），放到后台执行，
        // 期间面板显示「准备中」，UI 线程不阻塞。
        let ffprobe = self.state.ffprobe.clone();
        let probes = self.state.export.probes.clone().unwrap_or_default();
        let project_settings = self.state.project.settings.clone();
        let media = self.state.media.clone();
        let timeline = self.state.timeline.clone();
        let allow_overwrite = self.state.export.overwrite_armed;
        let executor = cx.background_executor().clone();

        self.state.export.error = None;
        self.state.export.progress.stage = ExportStage::Preparing;
        self.state.export.progress.total_ms = self.state.timeline.content_duration_ms();
        self.state.export.progress.message = "正在分析时间线…".to_string();
        cx.notify();

        cx.spawn(async move |this, cx| {
            let result = executor
                .spawn(async move {
                    let plan = render_plan::build(&project_settings, &media, &timeline)
                        .map_err(|error| (ExportStage::Preparing, error))?;
                    job::start(
                        ffmpeg,
                        ffprobe,
                        ExportRequest {
                            plan,
                            settings,
                            output,
                            allow_overwrite,
                            probes,
                        },
                    )
                    .map_err(|error| (ExportStage::Preparing, error))
                })
                .await;

            this.update(cx, |this, cx| {
                match result {
                    Ok(job) => {
                        this.state.export.job = Some(job);
                        this.ensure_export_pump(cx);
                    }
                    Err((stage, error)) => {
                        this.state.export.progress.stage = stage;
                        this.state.export.error = Some(error.clone());
                        this.show_toast(Toast::warning("无法导出", error), cx);
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// 取消正在运行的导出。
    pub fn cancel_export(&mut self, cx: &mut Context<Self>) {
        if let Some(job) = self.state.export.job.as_ref() {
            job.cancel();
            self.state.export.progress.message = "正在取消…".to_string();
            cx.notify();
        }
    }

    /// 把面板恢复到设置状态，准备下一次导出。
    pub fn reset_export_panel(&mut self, cx: &mut Context<Self>) {
        if self.state.export.is_running() {
            return;
        }
        self.state.export.progress = ExportProgress {
            stage: ExportStage::Preparing,
            total_ms: self.state.timeline.content_duration_ms(),
            ..Default::default()
        };
        self.state.export.report = None;
        self.state.export.error = None;
        self.state.export.overwrite_armed = false;
        self.ensure_export_summary(cx);
        cx.notify();
    }

    fn ensure_export_pump(&mut self, cx: &mut Context<Self>) {
        if self.export_pump {
            return;
        }
        self.export_pump = true;

        cx.spawn(async move |this, cx| loop {
            cx.background_executor()
                .timer(Duration::from_millis(100))
                .await;

            let keep_going = this
                .update(cx, |this, cx| this.export_tick(cx))
                .unwrap_or(false);
            if !keep_going {
                this.update(cx, |this, _cx| this.export_pump = false).ok();
                break;
            }
        })
        .detach();
    }

    /// 消费导出事件；返回 `true` 表示任务仍在进行。
    fn export_tick(&mut self, cx: &mut Context<Self>) -> bool {
        let mut notices: Vec<Toast> = Vec::new();
        let mut finished = false;
        let mut events = Vec::new();

        let thread_finished = if let Some(job) = self.state.export.job.as_ref() {
            while let Some(event) = job.try_recv() {
                events.push(event);
            }
            let thread_finished = job.is_finished();
            if thread_finished {
                // 线程已经退出，它发出的事件此刻一定已经在通道里；
                // 再取一次，避免把「刚发完终止事件」误判为异常。
                while let Some(event) = job.try_recv() {
                    events.push(event);
                }
            }
            thread_finished
        } else {
            true
        };

        for event in events {
            if self.apply_export_event(event, &mut notices) {
                finished = true;
            }
        }

        if !finished && thread_finished {
            let error = "导出线程意外结束，未收到结果".to_string();
            self.state.export.progress.stage = ExportStage::Failed;
            self.state.export.error = Some(error.clone());
            notices.push(Toast::warning("导出失败", error));
            finished = true;
        }

        if finished {
            self.state.export.job = None;
        }

        for toast in notices {
            self.show_toast(toast, cx);
        }
        cx.notify();
        !finished
    }

    /// 应用单个导出事件；返回 `true` 表示任务结束。
    fn apply_export_event(&mut self, event: ExportEvent, notices: &mut Vec<Toast>) -> bool {
        match event {
            ExportEvent::Started { encoder, note } => {
                self.state.export.progress.stage = ExportStage::Encoding;
                self.state.export.progress.encoder = Some(encoder);
                self.state.export.progress.message =
                    note.unwrap_or_else(|| format!("使用 {} 编码", encoder.label()));
                false
            }
            ExportEvent::Progress(progress) => {
                self.state.export.progress = progress;
                false
            }
            ExportEvent::Verifying => {
                self.state.export.progress.stage = ExportStage::Verifying;
                self.state.export.progress.processed_ms = self.state.export.progress.total_ms;
                self.state.export.progress.message =
                    "编码完成，正在用 FFprobe 校验输出".to_string();
                false
            }
            ExportEvent::Finished(report) => {
                let verified_ok = report.ok();
                let verified = report.verify.verified;
                let failures = report.verify.failure_count();
                let encoder = report.encoder;
                let fallback = report.used_fallback;
                let output = report.output.to_string_lossy().to_string();
                let report = *report;

                self.state.export.progress.stage = ExportStage::Completed;
                self.state.export.progress.processed_ms = self.state.export.progress.total_ms;
                self.state.export.progress.message = if !verified {
                    "导出完成；未检测到 ffprobe，未能校验".to_string()
                } else if verified_ok {
                    "导出完成，已通过 FFprobe 校验".to_string()
                } else {
                    format!("导出完成，但 {failures} 项校验未通过")
                };
                self.state.export.report = Some(report);

                let detail = format!(
                    "{} · {output}{}",
                    encoder.label(),
                    if fallback {
                        " · 已回退软件编码"
                    } else {
                        ""
                    }
                );
                notices.push(if verified_ok {
                    Toast::info("导出完成", detail)
                } else if !verified {
                    Toast::warning("导出完成（未校验）", detail)
                } else {
                    Toast::warning("导出完成但校验未通过", detail)
                });
                true
            }
            ExportEvent::Failed { stage, error } => {
                self.state.export.progress.stage = stage;
                self.state.export.error = Some(error.clone());
                self.state.export.progress.message = error.clone();
                notices.push(Toast::warning("导出失败", error));
                true
            }
            ExportEvent::Cancelled => {
                self.state.export.progress.stage = ExportStage::Cancelled;
                self.state.export.progress.message = "已取消导出，临时文件已清理".to_string();
                notices.push(Toast::warning(
                    "已取消导出",
                    "未完成的临时文件已清理，原输出文件未受影响",
                ));
                true
            }
        }
    }

    // ------------------------------------------------------------------
    // 音量与音视频分离
    // ------------------------------------------------------------------

    /// 调整选中片段的音量（步长见调用方）。
    pub fn adjust_clip_volume(&mut self, delta: f32, cx: &mut Context<Self>) {
        let Some(clip_ref) = self.state.selection.clip_refs().first().copied() else {
            return;
        };
        let Some(current) = self
            .state
            .timeline
            .clip(clip_ref.track_id, clip_ref.clip_id)
            .map(|clip| clip.volume)
        else {
            return;
        };
        let next = (current + delta).clamp(
            crate::timeline::model::MIN_CLIP_VOLUME,
            crate::timeline::model::MAX_CLIP_VOLUME,
        );
        self.apply_selection_volume(clip_ref, next, cx);
    }

    /// 恢复选中片段的原始音量。
    pub fn reset_clip_volume(&mut self, cx: &mut Context<Self>) {
        let Some(clip_ref) = self.state.selection.clip_refs().first().copied() else {
            return;
        };
        self.apply_selection_volume(clip_ref, crate::timeline::model::DEFAULT_CLIP_VOLUME, cx);
    }

    fn apply_selection_volume(&mut self, clip_ref: ClipRef, volume: f32, cx: &mut Context<Self>) {
        self.state.begin_change();
        match timeline_service::set_clip_volume(&mut self.state, clip_ref, volume) {
            Ok(_) => {
                self.state.mark_dirty();
            }
            Err(error) => {
                self.state.discard_last_change();
                self.show_toast(Toast::warning("无法调整音量", error), cx);
            }
        }
        cx.notify();
    }

    /// 把选中视频片段的音频分离到音频轨道。
    pub fn separate_selected_audio(&mut self, cx: &mut Context<Self>) {
        let refs = self.state.selection.clip_refs().to_vec();
        if refs.is_empty() {
            self.show_toast(Toast::warning("无法分离音频", "请先选择视频片段"), cx);
            return;
        }

        self.state.begin_change();
        match timeline_service::separate_audio(&mut self.state, &refs) {
            Ok(count) => {
                self.state.mark_dirty();
                self.show_toast(
                    Toast::info(
                        format!("已分离 {count} 段音频"),
                        "原片段保留画面，声音已移到音频轨道，可单独调节音量",
                    ),
                    cx,
                );
            }
            Err(error) => {
                self.state.discard_last_change();
                self.show_toast(Toast::warning("无法分离音频", error), cx);
            }
        }
        self.ensure_preview_pump(cx);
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

    /// 双击素材：直接放到播放头所在的兼容轨道。
    pub fn quick_add_asset(&mut self, asset_id: Uuid, cx: &mut Context<Self>) {
        let Some(asset) = self.state.media.find(asset_id).cloned() else {
            return;
        };
        let track_id = self
            .state
            .timeline
            .tracks
            .iter()
            .find(|track| !track.locked && track.accepts(asset.kind))
            .map(|track| track.id);
        let Some(track_id) = track_id else {
            self.show_toast(
                Toast::warning("没有可用轨道", "请先添加对应类型的轨道并解除锁定"),
                cx,
            );
            return;
        };

        let start = self.state.timeline.playhead_ms;
        if let Err(error) = timeline_service::validate_add_asset(&self.state, asset_id, track_id) {
            self.show_toast(Toast::warning("无法加入时间线", error), cx);
            return;
        }

        self.state.begin_change();
        match timeline_service::add_asset_clip(&mut self.state, asset_id, track_id, start) {
            Ok(clip_ref) => {
                self.state.selection = Selection::Clips(vec![clip_ref]);
                self.state.mark_dirty();
                self.show_toast(Toast::info("素材已加入时间线", "已放置在播放头位置"), cx);
            }
            Err(error) => {
                self.state.discard_last_change();
                self.show_toast(Toast::warning("加入失败", error), cx);
            }
        }
        cx.notify();
    }

    /// 按修饰键更新片段选择：Shift 追加，Ctrl 切换，都不按时替换。
    fn update_clip_selection(&mut self, clip_ref: ClipRef, modifiers: gpui::Modifiers) {
        let mut refs = self.state.selection.clip_refs().to_vec();
        if modifiers.shift {
            if !refs.contains(&clip_ref) {
                refs.push(clip_ref);
            }
        } else if modifiers.control {
            if let Some(index) = refs.iter().position(|item| *item == clip_ref) {
                refs.remove(index);
            } else {
                refs.push(clip_ref);
            }
        } else if !refs.contains(&clip_ref) {
            refs = vec![clip_ref];
        }

        self.state.selection = if refs.is_empty() {
            Selection::None
        } else {
            Selection::Clips(refs)
        };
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

    /// 设置时间线缩放（保持当前滚动锚点）。
    pub fn set_timeline_zoom(&mut self, pps: f32, cx: &mut Context<Self>) {
        let width = self.timeline_width();
        let scroll_px = self.state.timeline.scroll_px();
        self.state.timeline.pixels_per_second = pps.clamp(
            crate::timeline::model::MIN_PPS,
            crate::timeline::model::MAX_PPS,
        );
        if width > 0.0 {
            self.state.timeline.set_scroll_px(scroll_px, width);
        }
        cx.notify();
    }

    /// 逐帧前进 / 后退（按项目帧率对齐到帧网格）。
    ///
    /// 直接加减毫秒会累积误差，因此先换算成帧序号再回到时间。
    pub fn step_frame(&mut self, direction: i32, cx: &mut Context<Self>) {
        self.state.playing = false;
        self.state.play_token += 1;
        let fps = decoder::fps_milli(self.state.project.settings.fps);
        let next = decoder::step_playhead(self.state.timeline.playhead_ms, direction, fps);
        self.state.timeline.set_playhead_ms(next);
        self.ensure_preview_pump(cx);
        cx.notify();
    }

    // ------------------------------------------------------------------
    // 预览解码与播放
    // ------------------------------------------------------------------

    /// 重置预览：切换项目 / 修改项目参数后取消当前解码会话并清空画面。
    fn reset_preview(&mut self, cx: &mut Context<Self>) {
        self.state.playing = false;
        self.state.play_token += 1;
        self.state.decoder.clear();
        self.state.preview = PreviewState::default();
        self.preview_requested_key = None;
        self.preview_retries = 0;
        self.ensure_preview_pump(cx);
        cx.notify();
    }

    /// 确保预览泵在运行：播放中持续推进播放头，暂停时等待解码结果。
    fn ensure_preview_pump(&mut self, cx: &mut Context<Self>) {
        if self.preview_pump {
            return;
        }
        self.preview_pump = true;
        if self.state.playing {
            self.last_tick = Some(Instant::now());
        }

        cx.spawn(async move |this, cx| loop {
            cx.background_executor()
                .timer(Duration::from_millis(16))
                .await;

            let keep_going = this
                .update(cx, |this, cx| this.preview_tick(cx))
                .unwrap_or(false);
            if !keep_going {
                this.update(cx, |this, _cx| this.preview_pump = false).ok();
                break;
            }
        })
        .detach();
    }

    /// 预览泵的一帧：推进播放头、取走解码结果、按需提交新的取帧请求。
    ///
    /// 返回 `true` 表示还需要继续运行（播放中，或仍在等待解码结果）。
    fn preview_tick(&mut self, cx: &mut Context<Self>) -> bool {
        let mut changed = false;

        // 1) 播放中按墙钟推进播放头；单次跳变限制在 250ms 内，避免卡顿后画面飞出去。
        if self.state.playing {
            let now = Instant::now();
            let delta = self
                .last_tick
                .map(|last| (now - last).as_millis() as i64)
                .unwrap_or(0);
            self.last_tick = Some(now);

            let duration = self.state.playback_duration_ms();
            let step = playback::advance(
                self.state.timeline.playhead_ms,
                delta.clamp(0, 250),
                duration,
            );
            let width = self.timeline_width();
            self.state
                .timeline
                .set_playhead_ms_visible(step.playhead_ms, width);
            self.state.playing = step.playing;
            if !step.playing {
                self.last_tick = None;
            }
            changed = true;
        } else {
            self.last_tick = None;
        }

        // 2) 解码错误：停止播放并给出明确提示，不继续空转。
        let status = self.state.decoder.status();
        if status.error_seq > self.state.preview.last_error_seq {
            self.state.preview.last_error_seq = status.error_seq;
            if let Some(error) = status.error.clone() {
                self.state.preview.message = Some(error.clone());
                self.state.preview.pending = false;
                self.state.playing = false;
                self.show_toast(Toast::warning("预览解码失败", error), cx);
            }
            changed = true;
        }

        // 3) 取走解码结果：只接受「当前素材、且不倒退」的帧。
        if let Some(delivered) = self.state.decoder.take_delivered() {
            let target = self.state.preview_target().ok();
            let accept = match (&target, self.state.playing) {
                (Some(target), true) => {
                    // 帧序号是「素材内」的序号，跨素材切换时必须允许序号归零，
                    // 只有同一素材内才禁止倒退，避免播放时画面闪回。
                    let previous = self.state.preview.frame.as_ref();
                    let same_asset = previous
                        .map(|frame| frame.asset_id == target.asset_id)
                        .unwrap_or(false);
                    let current = previous.map(|frame| frame.frame_index).unwrap_or(-1);
                    delivered.asset == target.asset_path
                        && (!same_asset || delivered.frame_index >= current)
                }
                (Some(target), false) => delivered.asset == target.asset_path,
                (None, _) => false,
            };

            if accept {
                let (asset_id, asset_name) = target
                    .as_ref()
                    .map(|target| (target.asset_id, target.asset_name.clone()))
                    .unwrap_or_default();
                self.state.preview.frame = Some(PreviewFrame {
                    asset_id,
                    asset_name,
                    image: delivered.image,
                    width: delivered.width,
                    height: delivered.height,
                    source_ms: delivered.source_ms,
                    frame_index: delivered.frame_index,
                    decode_ms: delivered.decode_ms,
                    from_cache: delivered.from_cache,
                });
                self.state.preview.message = None;
                self.preview_retries = 0;
                if delivered.request_id >= self.state.preview.request_id {
                    self.state.preview.pending = false;
                }
                changed = true;
            } else if delivered.request_id >= self.state.preview.request_id {
                // 过期结果：丢弃，但这次请求已经结束。
                self.state.preview.pending = false;
                changed = true;
            }
        }

        // 4) 按播放头位置提交 / 复用帧。
        if self.sync_preview_request() {
            changed = true;
        }

        if changed {
            cx.notify();
        }

        self.state.playing || self.state.preview.pending
    }

    /// 让预览画面与播放头对齐：优先用缓存，其次提交解码请求。
    fn sync_preview_request(&mut self) -> bool {
        let target = match self.state.preview_target() {
            Ok(target) => target,
            Err(message) => {
                let had_content = self.state.preview.frame.is_some() || self.state.preview.pending;
                let changed =
                    had_content || self.state.preview.message.as_deref() != Some(message.as_str());
                if had_content {
                    // 播放头处没有画面：释放解码会话，别让 ffmpeg 进程空转。
                    self.state.decoder.clear();
                    self.preview_requested_key = None;
                }
                self.state.preview.pending = false;
                self.state.preview.frame = None;
                self.state.preview.message = Some(message);
                return changed;
            }
        };

        // 画面已与播放头一致
        let displayed = self
            .state
            .preview
            .frame
            .as_ref()
            .map(|frame| (frame.asset_id, frame.frame_index));
        if displayed == Some((target.asset_id, target.frame_index)) {
            let changed = self.state.preview.pending;
            self.state.preview.pending = false;
            return changed;
        }

        // 缓存命中也交给解码线程统一交付：这样状态栏显示的解码方式始终对应
        // 「这一帧实际是怎么解出来的」，不会把上一段素材的硬解状态张冠李戴。
        // 缓存命中在解码线程里是一次哈希查找，不会重新拉起 ffmpeg。

        // 同一帧的请求还在路上（1.2 秒内不重复提交）
        let same_request = self.preview_requested_key.as_ref() == Some(&target.cache_key);
        if same_request && self.state.preview.pending {
            let waited = self
                .state
                .preview
                .requested_at
                .map(|at| at.elapsed())
                .unwrap_or_default();
            if waited < Duration::from_millis(1_200) {
                return false;
            }
            if self.preview_retries >= 2 {
                self.state.preview.pending = false;
                self.state.preview.message =
                    Some("解码超时：未能从素材中取到画面，请重试".to_string());
                return true;
            }
            self.preview_retries += 1;
            self.state.preview.pending = false;
        }

        self.submit_preview_request(&target);
        true
    }

    /// 提交一个取帧请求。
    fn submit_preview_request(&mut self, target: &PreviewTarget) {
        if self.state.ffmpeg.is_none() {
            self.state.preview.pending = false;
            self.state.preview.message = Some("未检测到 ffmpeg，无法解码视频预览".to_string());
            return;
        }

        let mut request = Request::new(target.asset_path.clone(), target.source_ms);
        request.is_image = target.is_image;
        request.codec = target.codec.clone();
        request.fps_milli = target.fps_milli;
        request.src_width = target.src_width;
        request.src_height = target.src_height;
        request.max_width = decoder::MAX_PREVIEW_WIDTH;
        request.prefetch = decoder::PREFETCH_FRAMES;
        request.playback = self.state.playing;

        let id = self.state.decoder.request(request);
        self.state.preview.request_id = id;
        self.state.preview.pending = true;
        self.state.preview.requested_at = Some(Instant::now());
        self.preview_requested_key = Some(target.cache_key.clone());
        self.preview_retries = 0;
    }

    // ------------------------------------------------------------------
    // 时间线指针交互
    // ------------------------------------------------------------------

    /// 时间线视口宽度（像素）。
    fn timeline_width(&self) -> f32 {
        self.timeline_ruler
            .get()
            .map(|bounds| f32::from(bounds.size.width))
            .unwrap_or(0.0)
    }

    /// 指针在时间线视口中的局部坐标。
    fn timeline_local(&self, position: Point<Pixels>) -> Option<(f32, f32)> {
        let bounds = self.timeline_ruler.get()?;
        Some((
            f32::from(position.x - bounds.left()),
            f32::from(position.y - bounds.top()),
        ))
    }

    /// 指针所在的轨道（落在刻度或轨道区域之外时返回 None）。
    fn track_at(&self, position: Point<Pixels>) -> Option<Uuid> {
        let (local_x, local_y) = self.timeline_local(position)?;
        let width = self.timeline_width();
        if local_x < 0.0 || local_x > width {
            return None;
        }
        let mut y = local_y - metrics::RULER_H + self.state.timeline.scroll_y_px;
        if y < 0.0 {
            return None;
        }
        for track in &self.state.timeline.tracks {
            let height = track.kind.height();
            if y < height {
                return Some(track.id);
            }
            y -= height;
        }
        None
    }

    /// 指针对应的时间（毫秒）。
    fn time_at(&self, position: Point<Pixels>) -> Option<i64> {
        let (local_x, _) = self.timeline_local(position)?;
        let width = self.timeline_width();
        if local_x < 0.0 || local_x > width {
            return None;
        }
        Some(snap_time(
            self.state.timeline.view_px_to_ms(local_x).max(0),
            self.state.timeline.snap_enabled,
        ))
    }

    /// 按下刻度 / 播放头：开始拖动播放头。
    pub fn begin_playhead_pointer(&mut self, position: Point<Pixels>, cx: &mut Context<Self>) {
        if let Some(ms) = self.time_at(position) {
            let width = self.timeline_width();
            self.state.timeline.set_playhead_ms_visible(ms, width);
        }
        self.drag = TimelineDrag::Playhead;
        self.ensure_preview_pump(cx);
        cx.notify();
    }

    /// 按下预览区进度条：开始拖动播放头。
    pub fn begin_scrub_pointer(&mut self, position: Point<Pixels>, cx: &mut Context<Self>) {
        self.scrub_to_pointer(position);
        self.drag = TimelineDrag::Scrub;
        self.ensure_preview_pump(cx);
        cx.notify();
    }

    /// 把进度条上的指针位置换算成播放头时间。
    fn scrub_to_pointer(&mut self, position: Point<Pixels>) {
        let Some(bounds) = self.scrub_bounds.get() else {
            return;
        };
        let width = f32::from(bounds.size.width).max(1.0);
        let offset = f32::from(position.x - bounds.left()).clamp(0.0, width);
        let duration = self.state.playback_duration_ms();
        if duration <= 0 {
            return;
        }
        let ms = ((offset / width) * duration as f32).round() as i64;
        self.state.timeline.set_playhead_ms(ms);
    }

    /// 按下片段：更新选择并准备移动。
    pub fn begin_clip_pointer(
        &mut self,
        track_id: Uuid,
        clip_id: Uuid,
        position: Point<Pixels>,
        modifiers: gpui::Modifiers,
        cx: &mut Context<Self>,
    ) {
        let clip_ref = ClipRef::new(track_id, clip_id);
        self.update_clip_selection(clip_ref, modifiers);

        if self
            .state
            .timeline
            .track(track_id)
            .map(|track| track.locked)
            .unwrap_or(true)
        {
            self.show_toast(Toast::warning("轨道已锁定", "解锁后才能移动片段"), cx);
            cx.notify();
            return;
        }

        let Some(grab_ms) = self.time_at(position) else {
            return;
        };
        let origin: Vec<(ClipRef, i64)> = self
            .state
            .selection
            .clip_refs()
            .iter()
            .filter_map(|clip_ref| {
                self.state
                    .timeline
                    .clip(clip_ref.track_id, clip_ref.clip_id)
                    .map(|clip| (*clip_ref, clip.start_ms))
            })
            .collect();
        if origin.is_empty() {
            return;
        }

        self.drag = TimelineDrag::Clips {
            origin,
            grab_ms,
            changed: false,
        };
        cx.notify();
    }

    /// 按下片段边界：准备裁剪。
    pub fn begin_trim_pointer(
        &mut self,
        track_id: Uuid,
        clip_id: Uuid,
        edge: TrimEdge,
        position: Point<Pixels>,
        cx: &mut Context<Self>,
    ) {
        let clip_ref = ClipRef::new(track_id, clip_id);
        if !self.state.selection.contains_clip(track_id, clip_id) {
            self.state.selection = Selection::Clips(vec![clip_ref]);
        }

        if self
            .state
            .timeline
            .track(track_id)
            .map(|track| track.locked)
            .unwrap_or(true)
        {
            self.show_toast(Toast::warning("轨道已锁定", "解锁后才能裁剪片段"), cx);
            cx.notify();
            return;
        }

        let Some(clip) = self.state.timeline.clip(track_id, clip_id) else {
            return;
        };
        let origin_start = clip.start_ms;
        let origin_end = clip.end_ms();
        let Some(grab_ms) = self.time_at(position) else {
            return;
        };

        self.drag = match edge {
            TrimEdge::Start => TimelineDrag::TrimStart {
                clip: clip_ref,
                origin_start,
                grab_ms,
                changed: false,
            },
            TrimEdge::End => TimelineDrag::TrimEnd {
                clip: clip_ref,
                origin_start,
                origin_end,
                grab_ms,
                changed: false,
            },
        };
        cx.notify();
    }

    /// 从媒体库按下素材：开始拖入时间线。
    pub fn begin_library_pointer(
        &mut self,
        asset_id: Uuid,
        position: Point<Pixels>,
        cx: &mut Context<Self>,
    ) {
        let time_ms = self
            .time_at(position)
            .unwrap_or(self.state.timeline.playhead_ms);
        self.drag = TimelineDrag::Library {
            asset_id,
            time_ms,
            track_id: self.track_at(position),
        };
        cx.notify();
    }

    /// 时间线滚轮：Shift 或横向滚动时平移时间，否则上下滚动轨道区。
    pub fn handle_timeline_scroll(&mut self, event: &ScrollEvent, cx: &mut Context<Self>) {
        let (delta_x, delta_y) = match event.delta {
            ScrollDelta::Pixels(point) => (f32::from(point.x), f32::from(point.y)),
            ScrollDelta::Lines(point) => (point.x * 42.0, point.y * 42.0),
        };

        let horizontal = event.modifiers.shift || delta_x.abs() > delta_y.abs();
        if horizontal {
            let delta = if delta_x.abs() > 0.01 {
                delta_x
            } else {
                delta_y
            };
            if delta.abs() > 0.01 {
                // 滚轮向下 / 向右对应时间线向前
                self.scroll_timeline(-delta, cx);
            }
        } else if delta_y.abs() > 0.01 {
            self.scroll_timeline_vertical(-delta_y, cx);
        }
    }

    /// 根视图滚轮：仅当指针位于时间线区域内时接管。
    pub fn handle_root_scroll(
        &mut self,
        window: &Window,
        event: &ScrollEvent,
        cx: &mut Context<Self>,
    ) {
        let Some(bounds) = self.timeline_ruler.get() else {
            return;
        };
        let position = window.mouse_position();
        if position.x < bounds.left() || position.x > bounds.right() {
            return;
        }
        let top = bounds.top() - px(metrics::TL_TOOLBAR_H);
        let bottom = bounds.top() + px(metrics::RULER_H + self.lanes_visible_height());
        if position.y < top || position.y > bottom {
            return;
        }
        self.handle_timeline_scroll(event, cx);
    }

    fn scroll_timeline(&mut self, delta_px: f32, cx: &mut Context<Self>) {
        let width = self.timeline_width();
        if width <= 0.0 {
            return;
        }
        let next = self.state.timeline.scroll_px() + delta_px;
        self.state.timeline.set_scroll_px(next, width);
        cx.notify();
    }

    fn scroll_timeline_vertical(&mut self, delta_px: f32, cx: &mut Context<Self>) {
        let visible = self.lanes_visible_height();
        if visible <= 0.0 {
            return;
        }
        let next = self.state.timeline.scroll_y_px + delta_px;
        self.state.timeline.set_scroll_y(next, visible);
        cx.notify();
    }

    /// 轨道区可视高度（不含工具条、刻度与底部信息条）。
    fn lanes_visible_height(&self) -> f32 {
        (metrics::TIMELINE_H - metrics::TL_TOOLBAR_H - metrics::RULER_H - 20.0).max(0.0)
    }

    /// 根视图鼠标移动：驱动播放头、片段移动、裁剪与素材拖入。
    fn on_pointer_move(&mut self, event: &MouseMoveEvent, cx: &mut Context<Self>) {
        if matches!(self.drag, TimelineDrag::None) {
            return;
        }
        if event.pressed_button != Some(gpui::MouseButton::Left) {
            self.finish_drag(cx);
            return;
        }

        // 预览进度条拖动与时间线无关，单独处理。
        if matches!(self.drag, TimelineDrag::Scrub) {
            self.scrub_to_pointer(event.position);
            self.ensure_preview_pump(cx);
            cx.notify();
            return;
        }

        let Some((local_x, _)) = self.timeline_local(event.position) else {
            return;
        };
        let width = self.timeline_width();
        if width <= 0.0 {
            return;
        }

        // 拖到视口边缘时自动横向滚动
        if local_x < 24.0 {
            self.scroll_timeline(-16.0, cx);
        } else if local_x > width - 24.0 {
            self.scroll_timeline(16.0, cx);
        }

        let clamped_x = local_x.clamp(0.0, width);
        let pointer_ms = snap_time(
            self.state.timeline.view_px_to_ms(clamped_x).max(0),
            self.state.timeline.snap_enabled,
        );

        let drag = self.drag.clone();
        match drag {
            TimelineDrag::Scrub => {}
            TimelineDrag::Playhead => {
                self.state
                    .timeline
                    .set_playhead_ms_visible(pointer_ms, width);
                self.ensure_preview_pump(cx);
                cx.notify();
            }
            TimelineDrag::Clips {
                origin,
                grab_ms,
                changed,
            } => {
                let delta = pointer_ms - grab_ms;
                if delta == 0 && !changed {
                    return;
                }
                let any_movable = origin.iter().any(|(clip_ref, _)| {
                    self.state
                        .timeline
                        .track(clip_ref.track_id)
                        .map(|track| !track.locked)
                        .unwrap_or(false)
                });
                if !any_movable {
                    return;
                }
                if !changed {
                    self.state.begin_change();
                }

                let single_target = if origin.len() == 1 {
                    self.track_at(event.position)
                } else {
                    None
                };

                let mut next_origin = Vec::new();
                for (clip_ref, origin_start) in &origin {
                    let locked = self
                        .state
                        .timeline
                        .track(clip_ref.track_id)
                        .map(|track| track.locked)
                        .unwrap_or(true);
                    if locked {
                        next_origin.push((*clip_ref, *origin_start));
                        continue;
                    }

                    let mut target = clip_ref.track_id;
                    if let Some(candidate) = single_target {
                        let kind = self
                            .state
                            .timeline
                            .clip(clip_ref.track_id, clip_ref.clip_id)
                            .map(|clip| clip.kind);
                        if let (Some(track), Some(kind)) =
                            (self.state.timeline.track(candidate), kind)
                        {
                            if !track.locked && track.accepts(kind) {
                                target = candidate;
                            }
                        }
                    }

                    match timeline_service::move_clip(
                        &mut self.state,
                        *clip_ref,
                        target,
                        (*origin_start + delta).max(0),
                    ) {
                        Ok(moved) => next_origin.push((moved, *origin_start)),
                        Err(_) => next_origin.push((*clip_ref, *origin_start)),
                    }
                }

                self.state.selection =
                    Selection::Clips(next_origin.iter().map(|(clip_ref, _)| *clip_ref).collect());
                self.drag = TimelineDrag::Clips {
                    origin: next_origin,
                    grab_ms,
                    changed: true,
                };
                self.state.mark_dirty();
                cx.notify();
            }
            TimelineDrag::TrimStart {
                clip,
                origin_start,
                grab_ms,
                changed,
            } => {
                let target = (origin_start + (pointer_ms - grab_ms)).max(0);
                if target == origin_start && !changed {
                    return;
                }
                if !changed {
                    self.state.begin_change();
                }
                if timeline_service::trim_clip_start(&mut self.state, clip, target).is_err() {
                    self.finish_drag(cx);
                    return;
                }
                self.drag = TimelineDrag::TrimStart {
                    clip,
                    origin_start,
                    grab_ms,
                    changed: true,
                };
                self.state.mark_dirty();
                cx.notify();
            }
            TimelineDrag::TrimEnd {
                clip,
                origin_start,
                origin_end,
                grab_ms,
                changed,
            } => {
                let target = (origin_end + (pointer_ms - grab_ms)).max(0);
                if target == origin_end && !changed {
                    return;
                }
                if !changed {
                    self.state.begin_change();
                }
                if timeline_service::trim_clip_end(&mut self.state, clip, target).is_err() {
                    self.finish_drag(cx);
                    return;
                }
                self.drag = TimelineDrag::TrimEnd {
                    clip,
                    origin_start,
                    origin_end,
                    grab_ms,
                    changed: true,
                };
                self.state.mark_dirty();
                cx.notify();
            }
            TimelineDrag::Library { asset_id, .. } => {
                let track_id = if local_x >= 0.0 && local_x <= width {
                    self.track_at(event.position)
                } else {
                    None
                };
                self.drag = TimelineDrag::Library {
                    asset_id,
                    time_ms: pointer_ms,
                    track_id,
                };
                cx.notify();
            }
            TimelineDrag::None => {}
        }
    }

    /// 根视图鼠标释放：结束拖拽并提交结果。
    fn on_pointer_up(&mut self, _event: &gpui::MouseUpEvent, cx: &mut Context<Self>) {
        if matches!(self.drag, TimelineDrag::None) {
            return;
        }
        self.finish_drag(cx);
    }

    fn finish_drag(&mut self, cx: &mut Context<Self>) {
        let drag = std::mem::take(&mut self.drag);
        match drag {
            TimelineDrag::Library {
                asset_id,
                time_ms,
                track_id: Some(track_id),
            } => {
                if let Err(error) =
                    timeline_service::validate_add_asset(&self.state, asset_id, track_id)
                {
                    self.show_toast(Toast::warning("无法加入时间线", error), cx);
                    return;
                }

                self.state.begin_change();
                match timeline_service::add_asset_clip(&mut self.state, asset_id, track_id, time_ms)
                {
                    Ok(clip_ref) => {
                        self.state.selection = Selection::Clips(vec![clip_ref]);
                        self.state.mark_dirty();
                        let track_name = self
                            .state
                            .timeline
                            .track(track_id)
                            .map(|track| track.name.clone())
                            .unwrap_or_default();
                        self.show_toast(
                            Toast::info(
                                "素材已加入时间线",
                                format!(
                                    "{} · {}",
                                    track_name,
                                    crate::utils::timecode::format_clock(time_ms)
                                ),
                            ),
                            cx,
                        );
                    }
                    Err(error) => {
                        self.state.discard_last_change();
                        self.show_toast(Toast::warning("加入失败", error), cx);
                    }
                }
            }
            TimelineDrag::Clips { changed, .. }
            | TimelineDrag::TrimStart { changed, .. }
            | TimelineDrag::TrimEnd { changed, .. } => {
                if changed {
                    self.state.mark_dirty();
                }
            }
            _ => {}
        }
        // 剪辑结束后播放头处的内容可能已经变化，刷新预览。
        self.ensure_preview_pump(cx);
        cx.notify();
    }

    /// 媒体库拖拽时用于渲染落点预览。
    pub fn drag_ghost(&self) -> Option<timeline_view::DragGhost> {
        let TimelineDrag::Library {
            asset_id,
            time_ms,
            track_id,
        } = &self.drag
        else {
            return None;
        };
        let asset = self.state.media.find(*asset_id)?;
        Some(timeline_view::DragGhost {
            kind: asset.kind,
            start_ms: *time_ms,
            duration_ms: asset.duration_ms.unwrap_or(5_000).max(100),
            track_id: *track_id,
        })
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
        if self.state.playing {
            self.state.playing = false;
            self.state.play_token += 1;
            self.state.preview.pending = false;
            self.last_tick = None;
            cx.notify();
            return;
        }

        let duration = self.state.playback_duration_ms();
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
        self.last_tick = Some(Instant::now());
        self.ensure_preview_pump(cx);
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
        let render_started = Instant::now();
        let theme = Theme::global(cx).clone();

        // 首帧渲染完成后再启动自检：此时视口尺寸、窗口都已稳定。
        if !self.self_test_started {
            if let Some(config) = self.self_test.clone() {
                self.self_test_started = true;
                self_test::start(config, cx);
            }
        }
        window.set_window_title(&format!(
            "{} — FrameTale Video Editor",
            self.state.project_title()
        ));

        let mut middle = div().flex().flex_1().min_h_0().w_full();
        if self.state.panes.media {
            middle = middle.child(media_library::render(&self.state, &theme, &self.search, cx));
        }
        middle = middle.child(preview::render(
            &self.state,
            &theme,
            self.scrub_bounds.clone(),
            cx,
        ));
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
            .on_mouse_move(cx.listener(|this, event: &MouseMoveEvent, _window, cx| {
                this.on_pointer_move(event, cx);
            }))
            .on_mouse_up(
                gpui::MouseButton::Left,
                cx.listener(|this, event: &gpui::MouseUpEvent, _window, cx| {
                    this.on_pointer_up(event, cx);
                }),
            )
            .on_action(cx.listener(|this, _: &actions::NewProject, window, cx| {
                this.dispatch(CommandId::NewProject, window, cx);
            }))
            .on_action(cx.listener(|this, _: &actions::OpenProject, window, cx| {
                this.dispatch(CommandId::OpenProject, window, cx);
            }))
            .on_action(cx.listener(|this, _: &actions::SaveProject, window, cx| {
                this.dispatch(CommandId::SaveProject, window, cx);
            }))
            .on_action(cx.listener(|this, _: &actions::SaveProjectAs, window, cx| {
                this.dispatch(CommandId::SaveProjectAs, window, cx);
            }))
            .on_action(cx.listener(|this, _: &actions::ToggleSnap, window, cx| {
                this.dispatch(CommandId::ToggleSnap, window, cx);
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
            .on_action(cx.listener(|this, _: &actions::CopyClips, window, cx| {
                this.dispatch(CommandId::CopyClips, window, cx);
            }))
            .on_action(cx.listener(|this, _: &actions::PasteClips, window, cx| {
                this.dispatch(CommandId::PasteClips, window, cx);
            }))
            .on_action(
                cx.listener(|this, _: &actions::DuplicateClips, window, cx| {
                    this.dispatch(CommandId::DuplicateClips, window, cx);
                }),
            )
            .on_action(cx.listener(|this, _: &actions::SplitClip, window, cx| {
                if this.search_focused(window, cx) {
                    return;
                }
                this.dispatch(CommandId::SplitClip, window, cx);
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
                    this.step_frame(-1, cx);
                }),
            )
            .on_action(cx.listener(|this, _: &actions::NextFrame, _window, cx| {
                this.step_frame(1, cx);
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
            let ghost = self.drag_ghost();
            root = root.child(timeline_view::render(
                &self.state,
                &theme,
                self.timeline_ruler.clone(),
                ghost.as_ref(),
                cx,
            ));
        }

        if self.state.panes.status_bar {
            root = root.child(status_bar::render(&self.state, &theme));
        }

        if let Some((menu, x)) = self.open_menu {
            root = root.child(overlays::menu_overlay(menu, x, &self.state, &theme, cx));
        }

        if let Some(modal) = self.modal {
            root = root.child(overlays::modal_view(
                modal,
                &self.state,
                &self.form,
                &theme,
                cx,
            ));
        }

        if let Some(toast) = self.toast.clone() {
            root = root.child(overlays::toast_view(&toast, &theme, cx));
        }

        crate::utils::perf::record_render(render_started.elapsed());
        root
    }
}

/// 面板最小宽度约束（供窗口最小尺寸使用）。
pub const MIN_WINDOW_WIDTH: f32 = 1120.0;
/// 面板最小高度约束。
pub const MIN_WINDOW_HEIGHT: f32 = 720.0;

/// 时间吸附粒度（毫秒），避免拖拽时出现抖动的小数级位置。
/// 关闭吸附后返回原始时间，拖动 / 裁剪使用精确值。
fn snap_time(ms: i64, enabled: bool) -> i64 {
    if enabled {
        (ms / 10) * 10
    } else {
        ms
    }
}
