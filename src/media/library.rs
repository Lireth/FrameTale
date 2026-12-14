//! 媒体库面板：分类、搜索、导入入口、素材列表。

use gpui::prelude::*;
use gpui::{div, img, px, Div, Entity, InteractiveElement, ObjectFit, Stateful};

use crate::core::icons::{icon, Icon};
use crate::core::state::{AppState, Selection};
use crate::core::theme::{metrics, radius, weight, Theme, FONT_MONO};
use crate::media::model::{MediaAsset, MediaFilter, MediaKind};
use crate::ui::widgets::button::small_button;
use crate::ui::widgets::element_id;
use crate::ui::widgets::text_field::TextField;
use crate::ui::workbench::Workbench;
use crate::utils::timecode::format_duration;

/// 素材卡片宽度（两列布局）。
const CARD_W: f32 = 124.0;
/// 缩略图高度。
const THUMB_H: f32 = 63.0;

/// 渲染媒体库面板。
pub fn render(
    state: &AppState,
    theme: &Theme,
    search: &Entity<TextField>,
    cx: &mut gpui::Context<Workbench>,
) -> Div {
    let library = div()
        .flex()
        .flex_col()
        .gap(px(12.0))
        .w(px(metrics::MEDIA_W))
        .h_full()
        .flex_shrink_0()
        .bg(theme.bg_panel)
        .border_r_1()
        .border_color(theme.border)
        .p(px(12.0));

    // 面板头
    let header = div()
        .flex()
        .items_center()
        .justify_between()
        .gap(px(8.0))
        .child(
            div()
                .text_size(px(16.0))
                .font_weight(weight::SEMIBOLD)
                .text_color(theme.text_primary)
                .child("媒体库"),
        )
        .child(
            small_button("import-media", theme, "导入素材", Some(Icon::Import), true).on_click(
                cx.listener(|this, _event, window, cx| {
                    this.dispatch(crate::core::commands::CommandId::ImportMedia, window, cx);
                }),
            ),
        );

    // 搜索框
    let search_row = div().child(search.clone());

    // 分类标签
    let mut tabs = div()
        .flex()
        .items_center()
        .gap(px(2.0))
        .h(px(28.0))
        .p(px(2.0))
        .w_full()
        .rounded(px(radius::CONTROL))
        .bg(theme.bg_input);

    for filter in [
        MediaFilter::All,
        MediaFilter::Video,
        MediaFilter::Audio,
        MediaFilter::Image,
    ] {
        let active = state.media.filter == filter;
        let count = state.media.count_of(filter);
        let idle_color = theme.text_secondary;
        let hover_color = theme.text_primary;
        let tab = div()
            .id(("media-tab", filter as usize))
            .flex_1()
            .h_full()
            .flex()
            .items_center()
            .justify_center()
            .gap(px(4.0))
            .rounded(px(radius::CLIP))
            .text_size(px(12.0))
            .text_color(if active {
                theme.text_primary
            } else {
                idle_color
            })
            .bg(if active {
                theme.bg_panel_2
            } else {
                theme.bg_input
            })
            .cursor_pointer()
            .hover(move |style| style.text_color(hover_color))
            .on_click(cx.listener(move |this, _event, _window, cx| {
                this.set_filter(filter, cx);
            }))
            .child(filter.label())
            .child(
                div()
                    .font_family(FONT_MONO)
                    .text_size(px(10.0))
                    .text_color(theme.text_disabled)
                    .child(count.to_string()),
            );
        tabs = tabs.child(tab);
    }

    // 素材列表（搜索关键词由输入框实体持有）
    let query = search.read(cx).text().to_string();
    let assets = state.media.filtered(&query);
    let mut list = div()
        .id("media-list")
        .flex()
        .flex_col()
        .flex_1()
        .min_h_0()
        .overflow_y_scroll();

    if state.importing > 0 {
        list = list.child(loading_row(state.importing, theme));
    }

    if assets.is_empty() {
        list = list.child(empty_state(&query, theme, cx));
    } else {
        let mut grid = div().flex().flex_wrap().gap(px(8.0));
        for asset in &assets {
            let selected = matches!(&state.selection, Selection::Asset(id) if *id == asset.id);
            grid = grid.child(asset_card(asset, selected, theme, cx));
        }
        list = list.child(grid);
    }

    let total = assets.len();
    let missing = state.media.missing_count();
    let footer_text = if state.importing > 0 {
        format!("正在导入 {} 个文件…", state.importing)
    } else if query.trim().is_empty() {
        format!("共 {total} 项素材")
    } else {
        format!("筛选出 {total} 项素材")
    };

    let mut footer = div()
        .flex_shrink_0()
        .flex()
        .items_center()
        .gap(px(6.0))
        .text_size(px(11.0))
        .child(div().text_color(theme.text_disabled).child(footer_text));

    if missing > 0 {
        footer = footer
            .child(div().w(px(1.0)).h(px(9.0)).bg(theme.border))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(3.0))
                    .child(icon(Icon::Warning, 10.0, theme.warning))
                    .child(
                        div()
                            .text_color(theme.warning)
                            .child(format!("{missing} 个文件缺失")),
                    ),
            );
    }

    library
        .child(header)
        .child(search_row)
        .child(tabs)
        .child(div().h(px(1.0)).w_full().bg(theme.border).flex_shrink_0())
        .child(list)
        .child(footer)
}

