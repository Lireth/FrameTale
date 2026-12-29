//! 线性图标集合 —— 对应设计稿中的 46 枚 SVG 图标。

use gpui::prelude::*;
use gpui::{Rgba, Svg, px, svg};

/// 图标集合与设计稿 46 枚线性图标保持完整对应（部分预留图标供后续功能使用）。
#[allow(dead_code)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Icon {
    Audio,
    CapClose,
    Check,
    ChevronDown,
    ChevronRight,
    Clock,
    Close,
    Cursor,
    Error,
    Export,
    Eye,
    FilePlus,
    Film,
    Fit,
    Folder,
    FrameNext,
    FramePrev,
    Image,
    Import,
    Info,
    Keyboard,
    Link,
    Lock,
    Logo,
    Magnet,
    Max,
    Min,
    More,
    Mute,
    Pause,
    Play,
    Plus,
    Redo,
    Refresh,
    Save,
    Scissors,
    Search,
    Settings,
    Sliders,
    Spinner,
    Trash,
    Undo,
    Volume,
    Warning,
    ZoomIn,
    ZoomOut,
}

impl Icon {
    /// 资源路径（相对于内嵌 `Assets` 的根）。
    pub fn path(self) -> &'static str {
        match self {
            Icon::Audio => "icons/audio.svg",
            Icon::CapClose => "icons/cap-close.svg",
            Icon::Check => "icons/check.svg",
            Icon::ChevronDown => "icons/chevron-down.svg",
            Icon::ChevronRight => "icons/chevron-right.svg",
            Icon::Clock => "icons/clock.svg",
            Icon::Close => "icons/close.svg",
            Icon::Cursor => "icons/cursor.svg",
            Icon::Error => "icons/error.svg",
            Icon::Export => "icons/export.svg",
            Icon::Eye => "icons/eye.svg",
            Icon::FilePlus => "icons/file-plus.svg",
            Icon::Film => "icons/film.svg",
            Icon::Fit => "icons/fit.svg",
            Icon::Folder => "icons/folder.svg",
            Icon::FrameNext => "icons/frame-next.svg",
            Icon::FramePrev => "icons/frame-prev.svg",
            Icon::Image => "icons/image.svg",
            Icon::Import => "icons/import.svg",
            Icon::Info => "icons/info.svg",
            Icon::Keyboard => "icons/keyboard.svg",
            Icon::Link => "icons/link.svg",
            Icon::Lock => "icons/lock.svg",
            Icon::Logo => "icons/logo.svg",
            Icon::Magnet => "icons/magnet.svg",
            Icon::Max => "icons/max.svg",
            Icon::Min => "icons/min.svg",
            Icon::More => "icons/more.svg",
            Icon::Mute => "icons/mute.svg",
            Icon::Pause => "icons/pause.svg",
            Icon::Play => "icons/play.svg",
            Icon::Plus => "icons/plus.svg",
            Icon::Redo => "icons/redo.svg",
            Icon::Refresh => "icons/refresh.svg",
            Icon::Save => "icons/save.svg",
            Icon::Scissors => "icons/scissors.svg",
            Icon::Search => "icons/search.svg",
            Icon::Settings => "icons/settings.svg",
            Icon::Sliders => "icons/sliders.svg",
            Icon::Spinner => "icons/spinner.svg",
            Icon::Trash => "icons/trash.svg",
            Icon::Undo => "icons/undo.svg",
            Icon::Volume => "icons/volume.svg",
            Icon::Warning => "icons/warning.svg",
            Icon::ZoomIn => "icons/zoom-in.svg",
            Icon::ZoomOut => "icons/zoom-out.svg",
        }
    }

    /// 构造指定尺寸与颜色的图标元素。
    pub fn render(self, size: f32, color: Rgba) -> Svg {
        svg().path(self.path()).size(px(size)).text_color(color)
    }
}
