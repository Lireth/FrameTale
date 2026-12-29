//! 全局应用状态：项目、撤销历史、媒体库选择、时间线视图、播放状态与界面状态。

use std::path::PathBuf;

use uuid::Uuid;

use crate::core::commands::MenuId;
use crate::core::history::History;
use crate::media::library::{MediaAsset, MediaCategory};
use crate::project::model::{Project, ProjectSettings};
use crate::timeline::TimelineView;
use crate::timeline::model::{Clip, Track};

/// Toast 提示类型。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ToastKind {
    Info,
    Success,
    Warning,
    Danger,
}

/// 轻提示消息。
#[derive(Clone, Debug, PartialEq)]
pub struct Toast {
    pub id: u64,
    pub kind: ToastKind,
    pub title: String,
    pub detail: String,
}

/// 项目设置对话框草稿。
#[derive(Clone, Debug, PartialEq)]
pub struct ProjectSettingsDraft {
    pub name: String,
    pub width: u32,
    pub height: u32,
    pub fps: f64,
}

impl ProjectSettingsDraft {
    pub fn from_settings(name: &str, settings: &ProjectSettings) -> Self {
        Self {
            name: name.to_string(),
            width: settings.width,
            height: settings.height,
            fps: settings.fps,
        }
    }
}

/// 当前打开的模态对话框。
#[derive(Clone, Debug, PartialEq)]
pub enum Dialog {
    ProjectSettings(ProjectSettingsDraft),
    Shortcuts,
    About,
}

/// 界面会话状态（不写入项目文件）。
#[derive(Clone, Debug)]
pub struct UiState {
    pub open_menu: Option<MenuId>,
    pub search_query: String,
    pub category: MediaCategory,
    pub toasts: Vec<Toast>,
    pub next_toast_id: u64,
    pub dialog: Option<Dialog>,
    pub show_media: bool,
    pub show_inspector: bool,
    pub show_timeline: bool,
    /// 正在后台探测的素材数量（状态栏展示）。
    pub pending_probes: usize,
    /// 是否正在保存（避免重复触发）。
    pub saving: bool,
}

impl Default for UiState {
    fn default() -> Self {
        Self {
            open_menu: None,
            search_query: String::new(),
            category: MediaCategory::All,
            toasts: Vec::new(),
            next_toast_id: 1,
            dialog: None,
            show_media: true,
            show_inspector: true,
            show_timeline: true,
            pending_probes: 0,
            saving: false,
        }
    }
}

/// 播放控制状态。播放头时间保存在 [`TimelineView::playhead_secs`] 中。
#[derive(Clone, Debug, Default)]
pub struct PlaybackState {
    pub playing: bool,
    /// 每次开始播放自增，用于让旧的计时任务自动退出。
    pub session: u64,
}

/// 全局应用状态 —— 整个工作台的单一事实来源。
pub struct AppState {
    pub project: Project,
    pub project_path: Option<PathBuf>,
    pub dirty: bool,
    pub history: History<Project>,
    /// 媒体库中当前选中的素材。
    pub selected_asset: Option<Uuid>,
    pub timeline: TimelineView,
    pub playback: PlaybackState,
    pub ui: UiState,
}

impl AppState {
    pub fn new() -> Self {
        Self {
            project: Project::new(),
            project_path: None,
            dirty: false,
            history: History::new(64),
            selected_asset: None,
            timeline: TimelineView::default(),
            playback: PlaybackState::default(),
            ui: UiState::default(),
        }
    }

    // ------------------------------------------------------------------
    // 查询
    // ------------------------------------------------------------------

    pub fn duration_secs(&self) -> f64 {
        self.project.duration_secs()
    }

    pub fn selected_asset(&self) -> Option<&MediaAsset> {
        self.selected_asset.and_then(|id| self.project.asset(id))
    }

    pub fn selected_clip(&self) -> Option<(&Track, &Clip)> {
        self.timeline
            .selected_clip
            .and_then(|id| self.project.find_clip(id))
    }

    pub fn can_undo(&self) -> bool {
        self.history.can_undo()
    }

    pub fn can_redo(&self) -> bool {
        self.history.can_redo()
    }

    // ------------------------------------------------------------------
    // 选择
    // ------------------------------------------------------------------

    pub fn select_asset(&mut self, id: Option<Uuid>) {
        self.selected_asset = id;
    }

    /// 选中时间线片段（同时选中其所在轨道）。
    pub fn select_clip(&mut self, clip_id: Option<Uuid>) {
        self.timeline.selected_clip = clip_id;
        if let Some(id) = clip_id
            && let Some((track, _)) = self.project.find_clip(id)
        {
            self.timeline.selected_track = Some(track.id);
        }
    }

    pub fn clear_timeline_selection(&mut self) {
        self.timeline.selected_clip = None;
    }

    /// 清理已失效的选择（撤销、删除、载入项目后调用）。
    pub fn sanitize_selection(&mut self) {
        if let Some(id) = self.selected_asset
            && self.project.asset(id).is_none()
        {
            self.selected_asset = None;
        }
        if let Some(id) = self.timeline.selected_clip
            && self.project.find_clip(id).is_none()
        {
            self.timeline.selected_clip = None;
        }
        if let Some(id) = self.timeline.selected_track
            && self.project.track(id).is_none()
        {
            self.timeline.selected_track = None;
        }
    }

