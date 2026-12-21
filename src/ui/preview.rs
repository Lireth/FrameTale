//! 中央预览区：真实视频画面、进度拖动、时间码与播放控制。
//!
//! 预览画面来自解码引擎交付的真实帧（BGRA → `gpui::RenderImage`），
//! 不是定时替换的静态图片：每一帧都由 ffmpeg 按播放头时间解码得到。

use std::cell::Cell;
use std::rc::Rc;

use gpui::prelude::*;
use gpui::{
    canvas, div, fill, img, point, px, size, Bounds, Div, InteractiveElement, Pixels, Stateful,
};

use crate::core::icons::{icon, Icon};
use crate::core::state::{AppState, PreviewFrame};
use crate::core::theme::{metrics, radius, Theme, FONT_MONO};
use crate::engine::decoder::DecoderStatus;
use crate::ui::widgets::button::icon_button;
use crate::ui::workbench::Workbench;
use crate::utils::timecode::format_timecode;

/// 渲染预览区。
///
/// `scrub_bounds` 由进度条自绘时写入，供工作台把指针位置换算成时间。
pub fn render(
    state: &AppState,
    theme: &Theme,
    scrub_bounds: Rc<Cell<Option<Bounds<Pixels>>>>,
    cx: &mut gpui::Context<Workbench>,
) -> Div {
    let fps = state.project.settings.fps;
    let duration = state.playback_duration_ms();
    let status = state.decoder.status();

    let canvas = div()
        .relative()
        .flex_1()
        .min_h_0()
        .w_full()
        .bg(theme.bg_canvas)
        .flex()
        .items_center()
        .justify_center()
        .p(px(24.0))
        .overflow_hidden()
        .child(
            div()
                .absolute()
                .top(px(12.0))
                .left(px(24.0))
                .font_family(FONT_MONO)
                .text_size(px(11.0))
                .text_color(theme.text_disabled)
                .child(format!(
                    "{} · {} · 预览",
                    state.project.resolution_label(),
                    crate::utils::format::format_fps(state.project.settings.fps)
                )),
        )
        .child(frame(state, theme, &status, fps));

    let transport = transport_bar(state, theme, duration, fps, &status, cx);
    let scrub = scrub_bar(state, theme, scrub_bounds, cx);

    div()
        .flex_1()
        .min_w_0()
        .h_full()
        .flex()
        .flex_col()
        .bg(theme.bg_primary)
        .child(canvas)
        .child(scrub)
        .child(transport)
}

/// 画面容器：按项目画幅比例显示真实帧。
fn frame(state: &AppState, theme: &Theme, status: &DecoderStatus, fps: f64) -> Div {
    let ratio = state.project.settings.width as f32 / state.project.settings.height.max(1) as f32;

    let mut container = div()
        .relative()
        .w_full()
        .max_w(px(760.0))
        .aspect_ratio(ratio.max(0.1))
        .rounded(px(2.0))
        .bg(theme.bg_canvas)
        .border_1()
        .border_color(theme.border_faint)
        .overflow_hidden()
        .flex()
        .items_center()
        .justify_center();

    match &state.preview.frame {
        Some(frame) => {
            container = container
                .child(
                    img(frame.image.clone())
                        .w_full()
                        .h_full()
                        .object_fit(gpui::ObjectFit::Contain),
                )
                .child(frame_badge(theme, frame, fps))
                .child(decoder_badge(theme, status));
        }
        None => {
            container = container.child(placeholder(state, theme, status));
        }
    }

    if let Some(message) = state.preview.message.as_ref() {
        container = container.child(message_banner(theme, message));
    }

    container
}

/// 左上角：素材名 + 源素材时间码 + 解码耗时。
fn frame_badge(theme: &Theme, frame: &PreviewFrame, fps: f64) -> Div {
    let source = if frame.source_ms > 0 {
        format!(" · {}", format_timecode(frame.source_ms, fps))
    } else {
        String::new()
    };
    let timing = if frame.from_cache {
        " · 缓存".to_string()
    } else {
        format!(" · {}ms", frame.decode_ms)
    };
    let size = format!(" · {}×{}", frame.width, frame.height);

    div()
        .absolute()
        .left(px(8.0))
        .top(px(8.0))
        .flex()
        .items_center()
        .gap(px(4.0))
        .px(px(6.0))
        .py(px(3.0))
        .rounded(px(radius::CONTROL))
        .bg(theme.preview_overlay)
        .font_family(FONT_MONO)
        .text_size(px(10.0))
        .text_color(theme.text_primary)
        .child(format!("{}{}{}{}", frame.asset_name, source, size, timing))
}

