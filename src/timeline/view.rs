//! 时间线面板：工具条、轨道头、刻度、片段、播放头、缩放与横向滚动。
//!
//! 交互（拖动播放头、移动 / 裁剪片段、素材拖入）由 `Workbench` 的根视图统一处理，
//! 这里只负责把指针事件转成带坐标的调用，并把模型真实状态渲染出来。

use std::cell::Cell;
use std::rc::Rc;

use gpui::prelude::*;
use gpui::{
    canvas, div, fill, point, px, size, Bounds, CursorStyle, Div, InteractiveElement, Pixels,
    Stateful, Window,
};
use uuid::Uuid;

use crate::core::commands::CommandId;
use crate::core::icons::{icon, Icon};
use crate::core::state::{AppState, Selection};
use crate::core::theme::{metrics, radius, Theme, FONT_MONO};
use crate::media::model::MediaKind;
use crate::timeline::model::{Clip, Track, TrackKind, MAX_PPS, MIN_PPS};
use crate::ui::widgets::button::icon_button;
use crate::ui::widgets::element_id;
use crate::ui::widgets::slider::slider;
use crate::ui::workbench::{TrimEdge, Workbench};
use crate::utils::timecode::format_clock;

/// 时间线底部信息条高度。
const FOOTER_H: f32 = 20.0;

/// 从媒体库拖入素材时的落点预览。
#[derive(Clone, Copy, Debug)]
pub struct DragGhost {
    pub kind: MediaKind,
    pub start_ms: i64,
    pub duration_ms: i64,
    pub track_id: Option<Uuid>,
}

