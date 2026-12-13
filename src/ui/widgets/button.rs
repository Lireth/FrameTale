//! 按钮控件：主按钮 / 次按钮 / 幽灵按钮 / 图标按钮。
//!
//! 未实现或不可用的按钮统一降低对比度，且不会绑定点击回调，
//! 保证“看起来不可用”与“实际不可用”一致。

use gpui::prelude::*;
use gpui::{div, px, Div, InteractiveElement, Stateful};

use crate::core::icons::{icon, Icon};
use crate::core::theme::{metrics, radius, weight, Theme, FONT_UI};

/// 按钮视觉变体。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ButtonVariant {
    Primary,
    Secondary,
    Ghost,
}

/// 图标按钮。
pub fn icon_button(
    id: impl Into<gpui::ElementId>,
    theme: &Theme,
    kind: Icon,
    enabled: bool,
    active: bool,
) -> Stateful<Div> {
    let hover_bg = theme.bg_panel_2;
    let foreground = if !enabled {
        theme.text_disabled
    } else if active {
        theme.accent
    } else {
        theme.text_secondary
    };

    let element = div()
        .id(id.into())
        .flex()
        .items_center()
        .justify_center()
        .flex_shrink_0()
        .w(px(metrics::ICON_BUTTON))
        .h(px(metrics::ICON_BUTTON))
        .rounded(px(radius::CONTROL))
        .child(icon(kind, 16.0, foreground));

    if enabled {
        element
            .cursor_pointer()
            .hover(move |style| style.bg(hover_bg))
    } else {
        element
    }
}

/// 带文字的按钮。
pub fn text_button(
    id: impl Into<gpui::ElementId>,
    theme: &Theme,
    label: &str,
    kind: Option<Icon>,
    variant: ButtonVariant,
    enabled: bool,
) -> Stateful<Div> {
    let (background, border, foreground, hover_bg) = match (variant, enabled) {
        (ButtonVariant::Primary, true) => (
            theme.accent,
            theme.accent,
            theme.text_inverse,
            theme.accent_hover,
        ),
        (ButtonVariant::Primary, false) => (
            theme.accent_dim,
            theme.accent_dim,
            theme.accent_dim_text,
            theme.accent_dim,
        ),
        (ButtonVariant::Secondary, true) => (
            theme.bg_panel_2,
            theme.border,
            theme.text_primary,
            theme.bg_hover,
        ),
        (ButtonVariant::Secondary, false) => (
            theme.bg_panel,
            theme.border_faint,
            theme.text_disabled,
            theme.bg_panel,
        ),
        (ButtonVariant::Ghost, true) => (
            theme.bg_primary,
            theme.bg_primary,
            theme.text_secondary,
            theme.bg_panel_2,
        ),
        (ButtonVariant::Ghost, false) => (
            theme.bg_primary,
            theme.bg_primary,
            theme.text_disabled,
            theme.bg_primary,
        ),
    };

    let is_primary = variant == ButtonVariant::Primary;

    let mut element = div()
        .id(id.into())
        .flex()
        .items_center()
        .justify_center()
        .gap(px(6.0))
        .flex_shrink_0()
        .h(px(28.0))
        .px(px(if is_primary { 12.0 } else { 10.0 }))
        .rounded(px(radius::CONTROL))
        .bg(background)
        .border_1()
        .border_color(border)
        .text_size(px(13.0))
        .font_family(FONT_UI)
        .font_weight(if is_primary {
            weight::SEMIBOLD
        } else {
            weight::MEDIUM
        })
        .text_color(foreground)
        .child(label.to_string());

    if let Some(kind) = kind {
        element = element.child(icon(kind, 16.0, foreground));
    }

    if enabled {
        element
            .cursor_pointer()
            .hover(move |style| style.bg(hover_bg))
    } else {
        element
    }
}

/// 小号文字按钮（面板头使用）。
pub fn small_button(
    id: impl Into<gpui::ElementId>,
    theme: &Theme,
    label: &str,
    kind: Option<Icon>,
    enabled: bool,
) -> Stateful<Div> {
    let foreground = if enabled {
        theme.text_primary
    } else {
        theme.text_disabled
    };
    let hover_bg = theme.bg_hover;

    let mut element = div()
        .id(id.into())
        .flex()
        .items_center()
        .justify_center()
        .gap(px(6.0))
        .flex_shrink_0()
        .h(px(28.0))
        .px(px(10.0))
        .rounded(px(radius::CONTROL))
        .bg(theme.bg_panel_2)
        .border_1()
        .border_color(theme.border)
        .text_size(px(12.0))
        .text_color(foreground)
        .child(label.to_string());

    if let Some(kind) = kind {
        element = element.child(icon(kind, 14.0, foreground));
    }

    if enabled {
        element
            .cursor_pointer()
            .hover(move |style| style.bg(hover_bg))
    } else {
        element
    }
}
