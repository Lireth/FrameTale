//! 内嵌资源：将 `assets/icons/*.svg` 编译进可执行文件，供 GPUI 的 `svg()` 元素使用。
//!
//! 图标来自设计参考 `assets/UI/frametale-design-reference.html` 的 46 枚线性图标。

use std::borrow::Cow;

use anyhow::Result;
use gpui::{AssetSource, SharedString};

pub struct Assets;

macro_rules! icon_assets {
    ($($name:literal => $path:literal),* $(,)?) => {
        fn load_icon(path: &str) -> Option<&'static [u8]> {
            match path {
                $($path => Some(include_bytes!(concat!("../assets/icons/", $name, ".svg"))),)*
                _ => None,
            }
        }
    };
}

icon_assets! {
    "audio" => "icons/audio.svg",
    "cap-close" => "icons/cap-close.svg",
    "check" => "icons/check.svg",
    "chevron-down" => "icons/chevron-down.svg",
    "chevron-right" => "icons/chevron-right.svg",
    "clock" => "icons/clock.svg",
    "close" => "icons/close.svg",
    "cursor" => "icons/cursor.svg",
    "error" => "icons/error.svg",
    "export" => "icons/export.svg",
    "eye" => "icons/eye.svg",
    "file-plus" => "icons/file-plus.svg",
    "film" => "icons/film.svg",
    "fit" => "icons/fit.svg",
    "folder" => "icons/folder.svg",
    "frame-next" => "icons/frame-next.svg",
    "frame-prev" => "icons/frame-prev.svg",
    "image" => "icons/image.svg",
    "import" => "icons/import.svg",
    "info" => "icons/info.svg",
    "keyboard" => "icons/keyboard.svg",
    "link" => "icons/link.svg",
    "lock" => "icons/lock.svg",
    "logo" => "icons/logo.svg",
    "magnet" => "icons/magnet.svg",
    "max" => "icons/max.svg",
    "min" => "icons/min.svg",
    "more" => "icons/more.svg",
    "mute" => "icons/mute.svg",
    "pause" => "icons/pause.svg",
    "play" => "icons/play.svg",
    "plus" => "icons/plus.svg",
    "redo" => "icons/redo.svg",
    "refresh" => "icons/refresh.svg",
    "save" => "icons/save.svg",
    "scissors" => "icons/scissors.svg",
    "search" => "icons/search.svg",
    "settings" => "icons/settings.svg",
    "sliders" => "icons/sliders.svg",
    "spinner" => "icons/spinner.svg",
    "trash" => "icons/trash.svg",
    "undo" => "icons/undo.svg",
    "volume" => "icons/volume.svg",
    "warning" => "icons/warning.svg",
    "zoom-in" => "icons/zoom-in.svg",
    "zoom-out" => "icons/zoom-out.svg",
}

impl AssetSource for Assets {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        Ok(load_icon(path).map(Cow::Borrowed))
    }

    fn list(&self, path: &str) -> Result<Vec<SharedString>> {
        if path.is_empty() || path == "icons" {
            let mut names: Vec<SharedString> = Vec::new();
            for name in [
                "audio",
                "cap-close",
                "check",
                "chevron-down",
                "chevron-right",
                "clock",
                "close",
                "cursor",
                "error",
                "export",
                "eye",
                "file-plus",
                "film",
                "fit",
                "folder",
                "frame-next",
                "frame-prev",
                "image",
                "import",
                "info",
                "keyboard",
                "link",
                "lock",
                "logo",
                "magnet",
                "max",
                "min",
                "more",
                "mute",
                "pause",
                "play",
                "plus",
                "redo",
                "refresh",
                "save",
                "scissors",
                "search",
                "settings",
                "sliders",
                "spinner",
                "trash",
                "undo",
                "volume",
                "warning",
                "zoom-in",
                "zoom-out",
            ] {
                names.push(SharedString::from(format!("{name}.svg")));
            }
            return Ok(names);
        }
        Ok(Vec::new())
    }
}
