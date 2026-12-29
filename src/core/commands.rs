//! 命令系统：集中定义全部命令的标识、名称、快捷键、描述与实现状态。
//!
//! 界面上的菜单、工具栏、时间线工具条都从这里读取元数据；
//! 尚未实现的命令标记为 [`CommandStatus::Planned`]，点击时明确提示「未实现」，
//! 不会伪造成功结果。

/// 命令唯一标识。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum CommandId {
    // 文件
    NewProject,
    OpenProject,
    SaveProject,
    SaveProjectAs,
    ImportMedia,
    ExportVideo,
    Exit,
    // 编辑
    Undo,
    Redo,
    AddSelectedAssetToTimeline,
    DeleteSelectedClip,
    SplitAtPlayhead,
    // 项目
    ProjectSettings,
    // 时间线
    ToolSelect,
    ToolSplit,
    ToggleSnapping,
    ZoomIn,
    ZoomOut,
    ZoomFit,
    AddVideoTrack,
    AddAudioTrack,
    // 视图
    ToggleMediaPanel,
    ToggleInspectorPanel,
    ToggleTimelinePanel,
    ResetLayout,
    ToggleFullscreen,
    // 帮助
    ShowShortcuts,
    ShowAbout,
}

/// 命令的实现状态。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CommandStatus {
    /// 已实现：执行真实逻辑。
    Implemented,
    /// 规划中：本轮未实现，界面需明确标识。
    Planned,
}

impl CommandStatus {
    pub fn is_implemented(self) -> bool {
        self == CommandStatus::Implemented
    }
}

/// 命令元数据。
#[derive(Clone, Copy, Debug)]
pub struct CommandSpec {
    pub id: CommandId,
    pub label: &'static str,
    pub shortcut: &'static str,
    pub status: CommandStatus,
    pub description: &'static str,
}

const fn implemented(
    id: CommandId,
    label: &'static str,
    shortcut: &'static str,
    description: &'static str,
) -> CommandSpec {
    CommandSpec {
        id,
        label,
        shortcut,
        status: CommandStatus::Implemented,
        description,
    }
}

const fn planned(
    id: CommandId,
    label: &'static str,
    shortcut: &'static str,
    description: &'static str,
) -> CommandSpec {
    CommandSpec {
        id,
        label,
        shortcut,
        status: CommandStatus::Planned,
        description,
    }
}

