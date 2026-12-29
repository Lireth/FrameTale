//! 底部时间线：工具条、轨道头、刻度尺、轨道与片段、播放头、缩放与横向滚动。

use gpui::prelude::*;
use gpui::*;
use uuid::Uuid;

use crate::core::commands::CommandId;
use crate::engine::playback::{clamp_time, snap_time};
use crate::media::library::MediaKind;
use crate::timeline::model::{Clip, Track, TrackKind};
use crate::timeline::{
    TimelineTool, content_width, major_tick_interval, scrollbar_metrics, slider_to_zoom,
    zoom_to_slider,
};
use crate::ui::app::FrameTaleApp;
use crate::ui::icons::Icon;
use crate::ui::theme::{Theme, layout};
use crate::ui::widgets::{icon_btn, tool_btn, track_toggle_btn};
use crate::utils::time::format_ruler_label;

/// 轨道头按钮对应的轨道开关。
#[derive(Clone, Copy)]
enum TrackFlag {
    Locked,
    Muted,
    Hidden,
}

impl FrameTaleApp {
    /// 根据轨道数量与窗口高度计算时间线总高度（像素）。
    pub(crate) fn timeline_height(&self, viewport: Size<Pixels>) -> f32 {
        let lane_total: f32 = self
            .state
            .project
            .tracks
            .iter()
            .map(|t| t.lane_height(self.state.project.is_primary_video(t.id)))
            .sum();
        let content_h = (layout::TL_TOOLBAR_H + layout::RULER_H + lane_total + layout::HSCROLL_H)
            .max(layout::TIMELINE_H);
        let available =
            (viewport.height.as_f32() - layout::NAV_H - layout::STATUS_H - 240.0).max(180.0);
        content_h.min(available).max(180.0)
    }

