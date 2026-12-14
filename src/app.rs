//! 应用启动引导：主题、快捷键、主窗口。

use gpui::{
    px, size, App, AppContext, KeyBinding, TaskExt, TitlebarOptions, WindowBounds, WindowOptions,
};

use crate::core::actions;
use crate::core::theme::Theme;
use crate::ui::workbench::{Workbench, CUSTOM_TITLEBAR, MIN_WINDOW_HEIGHT, MIN_WINDOW_WIDTH};

/// 启动 FrameTale 主窗口。
pub fn run() {
    gpui_platform::application().run(|cx: &mut App| {
        Theme::init(cx);
        register_key_bindings(cx);

        let bounds = gpui::Bounds::centered(None, size(px(1440.0), px(900.0)), cx);

        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            window_min_size: Some(size(px(MIN_WINDOW_WIDTH), px(MIN_WINDOW_HEIGHT))),
            titlebar: Some(TitlebarOptions {
                title: Some("帧语 FrameTale".into()),
                appears_transparent: CUSTOM_TITLEBAR,
                traffic_light_position: None,
            }),
            ..Default::default()
        };

        cx.open_window(options, |window, cx| {
            cx.new(|cx| Workbench::new(window, cx))
        })
        .detach_and_log_err(cx);

        cx.activate(true);
    });
}

fn register_key_bindings(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("ctrl-n", actions::NewProject, None),
        KeyBinding::new("ctrl-o", actions::OpenProject, None),
        KeyBinding::new("ctrl-s", actions::SaveProject, None),
        KeyBinding::new("ctrl-i", actions::ImportMedia, None),
        KeyBinding::new("ctrl-e", actions::ExportVideo, None),
        KeyBinding::new("ctrl-z", actions::Undo, None),
        KeyBinding::new("ctrl-shift-z", actions::Redo, None),
        KeyBinding::new("ctrl-y", actions::Redo, None),
        KeyBinding::new("ctrl-c", actions::CopyClips, None),
        KeyBinding::new("ctrl-v", actions::PasteClips, None),
        KeyBinding::new("ctrl-d", actions::DuplicateClips, None),
        KeyBinding::new("ctrl-b", actions::SplitClip, None),
        KeyBinding::new("ctrl-f", actions::FocusSearch, None),
        KeyBinding::new("space", actions::TogglePlayback, None),
        KeyBinding::new("left", actions::PreviousFrame, None),
        KeyBinding::new("right", actions::NextFrame, None),
        KeyBinding::new("delete", actions::DeleteClip, None),
        KeyBinding::new("ctrl-=", actions::ZoomIn, None),
        KeyBinding::new("ctrl--", actions::ZoomOut, None),
        KeyBinding::new("ctrl-0", actions::ZoomReset, None),
        KeyBinding::new("escape", actions::CloseOverlay, None),
    ]);
}