fn asset_card(
    asset: &MediaAsset,
    selected: bool,
    theme: &Theme,
    cx: &mut gpui::Context<Workbench>,
) -> Stateful<Div> {
    let thumb_bg = thumb_tint(asset.kind);
    let asset_id = asset.id;
    let hover_bg = theme.bg_panel_2;
    let name = asset.name.clone();
    let meta = asset.meta_line();

    let mut thumb = div()
        .relative()
        .h(px(THUMB_H))
        .w_full()
        .rounded(px(radius::CLIP))
        .overflow_hidden()
        .bg(thumb_bg)
        .flex()
        .items_center()
        .justify_center();

    match asset.thumbnail.as_ref() {
        Some(path) => {
            thumb = thumb.child(
                img(path.clone())
                    .w_full()
                    .h_full()
                    .object_fit(ObjectFit::Cover),
            );

            if asset.kind != MediaKind::Image {
                if let Some(duration) = asset.duration_ms {
                    thumb = thumb.child(
                        div()
                            .absolute()
                            .bottom(px(3.0))
                            .right(px(3.0))
                            .px(px(4.0))
                            .py(px(1.0))
                            .rounded(px(radius::CLIP))
                            .bg(gpui::rgba(0x0F1114CC))
                            .font_family(FONT_MONO)
                            .text_size(px(9.0))
                            .text_color(theme.text_primary)
                            .child(format_duration(duration)),
                    );
                }
            }
        }
        _ => {
            thumb = thumb.child(icon(asset.kind.icon(), 18.0, theme.text_disabled));
        }
    }

    if asset.missing {
        thumb = thumb.child(
            div()
                .absolute()
                .top(px(3.0))
                .left(px(3.0))
                .flex()
                .items_center()
                .gap(px(2.0))
                .px(px(4.0))
                .py(px(1.0))
                .rounded(px(radius::CLIP))
                .bg(theme.warning)
                .child(icon(Icon::Warning, 9.0, theme.text_inverse))
                .child(
                    div()
                        .text_size(px(9.0))
                        .font_weight(weight::MEDIUM)
                        .text_color(theme.text_inverse)
                        .child("缺失"),
                ),
        );
    }

    let mut card = div()
        .id(element_id("asset", asset_id))
        .flex()
        .flex_col()
        .gap(px(5.0))
        .p(px(6.0))
        .w(px(CARD_W))
        .rounded(px(radius::CONTROL))
        .bg(if selected {
            theme.bg_panel_2
        } else {
            theme.bg_panel
        })
        .border_1()
        .border_color(if selected {
            theme.accent
        } else {
            theme.bg_panel
        })
        .cursor_pointer()
        .hover(move |style| style.bg(hover_bg))
        .on_mouse_down(
            gpui::MouseButton::Left,
            cx.listener(move |this, event: &gpui::MouseDownEvent, _window, cx| {
                this.begin_library_pointer(asset_id, event.position, cx);
            }),
        )
        .on_click(
            cx.listener(move |this, event: &gpui::ClickEvent, _window, cx| {
                if event.click_count() >= 2 {
                    this.quick_add_asset(asset_id, cx);
                } else {
                    this.select_asset(asset_id, cx);
                }
            }),
        )
        .child(thumb)
        .child(
            div()
                .text_size(px(12.0))
                .text_color(if asset.missing {
                    theme.text_secondary
                } else {
                    theme.text_primary
                })
                .truncate()
                .child(name),
        )
        .child(
            div()
                .font_family(FONT_MONO)
                .text_size(px(11.0))
                .text_color(if asset.missing {
                    theme.warning
                } else {
                    theme.text_secondary
                })
                .truncate()
                .child(if asset.missing {
                    "源文件缺失".to_string()
                } else {
                    meta
                }),
        );

    if selected {
        card = card.border_1().border_color(theme.accent);
    }

    card
}

