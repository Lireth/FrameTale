//! 中央预览区：画布、时间码、播放控制。

use gpui::prelude::*;
use gpui::{div, px, Div, InteractiveElement};

use crate::core::icons::{icon, Icon};
use crate::core::state::AppState;
use crate::core::theme::{metrics, radius, Theme, FONT_MONO};
use crate::ui::widgets::button::icon_button;
use crate::ui::workbench::Workbench;
use crate::utils::timecode::format_timecode;

/// 渲染预览区。
pub fn render(state: &AppState, theme: &Theme, cx: &mut gpui::Context<Workbench>) -> Div {
    let fps = state.project.settings.fps;
    let duration = state.playback_duration_ms();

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
        .child(frame(state, theme));

    let transport = transport_bar(state, theme, duration, fps, cx);

    div()
        .flex_1()
        .min_w_0()
        .h_full()
        .flex()
        .flex_col()
        .bg(theme.bg_primary)
        .child(canvas)
        .child(transport)
}

/// 16:9 预览画布。
fn frame(state: &AppState, theme: &Theme) -> Div {
    let mut inner = div()
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap(px(8.0));

    match state.clip_at_playhead() {
        Some((track, clip)) => {
            inner = inner
                .child(icon(Icon::Film, 26.0, theme.text_disabled))
                .child(
                    div()
                        .font_family(FONT_MONO)
                        .text_size(px(11.0))
                        .text_color(theme.text_secondary)
                        .child(format!("{} · {}", track.name, clip.name)),
                )
                .child(
                    div()
                        .text_size(px(11.0))
                        .text_color(theme.text_disabled)
                        .child("预览解码将在剪辑引擎阶段接入"),
                );
        }
        None => {
            let hint = if state.playback_duration_ms() == 0 {
                "时间线为空 · 导入素材或载入示例项目"
            } else {
                "播放头处没有画面"
            };
            inner = inner
                .child(icon(Icon::Film, 26.0, theme.text_disabled))
                .child(
                    div()
                        .font_family(FONT_MONO)
                        .text_size(px(11.0))
                        .text_color(theme.text_disabled)
                        .child("VIDEO FRAME 16:9"),
                )
                .child(
                    div()
                        .text_size(px(11.0))
                        .text_color(theme.text_disabled)
                        .child(hint),
                );
        }
    }

    div()
        .w_full()
        .max_w(px(760.0))
        .aspect_ratio(16.0 / 9.0)
        .rounded(px(2.0))
        .bg(theme.bg_panel)
        .border_1()
        .border_color(theme.border_faint)
        .flex()
        .items_center()
        .justify_center()
        .child(inner)
}

fn transport_bar(
    state: &AppState,
    theme: &Theme,
    duration: i64,
    fps: f64,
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
                this.seek_by(-1_000 / 30, cx);
            },
        ))
    } else {
        icon_button("transport-prev", theme, Icon::PrevFrame, false, false)
    };

    let next = if frame_step_enabled {
        icon_button("transport-next", theme, Icon::NextFrame, true, false).on_click(cx.listener(
            |this, _event, _window, cx| {
                this.seek_by(1_000 / 30, cx);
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
                .child(chip(theme, &state.project.settings.aspect_ratio_label()))
                .child(chip(theme, "适应窗口")),
        )
}

/// 只读信息标签（非按钮，避免误导为可点击功能）。
fn chip(theme: &Theme, label: &str) -> Div {
    div()
        .flex()
        .items_center()
        .h(px(24.0))
        .px(px(8.0))
        .rounded(px(radius::CONTROL))
        .bg(theme.bg_panel)
        .border_1()
        .border_color(theme.border)
        .text_size(px(11.0))
        .text_color(theme.text_secondary)
        .child(label.to_string())
}
