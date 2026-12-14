//! 命令管理机制。
//!
//! 每个可执行动作都有唯一的 `CommandId`、显示名、快捷键与可用性。
//! 可用性分为三类：可用 / 禁用（附原因）/ 未实现（附原因）。
//! UI 必须按真实状态渲染，禁止把未实现能力显示为成功。

use crate::core::state::AppState;

/// 顶部菜单。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MenuId {
    File,
    Edit,
    Project,
    Timeline,
    View,
    Help,
}

impl MenuId {
    /// 菜单标题。
    pub fn label(self) -> &'static str {
        match self {
            MenuId::File => "文件",
            MenuId::Edit => "编辑",
            MenuId::Project => "项目",
            MenuId::Timeline => "时间线",
            MenuId::View => "视图",
            MenuId::Help => "帮助",
        }
    }

    /// 全部菜单（顺序即渲染顺序）。
    pub fn all() -> [MenuId; 6] {
        [
            MenuId::File,
            MenuId::Edit,
            MenuId::Project,
            MenuId::Timeline,
            MenuId::View,
            MenuId::Help,
        ]
    }
}

/// 全部命令。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CommandId {
    NewProject,
    OpenProject,
    RecentProjects,
    LoadSampleProject,
    SaveProject,
    SaveProjectAs,
    RecoverAutosave,
    ImportMedia,
    ExportVideo,
    Quit,
    Undo,
    Redo,
    CopyClips,
    PasteClips,
    DuplicateClips,
    ConcatClips,
    SeparateAudio,
    FocusSearch,
    SplitClip,
    DeleteClip,
    ProjectSettings,
    ProjectInfo,
    ZoomIn,
    ZoomOut,
    ZoomReset,
    AddVideoTrack,
    AddAudioTrack,
    RemoveTrack,
    ToggleSnap,
    TogglePlayback,
    PreviousFrame,
    NextFrame,
    ToggleMediaPanel,
    ToggleInspector,
    ToggleTimeline,
    ToggleStatusBar,
    Shortcuts,
    About,
}