/// 导入进行中的提示行（真实反映后台探测进度，不是假动画）。
fn loading_row(count: usize, theme: &Theme) -> Div {
    div()
        .flex()
        .items_center()
        .gap(px(8.0))
        .w_full()
        .mb(px(8.0))
        .p(px(8.0))
        .rounded(px(radius::CONTROL))
        .bg(theme.bg_panel_2)
        .border_1()
        .border_color(theme.border)
        .child(icon(Icon::Clock, 14.0, theme.accent))
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(1.0))
                .child(
                    div()
                        .text_size(px(12.0))
                        .text_color(theme.text_primary)
                        .child(format!("正在导入 {count} 个文件")),
                )
                .child(
                    div()
                        .text_size(px(10.0))
                        .text_color(theme.text_disabled)
                        .child("正在用 FFprobe 读取元数据，完成后自动出现在素材列表"),
                ),
        )
}

fn thumb_tint(kind: MediaKind) -> gpui::Rgba {
    match kind {
        MediaKind::Video => gpui::rgb(0x2C3B4B),
        MediaKind::Audio => gpui::rgb(0x293E39),
        MediaKind::Image => gpui::rgb(0x333A45),
    }
}

fn empty_state(query: &str, theme: &Theme, cx: &mut gpui::Context<Workbench>) -> Div {
    let searching = !query.trim().is_empty();
    let (title, hint) = if searching {
        ("没有匹配的素材", "试试其他关键词，或清空搜索")
    } else {
        ("媒体库为空", "导入视频、音频或图片开始创作")
    };

    let mut card = div()
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap(px(8.0))
        .w_full()
        .py(px(40.0))
        .rounded(px(radius::PANEL))
        .border_1()
        .border_dashed()
        .border_color(theme.border)
        .child(icon(Icon::Folder, 24.0, theme.text_disabled))
        .child(
            div()
                .text_size(px(12.0))
                .text_color(theme.text_primary)
                .child(title),
        )
        .child(
            div()
                .text_size(px(11.0))
                .text_color(theme.text_disabled)
                .child(hint),
        );

    if !searching {
        card = card.child(
            div().mt(px(4.0)).child(
                div()
                    .id("empty-import")
                    .flex()
                    .items_center()
                    .gap(px(6.0))
                    .h(px(28.0))
                    .px(px(10.0))
                    .rounded(px(radius::CONTROL))
                    .bg(theme.bg_panel_2)
                    .border_1()
                    .border_color(theme.border)
                    .text_size(px(12.0))
                    .text_color(theme.text_primary)
                    .cursor_pointer()
                    .on_click(cx.listener(|this, _event, window, cx| {
                        this.dispatch(crate::core::commands::CommandId::ImportMedia, window, cx);
                    }))
                    .child(icon(Icon::Import, 14.0, theme.text_secondary))
                    .child("导入素材"),
            ),
        );
    }

    card
}