/// 命令目录：全部命令的单一事实来源。
pub const CATALOG: &[CommandSpec] = &[
    // ---------------- 文件 ----------------
    implemented(
        CommandId::NewProject,
        "新建项目",
        "Ctrl+N",
        "创建一个空项目并重置工作台",
    ),
    implemented(
        CommandId::OpenProject,
        "打开项目…",
        "Ctrl+O",
        "从 .frametale 项目文件载入",
    ),
    implemented(
        CommandId::SaveProject,
        "保存项目",
        "Ctrl+S",
        "将当前项目保存为 .frametale 文件",
    ),
    implemented(
        CommandId::SaveProjectAs,
        "项目另存为…",
        "Ctrl+Alt+S",
        "将项目保存到新的位置",
    ),
    implemented(
        CommandId::ImportMedia,
        "导入素材…",
        "Ctrl+I",
        "选择本地视频、音频或图片文件并读取真实元数据",
    ),
    planned(
        CommandId::ExportVideo,
        "导出视频…",
        "Ctrl+E",
        "视频编码与导出管线将在后续版本接入",
    ),
    implemented(CommandId::Exit, "退出", "Alt+F4", "关闭 FrameTale"),
    // ---------------- 编辑 ----------------
    implemented(CommandId::Undo, "撤销", "Ctrl+Z", "撤销上一次项目修改"),
    implemented(CommandId::Redo, "重做", "Ctrl+Y", "重做上一次撤销的修改"),
    implemented(
        CommandId::AddSelectedAssetToTimeline,
        "添加到时间线",
        "Enter",
        "将媒体库中选中的素材追加到时间线轨道末尾",
    ),
    implemented(
        CommandId::DeleteSelectedClip,
        "删除选中片段",
        "Delete",
        "从时间线移除当前选中的片段",
    ),
    planned(
        CommandId::SplitAtPlayhead,
        "在播放头处分割",
        "Ctrl+K",
        "片段分割将在后续版本接入",
    ),
    // ---------------- 项目 ----------------
    implemented(
        CommandId::ProjectSettings,
        "项目设置…",
        "",
        "修改项目名称、分辨率与帧率",
    ),
    // ---------------- 时间线 ----------------
    implemented(
        CommandId::ToolSelect,
        "选择工具",
        "V",
        "选择与查看时间线元素",
    ),
    planned(
        CommandId::ToolSplit,
        "分割工具",
        "B",
        "分割工具将在后续版本接入",
    ),
    implemented(
        CommandId::ToggleSnapping,
        "吸附",
        "Ctrl+Shift+S",
        "拖动播放头时吸附到片段边界",
    ),
    implemented(
        CommandId::ZoomIn,
        "放大时间线",
        "Ctrl+=",
        "提高时间线缩放比例",
    ),
    implemented(
        CommandId::ZoomOut,
        "缩小时间线",
        "Ctrl+-",
        "降低时间线缩放比例",
    ),
    implemented(
        CommandId::ZoomFit,
        "适应项目时长",
        "Ctrl+0",
        "让整个项目时长恰好铺满时间线可视区域",
    ),
    implemented(
        CommandId::AddVideoTrack,
        "添加视频轨道",
        "",
        "在轨道列表顶部新增一条视频轨道",
    ),
    implemented(
        CommandId::AddAudioTrack,
        "添加音频轨道",
        "",
        "在轨道列表底部新增一条音频轨道",
    ),
    // ---------------- 视图 ----------------
    implemented(
        CommandId::ToggleMediaPanel,
        "显示媒体库",
        "",
        "显示或隐藏左侧媒体库面板",
    ),
    implemented(
        CommandId::ToggleInspectorPanel,
        "显示属性面板",
        "",
        "显示或隐藏右侧属性检查器",
    ),
    implemented(
        CommandId::ToggleTimelinePanel,
        "显示时间线",
        "",
        "显示或隐藏底部时间线面板",
    ),
    implemented(
        CommandId::ResetLayout,
        "重置布局",
        "",
        "恢复默认的面板显示与时间线缩放",
    ),
    implemented(
        CommandId::ToggleFullscreen,
        "切换全屏",
        "F11",
        "在全屏与窗口模式之间切换",
    ),
    // ---------------- 帮助 ----------------
    implemented(
        CommandId::ShowShortcuts,
        "键盘快捷键",
        "",
        "查看当前可用的键盘快捷键",
    ),
    implemented(
        CommandId::ShowAbout,
        "关于 FrameTale",
        "",
        "查看版本与运行环境信息",
    ),
];

/// 查询命令元数据。
pub fn spec(id: CommandId) -> &'static CommandSpec {
    CATALOG
        .iter()
        .find(|s| s.id == id)
        .expect("命令目录缺少对应条目")
}

/// 顶部菜单标识。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum MenuId {
    File,
    Edit,
    Project,
    Timeline,
    View,
    Help,
}

impl MenuId {
    pub const ALL: [MenuId; 6] = [
        MenuId::File,
        MenuId::Edit,
        MenuId::Project,
        MenuId::Timeline,
        MenuId::View,
        MenuId::Help,
    ];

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
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_menu_has_specs_and_planned_are_marked() {
        assert!(CATALOG.len() >= 20);
        assert_eq!(spec(CommandId::ExportVideo).status, CommandStatus::Planned);
        assert_eq!(
            spec(CommandId::SaveProject).status,
            CommandStatus::Implemented
        );
        assert!(
            spec(CommandId::ExportVideo)
                .description
                .contains("后续版本")
        );
    }

    #[test]
    fn catalog_has_unique_ids() {
        let mut ids: Vec<CommandId> = CATALOG.iter().map(|s| s.id).collect();
        let len = ids.len();
        ids.sort_by_key(|id| *id as u8);
        ids.dedup();
        assert_eq!(ids.len(), len);
    }
}
