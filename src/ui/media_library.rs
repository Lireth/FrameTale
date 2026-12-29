//! 左侧媒体库面板：素材分类、搜索、导入入口与素材网格。

use gpui::prelude::*;
use gpui::*;
use uuid::Uuid;

use crate::core::commands::CommandId;
use crate::media::library::{MediaCategory, MediaKind, filter_assets};
use crate::ui::app::FrameTaleApp;
use crate::ui::icons::Icon;
use crate::ui::theme::{Theme, layout};
use crate::ui::widgets::{TextKeyOutcome, apply_text_keystroke, btn_small_secondary, kbd, rule};

impl FrameTaleApp {
    pub(crate) fn render_media_library(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let filtered = filter_assets(
            &self.state.project.media,
            self.state.ui.category,
            &self.state.ui.search_query,
        );
        let total = self.state.project.media.len();
        let shown = filtered.len();
        let query_empty = self.state.ui.search_query.is_empty();
        let has_filter = !query_empty || self.state.ui.category != MediaCategory::All;

        let hint = if total == 0 {
            "尚未导入素材".to_string()
        } else if shown == total {
            format!("共 {total} 项素材")
        } else {
            format!("共 {total} 项 · 显示 {shown} 项")
        };

        let grid = div().grid().grid_cols(2).gap(px(8.0)).w_full().children(
            filtered.iter().enumerate().map(|(index, asset)| {
                let selected = self.state.selected_asset == Some(asset.id);
                self.render_asset_card(index, asset, selected, cx)
            }),
        );

        div()
            .flex_none()
            .w(px(layout::MEDIA_W))
            .h_full()
            .bg(Theme::bg_panel())
            .border_r_1()
            .border_color(Theme::border())
            .flex()
            .flex_col()
            .gap(px(12.0))
            .p(px(12.0))
            .overflow_hidden()
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(8.0))
                    .child(
                        div()
                            .text_size(px(16.0))
                            .line_height(px(24.0))
                            .font_weight(Theme::WEIGHT_SEMIBOLD)
                            .child("媒体库"),
                    )
                    .child(btn_small_secondary(
                        "media-import",
                        "导入素材",
                        Some(Icon::Import),
                        false,
                        cx.listener(|this, _: &ClickEvent, window, cx| {
                            this.dispatch(CommandId::ImportMedia, window, cx);
                        }),
                    )),
            )
            .child(self.render_search_box(window, query_empty, cx))
            .child(
                div()
                    .flex()
                    .gap(px(2.0))
                    .h(px(28.0))
                    .p(px(2.0))
                    .rounded(px(6.0))
                    .bg(Theme::bg_input())
                    .children(MediaCategory::ALL.iter().enumerate().map(|(index, cat)| {
                        let active = self.state.ui.category == *cat;
                        div()
                            .id(("media-tab", index))
                            .flex_1()
                            .h_full()
                            .rounded(px(4.0))
                            .flex()
                            .items_center()
                            .justify_center()
                            .text_size(px(12.0))
                            .text_color(if active {
                                Theme::text_primary()
                            } else {
                                Theme::text_secondary()
                            })
                            .when(active, |d| {
                                d.bg(Theme::bg_panel_2()).font_weight(Theme::WEIGHT_MEDIUM)
                            })
                            .cursor_pointer()
                            .hover(|s| s.text_color(Theme::text_primary()))
                            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                                this.state.ui.category = *cat;
                                cx.notify();
                            }))
                            .child(cat.label())
                    })),
            )
            .child(rule())
            .child(
                div()
                    .id("media-content-scroll")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .flex()
                    .flex_col()
                    .when(total == 0, |d| d.child(self.render_empty_library(cx)))
                    .when(total > 0 && shown == 0, |d| {
                        d.child(self.render_no_matches(has_filter, cx))
                    })
                    .when(shown > 0, |d| d.child(grid)),
            )
            .child(
                div()
                    .flex_none()
                    .text_size(px(11.0))
                    .line_height(px(16.0))
                    .text_color(Theme::text_disabled())
                    .child(hint),
            )
    }

    fn render_search_box(
        &self,
        window: &Window,
        query_empty: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let focused = self.focus_search.is_focused(window);
        let query = self.state.ui.search_query.clone();
        let caret = div().flex_none().w(px(1.5)).h(px(16.0)).bg(Theme::accent());

        div()
            .id("media-search")
            .flex_none()
            .track_focus(&self.focus_search)
            .key_context("SearchInput")
            .h(px(28.0))
            .px(px(8.0))
            .rounded(px(6.0))
            .bg(Theme::bg_input())
            .border_1()
            .border_color(if focused {
                Theme::accent()
            } else {
                Theme::border()
            })
            .flex()
            .items_center()
            .gap(px(6.0))
            .cursor_text()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _: &MouseDownEvent, window, cx| {
                    this.focus_search(window, cx);
                }),
            )
            .on_key_down(cx.listener(Self::on_search_key_down))
            .child(Icon::Search.render(16.0, Theme::text_secondary()))
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.0))
                    .flex()
                    .items_center()
                    .gap(px(2.0))
                    .when(query_empty, |d| {
                        d.child(
                            div()
                                .text_size(px(12.0))
                                .text_color(Theme::text_disabled())
                                .child("搜索素材"),
                        )
                    })
                    .when(!query_empty, |d| {
                        d.child(
                            div()
                                .min_w(px(0.0))
                                .text_size(px(12.0))
                                .text_color(Theme::text_primary())
                                .truncate()
                                .child(query.clone()),
                        )
                    })
                    .when(focused, |d| d.child(caret)),
            )
            .when(query_empty && !focused, |d| d.child(kbd("Ctrl F")))
            .when(!query_empty, |d| {
                d.child(
                    div()
                        .id("search-clear")
                        .flex_none()
                        .size(px(16.0))
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded(px(4.0))
                        .cursor_pointer()
                        .hover(|s| s.bg(Theme::bg_hover()))
                        .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                            this.state.ui.search_query.clear();
                            cx.notify();
                        }))
                        .child(Icon::Close.render(12.0, Theme::text_secondary())),
                )
            })
    }

    fn render_asset_card(
        &self,
        index: usize,
        asset: &crate::media::library::MediaAsset,
        selected: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let (thumb_a, thumb_b, icon_color) = match asset.kind {
            MediaKind::Video => (rgb(0x22303C), rgb(0x33465A), rgb(0x5A606B)),
            MediaKind::Audio => (rgb(0x22322D), rgb(0x2E4740), rgb(0x3F6259)),
            MediaKind::Image => (rgb(0x2A2F38), rgb(0x3B424E), rgb(0x5A606B)),
        };
        let asset_id = asset.id;

        div()
            .id(("asset", index))
            .flex()
            .flex_col()
            .gap(px(5.0))
            .p(px(6.0))
            .min_w(px(0.0))
            .rounded(px(6.0))
            .border_1()
            .border_color(if selected {
                Theme::accent()
            } else {
                rgba(0x00000000)
            })
            .bg(if selected {
                Theme::bg_panel_2()
            } else {
                rgba(0x00000000)
            })
            .cursor_pointer()
            .hover(|s| s.bg(Theme::bg_panel_2()))
            .on_click(cx.listener(move |this, event: &ClickEvent, window, cx| {
                this.on_asset_click(asset_id, event, window, cx);
            }))
            .child(
                div()
                    .h(px(63.0))
                    .w_full()
                    .rounded(px(4.0))
                    .flex()
                    .items_center()
                    .justify_center()
                    .overflow_hidden()
                    .bg(linear_gradient(
                        135.0,
                        linear_color_stop(thumb_a, 0.0),
                        linear_color_stop(thumb_b, 1.0),
                    ))
                    .child(asset.kind.icon().render(18.0, icon_color)),
            )
            .child(
                div()
                    .w_full()
                    .text_size(px(12.0))
                    .line_height(px(16.0))
                    .text_color(Theme::text_primary())
                    .truncate()
                    .when(selected, |d| d.font_weight(Theme::WEIGHT_MEDIUM))
                    .child(asset.name.clone()),
            )
            .child(
                div()
                    .w_full()
                    .font_family(Theme::FONT_MONO)
                    .text_size(px(11.0))
                    .line_height(px(16.0))
                    .text_color(Theme::text_secondary())
                    .truncate()
                    .child(asset.card_meta()),
            )
    }

    fn render_empty_library(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        div()
            .flex_none()
            .min_h(px(200.0))
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(px(8.0))
            .p(px(20.0))
            .rounded(px(8.0))
            .border_1()
            .border_dashed()
            .border_color(Theme::border_strong())
            .bg(Theme::bg_primary())
            .child(Icon::Film.render(24.0, Theme::text_disabled()))
            .child(
                div()
                    .text_size(px(13.0))
                    .font_weight(Theme::WEIGHT_MEDIUM)
                    .child("媒体库为空"),
            )
            .child(
                div()
                    .text_size(px(11.0))
                    .line_height(px(16.0))
                    .text_color(Theme::text_secondary())
                    .text_center()
                    .child("导入本地的视频、音频或图片文件，导入后会通过 FFprobe 读取真实元数据"),
            )
            .child(btn_small_secondary(
                "empty-import",
                "导入素材",
                Some(Icon::Import),
                false,
                cx.listener(|this, _: &ClickEvent, window, cx| {
                    this.dispatch(CommandId::ImportMedia, window, cx);
                }),
            ))
    }

    fn render_no_matches(
        &self,
        has_filter: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        div()
            .flex_none()
            .min_h(px(200.0))
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(px(8.0))
            .p(px(20.0))
            .rounded(px(8.0))
            .border_1()
            .border_dashed()
            .border_color(Theme::border_strong())
            .bg(Theme::bg_primary())
            .child(Icon::Search.render(24.0, Theme::text_disabled()))
            .child(
                div()
                    .text_size(px(13.0))
                    .font_weight(Theme::WEIGHT_MEDIUM)
                    .child("没有匹配的素材"),
            )
            .child(
                div()
                    .text_size(px(11.0))
                    .line_height(px(16.0))
                    .text_color(Theme::text_secondary())
                    .text_center()
                    .child("尝试更换分类，或清空搜索关键词"),
            )
            .when(has_filter, |d| {
                d.child(btn_small_secondary(
                    "clear-filter",
                    "清空筛选",
                    None,
                    false,
                    cx.listener(|this, _: &ClickEvent, _, cx| {
                        this.state.ui.search_query.clear();
                        this.state.ui.category = MediaCategory::All;
                        cx.notify();
                    }),
                ))
            })
    }

    pub(crate) fn focus_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.focus_search, cx);
        cx.notify();
    }

    fn on_search_key_down(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let outcome = apply_text_keystroke(&mut self.state.ui.search_query, event);
        match outcome {
            TextKeyOutcome::Edited => cx.notify(),
            TextKeyOutcome::Submit => {
                window.focus(&self.focus_root, cx);
                cx.notify();
            }
            TextKeyOutcome::Cancel => {
                self.state.ui.search_query.clear();
                window.focus(&self.focus_root, cx);
                cx.notify();
            }
            TextKeyOutcome::Ignored => {}
        }
    }

    fn on_asset_click(
        &mut self,
        asset_id: Uuid,
        event: &ClickEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.state.select_asset(Some(asset_id));
        self.state.clear_timeline_selection();
        let is_double_click =
            matches!(event, ClickEvent::Mouse(mouse) if mouse.down.click_count >= 2);
        if is_double_click {
            self.dispatch(CommandId::AddSelectedAssetToTimeline, window, cx);
        } else {
            cx.notify();
        }
    }
}
