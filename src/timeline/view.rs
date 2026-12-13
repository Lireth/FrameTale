//! 时间线面板：工具条、轨道头、刻度、片段、播放头、缩放。

use std::cell::Cell;
use std::rc::Rc;

use gpui::prelude::*;
use gpui::{
    canvas, div, fill, point, px, size, Bounds, Div, InteractiveElement, Pixels, Stateful, Window,
};

use crate::core::commands::CommandId;
use crate::core::icons::{icon, Icon};
use crate::core::state::{AppState, Selection};
use crate::core::theme::{metrics, radius, Theme, FONT_MONO};
use crate::media::model::MediaKind;
use crate::timeline::model::{Clip, Timeline, Track, TrackKind, MAX_PPS, MIN_PPS};
use crate::ui::widgets::button::icon_button;
use crate::ui::widgets::element_id;
use crate::ui::widgets::slider::slider;
use crate::ui::workbench::Workbench;

/// 时间线底部信息条高度。
const FOOTER_H: f32 = 20.0;

/// 渲染时间线。
pub fn render(state: &AppState, theme: &Theme, cx: &mut gpui::Context<Workbench>) -> Div {
    let timeline = &state.timeline;

    let body = div()
        .flex()
        .flex_1()
        .min_h_0()
        .w_full()
        .child(track_headers(state, theme, cx))
        .child(lanes(state, theme, cx));

    div()
        .flex()
        .flex_col()
        .h(px(metrics::TIMELINE_H))
        .w_full()
        .flex_shrink_0()
        .bg(theme.bg_primary)
        .border_t_1()
        .border_color(theme.border)
        .child(toolbar(state, theme, cx))
        .child(body)
        .child(footer(timeline, theme))
}

fn toolbar(state: &AppState, theme: &Theme, cx: &mut gpui::Context<Workbench>) -> Div {
    let timeline = &state.timeline;
    let pps = timeline.pixels_per_second;
    let fraction = ((pps - MIN_PPS) / (MAX_PPS - MIN_PPS)).clamp(0.0, 1.0);

    let weak = cx.entity().downgrade();
    let zoom_slider = slider(
        "timeline-zoom",
        theme,
        fraction,
        120.0,
        move |value, _window, cx| {
            let pps = MIN_PPS + value * (MAX_PPS - MIN_PPS);
            let _ = weak.update(cx, |this, cx| this.set_timeline_zoom(pps, cx));
        },
    );

    let snap = CommandId::ToggleSnap.availability(state);
    let add_track = CommandId::AddTrack.availability(state);
    let divide = CommandId::SplitClip.availability(state);
    let delete = CommandId::DeleteClip.availability(state);

    div()
        .h(px(metrics::TL_TOOLBAR_H))
        .w_full()
        .flex_shrink_0()
        .flex()
        .items_center()
        .justify_between()
        .px(px(12.0))
        .bg(theme.bg_panel)
        .border_b_1()
        .border_color(theme.border)
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(4.0))
                .child(tool_chip(theme, Icon::Select, "选择", true, true))
                .child(tool_chip(
                    theme,
                    Icon::Split,
                    "分割",
                    false,
                    divide.is_ready(),
                ))
                .child(tool_chip(
                    theme,
                    Icon::Trash,
                    "删除",
                    false,
                    delete.is_ready(),
                ))
                .child(div().w(px(1.0)).h(px(16.0)).mx(px(4.0)).bg(theme.border))
                .child(tool_chip(
                    theme,
                    Icon::Magnet,
                    "吸附",
                    false,
                    snap.is_ready(),
                )),
        )
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(6.0))
                .child(zoom_button(
                    theme,
                    CommandId::ZoomOut,
                    Icon::ZoomOut,
                    state,
                    cx,
                ))
                .child(zoom_slider)
                .child(zoom_button(
                    theme,
                    CommandId::ZoomIn,
                    Icon::ZoomIn,
                    state,
                    cx,
                ))
                .child(
                    div()
                        .w(px(44.0))
                        .text_center()
                        .font_family(FONT_MONO)
                        .text_size(px(12.0))
                        .text_color(theme.text_secondary)
                        .child(format!("{:.0}%", timeline.zoom_percent())),
                )
                .child(div().w(px(1.0)).h(px(16.0)).mx(px(4.0)).bg(theme.border))
                .child(tool_chip(
                    theme,
                    Icon::Plus,
                    "添加轨道",
                    false,
                    add_track.is_ready(),
                )),
        )
}