/// 命令可用性。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Availability {
    /// 已实现且当前可用。
    Ready,
    /// 已实现但当前条件不满足。
    Disabled(&'static str),
    /// 尚未实现。
    ///
    /// 保留该分支：新命令先以「未实现 + 原因」上线，界面会如实提示，
    /// 不会伪装成可用。
    #[allow(dead_code)]
    NotImplemented(&'static str),
}

impl Availability {
    /// 是否可点击执行。
    pub fn is_ready(self) -> bool {
        matches!(self, Availability::Ready)
    }

    /// 是否属于“已实现”。
    pub fn is_implemented(self) -> bool {
        !matches!(self, Availability::NotImplemented(_))
    }
}

impl CommandId {
    /// 命令显示名。
    pub fn label(self) -> &'static str {
        match self {
            CommandId::NewProject => "新建项目…",
            CommandId::OpenProject => "打开项目…",
            CommandId::RecentProjects => "最近打开…",
            CommandId::LoadSampleProject => "载入示例项目",
            CommandId::SaveProject => "保存项目",
            CommandId::SaveProjectAs => "另存为…",
            CommandId::RecoverAutosave => "恢复自动保存…",
            CommandId::ImportMedia => "导入素材…",
            CommandId::ExportVideo => "导出视频…",
            CommandId::Quit => "退出帧语",
            CommandId::Undo => "撤销",
            CommandId::Redo => "重做",
            CommandId::CopyClips => "复制片段",
            CommandId::PasteClips => "粘贴片段",
            CommandId::DuplicateClips => "复制一份",
            CommandId::ConcatClips => "首尾相接（拼接）",
            CommandId::SeparateAudio => "音视频分离",
            CommandId::FocusSearch => "搜索素材",
            CommandId::SplitClip => "分割片段",
            CommandId::DeleteClip => "删除片段",
            CommandId::ProjectSettings => "项目设置…",
            CommandId::ProjectInfo => "项目信息…",
            CommandId::ZoomIn => "放大时间线",
            CommandId::ZoomOut => "缩小时间线",
            CommandId::ZoomReset => "重置缩放",
            CommandId::AddVideoTrack => "添加视频轨道",
            CommandId::AddAudioTrack => "添加音频轨道",
            CommandId::RemoveTrack => "删除选中轨道",
            CommandId::ToggleSnap => "吸附到 10ms 网格",
            CommandId::TogglePlayback => "播放 / 暂停",
            CommandId::PreviousFrame => "上一帧",
            CommandId::NextFrame => "下一帧",
            CommandId::ToggleMediaPanel => "媒体库",
            CommandId::ToggleInspector => "属性面板",
            CommandId::ToggleTimeline => "时间线",
            CommandId::ToggleStatusBar => "状态栏",
            CommandId::Shortcuts => "快捷键一览…",
            CommandId::About => "关于帧语",
        }
    }

    /// 快捷键提示文本。
    pub fn shortcut(self) -> Option<&'static str> {
        match self {
            CommandId::NewProject => Some("Ctrl N"),
            CommandId::OpenProject => Some("Ctrl O"),
            CommandId::SaveProject => Some("Ctrl S"),
            CommandId::SaveProjectAs => Some("Ctrl Shift S"),
            CommandId::ImportMedia => Some("Ctrl I"),
            CommandId::ExportVideo => Some("Ctrl E"),
            CommandId::Undo => Some("Ctrl Z"),
            CommandId::Redo => Some("Ctrl Shift Z"),
            CommandId::CopyClips => Some("Ctrl C"),
            CommandId::PasteClips => Some("Ctrl V"),
            CommandId::DuplicateClips => Some("Ctrl D"),
            CommandId::FocusSearch => Some("Ctrl F"),
            CommandId::DeleteClip => Some("Delete"),
            CommandId::SplitClip => Some("Ctrl B"),
            CommandId::ZoomIn => Some("Ctrl +"),
            CommandId::ZoomOut => Some("Ctrl -"),
            CommandId::ZoomReset => Some("Ctrl 0"),
            CommandId::TogglePlayback => Some("Space"),
            CommandId::PreviousFrame => Some("←"),
            CommandId::NextFrame => Some("→"),
            CommandId::ToggleSnap => Some("Ctrl Shift N"),
            CommandId::Quit => Some("Alt F4"),
            _ => None,
        }
    }

    /// 计算当前可用性。
    pub fn availability(self, state: &AppState) -> Availability {
        match self {
            CommandId::NewProject
            | CommandId::OpenProject
            | CommandId::RecentProjects
            | CommandId::LoadSampleProject
            | CommandId::SaveProject
            | CommandId::SaveProjectAs
            | CommandId::ImportMedia
            | CommandId::FocusSearch
            | CommandId::ProjectSettings
            | CommandId::ProjectInfo
            | CommandId::Shortcuts
            | CommandId::About
            | CommandId::Quit => Availability::Ready,
            CommandId::RecoverAutosave => {
                if state.recovery.is_empty() {
                    Availability::Disabled("没有可恢复的自动保存")
                } else {
                    Availability::Ready
                }
            }
            CommandId::TogglePlayback | CommandId::PreviousFrame | CommandId::NextFrame => {
                if state.timeline.content_duration_ms() > 0 {
                    Availability::Ready
                } else {
                    Availability::Disabled("时间线为空")
                }
            }
            CommandId::ExportVideo => {
                if state.ffmpeg.is_none() {
                    Availability::Disabled("未检测到 ffmpeg，无法导出")
                } else if state.timeline.content_duration_ms() <= 0 {
                    Availability::Disabled("时间线为空")
                } else {
                    // 导出进行中也允许打开面板查看进度 / 取消任务。
                    Availability::Ready
                }
            }
            CommandId::Undo => {
                if state.history.can_undo() {
                    Availability::Ready
                } else {
                    Availability::Disabled("没有可撤销的操作")
                }
            }
            CommandId::Redo => {
                if state.history.can_redo() {
                    Availability::Ready
                } else {
                    Availability::Disabled("没有可重做的操作")
                }
            }
            CommandId::SplitClip => {
                if crate::services::timeline_service::split_targets(state).is_empty() {
                    Availability::Disabled("播放头下没有可分割的片段")
                } else {
                    Availability::Ready
                }
            }
            CommandId::DeleteClip => {
                if state.selection.has_clips() {
                    Availability::Ready
                } else {
                    Availability::Disabled("未选择片段")
                }
            }
            CommandId::CopyClips => {
                if state.selection.has_clips() {
                    Availability::Ready
                } else {
                    Availability::Disabled("未选择片段")
                }
            }
            CommandId::PasteClips => {
                if state.clipboard.is_empty() {
                    Availability::Disabled("剪贴板为空")
                } else {
                    Availability::Ready
                }
            }
            CommandId::DuplicateClips => {
                if state.selection.has_clips() {
                    Availability::Ready
                } else {
                    Availability::Disabled("未选择片段")
                }
            }
            CommandId::ConcatClips => {
                if state.selection.clip_refs().len() >= 2 {
                    Availability::Ready
                } else {
                    Availability::Disabled("至少选择两个片段")
                }
            }
            CommandId::SeparateAudio => {
                let separable = state.selection.clip_refs().iter().any(|clip_ref| {
                    let Some(track) = state.timeline.track(clip_ref.track_id) else {
                        return false;
                    };
                    if !track.is_video_like() || track.locked {
                        return false;
                    }
                    let Some(clip) = track.clip(clip_ref.clip_id) else {
                        return false;
                    };
                    clip.kind != crate::media::model::MediaKind::Image
                        && clip.audio_enabled
                        && clip
                            .asset_id
                            .and_then(|asset_id| state.media.find(asset_id))
                            .map(|asset| asset.audio_codec.is_some())
                            .unwrap_or(false)
                });
                if separable {
                    Availability::Ready
                } else {
                    Availability::Disabled("所选片段没有可分离的音频")
                }
            }
            CommandId::ZoomIn => {
                if state.timeline.can_zoom_in() {
                    Availability::Ready
                } else {
                    Availability::Disabled("已到最大缩放")
                }
            }
            CommandId::ZoomOut => {
                if state.timeline.can_zoom_out() {
                    Availability::Ready
                } else {
                    Availability::Disabled("已到最小缩放")
                }
            }
            CommandId::ZoomReset => Availability::Ready,
            CommandId::AddVideoTrack | CommandId::AddAudioTrack => Availability::Ready,
            CommandId::RemoveTrack => {
                if matches!(&state.selection, crate::core::state::Selection::Track(_)) {
                    if state.timeline.track_count() <= 1 {
                        Availability::Disabled("至少需要保留一条轨道")
                    } else {
                        Availability::Ready
                    }
                } else {
                    Availability::Disabled("先在轨道头选中一条轨道")
                }
            }
            CommandId::ToggleSnap => Availability::Ready,
            CommandId::ToggleMediaPanel => Availability::Ready,
            CommandId::ToggleInspector => Availability::Ready,
            CommandId::ToggleTimeline => Availability::Ready,
            CommandId::ToggleStatusBar => Availability::Ready,
        }
    }
}

