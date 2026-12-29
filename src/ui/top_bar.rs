//! 顶部导航栏：品牌标识、主菜单、全局工具栏（撤销/重做/保存/导出）与窗口控制按钮。

use gpui::prelude::*;
use gpui::*;

use crate::core::commands::{CommandId, MenuId};
use crate::ui::app::FrameTaleApp;
use crate::ui::icons::Icon;
use crate::ui::menu::MENU_BTN_W;
use crate::ui::theme::{Theme, layout};
use crate::ui::widgets::{btn_primary, btn_secondary, caption_btn, icon_btn};

impl FrameTaleApp {
    pub(crate) fn render_top_bar(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        div()
            .flex_none()
            .h(px(layout::NAV_H))
            .w_full()
            .bg(Theme::bg_primary())
            .border_b_1()
            .border_color(Theme::border())
            .flex()
            .items_center()
            .child(
                // 品牌区：同时作为窗口拖动区域
                div()
                    .flex()
                    .items_center()
                    .gap(px(10.0))
                    .h_full()
                    .pl(px(14.0))
                    .window_control_area(WindowControlArea::Drag)
                    .child(Icon::Logo.render(20.0, Theme::accent()))
                    .child(
                        div()
                            .w(px(72.0))
                            .text_size(px(14.0))
                            .font_weight(Theme::WEIGHT_SEMIBOLD)
                            .text_color(Theme::text_primary())
                            .child("FrameTale"),
                    )
                    .child(div().w(px(1.0)).h(px(16.0)).bg(Theme::border()))
                    .child(div().w(px(10.0))),
            )
            .child(
                div().flex().items_center().h_full().children(
                    MenuId::ALL
                        .iter()
                        .enumerate()
                        .map(|(index, menu)| self.render_menu_button(index, *menu, cx)),
                ),
            )
            // 中间空白区域：窗口拖动区域
            .child(
                div()
                    .flex_1()
                    .h_full()
                    .min_w(px(16.0))
                    .window_control_area(WindowControlArea::Drag),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.0))
                    .pr(px(8.0))
                    .child(icon_btn(
                        "nav-undo",
                        Icon::Undo,
                        false,
                        !self.state.can_undo(),
                        cx.listener(|this, _: &ClickEvent, window, cx| {
                            this.dispatch(CommandId::Undo, window, cx);
                        }),
                    ))
                    .child(icon_btn(
                        "nav-redo",
                        Icon::Redo,
                        false,
                        !self.state.can_redo(),
                        cx.listener(|this, _: &ClickEvent, window, cx| {
                            this.dispatch(CommandId::Redo, window, cx);
                        }),
                    ))
                    .child(div().w(px(1.0)).h(px(16.0)).bg(Theme::border()).mx(px(4.0)))
                    .child(btn_secondary(
                        "nav-save",
                        "保存",
                        Some(Icon::Save),
                        false,
                        cx.listener(|this, _: &ClickEvent, window, cx| {
                            this.dispatch(CommandId::SaveProject, window, cx);
                        }),
                    ))
                    .child(btn_primary(
                        "nav-export",
                        "导出视频",
                        Some(Icon::Export),
                        Some("未实现"),
                        cx.listener(|this, _: &ClickEvent, window, cx| {
                            this.dispatch(CommandId::ExportVideo, window, cx);
                        }),
                    )),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .h_full()
                    .ml(px(8.0))
                    .child(caption_btn(
                        "cap-min",
                        Icon::Min,
                        false,
                        cx.listener(|_, _: &ClickEvent, window, _| {
                            window.minimize_window();
                        }),
                    ))
                    .child(caption_btn(
                        "cap-max",
                        Icon::Max,
                        false,
                        cx.listener(|_, _: &ClickEvent, window, _| {
                            crate::services::window::toggle_maximize(window);
                        }),
                    ))
                    .child(caption_btn(
                        "cap-close",
                        Icon::CapClose,
                        true,
                        cx.listener(|_, _: &ClickEvent, window, cx| {
                            let _ = window;
                            cx.quit();
                        }),
                    )),
            )
    }

    fn render_menu_button(
        &self,
        index: usize,
        menu: MenuId,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let is_open = self.state.ui.open_menu == Some(menu);
        div()
            .id(("menu-btn", index))
            .flex_none()
            .w(px(MENU_BTN_W))
            .h(px(28.0))
            .rounded(px(4.0))
            .flex()
            .items_center()
            .justify_center()
            .text_size(px(13.0))
            .text_color(if is_open {
                Theme::accent()
            } else {
                Theme::text_primary()
            })
            .when(is_open, |d| d.bg(Theme::bg_panel_2()))
            .cursor_pointer()
            .hover(|s| s.bg(Theme::bg_panel_2()).text_color(Theme::accent()))
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                this.state.ui.open_menu = if this.state.ui.open_menu == Some(menu) {
                    None
                } else {
                    Some(menu)
                };
                cx.notify();
            }))
            .child(menu.label())
    }
}