fn zoom_button(
    theme: &Theme,
    command: CommandId,
    kind: Icon,
    state: &AppState,
    cx: &mut gpui::Context<Workbench>,
) -> Stateful<Div> {
    let availability = command.availability(state);
    let enabled = availability.is_ready();
    let element = icon_button(("zoom", command as usize), theme, kind, enabled, false);
    if enabled {
        element.on_click(cx.listener(move |this, _event, window, cx| {
            this.dispatch(command, window, cx);
        }))
    } else {
        element
    }
}

fn tool_chip(theme: &Theme, kind: Icon, label: &str, active: bool, enabled: bool) -> Div {
    let foreground = if !enabled {
        theme.text_disabled
    } else if active {
        theme.text_primary
    } else {
        theme.text_secondary
    };
    let icon_color = if !enabled {
        theme.text_disabled
    } else if active {
        theme.accent
    } else {
        theme.text_secondary
    };

    div()
        .flex()
        .items_center()
        .gap(px(6.0))
        .h(px(28.0))
        .px(px(8.0))
        .rounded(px(radius::CONTROL))
        .bg(if active {
            theme.bg_panel_2
        } else {
            theme.bg_panel
        })
        .border_1()
        .border_color(if active { theme.border } else { theme.bg_panel })
        .text_size(px(12.0))
        .text_color(foreground)
        .child(icon(kind, 16.0, icon_color))
        .child(label.to_string())
}

fn footer(timeline: &Timeline, theme: &Theme) -> Div {
    div()
        .h(px(FOOTER_H))
        .w_full()
        .flex_shrink_0()
        .flex()
        .items_center()
        .justify_between()
        .px(px(12.0))
        .border_t_1()
        .border_color(theme.border_faint)
        .font_family(FONT_MONO)
        .text_size(px(10.0))
        .text_color(theme.text_disabled)
        .child(format!(
            "{} 条轨道 · {:.0} px/s",
            timeline.track_count(),
            timeline.pixels_per_second
        ))
        .child(format!(
            "内容时长 {}",
            crate::utils::timecode::format_clock(timeline.content_duration_ms())
        ))
}

fn track_headers(state: &AppState, theme: &Theme, cx: &mut gpui::Context<Workbench>) -> Div {
    let mut column = div()
        .w(px(metrics::TRACK_HEAD_W))
        .h_full()
        .flex_shrink_0()
        .flex()
        .flex_col()
        .bg(theme.bg_panel)
        .border_r_1()
        .border_color(theme.border)
        .child(
            div()
                .h(px(metrics::RULER_H))
                .w_full()
                .flex_shrink_0()
                .flex()
                .items_center()
                .pl(px(10.0))
                .border_b_1()
                .border_color(theme.border)
                .text_size(px(11.0))
                .text_color(theme.text_disabled)
                .child("轨道"),
        );

    for track in &state.timeline.tracks {
        let selected = matches!(state.selection, Selection::Track(id) if id == track.id);
        column = column.child(track_head(track, selected, theme, cx));
    }

    column
}

