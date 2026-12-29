//! 通用控件：按钮、图标按钮、标签、文本输入辅助。

use gpui::prelude::*;
use gpui::*;

use crate::ui::icons::Icon;
use crate::ui::theme::Theme;

/// 小标签（如「未实现」）。
pub fn tag(text: impl Into<SharedString>, color: Rgba) -> Div {
    div()
        .flex_none()
        .px(px(4.0))
        .py(px(1.0))
        .rounded(px(3.0))
        .border_1()
        .border_color(color.opacity(0.45))
        .text_size(px(10.0))
        .line_height(px(14.0))
        .text_color(color)
        .child(text.into())
}

/// 28×28 图标按钮，支持激活态与禁用态。
pub fn icon_btn(
    id: impl Into<ElementId>,
    icon: Icon,
    active: bool,
    disabled: bool,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    let icon_color = if disabled {
        Theme::text_disabled()
    } else if active {
        Theme::accent()
    } else {
        Theme::text_secondary()
    };

    let base = div()
        .id(id)
        .flex_none()
        .size(px(28.0))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(6.0))
        .when(active && !disabled, |d| {
            d.bg(Theme::bg_panel_2())
                .border_1()
                .border_color(Theme::border())
        })
        .child(icon.render(16.0, icon_color));

    if disabled {
        base
    } else {
        base.cursor_pointer()
            .hover(|s| s.bg(Theme::bg_hover()))
            .active(|s| s.bg(Theme::bg_pressed()))
            .on_click(on_click)
    }
}

/// 20×20 轨道头小按钮。
pub fn track_toggle_btn(
    id: impl Into<ElementId>,
    icon: Icon,
    on: bool,
    color_override: Option<Rgba>,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    let color = color_override.unwrap_or(if on {
        Theme::accent()
    } else {
        Theme::text_secondary()
    });
    div()
        .id(id)
        .flex_none()
        .size(px(20.0))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(4.0))
        .cursor_pointer()
        .when(on, |d| d.bg(Theme::bg_panel_2()))
        .hover(|s| s.bg(Theme::bg_hover()))
        .on_click(on_click)
        .child(icon.render(16.0, color))
}

/// 窗口标题栏按钮（最小化 / 最大化 / 关闭）。
pub fn caption_btn(
    id: &'static str,
    icon: Icon,
    close: bool,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    div()
        .id(id)
        .flex_none()
        .w(px(46.0))
        .h(px(layout_nav_h()))
        .flex()
        .items_center()
        .justify_center()
        .cursor_pointer()
        .hover(move |s| {
            if close {
                s.bg(rgb(0xC42B1C))
            } else {
                s.bg(Theme::bg_panel_2())
            }
        })
        .active(|s| s.bg(Theme::bg_pressed()))
        .on_click(on_click)
        .child(icon.render(10.0, Theme::text_secondary()))
}

fn layout_nav_h() -> f32 {
    crate::ui::theme::layout::NAV_H
}

/// 次级按钮（h 28，r 6，px 12）。
pub fn btn_secondary(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    icon: Option<Icon>,
    disabled: bool,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    let text_color = if disabled {
        Theme::text_disabled()
    } else {
        Theme::text_primary()
    };
    let base = div()
        .id(id)
        .flex_none()
        .h(px(28.0))
        .px(px(12.0))
        .rounded(px(6.0))
        .border_1()
        .flex()
        .items_center()
        .gap(px(6.0))
        .text_size(px(13.0))
        .text_color(text_color)
        .when(disabled, |d| {
            d.bg(Theme::bg_panel()).border_color(Theme::border_faint())
        })
        .when(!disabled, |d| {
            d.bg(Theme::bg_panel_2()).border_color(Theme::border())
        })
        .when(icon.is_some(), |d| {
            d.child(icon.expect("checked").render(16.0, text_color))
        })
        .child(label.into());

    if disabled {
        base
    } else {
        base.cursor_pointer()
            .hover(|s| s.bg(Theme::bg_hover()).border_color(Theme::border_strong()))
            .active(|s| s.bg(Theme::bg_pressed()))
            .on_click(on_click)
    }
}

/// 小号次级按钮（h 28，px 10，字号 12）。
pub fn btn_small_secondary(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    icon: Option<Icon>,
    disabled: bool,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    let text_color = if disabled {
        Theme::text_disabled()
    } else {
        Theme::text_primary()
    };
    let base = div()
        .id(id)
        .flex_none()
        .h(px(28.0))
        .px(px(10.0))
        .rounded(px(6.0))
        .border_1()
        .flex()
        .items_center()
        .gap(px(6.0))
        .text_size(px(12.0))
        .text_color(text_color)
        .when(disabled, |d| {
            d.bg(Theme::bg_panel()).border_color(Theme::border_faint())
        })
        .when(!disabled, |d| {
            d.bg(Theme::bg_panel_2()).border_color(Theme::border())
        })
        .when(icon.is_some(), |d| {
            d.child(icon.expect("checked").render(16.0, text_color))
        })
        .child(label.into());

    if disabled {
        base
    } else {
        base.cursor_pointer()
            .hover(|s| s.bg(Theme::bg_hover()).border_color(Theme::border_strong()))
            .active(|s| s.bg(Theme::bg_pressed()))
            .on_click(on_click)
    }
}

