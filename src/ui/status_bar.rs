//! 底部状态栏：项目状态、缓存状态与运行信息。

use gpui::prelude::*;
use gpui::*;

use crate::ui::app::FrameTaleApp;
use crate::ui::theme::{Theme, layout};

impl FrameTaleApp {
    pub(crate) fn render_status_bar(&self) -> impl IntoElement + use<> {
        let state = &self.state;
        let saved = !state.dirty;
        let dot_color = if saved {
            Theme::success()
        } else {
            Theme::warning()
        };
        let project_status = if saved {
            "已保存"
        } else {
            "未保存修改"
        };
        let transport = if state.playback.playing {
            "播放中"
        } else {
            "已暂停"
        };

        let cache_status = if state.ui.pending_probes > 0 {
            format!("素材探测中（{}）", state.ui.pending_probes)
        } else if state.ui.saving {
            "项目保存中".to_string()
        } else {
            let frames = self.preview_runtime.cached_frames();
            if frames == 0 {
                "预览缓存空闲".to_string()
            } else {
                format!(
                    "预览缓存 {frames} 帧 · {:.1} MB",
                    self.preview_runtime.cached_bytes() as f64 / (1024.0 * 1024.0)
                )
            }
        };

        let runtime_info = format!(
            "FFmpeg {} · FFprobe {} · FrameTale v{}",
            self.services.ffmpeg.short_status(),
            self.services.ffprobe.short_status(),
            self.version
        );

        div()
            .flex_none()
            .h(px(layout::STATUS_H))
            .w_full()
            .px(px(12.0))
            .bg(Theme::bg_panel())
            .border_t_1()
            .border_color(Theme::border())
            .flex()
            .items_center()
            .justify_between()
            .gap(px(12.0))
            .text_size(px(11.0))
            .text_color(Theme::text_secondary())
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .min_w(px(0.0))
                    .child(div().flex_none().size(px(6.0)).rounded_full().bg(dot_color))
                    .child(
                        div()
                            .text_color(Theme::text_primary())
                            .truncate()
                            .child(state.project.name.clone()),
                    )
                    .child(div().text_color(Theme::text_disabled()).child("·"))
                    .child(project_status)
                    .child(div().text_color(Theme::text_disabled()).child("·"))
                    .child(transport),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.0))
                    .flex_none()
                    .child(cache_status),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.0))
                    .flex_none()
                    .font_family(Theme::FONT_MONO)
                    .text_size(px(11.0))
                    .child(runtime_info),
            )
    }
}