fn track_head(
    track: &Track,
    selected: bool,
    theme: &Theme,
    cx: &mut gpui::Context<Workbench>,
) -> Stateful<Div> {
    let track_id = track.id;
    let height = track.kind.height();
    let background = if selected {
        theme.bg_panel_2
    } else if track.kind == TrackKind::Video {
        theme.bg_panel_2
    } else {
        theme.bg_panel
    };
    let name_color = if track.locked {
        theme.text_secondary
    } else {
        theme.text_primary
    };
    let kind_icon = match track.kind {
        TrackKind::Overlay => Icon::Layers,
        TrackKind::Video => Icon::Film,
        TrackKind::Audio => Icon::Audio,
    };

    let mute_icon = if track.muted {
        Icon::VolumeOff
    } else {
        Icon::Volume
    };
    let eye_icon = if track.hidden {
        Icon::EyeOff
    } else {
        Icon::Eye
    };
    let lock_icon = if track.locked {
        Icon::Lock
    } else {
        Icon::Unlock
    };

    let mut head = div()
        .id(element_id("track-head", track_id))
        .h(px(height))
        .w_full()
        .flex_shrink_0()
        .flex()
        .items_center()
        .gap(px(4.0))
        .pl(px(10.0))
        .pr(px(6.0))
        .bg(background)
        .border_b_1()
        .border_color(theme.border)
        .cursor_pointer()
        .on_click(cx.listener(move |this, _event, _window, cx| {
            this.select_track(track_id, cx);
        }));

    if selected {
        head = head.border_l_2().border_color(theme.accent);
    }

    head.child(icon(kind_icon, 16.0, theme.text_secondary))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .text_size(px(12.0))
                .text_color(name_color)
                .child(track.name.clone()),
        )
        .child(toggle_button(
            "track-eye",
            track_id,
            theme,
            eye_icon,
            track.hidden,
            cx,
            |this, id, cx| this.toggle_track_hidden(id, cx),
        ))
        .child(toggle_button(
            "track-lock",
            track_id,
            theme,
            lock_icon,
            track.locked,
            cx,
            |this, id, cx| this.toggle_track_locked(id, cx),
        ))
        .child(toggle_button(
            "track-mute",
            track_id,
            theme,
            mute_icon,
            track.muted,
            cx,
            |this, id, cx| this.toggle_track_muted(id, cx),
        ))
}

fn toggle_button(
    id_prefix: &'static str,
    track_id: uuid::Uuid,
    theme: &Theme,
    kind: Icon,
    active: bool,
    cx: &mut gpui::Context<Workbench>,
    handler: fn(&mut Workbench, uuid::Uuid, &mut gpui::Context<Workbench>),
) -> Stateful<Div> {
    let color = if active {
        theme.accent
    } else {
        theme.text_secondary
    };
    let hover_bg = theme.bg_hover;

    div()
        .id(element_id(id_prefix, track_id))
        .flex()
        .items_center()
        .justify_center()
        .w(px(20.0))
        .h(px(20.0))
        .flex_shrink_0()
        .rounded(px(4.0))
        .cursor_pointer()
        .hover(move |style| style.bg(hover_bg))
        .child(icon(kind, 14.0, color))
        .on_click(cx.listener(move |this, _event, _window, cx| {
            handler(this, track_id, cx);
        }))
}

fn lanes(state: &AppState, theme: &Theme, cx: &mut gpui::Context<Workbench>) -> Div {
    let timeline = &state.timeline;
    let pps = timeline.pixels_per_second;
    let duration = timeline.ruler_duration_ms();

    let bounds_cell: Rc<Cell<Option<Bounds<Pixels>>>> = Rc::new(Cell::new(None));

    let ruler_cell = bounds_cell.clone();
    let ruler_theme = theme.clone();
    let ruler = canvas(
        move |bounds, _window, _cx| {
            ruler_cell.set(Some(bounds));
            bounds
        },
        move |bounds, _state, window, _cx| {
            paint_ruler(&ruler_theme, bounds, pps, duration, window);
        },
    )
    .h(px(metrics::RULER_H))
    .w_full()
    .border_b_1()
    .border_color(theme.border);

    let ruler_click_cell = bounds_cell.clone();
    let ruler_click = div()
        .id("timeline-ruler")
        .absolute()
        .inset_0()
        .cursor_pointer()
        .on_mouse_down(
            gpui::MouseButton::Left,
            cx.listener(move |this, event: &gpui::MouseDownEvent, _window, cx| {
                if let Some(bounds) = ruler_click_cell.get() {
                    let offset = f32::from(event.position.x - bounds.left());
                    this.set_playhead_px(offset, cx);
                }
            }),
        );

    // 刻度文字
    let (major_step, _minor_step) = tick_steps(pps);
    let mut ruler_labels = div().absolute().inset_0();
    let mut second = 0;
    while (second as f32) * pps <= 4000.0 {
        let x = second as f32 * pps;
        if x > 4000.0 {
            break;
        }
        ruler_labels = ruler_labels.child(
            div()
                .absolute()
                .left(px(x + 4.0))
                .top(px(2.0))
                .font_family(FONT_MONO)
                .text_size(px(10.0))
                .text_color(theme.text_secondary)
                .child(crate::utils::timecode::format_ruler_label(second * 1000)),
        );
        second += major_step;
    }

    let ruler_container = div()
        .relative()
        .h(px(metrics::RULER_H))
        .w_full()
        .flex_shrink_0()
        .bg(theme.bg_primary)
        .overflow_hidden()
        .child(ruler)
        .child(ruler_labels)
        .child(ruler_click);

    let mut lane_stack = div().flex().flex_col().w_full();
    for track in &state.timeline.tracks {
        lane_stack = lane_stack.child(lane(track, state, theme, cx));
    }

    let playhead = playhead(state, theme);

    div()
        .flex()
        .flex_1()
        .min_w_0()
        .h_full()
        .flex()
        .flex_col()
        .relative()
        .overflow_hidden()
        .child(ruler_container)
        .child(lane_stack)
        .child(playhead)
}

