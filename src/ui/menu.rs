//! 顶部菜单定义与下拉菜单渲染。

use gpui::prelude::*;
use gpui::*;

use crate::core::commands::{self, CommandId, CommandStatus, MenuId};
use crate::ui::app::FrameTaleApp;
use crate::ui::theme::{Theme, layout};
use crate::ui::widgets::tag;

/// 菜单条目。
#[derive(Clone, Copy, Debug)]
pub enum MenuEntry {
    Command(CommandId),
    Separator,
}

use CommandId::*;
use MenuEntry::*;

const FILE_MENU: &[MenuEntry] = &[
    Command(NewProject),
    Command(OpenProject),
    Command(SaveProject),
    Command(SaveProjectAs),
    Separator,
    Command(ImportMedia),
    Separator,
    Command(ExportVideo),
    Separator,
    Command(Exit),
];

const EDIT_MENU: &[MenuEntry] = &[
    Command(Undo),
    Command(Redo),
    Separator,
    Command(AddSelectedAssetToTimeline),
    Command(DeleteSelectedClip),
    Separator,
    Command(SplitAtPlayhead),
];

const PROJECT_MENU: &[MenuEntry] = &[Command(ProjectSettings)];

const TIMELINE_MENU: &[MenuEntry] = &[
    Command(ToolSelect),
    Command(ToolSplit),
    Separator,
    Command(ToggleSnapping),
    Separator,
    Command(ZoomIn),
    Command(ZoomOut),
    Command(ZoomFit),
    Separator,
    Command(AddVideoTrack),
    Command(AddAudioTrack),
];

const VIEW_MENU: &[MenuEntry] = &[
    Command(ToggleMediaPanel),
    Command(ToggleInspectorPanel),
    Command(ToggleTimelinePanel),
    Separator,
    Command(ResetLayout),
    Separator,
    Command(ToggleFullscreen),
];

const HELP_MENU: &[MenuEntry] = &[Command(ShowShortcuts), Command(ShowAbout)];

/// 返回某个顶部菜单的条目列表。
pub fn menu_entries(menu: MenuId) -> &'static [MenuEntry] {
    match menu {
        MenuId::File => FILE_MENU,
        MenuId::Edit => EDIT_MENU,
        MenuId::Project => PROJECT_MENU,
        MenuId::Timeline => TIMELINE_MENU,
        MenuId::View => VIEW_MENU,
        MenuId::Help => HELP_MENU,
    }
}

/// 菜单按钮的固定布局参数。
pub const MENU_BTN_W: f32 = 46.0;

/// 顶部导航中菜单按钮组的起始 x 坐标。
///
/// 由左侧固定布局推导：padding 14 + logo 20 + gap 10 + 字标 72 + gap 10 + 分隔线 1 + gap 10。
pub const MENU_START_X: f32 = 137.0;

/// 菜单下拉层的左上角位置。
pub fn menu_popup_position(menu: MenuId) -> Point<Pixels> {
    let index = MenuId::ALL.iter().position(|m| *m == menu).unwrap_or(0) as f32;
    point(
        px(MENU_START_X + index * MENU_BTN_W),
        px(layout::NAV_H + 2.0),
    )
}

impl FrameTaleApp {
    /// 渲染当前展开的下拉菜单（浮层）。
    pub(crate) fn render_menu_popup(
        &self,
        menu: MenuId,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let entries = menu_entries(menu);
        let position = menu_popup_position(menu);

        deferred(
            anchored()
                .anchor(Anchor::TopLeft)
                .position(position)
                .snap_to_window_with_margin(px(8.0))
                .child(
                    div()
                        .id("menu-popup")
                        .occlude()
                        .w(px(280.0))
                        .p(px(4.0))
                        .rounded(px(6.0))
                        .bg(Theme::bg_panel_2())
                        .border_1()
                        .border_color(Theme::border())
                        .shadow_lg()
                        .flex()
                        .flex_col()
                        .on_mouse_down_out(cx.listener(|this, event: &MouseDownEvent, _, cx| {
                            // 点击顶部导航区域时交给导航按钮自行切换菜单，不在此处关闭
                            if event.position.y.as_f32() >= layout::NAV_H {
                                if this.state.ui.open_menu.is_some() {
                                    this.state.ui.open_menu = None;
                                    cx.notify();
                                }
                            }
                        }))
                        .children(entries.iter().enumerate().map(|(index, entry)| {
                            match entry {
                                Separator => div()
                                    .h(px(1.0))
                                    .mx(px(6.0))
                                    .my(px(4.0))
                                    .bg(Theme::border())
                                    .into_any_element(),
                                Command(cmd) => {
                                    self.render_menu_item(*cmd, index, cx).into_any_element()
                                }
                            }
                        })),
                ),
        )
        .priority(20)
    }

    fn render_menu_item(
        &self,
        cmd: CommandId,
        index: usize,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let spec = commands::spec(cmd);
        let implemented = spec.status == CommandStatus::Implemented;
        let enabled = self.command_enabled(cmd);

        let text_color = if !enabled {
            Theme::text_disabled()
        } else if implemented {
            Theme::text_primary()
        } else {
            Theme::text_secondary()
        };

        let base = div()
            .id(("menu-item", index))
            .h(px(28.0))
            .px(px(8.0))
            .rounded(px(4.0))
            .flex()
            .items_center()
            .gap(px(8.0))
            .text_size(px(12.0))
            .text_color(text_color)
            .child(spec.label)
            .child(div().flex_1());

        // 未实现的功能始终可点击，用于给出明确提示；已实现但当前不可用的功能置灰。
        let clickable = !implemented || enabled;

        let base = if clickable {
            base.cursor_pointer()
                .hover(|s| s.bg(Theme::bg_pressed()))
                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                    this.dispatch(cmd, window, cx);
                }))
        } else {
            base
        };

        base.when(!implemented, |d| d.child(tag("未实现", Theme::warning())))
            .when(implemented && !spec.shortcut.is_empty(), |d| {
                d.child(
                    div()
                        .font_family(Theme::FONT_MONO)
                        .text_size(px(11.0))
                        .text_color(if enabled {
                            Theme::text_secondary()
                        } else {
                            Theme::text_disabled()
                        })
                        .child(spec.shortcut),
                )
            })
    }
}
