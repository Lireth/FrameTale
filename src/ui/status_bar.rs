//! 底部状态栏：项目状态、缓存状态、运行信息。

use gpui::prelude::*;
use gpui::{div, px, Div};

use crate::core::state::AppState;
use crate::core::theme::{metrics, Theme, FONT_MONO};
use crate::utils::format::format_bytes;
use crate::utils::timecode::format_clock;

/// 渲染状态栏。
pub fn render(state: &AppState, theme: &Theme) -> Div {
    let saved = !state.dirty;
    let (dot_color, save_text) = if state.saving {
        (theme.accent, "保存中…".to_string())
    } else if state.opening {
        (theme.accent, "打开中…".to_string())
    } else if saved {
        (theme.success, "已保存".to_string())
    } else if state.autosave_error.is_some() {
        (theme.danger, "有未保存的更改（自动保存失败）".to_string())
    } else if let Some(ms) = state.autosaved_at_ms {
        (
            theme.warning,
            format!(
                "有未保存的更改 · 自动保存于 {}",
                crate::utils::clock::format_relative_time(ms)
            ),
        )
    } else {
        (theme.warning, "有未保存的更改".to_string())
    };
    let save_time = state
        .last_saved_at_ms
        .map(|ms| format!(" · {}", format_timestamp_local(ms)))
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

    // 缩略图缓存状态：后台任务数与已缓存素材数
    let thumbnail_total = state.media.assets.len();
    let thumbnail_cached = state.media.thumbnail_count();
    let (cache_text, cache_color) = if state.thumbnail_pending > 0 {
        (
            format!("缩略图生成中 · 剩余 {} 项", state.thumbnail_pending),
            theme.warning,
        )
    } else if thumbnail_cached > 0 {
        (
            format!("缩略图缓存 {thumbnail_cached}/{thumbnail_total}"),
            theme.success,
        )
    } else if state.ffmpeg.is_some() {
        ("缩略图缓存待生成".to_string(), theme.text_disabled)
    } else {
        ("未检测到 ffmpeg（无缩略图）".to_string(), theme.warning)
    };

    let missing = state.media.missing_count();
    let mut middle = div()
        .flex()
        .items_center()
        .gap(px(10.0))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(5.0))
                .child(div().w(px(6.0)).h(px(6.0)).rounded_full().bg(cache_color))
                .child(div().text_color(theme.text_secondary).child(cache_text)),
        )
        .child(div().w(px(1.0)).h(px(10.0)).bg(theme.border))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(5.0))
                .child(div().w(px(6.0)).h(px(6.0)).rounded_full().bg(ffprobe_color))
                .child(div().text_color(theme.text_secondary).child(ffprobe_text)),
        )
        .child(div().w(px(1.0)).h(px(10.0)).bg(theme.border))
        .child(decode_text(state, theme));

    if missing > 0 {
        middle = middle
            .child(div().w(px(1.0)).h(px(10.0)).bg(theme.border))
            .child(
                div()
                    .text_color(theme.warning)
                    .child(format!("{missing} 个素材源文件缺失")),
            );
    }

    if state.export.is_running() {
        let progress = &state.export.progress;
        let percent = (progress.fraction() * 100.0).round() as i32;
        middle = middle
            .child(div().w(px(1.0)).h(px(10.0)).bg(theme.border))
            .child(div().text_color(theme.accent).child(format!(
                "导出 {} · {}% · {} / {}",
                progress.stage.label(),
                percent,
                format_clock(progress.processed_ms),
                format_clock(progress.total_ms)
            )));
    }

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
        .child(middle)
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
                .child(format!("v{}", env!("CARGO_PKG_VERSION")))
                .child(div().w(px(1.0)).h(px(10.0)).bg(theme.border))
                .child(state.project.resolution_label()),
        )
}

/// 状态栏的时间戳：与 `format_timestamp` 一致（UTC 口径，仅作参考）。
fn format_timestamp_local(ms: u64) -> String {
    crate::utils::clock::format_timestamp(ms)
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

/// 解码方式与帧缓存状态（硬件解码必须经过真实解码确认才算已启用）。
fn decode_text(state: &AppState, theme: &Theme) -> Div {
    let status = state.decoder.status();
    let active = status.accel.is_some() && status.confirmed;
    let color = if active {
        theme.success
    } else if status.error.is_some() {
        theme.warning
    } else {
        theme.text_secondary
    };

    let cache = if status.cache_bytes > 0 {
        format!(
            " · 缓存 {} 帧 {}",
            status.cache_frames,
            format_bytes(status.cache_bytes as u64)
        )
    } else {
        String::new()
    };

    div()
        .flex()
        .items_center()
        .gap(px(5.0))
        .child(div().w(px(6.0)).h(px(6.0)).rounded_full().bg(color))
        .child(div().text_color(theme.text_secondary).child(format!(
            "解码 {}{}",
            status.summary(),
            cache
        )))
}