fn tick_steps(pps: f32) -> (i64, i64) {
    if pps >= 48.0 {
        (5, 1)
    } else if pps >= 24.0 {
        (10, 2)
    } else if pps >= 12.0 {
        (10, 5)
    } else {
        (30, 10)
    }
}

fn paint_ruler(
    theme: &Theme,
    bounds: Bounds<Pixels>,
    pps: f32,
    duration: i64,
    window: &mut Window,
) {
    let (major_step, minor_step) = tick_steps(pps);
    let width = f32::from(bounds.size.width);
    let bottom = bounds.bottom();

    let mut second = 0;
    loop {
        let x = second as f32 * pps;
        if x > width || (second * 1000) > duration {
            break;
        }
        let is_major = second % major_step == 0;
        let tick_height = if is_major { 10.0 } else { 5.0 };
        let color = if is_major {
            theme.border_strong
        } else {
            theme.border
        };
        let line = Bounds::new(
            point(bounds.left() + px(x), bottom - px(tick_height)),
            size(px(1.0), px(tick_height)),
        );
        window.paint_quad(fill(line, color));
        second += minor_step;
    }
}

fn lane(
    track: &Track,
    state: &AppState,
    theme: &Theme,
    cx: &mut gpui::Context<Workbench>,
) -> Stateful<Div> {
    let height = track.kind.height();
    let dimmed = track.hidden;

    let mut container = div()
        .id(element_id("lane", track.id))
        .relative()
        .h(px(height))
        .w_full()
        .flex_shrink_0()
        .bg(if track.kind == TrackKind::Video {
            theme.lane_primary
        } else {
            theme.lane
        })
        .border_b_1()
        .border_color(theme.border_faint)
        .overflow_hidden()
        .on_mouse_down(
            gpui::MouseButton::Left,
            cx.listener(|this, _event, _window, cx| {
                this.clear_selection(cx);
            }),
        );

    if dimmed {
        container = container.opacity(0.45);
    }

    for clip in &track.clips {
        container = container.child(clip_element(state, track, clip, theme, cx));
    }

    container
}

