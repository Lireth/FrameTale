//! 线性图标系统。
//!
//! 图标以单色 SVG 资源内嵌进二进制，渲染时通过 `text_color` 着色，
//! 因此不需要任何运行时文件依赖。

use gpui::prelude::*;
use gpui::{px, svg, Rgba, Svg};

/// 图标枚举，覆盖工作台所需的全部线性图标。
///
/// 部分图标为后续面板预留，保持图标集合完整。
#[allow(dead_code)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Icon {
    Logo,
    Undo,
    Redo,
    Save,
    Export,
    Import,
    Search,
    Play,
    Pause,
    PrevFrame,
    NextFrame,
    Video,
    Audio,
    Image,
    Eye,
    EyeOff,
    Lock,
    Unlock,
    Volume,
    VolumeOff,
    Select,
    Split,
    Trash,
    Magnet,
    ZoomIn,
    ZoomOut,
    Plus,
    Folder,
    ChevronDown,
    Check,
    Close,
    Minimize,
    Maximize,
    Restore,
    Info,
    Warning,
    Layers,
    Film,
    Clock,
    Help,
    Grid,
    Reset,
    Playhead,
}

impl Icon {
    /// 内嵌的 SVG 字节。
    pub fn bytes(self) -> &'static [u8] {
        match self {
            Icon::Logo => include_bytes!("../../assets/icons/logo.svg"),
            Icon::Undo => include_bytes!("../../assets/icons/undo.svg"),
            Icon::Redo => include_bytes!("../../assets/icons/redo.svg"),
            Icon::Save => include_bytes!("../../assets/icons/save.svg"),
            Icon::Export => include_bytes!("../../assets/icons/export.svg"),
            Icon::Import => include_bytes!("../../assets/icons/import.svg"),
            Icon::Search => include_bytes!("../../assets/icons/search.svg"),
            Icon::Play => include_bytes!("../../assets/icons/play.svg"),
            Icon::Pause => include_bytes!("../../assets/icons/pause.svg"),
            Icon::PrevFrame => include_bytes!("../../assets/icons/prev-frame.svg"),
            Icon::NextFrame => include_bytes!("../../assets/icons/next-frame.svg"),
            Icon::Video => include_bytes!("../../assets/icons/video.svg"),
            Icon::Audio => include_bytes!("../../assets/icons/audio.svg"),
            Icon::Image => include_bytes!("../../assets/icons/image.svg"),
            Icon::Eye => include_bytes!("../../assets/icons/eye.svg"),
            Icon::EyeOff => include_bytes!("../../assets/icons/eye-off.svg"),
            Icon::Lock => include_bytes!("../../assets/icons/lock.svg"),
            Icon::Unlock => include_bytes!("../../assets/icons/unlock.svg"),
            Icon::Volume => include_bytes!("../../assets/icons/volume.svg"),
            Icon::VolumeOff => include_bytes!("../../assets/icons/volume-off.svg"),
            Icon::Select => include_bytes!("../../assets/icons/select.svg"),
            Icon::Split => include_bytes!("../../assets/icons/split.svg"),
            Icon::Trash => include_bytes!("../../assets/icons/trash.svg"),
            Icon::Magnet => include_bytes!("../../assets/icons/magnet.svg"),
            Icon::ZoomIn => include_bytes!("../../assets/icons/zoom-in.svg"),
            Icon::ZoomOut => include_bytes!("../../assets/icons/zoom-out.svg"),
            Icon::Plus => include_bytes!("../../assets/icons/plus.svg"),
            Icon::Folder => include_bytes!("../../assets/icons/folder.svg"),
            Icon::ChevronDown => include_bytes!("../../assets/icons/chevron-down.svg"),
            Icon::Check => include_bytes!("../../assets/icons/check.svg"),
            Icon::Close => include_bytes!("../../assets/icons/close.svg"),
            Icon::Minimize => include_bytes!("../../assets/icons/minimize.svg"),
            Icon::Maximize => include_bytes!("../../assets/icons/maximize.svg"),
            Icon::Restore => include_bytes!("../../assets/icons/restore.svg"),
            Icon::Info => include_bytes!("../../assets/icons/info.svg"),
            Icon::Warning => include_bytes!("../../assets/icons/warning.svg"),
            Icon::Layers => include_bytes!("../../assets/icons/layers.svg"),
            Icon::Film => include_bytes!("../../assets/icons/film.svg"),
            Icon::Clock => include_bytes!("../../assets/icons/clock.svg"),
            Icon::Help => include_bytes!("../../assets/icons/help.svg"),
            Icon::Grid => include_bytes!("../../assets/icons/grid.svg"),
            Icon::Reset => include_bytes!("../../assets/icons/reset.svg"),
            Icon::Playhead => include_bytes!("../../assets/icons/playhead.svg"),
        }
    }
}

/// 构建一个指定尺寸与颜色的图标元素。
pub fn icon(kind: Icon, size: f32, color: Rgba) -> Svg {
    svg()
        .data(kind.bytes())
        .w(px(size))
        .h(px(size))
        .flex_shrink_0()
        .text_color(color)
}
