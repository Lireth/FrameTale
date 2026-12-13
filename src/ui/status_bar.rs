//! 底部状态栏：项目状态、缓存状态、运行信息。

use gpui::prelude::*;
use gpui::{div, px, Div};

use crate::core::state::AppState;
use crate::core::theme::{metrics, Theme, FONT_MONO};
use crate::utils::timecode::format_clock;

/// 渲染状态栏。
pub fn render(state: &AppState, theme: &Theme) -> Div {
    let saved = !state.dirty;
    let dot_color = if saved { theme.success } else { theme.warning };
    let save_text = if saved {
        "已保存".to_string()
    } else {
        "有未保存的更改".to_string()
    };
    let save_time = state
        .last_saved_at_ms
        .map(|ms| format!(" · {}", crate::utils::clock::format_timestamp(ms)))
        .unwrap_or_default();

    let ffprobe_text = match &state.ffprobe {
        Some(ffprobe) => format!("ffprobe 已就绪（{}）", short_version(&ffprobe.version)),
        None => "未检测到 ffprobe".to_string(),
    };
    let ffprobe_color = if state.ffprobe.is_some() {
        theme.success
    } else {
        theme.warning
    };

    div()
        .h(px(metrics::STATUS_H))
        .w_full()
        .flex_shrink_0()
        .flex()
        .items_center()
        .justify_between()
        .px(px(12.0))
        .bg(theme.bg_panel)
        .border_t_1()
        .border_color(theme.border)
        .text_size(px(11.0))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(8.0))
                .child(div().w(px(6.0)).h(px(6.0)).rounded_full().bg(dot_color))
                .child(div().text_color(theme.text_secondary).child(format!(
                    "{} · {save_text}{save_time}",
                    state.project_title()
                ))),
        )
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(10.0))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(5.0))
                        .child(
                            div()
                                .w(px(6.0))
                                .h(px(6.0))
                                .rounded_full()
                                .bg(theme.text_disabled),
                        )
                        .child(
                            div()
                                .text_color(theme.text_secondary)
                                .child("缓存：未启用（渲染缓存待接入）"),
                        ),
                )
                .child(div().w(px(1.0)).h(px(10.0)).bg(theme.border))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(5.0))
                        .child(div().w(px(6.0)).h(px(6.0)).rounded_full().bg(ffprobe_color))
                        .child(div().text_color(theme.text_secondary).child(ffprobe_text)),
                ),
        )
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(10.0))
                .font_family(FONT_MONO)
                .text_color(theme.text_disabled)
                .child(format!(
                    "播放头 {}",
                    format_clock(state.timeline.playhead_ms)
                ))
                .child(div().w(px(1.0)).h(px(10.0)).bg(theme.border))
                .child(format!(
                    "运行 {}",
                    format_clock(state.uptime_seconds() as i64 * 1000)
                ))
                .child(div().w(px(1.0)).h(px(10.0)).bg(theme.border))
                .child("GPUI 0.3.0")
                .child(div().w(px(1.0)).h(px(10.0)).bg(theme.border))
                .child(state.project.resolution_label()),
        )
}

/// 只保留版本号片段，避免状态栏过长。
fn short_version(version: &str) -> String {
    // ffprobe 首行形如 "ffprobe version 7.1.1-full_build-www.gyan.dev ..."
    version
        .split_whitespace()
        .nth(2)
        .unwrap_or(version)
        .trim_end_matches(',')
        .to_string()
}