fn clip_element(
    state: &AppState,
    track: &Track,
    clip: &Clip,
    theme: &Theme,
    cx: &mut gpui::Context<Workbench>,
) -> Stateful<Div> {
    let timeline = &state.timeline;
    let left = timeline.ms_to_px(clip.start_ms);
    let width = timeline.ms_to_px(clip.duration_ms).max(6.0);
    let selected = matches!(state.selection, Selection::Clip { clip_id, .. } if clip_id == clip.id);

    let (background, edge, bar) = if clip.missing {
        (theme.bg_panel_2, theme.warning, theme.warning)
    } else {
        match clip.kind {
            MediaKind::Video => (
                theme.clip_video,
                theme.clip_video_edge,
                theme.clip_video_bar,
            ),
            MediaKind::Audio => (
                theme.clip_audio,
                theme.clip_audio_edge,
                theme.clip_audio_bar,
            ),
            MediaKind::Image => (
                theme.clip_image,
                theme.clip_image_edge,
                theme.clip_image_bar,
            ),
        }
    };

    let height_offset = if track.kind == TrackKind::Video {
        6.0
    } else {
        5.0
    };
    let lane_height = track.kind.height();

    let clip_id = clip.id;
    let clip_name = clip.name.clone();
    let track_id = track.id;

    let mut element = div()
        .id(element_id("clip", clip_id))
        .absolute()
        .left(px(left))
        .top(px(height_offset))
        .w(px(width))
        .h(px(lane_height - height_offset * 2.0))
        .rounded(px(radius::CLIP))
        .bg(background)
        .border_1()
        .border_color(edge)
        .overflow_hidden()
        .cursor_pointer()
        .on_click(cx.listener(move |this, _event, _window, cx| {
            this.select_clip(track_id, clip_id, cx);
        }))
        .child(
            div()
                .absolute()
                .top(px(0.0))
                .left(px(0.0))
                .right(px(0.0))
                .h(px(3.0))
                .bg(bar),
        )
        .child(
            div()
                .absolute()
                .top(px(8.0))
                .left(px(if selected { 10.0 } else { 8.0 }))
                .right(px(8.0))
                .truncate()
                .text_size(px(11.0))
                .text_color(if selected {
                    theme.accent
                } else if clip.missing {
                    theme.warning
                } else {
                    theme.text_primary
                })
                .child(clip_name),
        );

    if clip.kind == MediaKind::Audio && !clip.missing {
        element = element.child(audio_stripes(theme));
    }

    if clip.kind == MediaKind::Video && !clip.missing {
        element = element.child(film_ticks(theme, width));
    }

    if selected {
        element = element
            .border_2()
            .border_color(theme.accent)
            .child(
                div()
                    .absolute()
                    .left(px(0.0))
                    .top(px(0.0))
                    .bottom(px(0.0))
                    .w(px(6.0))
                    .bg(theme.accent),
            )
            .child(
                div()
                    .absolute()
                    .right(px(0.0))
                    .top(px(0.0))
                    .bottom(px(0.0))
                    .w(px(6.0))
                    .bg(theme.accent),
            );
    }

    element
}

/// 视频片段的胶片分隔线（纯装饰，不代表真实帧内容）。
fn film_ticks(theme: &Theme, width: f32) -> Div {
    let mut ticks = div().absolute().inset_0().opacity(0.35);
    let mut x = 64.0;
    while x < width {
        ticks = ticks.child(
            div()
                .absolute()
                .left(px(x))
                .top(px(3.0))
                .bottom(px(0.0))
                .w(px(1.0))
                .bg(theme.clip_video_edge),
        );
        x += 64.0;
    }
    ticks
}

fn audio_stripes(theme: &Theme) -> Div {
    div()
        .absolute()
        .inset_0()
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap(px(2.0))
        .child(
            div()
                .h(px(10.0))
                .w_full()
                .bg(theme.clip_audio_edge)
                .opacity(0.28),
        )
        .child(
            div()
                .h(px(6.0))
                .w_full()
                .bg(theme.clip_audio_edge)
                .opacity(0.42),
        )
}

fn playhead(state: &AppState, theme: &Theme) -> Div {
    let timeline = &state.timeline;
    let x = timeline.ms_to_px(timeline.playhead_ms);
    let height = metrics::RULER_H
        + timeline
            .tracks
            .iter()
            .map(|track| track.kind.height())
            .sum::<f32>();

    div()
        .absolute()
        .left(px(x - 7.0))
        .top(px(0.0))
        .w(px(14.0))
        .h(px(height))
        .child(
            div()
                .absolute()
                .left(px(6.0))
                .top(px(10.0))
                .w(px(2.0))
                .bottom(px(0.0))
                .bg(theme.accent),
        )
        .child(div().absolute().left(px(1.0)).top(px(0.0)).child(icon(
            Icon::Playhead,
            12.0,
            theme.accent,
        )))
}