/// 右上角：实际使用的解码方式（硬件 / CPU）。
fn decoder_badge(theme: &Theme, status: &DecoderStatus) -> Div {
    let is_gpu = status.accel.is_some() && status.confirmed;
    let color = if is_gpu {
        theme.success
    } else {
        theme.text_secondary
    };
    div()
        .absolute()
        .right(px(8.0))
        .top(px(8.0))
        .flex()
        .items_center()
        .gap(px(4.0))
        .px(px(6.0))
        .py(px(3.0))
        .rounded(px(radius::CONTROL))
        .bg(theme.preview_overlay)
        .text_size(px(10.0))
        .text_color(color)
        .child(status.summary())
}

/// 没有画面时的占位说明（真实说明原因，不伪装成画面）。
fn placeholder(state: &AppState, theme: &Theme, status: &DecoderStatus) -> Div {
    let (title, hint) = if status.probing {
        (
            "正在检测硬件解码能力".to_string(),
            "首次解码会用当前素材做一次真实解码验证".to_string(),
        )
    } else if state.preview.pending {
        (
            "解码中…".to_string(),
            "正在从素材中提取播放头处的画面".to_string(),
        )
    } else {
        let hint = state
            .preview
            .message
            .clone()
            .or_else(|| state.preview_target().err())
            .unwrap_or_else(|| "播放头处没有画面".to_string());
        ("VIDEO FRAME".to_string(), hint)
    };

    div()
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap(px(8.0))
        .child(icon(Icon::Film, 26.0, theme.text_disabled))
        .child(
            div()
                .font_family(FONT_MONO)
                .text_size(px(11.0))
                .text_color(theme.text_secondary)
                .child(title),
        )
        .child(
            div()
                .text_size(px(11.0))
                .text_color(theme.text_disabled)
                .child(hint),
        )
}

/// 底部错误 / 提示横幅。
fn message_banner(theme: &Theme, message: &str) -> Div {
    div()
        .absolute()
        .left(px(8.0))
        .right(px(8.0))
        .bottom(px(8.0))
        .px(px(8.0))
        .py(px(4.0))
        .rounded(px(radius::CONTROL))
        .bg(theme.preview_overlay)
        .text_size(px(10.0))
        .text_color(theme.warning)
        .child(message.to_string())
}

/// 进度条：可点击 / 拖动定位。
fn scrub_bar(
    state: &AppState,
    theme: &Theme,
    bounds_cell: Rc<Cell<Option<Bounds<Pixels>>>>,
    cx: &mut gpui::Context<Workbench>,
) -> Stateful<Div> {
    let duration = state.playback_duration_ms().max(0);
    let fraction = if duration > 0 {
        (state.timeline.playhead_ms as f32 / duration as f32).clamp(0.0, 1.0)
    } else {
        0.0
    };

    let paint_theme = theme.clone();
    let measure = bounds_cell;
    let track = canvas(
        move |bounds, _window, _cx| {
            measure.set(Some(bounds));
            bounds
        },
        move |bounds, _state, window, _cx| {
            let center = bounds.center().y;
            let base = Bounds::new(
                point(bounds.left(), center - px(2.0)),
                size(bounds.size.width, px(4.0)),
            );
            window.paint_quad(fill(base, paint_theme.bg_panel_2).corner_radii(px(2.0)));

            let filled_width = bounds.size.width * fraction;
            if filled_width > px(0.0) {
                let filled = Bounds::new(
                    point(bounds.left(), center - px(2.0)),
                    size(filled_width, px(4.0)),
                );
                window.paint_quad(fill(filled, paint_theme.accent).corner_radii(px(2.0)));
            }

            let knob_radius = px(5.0);
            let knob = Bounds::new(
                point(
                    bounds.left() + filled_width - knob_radius,
                    center - knob_radius,
                ),
                size(knob_radius * 2.0, knob_radius * 2.0),
            );
            window.paint_quad(fill(knob, paint_theme.text_primary).corner_radii(knob_radius));
        },
    )
    .w_full()
    .h_full();

    div()
        .id("preview-scrub")
        .w_full()
        .h(px(18.0))
        .px(px(16.0))
        .flex()
        .items_center()
        .cursor_pointer()
        .child(track)
        .on_mouse_down(
            gpui::MouseButton::Left,
            cx.listener(|this, event: &gpui::MouseDownEvent, _window, cx| {
                cx.stop_propagation();
                this.begin_scrub_pointer(event.position, cx);
            }),
        )
}