    pub(crate) fn render_timeline(
        &self,
        viewport: Size<Pixels>,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let timeline_h = self.timeline_height(viewport);
        let lanes_w = (viewport.width.as_f32() - layout::TRACK_HEAD_W).max(120.0);
        let pps = self.state.timeline.px_per_sec;
        let duration = self.state.duration_secs();
        let content_w = content_width(duration, pps, lanes_w);
        let max_scroll = (content_w - lanes_w).max(0.0) as f64;
        let scroll_x = self.state.timeline.scroll_x.clamp(0.0, max_scroll) as f32;

        div()
            .flex_none()
            .w_full()
            .h(px(timeline_h))
            .bg(Theme::bg_primary())
            .border_t_1()
            .border_color(Theme::border())
            .flex()
            .flex_col()
            .overflow_hidden()
            .child(self.render_timeline_toolbar(cx))
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .flex_row()
                    .overflow_hidden()
                    .child(self.render_track_headers(cx))
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.0))
                            .h_full()
                            .flex()
                            .flex_col()
                            .overflow_hidden()
                            .child(self.render_lanes_area(lanes_w, pps, scroll_x, cx))
                            .child(self.render_hscroll(lanes_w, content_w, scroll_x, cx)),
                    ),
            )
    }

    // ------------------------------------------------------------------
    // 工具条
    // ------------------------------------------------------------------

    fn render_timeline_toolbar(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        use crate::ui::theme::layout::{MAX_PX_PER_SEC, MIN_PX_PER_SEC};

        let tool = self.state.timeline.tool;
        let snapping = self.state.timeline.snapping;
        let pps = self.state.timeline.px_per_sec;
        let zoom_val = zoom_to_slider(pps);
        let zoom_pct = format!("{:.0}%", self.state.timeline.zoom_percent());
        let slider_bounds = self.zoom_slider_bounds.clone();

        div()
            .flex_none()
            .h(px(layout::TL_TOOLBAR_H))
            .w_full()
            .px(px(12.0))
            .bg(Theme::bg_panel())
            .border_b_1()
            .border_color(Theme::border())
            .flex()
            .items_center()
            .justify_between()
            // 左侧：工具
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(4.0))
                    .child(tool_btn(
                        "tl-select",
                        "选择",
                        Icon::Cursor,
                        tool == TimelineTool::Select,
                        false,
                        cx.listener(|this, _: &ClickEvent, window, cx| {
                            this.dispatch(CommandId::ToolSelect, window, cx);
                        }),
                    ))
                    .child(tool_btn(
                        "tl-split",
                        "分割",
                        Icon::Scissors,
                        tool == TimelineTool::Split,
                        true,
                        cx.listener(|this, _: &ClickEvent, window, cx| {
                            this.dispatch(CommandId::ToolSplit, window, cx);
                        }),
                    ))
                    .child(tool_btn(
                        "tl-delete",
                        "删除",
                        Icon::Trash,
                        false,
                        false,
                        cx.listener(|this, _: &ClickEvent, window, cx| {
                            this.dispatch(CommandId::DeleteSelectedClip, window, cx);
                        }),
                    ))
                    .child(div().w(px(1.0)).h(px(16.0)).bg(Theme::border()).mx(px(4.0)))
                    .child(tool_btn(
                        "tl-snap",
                        "吸附",
                        Icon::Magnet,
                        snapping,
                        false,
                        cx.listener(|this, _: &ClickEvent, window, cx| {
                            this.dispatch(CommandId::ToggleSnapping, window, cx);
                        }),
                    )),
            )
            // 右侧：缩放与添加轨道
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(4.0))
                    .child(icon_btn(
                        "tl-zoom-out",
                        Icon::ZoomOut,
                        false,
                        pps <= MIN_PX_PER_SEC + 0.01,
                        cx.listener(|this, _: &ClickEvent, window, cx| {
                            this.dispatch(CommandId::ZoomOut, window, cx);
                        }),
                    ))
                    .child(
                        div()
                            .id("tl-zoom-slider")
                            .relative()
                            .flex_none()
                            .w(px(120.0))
                            .h(px(20.0))
                            .cursor_pointer()
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(|this, event: &MouseDownEvent, window, cx| {
                                    this.state.timeline.dragging_zoom = true;
                                    this.update_zoom_from_x(event.position.x, window);
                                    cx.notify();
                                }),
                            )
                            .child(
                                div()
                                    .absolute()
                                    .left_0()
                                    .right_0()
                                    .top(px(9.0))
                                    .h(px(2.0))
                                    .rounded(px(1.0))
                                    .bg(Theme::border()),
                            )
                            .child(
                                div()
                                    .absolute()
                                    .left_0()
                                    .top(px(9.0))
                                    .h(px(2.0))
                                    .w(px(120.0 * zoom_val))
                                    .rounded(px(1.0))
                                    .bg(Theme::accent()),
                            )
                            .child(
                                div()
                                    .absolute()
                                    .left(px(120.0 * zoom_val - 6.0))
                                    .top(px(4.0))
                                    .size(px(12.0))
                                    .rounded_full()
                                    .bg(Theme::text_primary())
                                    .border_2()
                                    .border_color(Theme::accent()),
                            )
                            .child(
                                canvas(
                                    move |bounds, _, _| {
                                        *slider_bounds.borrow_mut() = Some(bounds);
                                    },
                                    |_, _, _, _| {},
                                )
                                .absolute()
                                .inset_0(),
                            ),
                    )
                    .child(icon_btn(
                        "tl-zoom-in",
                        Icon::ZoomIn,
                        false,
                        pps >= MAX_PX_PER_SEC - 0.01,
                        cx.listener(|this, _: &ClickEvent, window, cx| {
                            this.dispatch(CommandId::ZoomIn, window, cx);
                        }),
                    ))
                    .child(
                        div()
                            .w(px(44.0))
                            .text_center()
                            .font_family(Theme::FONT_MONO)
                            .text_size(px(12.0))
                            .text_color(Theme::text_secondary())
                            .child(zoom_pct),
                    )
                    .child(tool_btn(
                        "tl-fit",
                        "适应",
                        Icon::Fit,
                        false,
                        false,
                        cx.listener(|this, _: &ClickEvent, window, cx| {
                            this.dispatch(CommandId::ZoomFit, window, cx);
                        }),
                    ))
                    .child(div().w(px(1.0)).h(px(16.0)).bg(Theme::border()).mx(px(4.0)))
                    .child(tool_btn(
                        "tl-add-track",
                        "添加轨道",
                        Icon::Plus,
                        false,
                        false,
                        cx.listener(|this, _: &ClickEvent, window, cx| {
                            this.dispatch(CommandId::AddVideoTrack, window, cx);
                        }),
                    )),
            )
    }

    // ------------------------------------------------------------------
    // 轨道头列
    // ------------------------------------------------------------------

    fn render_track_headers(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        div()
            .flex_none()
            .w(px(layout::TRACK_HEAD_W))
            .h_full()
            .bg(Theme::bg_panel())
            .border_r_1()
            .border_color(Theme::border())
            .flex()
            .flex_col()
            .overflow_hidden()
            .child(
                div()
                    .flex_none()
                    .h(px(layout::RULER_H))
                    .px(px(10.0))
                    .flex()
                    .items_center()
                    .border_b_1()
                    .border_color(Theme::border())
                    .text_size(px(11.0))
                    .text_color(Theme::text_disabled())
                    .child("轨道"),
            )
            .children(
                self.state
                    .project
                    .tracks
                    .iter()
                    .enumerate()
                    .map(|(index, track)| self.render_track_head(index, track, cx)),
            )
            .child(
                div()
                    .flex_none()
                    .h(px(layout::HSCROLL_H))
                    .px(px(10.0))
                    .flex()
                    .items_center()
                    .text_size(px(11.0))
                    .text_color(Theme::text_disabled())
                    .child(format!("{} 条轨道", self.state.project.tracks.len())),
            )
    }

    fn render_track_head(
        &self,
        index: usize,
        track: &Track,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let id = track.id;
        let primary = self.state.project.is_primary_video(id);
        let selected = self.state.timeline.selected_track == Some(id);
        let lane_h = track.lane_height(primary);
        let is_audio = track.kind == TrackKind::Audio;

        let base = div()
            .id(("track-head", index))
            .relative()
            .flex_none()
            .h(px(lane_h))
            .pl(px(10.0))
            .pr(px(6.0))
            .border_b_1()
            .border_color(Theme::border())
            .flex()
            .items_center()
            .gap(px(4.0))
            .bg(if selected || primary {
                Theme::bg_panel_2()
            } else {
                Theme::bg_panel()
            })
            .cursor_pointer()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, _: &MouseDownEvent, _, cx| {
                    this.state.timeline.selected_track = Some(id);
                    this.state.clear_timeline_selection();
                    this.state.selected_asset = None;
                    cx.notify();
                }),
            )
            .when(selected, |d| {
                d.child(
                    div()
                        .absolute()
                        .left_0()
                        .top_0()
                        .bottom_0()
                        .w(px(2.0))
                        .bg(Theme::accent()),
                )
            })
            .child(if is_audio {
                Icon::Audio
                    .render(16.0, Theme::text_secondary())
                    .opacity(if track.muted { 0.4 } else { 1.0 })
            } else {
                Icon::Film.render(16.0, Theme::text_secondary())
            })
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.0))
                    .text_size(px(12.0))
                    .line_height(px(18.0))
                    .font_weight(Theme::WEIGHT_MEDIUM)
                    .text_color(if track.locked {
                        Theme::text_secondary()
                    } else {
                        Theme::text_primary()
                    })
                    .truncate()
                    .child(track.name.clone()),
            )
            .child(track_toggle_btn(
                ("track-lock", index),
                Icon::Lock,
                track.locked,
                None,
                cx.listener(move |this, _: &ClickEvent, _, cx| {
                    this.toggle_track_flag(id, TrackFlag::Locked, cx);
                }),
            ))
            .child(track_toggle_btn(
                ("track-mute", index),
                Icon::Mute,
                track.muted,
                if track.muted {
                    Some(Theme::warning())
                } else {
                    None
                },
                cx.listener(move |this, _: &ClickEvent, _, cx| {
                    this.toggle_track_flag(id, TrackFlag::Muted, cx);
                }),
            ))
            .child(track_toggle_btn(
                ("track-eye", index),
                Icon::Eye,
                track.hidden,
                if track.hidden {
                    Some(Theme::warning())
                } else {
                    None
                },
                cx.listener(move |this, _: &ClickEvent, _, cx| {
                    this.toggle_track_flag(id, TrackFlag::Hidden, cx);
                }),
            ));

        base
    }

    // ------------------------------------------------------------------
    // 刻度 + 轨道 + 播放头
    // ------------------------------------------------------------------

    fn render_lanes_area(
        &self,
        lanes_w: f32,
        pps: f64,
        scroll_x: f32,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let pps_f = pps as f32;
        let playhead_x = self.state.timeline.playhead_secs as f32 * pps_f - scroll_x;

        div()
            .relative()
            .flex_1()
            .min_h_0()
            .w_full()
            .flex()
            .flex_col()
            .overflow_hidden()
            .child(self.render_ruler(lanes_w, pps_f, scroll_x, cx))
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .flex_col()
                    .overflow_hidden()
                    .children(self.state.project.tracks.iter().enumerate().map(
                        |(index, track)| {
                            self.render_lane(index, track, pps_f, scroll_x, lanes_w, cx)
                        },
                    )),
            )
            .child(self.render_playhead(playhead_x))
    }

    fn render_ruler(
        &self,
        lanes_w: f32,
        pps: f32,
        scroll_x: f32,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let bounds_pre = self.timeline_bounds.clone();
        let major = major_tick_interval(pps as f64);
        let minor = major / 5.0;

        // 刻度标签
        let mut labels: Vec<(f32, String)> = Vec::new();
        let start_major = ((scroll_x / pps) as f64 / major).floor() as i64;
        for k in 0..64 {
            let t = (start_major + k) as f64 * major;
            if t < 0.0 {
                continue;
            }
            let x = (t as f32 * pps) - scroll_x + 5.0;
            if x > lanes_w {
                break;
            }
            if x >= 0.0 {
                labels.push((x, format_ruler_label(t)));
            }
        }

        div()
            .relative()
            .flex_none()
            .h(px(layout::RULER_H))
            .w_full()
            .bg(Theme::bg_primary())
            .border_b_1()
            .border_color(Theme::border())
            .overflow_hidden()
            .cursor_pointer()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, event: &MouseDownEvent, _, cx| {
                    this.begin_scrub(event.position.x, cx);
                }),
            )
            .child(
                canvas(
                    move |bounds, _, _| {
                        *bounds_pre.borrow_mut() = Some(bounds);
                    },
                    move |bounds, _, window, _| {
                        let w = bounds.size.width.as_f32();
                        let h = bounds.size.height.as_f32();
                        let start_t = (scroll_x / pps) as f64;
                        let first = ((start_t / minor).floor() as i64).max(0);
                        let mut guard = 0;
                        let mut i = first;
                        while guard < 4000 {
                            let t = i as f64 * minor;
                            let x = (t as f32 * pps) - scroll_x;
                            if x > w {
                                break;
                            }
                            if x >= -1.0 {
                                let is_major = i % 5 == 0;
                                let tick_h = if is_major { 14.0 } else { 8.0 };
                                let color = if is_major {
                                    Theme::border_strong()
                                } else {
                                    Theme::border_faint()
                                };
                                let tick = Bounds {
                                    origin: point(
                                        bounds.origin.x + px(x),
                                        bounds.origin.y + px(h - tick_h),
                                    ),
                                    size: size(px(1.0), px(tick_h)),
                                };
                                window.paint_quad(quad(
                                    tick,
                                    px(0.0),
                                    color,
                                    px(0.0),
                                    gpui::transparent_black(),
                                    Default::default(),
                                ));
                            }
                            i += 1;
                            guard += 1;
                        }
                    },
                )
                .absolute()
                .inset_0(),
            )
            .children(labels.into_iter().map(|(x, label)| {
                div()
                    .absolute()
                    .left(px(x))
                    .top(px(2.0))
                    .font_family(Theme::FONT_MONO)
                    .text_size(px(10.0))
                    .line_height(px(14.0))
                    .text_color(Theme::text_secondary())
                    .child(label)
            }))
    }

    fn render_lane(
        &self,
        track_index: usize,
        track: &Track,
        pps: f32,
        scroll_x: f32,
        lanes_w: f32,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let primary = self.state.project.is_primary_video(track.id);
        let lane_h = track.lane_height(primary);
        let track_id = track.id;
        let locked = track.locked;

        div()
            .id(("lane", track_index))
            .relative()
            .flex_none()
            .w_full()
            .h(px(lane_h))
            .bg(if primary && track.kind == TrackKind::Video {
                Theme::lane_v1()
            } else {
                Theme::lane()
            })
            .border_b_1()
            .border_color(Theme::lane_border())
            .overflow_hidden()
            .when(!locked, |d| d.cursor_pointer())
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                    this.on_lane_mouse_down(track_id, event.position.x, cx);
                }),
            )
            .children(
                track
                    .clips
                    .iter()
                    .enumerate()
                    .filter_map(|(clip_index, clip)| {
                        let left = clip.start_secs as f32 * pps - scroll_x;
                        let width = (clip.duration_secs as f32 * pps).max(2.0);
                        if left + width < -1.0 || left > lanes_w + 1.0 {
                            return None;
                        }
                        Some(self.render_clip(
                            track_index,
                            clip_index,
                            track,
                            clip,
                            left,
                            width,
                            lane_h,
                            cx,
                        ))
                    }),
            )
    }

    #[allow(clippy::too_many_arguments)]
    fn render_clip(
        &self,
        track_index: usize,
        clip_index: usize,
        track: &Track,
        clip: &Clip,
        left: f32,
        width: f32,
        lane_h: f32,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let selected = self.state.timeline.selected_clip == Some(clip.id);
        let clip_id = clip.id;
        let kind = clip.kind;
        let (bg, edge, bar) = match kind {
            MediaKind::Video => (
                Theme::clip_video(),
                Theme::clip_video_edge(),
                Theme::clip_video_bar(),
            ),
            MediaKind::Audio => (
                Theme::clip_audio(),
                Theme::clip_audio_edge(),
                Theme::clip_audio_bar(),
            ),
            MediaKind::Image => (
                Theme::clip_image(),
                Theme::clip_image_edge(),
                Theme::clip_image_bar(),
            ),
        };

        let opacity = if track.hidden {
            0.35
        } else if track.muted && track.kind == TrackKind::Audio {
            0.55
        } else {
            1.0
        };
        let name_color = if selected {
            Theme::accent()
        } else {
            Theme::text_primary()
        };
        let locked = track.locked;
        let clip_w = width;

        let texture = canvas(
            |_, _, _| {},
            move |bounds, _, window, _| {
                let bw = bounds.size.width.as_f32();
                let bh = bounds.size.height.as_f32();
                match kind {
                    MediaKind::Video => {
                        let mut x = 0.0;
                        while x < bw {
                            let b = Bounds {
                                origin: point(bounds.origin.x + px(x), bounds.origin.y),
                                size: size(px(1.0), px(bh)),
                            };
                            window.paint_quad(quad(
                                b,
                                px(0.0),
                                bar.opacity(0.4),
                                px(0.0),
                                gpui::transparent_black(),
                                Default::default(),
                            ));
                            x += 64.0;
                        }
                    }
                    MediaKind::Audio => {
                        let layers = [(30.0_f32, 0.18_f32), (18.0, 0.30), (8.0, 0.55)];
                        let mut x = 2.0;
                        while x < bw {
                            for (layer_h, layer_opacity) in layers {
                                let h = layer_h.min(bh - 4.0).max(1.0);
                                let y = (bh - h) / 2.0;
                                let b = Bounds {
                                    origin: point(bounds.origin.x + px(x), bounds.origin.y + px(y)),
                                    size: size(px(2.0), px(h)),
                                };
                                window.paint_quad(quad(
                                    b,
                                    px(0.0),
                                    bar.opacity(layer_opacity),
                                    px(0.0),
                                    gpui::transparent_black(),
                                    Default::default(),
                                ));
                            }
                            x += 6.0;
                        }
                    }
                    MediaKind::Image => {}
                }
            },
        )
        .absolute()
        .top(px(3.0))
        .left_0()
        .right_0()
        .bottom_0();

        div()
            .id(("clip", track_index * 1000 + clip_index))
            .absolute()
            .left(px(left))
            .top(px(4.0))
            .w(px(clip_w))
            .h(px(lane_h - 8.0))
            .rounded(px(4.0))
            .overflow_hidden()
            .bg(bg)
            .border_1()
            .border_color(if selected { Theme::accent() } else { edge })
            .when(selected, |d| d.border_2())
            .when(locked, |d| d.cursor_default())
            .when(!locked, |d| {
                d.cursor_pointer()
                    .when(!selected, |d| d.hover(|s| s.border_color(bar)))
            })
            .opacity(opacity)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                    this.on_clip_mouse_down(clip_id, event, cx);
                }),
            )
            .child(
                div()
                    .absolute()
                    .top_0()
                    .left_0()
                    .right_0()
                    .h(px(3.0))
                    .bg(bar),
            )
            .child(texture)
            .child(
                div()
                    .absolute()
                    .top(px(8.0))
                    .left(px(if selected { 10.0 } else { 8.0 }))
                    .right(px(8.0))
                    .text_size(px(11.0))
                    .line_height(px(15.0))
                    .font_weight(Theme::WEIGHT_MEDIUM)
                    .text_color(name_color)
                    .truncate()
                    .child(clip.name.clone()),
            )
            .when(selected, |d| {
                d.child(
                    div()
                        .absolute()
                        .top_0()
                        .bottom_0()
                        .left_0()
                        .w(px(6.0))
                        .rounded(px(2.0))
                        .bg(Theme::accent()),
                )
                .child(
                    div()
                        .absolute()
                        .top_0()
                        .bottom_0()
                        .right_0()
                        .w(px(6.0))
                        .rounded(px(2.0))
                        .bg(Theme::accent()),
                )
            })
    }

    fn render_playhead(&self, x: f32) -> impl IntoElement + use<> {
        div()
            .absolute()
            .top_0()
            .bottom_0()
            .left(px(x - 7.0))
            .w(px(14.0))
            .child(
                canvas(
                    |_, _, _| {},
                    |bounds, _, window, _| {
                        let o = bounds.origin;
                        let mut builder = PathBuilder::fill();
                        builder.move_to(point(o.x, o.y));
                        builder.line_to(point(o.x + px(14.0), o.y));
                        builder.line_to(point(o.x + px(14.0), o.y + px(7.0)));
                        builder.line_to(point(o.x + px(7.0), o.y + px(15.0)));
                        builder.line_to(point(o.x, o.y + px(7.0)));
                        builder.close();
                        if let Ok(path) = builder.build() {
                            window.paint_path(path, Theme::accent());
                        }
                    },
                )
                .absolute()
                .top_0()
                .left_0()
                .w(px(14.0))
                .h(px(16.0)),
            )
            .child(
                div()
                    .absolute()
                    .top(px(15.0))
                    .bottom_0()
                    .left(px(6.0))
                    .w(px(2.0))
                    .bg(Theme::accent()),
            )
    }

    fn render_hscroll(
        &self,
        lanes_w: f32,
        content_w: f32,
        scroll_x: f32,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let metrics = scrollbar_metrics(lanes_w, content_w, scroll_x);
        let bounds_pre = self.hscroll_bounds.clone();
        let scrollable = metrics.max_scroll > 0.0;

        div()
            .id("timeline-hscroll")
            .relative()
            .flex_none()
            .h(px(layout::HSCROLL_H))
            .w_full()
            .bg(Theme::bg_primary())
            .border_t_1()
            .border_color(Theme::border())
            .overflow_hidden()
            .when(scrollable, |d| d.cursor_pointer())
            .on_mouse_down(MouseButton::Left, cx.listener(Self::on_hscroll_mouse_down))
            .child(
                canvas(
                    move |bounds, _, _| {
                        *bounds_pre.borrow_mut() = Some(bounds);
                    },
                    |_, _, _, _| {},
                )
                .absolute()
                .inset_0(),
            )
            .child(
                div()
                    .absolute()
                    .left(px(metrics.thumb_x))
                    .top(px(7.0))
                    .h(px(6.0))
                    .w(px(metrics.thumb_w))
                    .rounded(px(3.0))
                    .bg(if scrollable {
                        Theme::border_strong()
                    } else {
                        Theme::border()
                    }),
            )
    }

    // ------------------------------------------------------------------
    // 交互
    // ------------------------------------------------------------------

    fn toggle_track_flag(&mut self, track_id: Uuid, flag: TrackFlag, cx: &mut Context<Self>) {
        self.state.mutate_project(|project| {
            if let Some(track) = project.track_mut(track_id) {
                match flag {
                    TrackFlag::Locked => track.locked = !track.locked,
                    TrackFlag::Muted => track.muted = !track.muted,
                    TrackFlag::Hidden => track.hidden = !track.hidden,
                }
            }
        });
        cx.notify();
    }

    fn on_lane_mouse_down(&mut self, track_id: Uuid, x: Pixels, cx: &mut Context<Self>) {
        self.state.timeline.selected_track = Some(track_id);
        self.state.clear_timeline_selection();
        self.state.selected_asset = None;
        self.begin_scrub(x, cx);
    }

    fn on_clip_mouse_down(
        &mut self,
        clip_id: Uuid,
        _event: &MouseDownEvent,
        cx: &mut Context<Self>,
    ) {
        self.state.select_clip(Some(clip_id));
        self.state.selected_asset = None;
        cx.notify();
    }

    fn begin_scrub(&mut self, x: Pixels, cx: &mut Context<Self>) {
        self.pause_playback(cx);
        self.state.timeline.scrubbing = true;
        self.seek_from_window_x(x);
        cx.notify();
    }

    /// 根据窗口横坐标更新播放头（包含吸附与范围限制）。
    pub(crate) fn seek_from_window_x(&mut self, x: Pixels) {
        let Some(bounds) = *self.timeline_bounds.borrow() else {
            return;
        };
        let duration = self.state.duration_secs();
        if duration <= 0.0 {
            self.state.timeline.playhead_secs = 0.0;
            return;
        }
        let pps = self.state.timeline.px_per_sec;
        let local_x = (x - bounds.origin.x).as_f32() as f64 + self.state.timeline.scroll_x;
        let mut t = local_x / pps;

        if self.state.timeline.snapping {
            let mut points: Vec<f64> = vec![0.0, duration];
            for track in &self.state.project.tracks {
                points.extend(track.snap_points());
            }
            t = snap_time(t, &points, 8.0 / pps);
        }
        self.state.timeline.playhead_secs = clamp_time(t, duration);
    }

    /// 根据窗口横坐标更新缩放滑杆。
    pub(crate) fn update_zoom_from_x(&mut self, x: Pixels, window: &mut Window) {
        let Some(bounds) = *self.zoom_slider_bounds.borrow() else {
            return;
        };
        let width = bounds.size.width.as_f32();
        if width <= 0.0 {
            return;
        }
        let value = ((x - bounds.origin.x).as_f32() / width).clamp(0.0, 1.0);
        let pps = slider_to_zoom(value);
        self.set_zoom(pps, window);
    }

    /// 设置时间线缩放，并保持播放头在屏幕上的横向位置不变。
    pub(crate) fn set_zoom(&mut self, new_pps: f64, window: &mut Window) {
        use crate::ui::theme::layout::{MAX_PX_PER_SEC, MIN_PX_PER_SEC};
        let new_pps = new_pps.clamp(MIN_PX_PER_SEC, MAX_PX_PER_SEC);
        let old_pps = self.state.timeline.px_per_sec;
        if (new_pps - old_pps).abs() < 1e-9 {
            return;
        }
        let lanes_w = (window.viewport_size().width.as_f32() - layout::TRACK_HEAD_W).max(120.0);
        let duration = self.state.duration_secs();
        let playhead = self.state.timeline.playhead_secs;
        let anchor_screen_x = playhead * old_pps - self.state.timeline.scroll_x;
        let mut new_scroll = playhead * new_pps - anchor_screen_x;
        let content_w = content_width(duration, new_pps, lanes_w);
        let max_scroll = (content_w - lanes_w).max(0.0) as f64;
        new_scroll = new_scroll.clamp(0.0, max_scroll);
        self.state.timeline.px_per_sec = new_pps;
        self.state.timeline.scroll_x = new_scroll;
    }

    fn on_hscroll_mouse_down(
        &mut self,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(bounds) = *self.hscroll_bounds.borrow() else {
            return;
        };
        let lanes_w = (window.viewport_size().width.as_f32() - layout::TRACK_HEAD_W).max(120.0);
        let pps = self.state.timeline.px_per_sec;
        let duration = self.state.duration_secs();
        let content_w = content_width(duration, pps, lanes_w);
        let metrics = scrollbar_metrics(lanes_w, content_w, self.state.timeline.scroll_x as f32);
        if metrics.max_scroll <= 0.0 {
            return;
        }
        let click_x = (event.position.x - bounds.origin.x).as_f32();
        let inside_thumb =
            click_x >= metrics.thumb_x && click_x <= metrics.thumb_x + metrics.thumb_w;
        self.state.timeline.dragging_scrollbar = true;
        self.state.timeline.scrollbar_grab = if inside_thumb {
            click_x - metrics.thumb_x
        } else {
            metrics.thumb_w / 2.0
        };
        self.update_scrollbar_from_x(event.position.x, window);
        cx.notify();
    }

    /// 根据窗口横坐标更新横向滚动位置。
    pub(crate) fn update_scrollbar_from_x(&mut self, x: Pixels, window: &mut Window) {
        let Some(bounds) = *self.hscroll_bounds.borrow() else {
            return;
        };
        let lanes_w = (window.viewport_size().width.as_f32() - layout::TRACK_HEAD_W).max(120.0);
        let pps = self.state.timeline.px_per_sec;
        let duration = self.state.duration_secs();
        let content_w = content_width(duration, pps, lanes_w);
        let metrics = scrollbar_metrics(lanes_w, content_w, self.state.timeline.scroll_x as f32);
        if metrics.max_scroll <= 0.0 {
            return;
        }
        let click_x = (x - bounds.origin.x).as_f32();
        let travel = (metrics.track_w - metrics.thumb_w).max(1e-3);
        let thumb_x = (click_x - self.state.timeline.scrollbar_grab).clamp(0.0, travel);
        self.state.timeline.scroll_x = (thumb_x / travel) as f64 * metrics.max_scroll as f64;
    }

    /// 结束所有指针拖动状态。
    pub(crate) fn end_pointer_drags(&mut self) {
        self.state.timeline.scrubbing = false;
        self.state.timeline.dragging_scrollbar = false;
        self.state.timeline.dragging_zoom = false;
    }
}
