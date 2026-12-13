//! 应用级动作定义（GPUI Action）。
//!
//! 快捷键绑定到这些 Action，再由根视图统一分发到命令层。

use gpui::actions;

actions!(
    frametale,
    [
        NewProject,
        OpenProject,
        SaveProject,
        ImportMedia,
        ExportVideo,
        Undo,
        Redo,
        TogglePlayback,
        FocusSearch,
        CloseOverlay,
        PreviousFrame,
        NextFrame,
        DeleteClip,
        ZoomIn,
        ZoomOut,
        ZoomReset,
    ]
);