fn transport_bar(
    state: &AppState,
    theme: &Theme,
    duration: i64,
    fps: f64,
    status: &DecoderStatus,
    cx: &mut gpui::Context<Workbench>,
) -> Div {
    let playing = state.playing;
    let can_play = duration > 0;

    let play_icon = if playing { Icon::Pause } else { Icon::Play };
    let play_bg = if can_play {
        theme.accent
    } else {
        theme.bg_panel_2
    };
    let play_fg = if can_play {
        theme.text_inverse
    } else {
        theme.text_disabled
    };

    let mut play_button = div()
        .id("transport-play")
        .flex()
        .items_center()
        .justify_center()
        .w(px(40.0))
        .h(px(40.0))
        .rounded_full()
        .bg(play_bg)
        .border_1()
        .border_color(if can_play { theme.accent } else { theme.border })
        .child(icon(play_icon, 16.0, play_fg));

    if can_play {
        let hover_bg = if playing {
            theme.accent_pressed
        } else {
            theme.accent_hover
        };
        play_button = play_button
            .cursor_pointer()
            .hover(move |style| style.bg(hover_bg))
            .on_click(cx.listener(|this, _event, window, cx| {
                this.toggle_playback(window, cx);
            }));
    }

    let frame_step_enabled = duration > 0;

    let prev = if frame_step_enabled {
        icon_button("transport-prev", theme, Icon::PrevFrame, true, false).on_click(cx.listener(
            |this, _event, _window, cx| {
                this.step_frame(-1, cx);
            },
        ))
    } else {
        icon_button("transport-prev", theme, Icon::PrevFrame, false, false)
    };

    let next = if frame_step_enabled {
        icon_button("transport-next", theme, Icon::NextFrame, true, false).on_click(cx.listener(
            |this, _event, _window, cx| {
                this.step_frame(1, cx);
            },
        ))
    } else {
        icon_button("transport-next", theme, Icon::NextFrame, false, false)
    };

    div()
        .h(px(metrics::TRANSPORT_H))
        .w_full()
        .flex_shrink_0()
        .flex()
        .items_center()
        .px(px(16.0))
        .border_t_1()
        .border_color(theme.border)
        .bg(theme.bg_primary)
        .child(
            div()
                .flex_1()
                .flex()
                .items_center()
                .gap(px(6.0))
                .child(
                    div()
                        .font_family(FONT_MONO)
                        .text_size(px(15.0))
                        .text_color(theme.text_primary)
                        .child(format_timecode(state.timeline.playhead_ms, fps)),
                )
                .child(
                    div()
                        .font_family(FONT_MONO)
                        .text_size(px(13.0))
                        .text_color(theme.text_secondary)
                        .child(format!(" / {}", format_timecode(duration, fps))),
                ),
        )
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(8.0))
                .child(prev)
                .child(play_button)
                .child(next),
        )
        .child(
            div()
                .flex_1()
                .flex()
                .items_center()
                .justify_end()
                .gap(px(6.0))
                .child(chip(theme, &status.summary(), status.accel.is_some()))
                .child(chip(
                    theme,
                    &state.project.settings.aspect_ratio_label(),
                    false,
                )),
        )
}

/// 只读信息标签（非按钮，避免误导为可点击功能）。
fn chip(theme: &Theme, label: &str, highlight: bool) -> Div {
    div()
        .flex()
        .items_center()
        .h(px(24.0))
        .px(px(8.0))
        .rounded(px(radius::CONTROL))
        .bg(theme.bg_panel)
        .border_1()
        .border_color(if highlight {
            theme.success
        } else {
            theme.border
        })
        .text_size(px(11.0))
        .text_color(if highlight {
            theme.success
        } else {
            theme.text_secondary
        })
        .child(label.to_string())
}
