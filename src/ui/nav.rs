//! 顶部导航栏：品牌、菜单、工具栏动作、窗口标题栏按钮。

use gpui::prelude::*;
use gpui::{div, px, Div, InteractiveElement, Stateful};

use crate::core::commands::{CommandId, MenuId};
use crate::core::icons::{icon, Icon};
use crate::core::state::AppState;
use crate::core::theme::{metrics, radius, weight, Theme, FONT_MONO};
use crate::ui::widgets::button::{icon_button, text_button, ButtonVariant};
use crate::ui::workbench::Workbench;

/// 渲染顶部导航。
pub fn render(
    state: &AppState,
    theme: &Theme,
    open_menu: Option<(MenuId, f32)>,
    custom_titlebar: bool,
    cx: &mut gpui::Context<Workbench>,
) -> Div {
    let mut nav = div()
        .flex()
        .items_center()
        .h(px(metrics::NAV_H))
        .w_full()
        .flex_shrink_0()
        .bg(theme.bg_primary)
        .border_b_1()
        .border_color(theme.border);

    // 品牌区
    nav = nav.child(
        div()
            .flex()
            .items_center()
            .gap(px(9.0))
            .pl(px(14.0))
            .child(icon(Icon::Logo, 20.0, theme.accent))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(1.0))
                    .child(
                        div()
                            .text_size(px(13.0))
                            .font_weight(weight::SEMIBOLD)
                            .text_color(theme.text_primary)
                            .child("帧语"),
                    )
                    .child(
                        div()
                            .font_family(FONT_MONO)
                            .text_size(px(8.0))
                            .text_color(theme.text_secondary)
                            .child("FRAMETALE"),
                    ),
            ),
    );

    // 分隔线
    nav = nav.child(
        div()
            .w(px(1.0))
            .h(px(16.0))
            .mx(px(14.0))
            .bg(theme.border)
            .flex_shrink_0(),
    );

    // 菜单
    let mut menus = div().flex().items_center().gap(px(2.0));
    for menu in MenuId::all() {
        let is_open = matches!(open_menu, Some((open, _)) if open == menu);
        let hover_bg = theme.bg_panel_2;
        let idle_color = theme.text_primary;
        let element = div()
            .id(("menu", menu as usize))
            .px(px(9.0))
            .h(px(26.0))
            .flex()
            .items_center()
            .rounded(px(radius::CLIP))
            .text_size(px(13.0))
            .text_color(if is_open { theme.accent } else { idle_color })
            .bg(if is_open {
                theme.bg_panel_2
            } else {
                theme.bg_primary
            })
            .cursor_pointer()
            .hover(move |style| style.bg(hover_bg))
            .on_click(
                cx.listener(move |this, event: &gpui::ClickEvent, _window, cx| {
                    this.toggle_menu(menu, f32::from(event.position().x), cx);
                }),
            )
            .child(menu.label());

        menus = menus.child(element);
    }
    nav = nav.child(menus);

    // 中间空白可拖拽区域（自定义标题栏时）
    let mut spacer = div().flex_1().h_full();
    if custom_titlebar {
        spacer = spacer.window_control_area(gpui::WindowControlArea::Drag);
    }
    nav = nav.child(spacer);

    // 工具栏动作
    nav = nav.child(
        div()
            .flex()
            .items_center()
            .gap(px(6.0))
            .pr(px(if custom_titlebar { 0.0 } else { 12.0 }))
            .child(action_icon_button(
                state,
                theme,
                CommandId::Undo,
                Icon::Undo,
                cx,
            ))
            .child(action_icon_button(
                state,
                theme,
                CommandId::Redo,
                Icon::Redo,
                cx,
            ))
            .child(div().w(px(1.0)).h(px(16.0)).mx(px(4.0)).bg(theme.border))
            .child(action_text_button(
                state,
                theme,
                CommandId::SaveProject,
                "保存",
                Some(Icon::Save),
                ButtonVariant::Secondary,
                cx,
            ))
            .child(action_text_button(
                state,
                theme,
                CommandId::ExportVideo,
                "导出视频",
                Some(Icon::Export),
                ButtonVariant::Primary,
                cx,
            )),
    );

    // 窗口控制按钮
    if custom_titlebar {
        nav = nav
            .child(caption_button(
                theme,
                Icon::Minimize,
                CaptionAction::Minimize,
                cx,
            ))
            .child(caption_button(
                theme,
                Icon::Maximize,
                CaptionAction::Maximize,
                cx,
            ))
            .child(caption_button(theme, Icon::Close, CaptionAction::Close, cx));
    }

    nav
}

fn action_icon_button(
    state: &AppState,
    theme: &Theme,
    command: CommandId,
    kind: Icon,
    cx: &mut gpui::Context<Workbench>,
) -> Stateful<Div> {
    let availability = command.availability(state);
    let enabled = availability.is_ready();
    let element = icon_button(("cmd", command as usize), theme, kind, enabled, false);

    if enabled {
        element.on_click(cx.listener(move |this, _event, window, cx| {
            this.dispatch(command, window, cx);
        }))
    } else {
        element
    }
}

fn action_text_button(
    state: &AppState,
    theme: &Theme,
    command: CommandId,
    label: &str,
    kind: Option<Icon>,
    variant: ButtonVariant,
    cx: &mut gpui::Context<Workbench>,
) -> Stateful<Div> {
    let availability = command.availability(state);
    let implemented = availability.is_implemented();
    // 已实现但不可用的按钮不绑定点击；未实现按钮仍可点击，用于给出明确说明。
    let clickable = implemented
        || matches!(
            availability,
            crate::core::commands::Availability::NotImplemented(_)
        );

    let element = text_button(
        ("cmd-text", command as usize),
        theme,
        label,
        kind,
        variant,
        availability.is_ready(),
    );

    if clickable {
        element.on_click(cx.listener(move |this, _event, window, cx| {
            this.dispatch(command, window, cx);
        }))
    } else {
        element
    }
}

#[derive(Clone, Copy, Debug)]
enum CaptionAction {
    Minimize,
    Maximize,
    Close,
}

fn caption_button(
    theme: &Theme,
    kind: Icon,
    action: CaptionAction,
    cx: &mut gpui::Context<Workbench>,
) -> Stateful<Div> {
    let is_close = matches!(action, CaptionAction::Close);
    let hover_bg = if is_close {
        theme.caption_close_hover
    } else {
        theme.bg_panel_2
    };
    let icon_color = theme.text_secondary;

    div()
        .id(("caption", action as usize))
        .flex()
        .items_center()
        .justify_center()
        .w(px(46.0))
        .h(px(metrics::NAV_H))
        .flex_shrink_0()
        .cursor_pointer()
        .hover(move |style| style.bg(hover_bg))
        .child(icon(kind, 12.0, icon_color))
        .on_click(cx.listener(move |this, _event, window, cx| match action {
            CaptionAction::Minimize => window.minimize_window(),
            CaptionAction::Maximize => window.zoom_window(),
            // 关闭前先确认未保存的修改，避免直接丢内容。
            CaptionAction::Close => this.request_quit(cx),
        }))
}

/// 菜单面板宽度。
pub const MENU_WIDTH: f32 = 232.0;