/// 渲染时间线。
pub fn render(
    state: &AppState,
    theme: &Theme,
    ruler_bounds: Rc<Cell<Option<Bounds<Pixels>>>>,
    ghost: Option<&DragGhost>,
    cx: &mut gpui::Context<Workbench>,
) -> Div {
    let body = div()
        .flex()
        .flex_1()
        .min_h_0()
        .w_full()
        .child(track_headers(state, theme, cx))
        .child(lanes(state, theme, ruler_bounds, ghost, cx));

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
        .child(footer(state, ghost, theme))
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
                .child(action_chip(
                    state,
                    theme,
                    "tl-split",
                    Icon::Split,
                    "分割",
                    CommandId::SplitClip,
                    cx,
                ))
                .child(action_chip(
                    state,
                    theme,
                    "tl-delete",
                    Icon::Trash,
                    "删除",
                    CommandId::DeleteClip,
                    cx,
                ))
                .child(toggle_chip(
                    state,
                    theme,
                    "tl-snap",
                    Icon::Magnet,
                    "吸附",
                    CommandId::ToggleSnap,
                    state.timeline.snap_enabled,
                    cx,
                ))
                .child(div().w(px(1.0)).h(px(16.0)).mx(px(4.0)).bg(theme.border))
                .child(action_chip(
                    state,
                    theme,
                    "tl-add-video",
                    Icon::Plus,
                    "视频轨",
                    CommandId::AddVideoTrack,
                    cx,
                ))
                .child(action_chip(
                    state,
                    theme,
                    "tl-add-audio",
                    Icon::Plus,
                    "音频轨",
                    CommandId::AddAudioTrack,
                    cx,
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
                ),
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

/// 可点击的工具条按钮。
fn action_chip(
    state: &AppState,
    theme: &Theme,
    id: &'static str,
    kind: Icon,
    label: &str,
    command: CommandId,
    cx: &mut gpui::Context<Workbench>,
) -> Stateful<Div> {
    let enabled = command.availability(state).is_ready();
    let foreground = if enabled {
        theme.text_secondary
    } else {
        theme.text_disabled
    };
    let icon_color = if enabled {
        theme.text_secondary
    } else {
        theme.text_disabled
    };
    let hover_bg = theme.bg_hover;

    let mut element = div()
        .id(id)
        .flex()
        .items_center()
        .gap(px(6.0))
        .h(px(28.0))
        .px(px(8.0))
        .rounded(px(radius::CONTROL))
        .bg(theme.bg_panel)
        .border_1()
        .border_color(theme.bg_panel)
        .text_size(px(12.0))
        .text_color(foreground)
        .child(icon(kind, 16.0, icon_color))
        .child(label.to_string());

    if enabled {
        element = element
            .cursor_pointer()
            .hover(move |style| style.bg(hover_bg))
            .on_click(cx.listener(move |this, _event, window, cx| {
                this.dispatch(command, window, cx);
            }));
    }
    element
}

/// 带开关状态的工具条按钮（吸附等）。
fn toggle_chip(
    state: &AppState,
    theme: &Theme,
    id: &'static str,
    kind: Icon,
    label: &str,
    command: CommandId,
    active: bool,
    cx: &mut gpui::Context<Workbench>,
) -> Stateful<Div> {
    let enabled = command.availability(state).is_ready();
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
    let hover_bg = theme.bg_hover;

    let mut element = div()
        .id(id)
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
        .child(label.to_string());

    if enabled {
        element = element
            .cursor_pointer()
            .hover(move |style| style.bg(hover_bg))
            .on_click(cx.listener(move |this, _event, window, cx| {
                this.dispatch(command, window, cx);
            }));
    }
    element
}

fn tool_chip(theme: &Theme, kind: Icon, label: &str, active: bool, enabled: bool) -> Div {    let foreground = if !enabled {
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

fn footer(state: &AppState, ghost: Option<&DragGhost>, theme: &Theme) -> Div {
    let timeline = &state.timeline;
    let clip_count: usize = timeline.tracks.iter().map(|track| track.clips.len()).sum();
    let scroll_hint = if ghost.is_some() {
        "松开鼠标即可添加到目标轨道"
    } else {
        "Shift+滚轮横向滚动 · 滚轮上下滚动轨道 · 拖动播放头定位"
    };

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
            "{} 条轨道 · {} 个片段 · 滚动 {}",
            timeline.track_count(),
            clip_count,
            format_clock(timeline.scroll_ms)
        ))
        .child(scroll_hint)
}

fn track_headers(state: &AppState, theme: &Theme, cx: &mut gpui::Context<Workbench>) -> Div {
    let scroll_y = state.timeline.scroll_y_px;
    let column = div()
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

    let mut headers = div()
        .absolute()
        .top(px(-scroll_y))
        .left(px(0.0))
        .right(px(0.0))
        .flex()
        .flex_col();

    for track in &state.timeline.tracks {
        let selected = matches!(&state.selection, Selection::Track(id) if *id == track.id);
        headers = headers.child(track_head(track, selected, theme, cx));
    }

    column.child(
        div()
            .relative()
            .flex_1()
            .min_h_0()
            .w_full()
            .overflow_hidden()
            .child(headers),
    )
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
    track_id: Uuid,
    theme: &Theme,
    kind: Icon,
    active: bool,
    cx: &mut gpui::Context<Workbench>,
    handler: fn(&mut Workbench, Uuid, &mut gpui::Context<Workbench>),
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

fn lanes(
    state: &AppState,
    theme: &Theme,
    ruler_bounds: Rc<Cell<Option<Bounds<Pixels>>>>,
    ghost: Option<&DragGhost>,
    cx: &mut gpui::Context<Workbench>,
) -> Div {
    let timeline = &state.timeline;
    let pps = timeline.pixels_per_second;
    let duration = timeline.ruler_duration_ms();
    let scroll_px = timeline.scroll_px();

    let bounds_cell = ruler_bounds.clone();
    let ruler_theme = theme.clone();
    let ruler = canvas(
        move |bounds, _window, _cx| {
            bounds_cell.set(Some(bounds));
            bounds
        },
        move |bounds, _state, window, _cx| {
            paint_ruler(&ruler_theme, bounds, pps, duration, scroll_px, window);
        },
    )
    .h(px(metrics::RULER_H))
    .w_full()
    .border_b_1()
    .border_color(theme.border);

    let ruler_click = div()
        .id("timeline-ruler")
        .absolute()
        .inset_0()
        .cursor(CursorStyle::PointingHand)
        .on_mouse_down(
            gpui::MouseButton::Left,
            cx.listener(move |this, event: &gpui::MouseDownEvent, _window, cx| {
                cx.stop_propagation();
                this.begin_playhead_pointer(event.position, cx);
            }),
        );

    // 刻度文字（随滚动偏移移动）
    let (major_step, _) = tick_steps(pps);
    let mut ruler_labels = div().absolute().inset_0().overflow_hidden();
    let mut second = 0;
    while (second as f32) * pps - scroll_px <= 3000.0 {
        let x = second as f32 * pps - scroll_px;
        if x > 3000.0 {
            break;
        }
        if x >= 0.0 {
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
        }
        second += major_step;
    }

    let ruler_container = div()
        .relative()
        .h(px(metrics::RULER_H))
        .w_full()
        .flex_shrink_0()
        .bg(theme.bg_primary)
        .overflow_hidden()
        .on_scroll(cx.listener(|this, event: &gpui::ScrollEvent, window, cx| {
            this.handle_root_scroll(window, event, cx);
        }))
        .child(ruler)
        .child(ruler_labels)
        .child(ruler_click);

    let mut lane_stack = div()
        .absolute()
        .top(px(-timeline.scroll_y_px))
        .left(px(0.0))
        .right(px(0.0))
        .flex()
        .flex_col();
    // 视口宽度来自上一帧的刻度区域测量结果；首帧尚未测量时不做裁剪（全部绘制）。
    let visible_px = ruler_bounds
        .get()
        .map(|bounds| f32::from(bounds.size.width))
        .filter(|width| *width > 1.0)
        .unwrap_or(0.0);
    for track in &state.timeline.tracks {
        lane_stack = lane_stack.child(lane(track, state, ghost, visible_px, theme, cx));
    }

    let lanes_viewport = div()
        .relative()
        .flex_1()
        .min_h_0()
        .w_full()
        .overflow_hidden()
        .child(lane_stack);

    let playhead = playhead(state, theme, cx);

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
        .child(lanes_viewport)
        .child(playhead)
}

/// 视口裁剪开关（`FRAMETALE_NO_CULL=1` 可关闭，用于 A/B 性能对比）。
fn culling_enabled() -> bool {
    static ENABLED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ENABLED.get_or_init(|| std::env::var_os("FRAMETALE_NO_CULL").is_none())
}

fn tick_steps(pps: f32) -> (i64, i64) {    if pps >= 48.0 {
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
    scroll_px: f32,
    window: &mut Window,
) {
    let (major_step, minor_step) = tick_steps(pps);
    let width = f32::from(bounds.size.width);
    let bottom = bounds.bottom();

    let mut second = 0;
    loop {
        let x = second as f32 * pps - scroll_px;
        if x > width || (second * 1000) > duration {
            break;
        }
        if x >= 0.0 {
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
        }
        second += minor_step;
    }
}

fn lane(
    track: &Track,
    state: &AppState,
    ghost: Option<&DragGhost>,
    visible_px: f32,
    theme: &Theme,
    cx: &mut gpui::Context<Workbench>,
) -> Stateful<Div> {
    let height = track.kind.height();
    let dimmed = track.hidden;
    let track_id = track.id;

    let mut container = div()
        .id(element_id("lane", track_id))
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
        )
        .on_scroll(cx.listener(|this, event: &gpui::ScrollEvent, window, cx| {
            this.handle_root_scroll(window, event, cx);
        }));

    if dimmed {
        container = container.opacity(0.45);
    }

    // 拖入素材的落点预览
    if let Some(ghost) = ghost {
        if ghost.track_id == Some(track_id) && track.accepts(ghost.kind) {
            let left = state.timeline.ms_to_view_px(ghost.start_ms);
            let width = state.timeline.ms_to_px(ghost.duration_ms).max(2.0);
            container = container.child(
                div()
                    .absolute()
                    .left(px(left))
                    .top(px(5.0))
                    .w(px(width))
                    .h(px(height - 10.0))
                    .rounded(px(radius::CLIP))
                    .bg(theme.accent_dim)
                    .border_2()
                    .border_dashed()
                    .border_color(theme.accent)
                    .opacity(0.9)
                    .child(
                        div()
                            .px(px(6.0))
                            .pt(px(4.0))
                            .text_size(px(10.0))
                            .text_color(theme.accent_dim_text)
                            .child(format_clock(ghost.start_ms)),
                    ),
            );
        }
    }

    for clip in &track.clips {
        // 视口裁剪：只绘制与可视区域相交的片段（外加 200px 过扫描，避免边缘闪烁）。
        // 片段很多时这是时间线保持流畅的关键——不可见的片段不产生任何元素。
        if culling_enabled() && visible_px > 1.0 {
            let left = state.timeline.ms_to_view_px(clip.start_ms);
            let right = state.timeline.ms_to_view_px(clip.end_ms());
            if right < -200.0 || left > visible_px + 200.0 {
                continue;
            }
        }
        container = container.child(clip_element(
            state, track, clip, visible_px, theme, cx,
        ));
    }

    container
}

fn clip_element(
    state: &AppState,
    track: &Track,
    clip: &Clip,
    visible_px: f32,
    theme: &Theme,
    cx: &mut gpui::Context<Workbench>,
) -> Stateful<Div> {
    let timeline = &state.timeline;
    let left = timeline.ms_to_view_px(clip.start_ms);
    // 宽度严格等于时间长度，不做最小宽度补偿
    let width = timeline.ms_to_px(clip.duration_ms).max(1.0);
    let selected = state.selection.contains_clip(track.id, clip.id);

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
    let locked = track.locked;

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
        .cursor(if locked {
            CursorStyle::Arrow
        } else {
            CursorStyle::PointingHand
        })
        .on_mouse_down(
            gpui::MouseButton::Left,
            cx.listener(move |this, event: &gpui::MouseDownEvent, _window, cx| {
                cx.stop_propagation();
                this.begin_clip_pointer(track_id, clip_id, event.position, event.modifiers, cx);
            }),
        )
        .on_scroll(cx.listener(|this, event: &gpui::ScrollEvent, window, cx| {
            this.handle_root_scroll(window, event, cx);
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
                .left(px(8.0))
                .right(px(6.0))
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

    // 选中时显示时间范围
    if selected && width > 70.0 {
        element = element.child(
            div()
                .absolute()
                .bottom(px(4.0))
                .left(px(8.0))
                .font_family(FONT_MONO)
                .text_size(px(9.0))
                .text_color(theme.text_secondary)
                .child(format!(
                    "{} → {}",
                    format_clock(clip.start_ms),
                    format_clock(clip.end_ms())
                )),
        );
    }

    if clip.kind == MediaKind::Audio && !clip.missing {
        element = element.child(audio_stripes(theme));
    }

    if clip.kind == MediaKind::Video && !clip.missing {
        element = element.child(film_ticks(theme, left, width, visible_px));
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
                    .w(px(5.0))
                    .bg(theme.accent)
                    .opacity(0.9),
            )
            .child(
                div()
                    .absolute()
                    .right(px(0.0))
                    .top(px(0.0))
                    .bottom(px(0.0))
                    .w(px(5.0))
                    .bg(theme.accent)
                    .opacity(0.9),
            );

        // 左右裁剪热区：只在选中且轨道未锁定时出现
        if !locked {
            element = element
                .child(trim_handle(track_id, clip_id, TrimEdge::Start, theme, cx))
                .child(trim_handle(track_id, clip_id, TrimEdge::End, theme, cx));
        }
    }

    element
}

/// 裁剪热区：位于片段左右边缘 8px 内。
fn trim_handle(
    track_id: Uuid,
    clip_id: Uuid,
    edge: TrimEdge,
    theme: &Theme,
    cx: &mut gpui::Context<Workbench>,
) -> Div {
    let accent = theme.accent;
    let mut handle = div()
        .absolute()
        .top(px(0.0))
        .bottom(px(0.0))
        .w(px(9.0))
        .cursor(CursorStyle::ResizeLeftRight)
        .hover(move |style| style.bg(accent).opacity(0.35))
        .on_mouse_down(
            gpui::MouseButton::Left,
            cx.listener(move |this, event: &gpui::MouseDownEvent, _window, cx| {
                cx.stop_propagation();
                this.begin_trim_pointer(track_id, clip_id, edge, event.position, cx);
            }),
        );

    handle = match edge {
        TrimEdge::Start => handle.left(px(0.0)),
        TrimEdge::End => handle.right(px(0.0)),
    };
    handle
}

/// 视频片段的胶片分隔线（纯装饰，不代表真实帧内容）。
///
/// 只绘制落在可视窗口内的分隔线：片段被放大到很长时，装饰元素数量仍然有界。
fn film_ticks(theme: &Theme, left: f32, width: f32, visible_px: f32) -> Div {
    const STEP: f32 = 64.0;
    const MAX_TICKS: usize = 64;

    let mut ticks = div().absolute().inset_0().opacity(0.35);
    // 片段在视口内的可见区间（相对片段左边缘）
    let view_start = (-left).max(0.0);
    let view_end = if visible_px > 1.0 {
        (visible_px - left).min(width)
    } else {
        width
    };
    if view_end <= view_start {
        return ticks;
    }

    let first = (view_start / STEP).floor() * STEP;
    let mut x = first;
    let mut count = 0;
    while x < view_end && count < MAX_TICKS {
        if x >= 0.0 {
            ticks = ticks.child(
                div()
                    .absolute()
                    .left(px(x))
                    .top(px(3.0))
                    .bottom(px(0.0))
                    .w(px(1.0))
                    .bg(theme.clip_video_edge),
            );
            count += 1;
        }
        x += STEP;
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

fn playhead(state: &AppState, theme: &Theme, cx: &mut gpui::Context<Workbench>) -> Div {
    let timeline = &state.timeline;
    let x = timeline.ms_to_view_px(timeline.playhead_ms);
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
        .child(
            div()
                .id("playhead-handle")
                .absolute()
                .left(px(0.0))
                .top(px(0.0))
                .w(px(14.0))
                .h(px(metrics::RULER_H))
                .cursor(CursorStyle::ResizeLeftRight)
                .on_mouse_down(
                    gpui::MouseButton::Left,
                    cx.listener(|this, event: &gpui::MouseDownEvent, _window, cx| {
                        cx.stop_propagation();
                        this.begin_playhead_pointer(event.position, cx);
                    }),
                )
                .child(icon(Icon::Playhead, 12.0, theme.accent)),
        )
}