    /// 将播放头限制在 `[0, 项目时长]` 内。
    pub fn clamp_playhead(&mut self) {
        let duration = self.duration_secs();
        let t = self.timeline.playhead_secs;
        self.timeline.playhead_secs = if duration <= 0.0 {
            0.0
        } else {
            t.clamp(0.0, duration)
        };
    }

    // ------------------------------------------------------------------
    // 项目修改（带撤销快照）
    // ------------------------------------------------------------------

    /// 对项目执行一次可撤销的修改。
    pub fn mutate_project<R>(&mut self, f: impl FnOnce(&mut Project) -> R) -> R {
        let snapshot = self.project.clone();
        let result = f(&mut self.project);
        self.history.record(snapshot);
        self.dirty = true;
        self.sanitize_selection();
        self.clamp_playhead();
        result
    }

    /// 与 [`Self::mutate_project`] 类似，但只有闭包返回 `Ok` 时才记录历史快照。
    pub fn try_mutate_project<R>(
        &mut self,
        f: impl FnOnce(&mut Project) -> Result<R, String>,
    ) -> Result<R, String> {
        let snapshot = self.project.clone();
        match f(&mut self.project) {
            Ok(value) => {
                self.history.record(snapshot);
                self.dirty = true;
                self.sanitize_selection();
                self.clamp_playhead();
                Ok(value)
            }
            Err(err) => Err(err),
        }
    }

    /// 将探测完成的素材加入项目媒体库（导入不进入撤销栈，但会标记项目已修改）。
    pub fn import_media_asset(&mut self, asset: MediaAsset) -> Uuid {
        let id = self.project.add_media(asset);
        self.dirty = true;
        id
    }

    /// 撤销。成功返回 `true`。
    pub fn undo(&mut self) -> bool {
        if self.history.undo(&mut self.project) {
            self.dirty = true;
            self.sanitize_selection();
            self.clamp_playhead();
            true
        } else {
            false
        }
    }

    /// 重做。成功返回 `true`。
    pub fn redo(&mut self) -> bool {
        if self.history.redo(&mut self.project) {
            self.dirty = true;
            self.sanitize_selection();
            self.clamp_playhead();
            true
        } else {
            false
        }
    }

    /// 用新项目替换当前项目（新建 / 打开 / 载入）。
    pub fn replace_project(&mut self, project: Project, path: Option<PathBuf>) {
        self.stop_playback();
        self.project = project;
        self.project_path = path;
        self.dirty = false;
        self.history.clear();
        self.selected_asset = None;
        self.timeline = TimelineView::default();
        self.sanitize_selection();
        self.clamp_playhead();
    }

    pub fn stop_playback(&mut self) {
        self.playback.playing = false;
        self.playback.session = self.playback.session.wrapping_add(1);
        self.timeline.scrubbing = false;
        self.timeline.dragging_scrollbar = false;
        self.timeline.dragging_zoom = false;
    }

    // ------------------------------------------------------------------
    // 提示
    // ------------------------------------------------------------------

    /// 追加一条 Toast，返回其 ID。最多同时保留 4 条。
    pub fn push_toast(
        &mut self,
        kind: ToastKind,
        title: impl Into<String>,
        detail: impl Into<String>,
    ) -> u64 {
        let id = self.ui.next_toast_id;
        self.ui.next_toast_id += 1;
        self.ui.toasts.push(Toast {
            id,
            kind,
            title: title.into(),
            detail: detail.into(),
        });
        while self.ui.toasts.len() > 4 {
            self.ui.toasts.remove(0);
        }
        id
    }

    pub fn dismiss_toast(&mut self, id: u64) {
        self.ui.toasts.retain(|t| t.id != id);
    }
}

impl Default for AppState {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::timeline::model::TrackKind;

    #[test]
    fn mutate_undo_redo_cycle() {
        let mut state = AppState::new();
        let track_id = state.mutate_project(|p| p.add_track(TrackKind::Video));
        assert_eq!(state.project.tracks.len(), 4);
        assert!(state.dirty);
        assert!(state.can_undo());

        assert!(state.undo());
        assert_eq!(state.project.tracks.len(), 3);
        assert_eq!(state.timeline.selected_track, None);

        assert!(state.redo());
        assert_eq!(state.project.tracks.len(), 4);
        assert!(state.project.track(track_id).is_some());
    }

    #[test]
    fn replace_project_resets_history_and_playback() {
        let mut state = AppState::new();
        state.mutate_project(|p| p.add_track(TrackKind::Audio));
        state.playback.playing = true;
        state.timeline.playhead_secs = 12.0;
        state.replace_project(Project::new(), None);
        assert!(!state.dirty);
        assert!(!state.can_undo());
        assert!(!state.playback.playing);
        assert_eq!(state.timeline.playhead_secs, 0.0);
    }

    #[test]
    fn toasts_are_capped() {
        let mut state = AppState::new();
        for i in 0..6 {
            state.push_toast(ToastKind::Info, format!("t{i}"), "d");
        }
        assert_eq!(state.ui.toasts.len(), 4);
        assert_eq!(state.ui.toasts[0].title, "t2");
    }
}