/// 菜单项。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MenuEntry {
    Command(CommandId),
    Separator,
}

/// 返回某个菜单的条目定义。
pub fn menu_entries(menu: MenuId) -> &'static [MenuEntry] {
    use CommandId::*;
    use MenuEntry::*;

    match menu {
        MenuId::File => &[
            Command(NewProject),
            Command(OpenProject),
            Command(RecentProjects),
            Command(LoadSampleProject),
            Separator,
            Command(SaveProject),
            Command(SaveProjectAs),
            Command(RecoverAutosave),
            Separator,
            Command(ImportMedia),
            Command(ExportVideo),
            Separator,
            Command(Quit),
        ],
        MenuId::Edit => &[
            Command(Undo),
            Command(Redo),
            Separator,
            Command(CopyClips),
            Command(PasteClips),
            Command(DuplicateClips),
            Command(ConcatClips),
            Separator,
            Command(SplitClip),
            Command(SeparateAudio),
            Command(DeleteClip),
            Separator,
            Command(FocusSearch),
        ],
        MenuId::Project => &[Command(ProjectInfo), Command(ProjectSettings)],
        MenuId::Timeline => &[
            Command(TogglePlayback),
            Command(PreviousFrame),
            Command(NextFrame),
            Separator,
            Command(ZoomIn),
            Command(ZoomOut),
            Command(ZoomReset),
            Separator,
            Command(AddVideoTrack),
            Command(AddAudioTrack),
            Command(RemoveTrack),
            Separator,
            Command(ToggleSnap),
        ],
        MenuId::View => &[
            Command(ToggleMediaPanel),
            Command(ToggleInspector),
            Command(ToggleTimeline),
            Command(ToggleStatusBar),
        ],
        MenuId::Help => &[Command(Shortcuts), Command(About)],
    }
}

/// 生成快捷键一览所需的命令列表（只包含有快捷键的命令）。
pub fn shortcuts() -> Vec<CommandId> {
    use CommandId::*;
    vec![
        NewProject,
        OpenProject,
        SaveProject,
        SaveProjectAs,
        ImportMedia,
        ExportVideo,
        Undo,
        Redo,
        CopyClips,
        PasteClips,
        DuplicateClips,
        FocusSearch,
        SplitClip,
        DeleteClip,
        TogglePlayback,
        PreviousFrame,
        NextFrame,
        ToggleSnap,
        ZoomIn,
        ZoomOut,
        ZoomReset,
    ]
}