/// 主操作按钮（琥珀金实心）。
pub fn btn_primary(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    icon: Option<Icon>,
    trailing: Option<&'static str>,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    div()
        .id(id)
        .flex_none()
        .h(px(28.0))
        .px(px(12.0))
        .rounded(px(6.0))
        .flex()
        .items_center()
        .gap(px(6.0))
        .bg(Theme::accent())
        .text_size(px(13.0))
        .font_weight(Theme::WEIGHT_SEMIBOLD)
        .text_color(Theme::text_inverse())
        .cursor_pointer()
        .hover(|s| s.bg(Theme::accent_hover()))
        .active(|s| s.bg(Theme::accent_pressed()))
        .on_click(on_click)
        .when(icon.is_some(), |d| {
            d.child(icon.expect("checked").render(16.0, Theme::text_inverse()))
        })
        .child(label.into())
        .when(trailing.is_some(), |d| {
            d.child(
                div()
                    .ml(px(2.0))
                    .px(px(4.0))
                    .py(px(1.0))
                    .rounded(px(3.0))
                    .border_1()
                    .border_color(Theme::text_inverse().opacity(0.35))
                    .text_size(px(10.0))
                    .line_height(px(13.0))
                    .font_weight(Theme::WEIGHT_NORMAL)
                    .child(trailing.expect("checked")),
            )
        })
}

/// 时间线工具条按钮（图标 + 文字）。
pub fn tool_btn(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    icon: Icon,
    active: bool,
    planned: bool,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    let text_color = if active {
        Theme::text_primary()
    } else if planned {
        Theme::text_disabled()
    } else {
        Theme::text_secondary()
    };
    let icon_color = if active {
        Theme::accent()
    } else if planned {
        Theme::text_disabled()
    } else {
        Theme::text_secondary()
    };
    div()
        .id(id)
        .flex_none()
        .h(px(28.0))
        .pl(px(8.0))
        .pr(px(10.0))
        .rounded(px(6.0))
        .flex()
        .items_center()
        .gap(px(6.0))
        .text_size(px(12.0))
        .text_color(text_color)
        .border_1()
        .when(active, |d| {
            d.bg(Theme::bg_panel_2()).border_color(Theme::border())
        })
        .when(!active, |d| d.border_color(gpui::transparent_black()))
        .cursor_pointer()
        .hover(|s| s.bg(Theme::bg_panel_2()).text_color(Theme::text_primary()))
        .on_click(on_click)
        .child(icon.render(16.0, icon_color))
        .child(label.into())
        .when(planned, |d| d.child(tag("未实现", Theme::warning())))
}

/// 1px 分隔线。
pub fn rule() -> Div {
    div().h(px(1.0)).w_full().flex_none().bg(Theme::border())
}

/// 键盘提示。
pub fn kbd(text: impl Into<SharedString>) -> Div {
    div()
        .font_family(Theme::FONT_MONO)
        .text_size(px(11.0))
        .text_color(Theme::text_disabled())
        .child(text.into())
}

/// 文本输入框按键处理结果。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextKeyOutcome {
    Edited,
    Submit,
    Cancel,
    Ignored,
}

/// 将按键事件应用到单行文本缓冲区（用于搜索框与对话框输入框）。
pub fn apply_text_keystroke(text: &mut String, event: &KeyDownEvent) -> TextKeyOutcome {
    let keystroke = &event.keystroke;
    if keystroke.modifiers.control || keystroke.modifiers.platform || keystroke.modifiers.alt {
        return TextKeyOutcome::Ignored;
    }
    match keystroke.key.as_str() {
        "backspace" => {
            if text.pop().is_some() {
                TextKeyOutcome::Edited
            } else {
                TextKeyOutcome::Ignored
            }
        }
        "enter" => TextKeyOutcome::Submit,
        "escape" => TextKeyOutcome::Cancel,
        _ => match keystroke.key_char.as_deref() {
            Some(chars) if !chars.is_empty() => {
                let filtered: String = chars.chars().filter(|c| !c.is_control()).collect();
                if filtered.is_empty() {
                    TextKeyOutcome::Ignored
                } else {
                    text.push_str(&filtered);
                    TextKeyOutcome::Edited
                }
            }
            _ => TextKeyOutcome::Ignored,
        },
    }
}
