//! 中央预览区：预览画布 + 传输控制条（时间码、逐帧、播放/暂停）。

use gpui::prelude::*;
use gpui::*;

use crate::engine::playback;
use crate::ui::app::FrameTaleApp;
use crate::ui::icons::Icon;
use crate::ui::theme::{Theme, layout};
use crate::ui::widgets::icon_btn;
use crate::utils::time::{format_fps, format_timecode};

impl FrameTaleApp {
    pub(crate) fn render_preview(
        &self,
        viewport: Size<Pixels>,
        timeline_h: f32,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let settings = &self.state.project.settings;
        let fps = settings.fps;
        let duration = self.state.duration_secs();
        let playhead = self.state.timeline.playhead_secs;
        let playing = self.state.playback.playing;

        let preview_w = viewport.width.as_f32()
            - if self.state.ui.show_media {
                layout::MEDIA_W
            } else {
                0.0
            }
            - if self.state.ui.show_inspector {
                layout::INSPECTOR_W
            } else {
                0.0
            };
        let area_h = viewport.height.as_f32()
            - layout::NAV_H
            - timeline_h
            - layout::STATUS_H
            - layout::TRANSPORT_H;
        let avail_w = (preview_w - 48.0).max(160.0);
        // 上下各留 28px，避免画框遮挡左上角的画布信息文字
        let avail_h = (area_h - 56.0).max(90.0);
        let ratio = settings.width as f32 / settings.height.max(1) as f32;
        let mut frame_w = avail_w.min(816.0);
        let mut frame_h = frame_w / ratio;
        if frame_h > avail_h {
            frame_h = avail_h;
            frame_w = frame_h * ratio;
        }

        let canvas_info = format!(
            "{} × {} · {} · 预览",
            settings.width,
            settings.height,
            format_fps(fps)
        );

        let active_clip = self.active_visual_clip_name(playhead);

        div()
            .flex_1()
            .min_w(px(0.0))
            .h_full()
            .bg(Theme::bg_primary())
            .flex()
            .flex_col()
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .relative()
                    .bg(Theme::bg_canvas())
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
                            .font_family(Theme::FONT_MONO)
                            .text_size(px(11.0))
                            .text_color(Theme::text_disabled())
                            .child(canvas_info),
                    )
                    .child(
                        // 16:9（或项目比例）预览画框
                        div()
                            .flex_none()
                            .w(px(frame_w))
                            .h(px(frame_h))
                            .rounded(px(2.0))
                            .border_1()
                            .border_color(rgb(0x2A2E36))
                            .overflow_hidden()
                            .shadow_lg()
                            .bg(linear_gradient(
                                135.0,
                                linear_color_stop(rgb(0x20242B), 0.0),
                                linear_color_stop(rgb(0x2E343E), 1.0),
                            ))
                            .flex()
                            .flex_col()
                            .items_center()
                            .justify_center()
                            .gap(px(8.0))
                            .child(Icon::Film.render(26.0, rgb(0x6B7280)))
                            .child(
                                div()
                                    .font_family(Theme::FONT_MONO)
                                    .text_size(px(11.0))
                                    .text_color(rgb(0x6B7280))
                                    .child("VIDEO FRAME"),
                            )
                            .child(
                                div()
                                    .mt(px(4.0))
                                    .px(px(8.0))
                                    .py(px(2.0))
                                    .rounded(px(4.0))
                                    .border_1()
                                    .border_color(Theme::border().opacity(0.7))
                                    .bg(Theme::bg_primary().opacity(0.55))
                                    .text_size(px(10.0))
                                    .text_color(Theme::text_secondary())
                                    .child("预览解码尚未接入 · 画布仅显示播放时钟位置"),
                            )
                            .when(active_clip.is_some(), |d| {
                                d.child(
                                    div()
                                        .text_size(px(11.0))
                                        .text_color(Theme::text_secondary())
                                        .child(format!(
                                            "当前片段 · {}",
                                            active_clip.clone().unwrap_or_default()
                                        )),
                                )
                            }),
                    ),
            )
            .child(self.render_transport(fps, duration, playhead, playing, cx))
    }

    fn render_transport(
        &self,
        fps: f64,
        duration: f64,
        playhead: f64,
        playing: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let aspect = aspect_label(
            self.state.project.settings.width,
            self.state.project.settings.height,
        );
        let can_play = duration > 0.0;

        div()
            .flex_none()
            .h(px(layout::TRANSPORT_H))
            .w_full()
            .px(px(16.0))
            .border_t_1()
            .border_color(Theme::border())
            .bg(Theme::bg_primary())
            .flex()
            .items_center()
            // 左：时间码
            .child(
                div()
                    .flex_1()
                    .flex()
                    .items_center()
                    .gap(px(6.0))
                    .child(
                        div()
                            .font_family(Theme::FONT_MONO)
                            .text_size(px(15.0))
                            .font_weight(Theme::WEIGHT_MEDIUM)
                            .text_color(Theme::text_primary())
                            .child(format_timecode(playhead, fps)),
                    )
                    .child(
                        div()
                            .font_family(Theme::FONT_MONO)
                            .text_size(px(13.0))
                            .text_color(Theme::text_secondary())
                            .child(format!("/ {}", format_timecode(duration, fps))),
                    ),
            )
            // 中：逐帧 / 播放 / 逐帧
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .child(icon_btn(
                        "tp-prev",
                        Icon::FramePrev,
                        false,
                        !can_play,
                        cx.listener(|this, _: &ClickEvent, window, cx| {
                            this.step_frame(-1, window, cx);
                        }),
                    ))
                    .child(
                        div()
                            .id("tp-play")
                            .flex_none()
                            .size(px(40.0))
                            .rounded_full()
                            .border_1()
                            .border_color(Theme::border())
                            .bg(Theme::bg_panel_2())
                            .flex()
                            .items_center()
                            .justify_center()
                            .when(can_play, |d| d.cursor_pointer())
                            .when(!can_play, |d| d.opacity(0.5))
                            .when(can_play, |d| {
                                d.hover(|s| {
                                    s.bg(Theme::bg_hover()).border_color(Theme::border_strong())
                                })
                            })
                            .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                                this.toggle_playback(window, cx);
                            }))
                            .child(if playing {
                                Icon::Pause.render(16.0, Theme::text_primary())
                            } else {
                                Icon::Play.render(16.0, Theme::text_primary())
                            }),
                    )
                    .child(icon_btn(
                        "tp-next",
                        Icon::FrameNext,
                        false,
                        !can_play,
                        cx.listener(|this, _: &ClickEvent, window, cx| {
                            this.step_frame(1, window, cx);
                        }),
                    )),
            )
            // 右：音量 / 画幅 / 适配（尚未实现的控件明确置灰并给出提示）
            .child(
                div()
                    .flex_1()
                    .flex()
                    .items_center()
                    .justify_end()
                    .gap(px(6.0))
                    .child(
                        div()
                            .id("tp-volume")
                            .flex_none()
                            .size(px(28.0))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded(px(6.0))
                            .cursor_pointer()
                            .hover(|s| s.bg(Theme::bg_panel_2()))
                            .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                                this.notify_unimplemented("预览音量控制", window, cx);
                            }))
                            .child(Icon::Volume.render(16.0, Theme::text_disabled())),
                    )
                    .child(self.planned_chip("tp-aspect", aspect, cx))
                    .child(self.planned_chip("tp-fit", "适应窗口".to_string(), cx)),
            )
    }

    /// 尚未实现的预览选项按钮：置灰外观 + 点击给出明确提示。
    fn planned_chip(
        &self,
        id: &'static str,
        label: String,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        div()
            .id(id)
            .flex_none()
            .h(px(28.0))
            .pl(px(10.0))
            .pr(px(6.0))
            .rounded(px(6.0))
            .border_1()
            .border_color(Theme::border())
            .bg(Theme::bg_panel())
            .flex()
            .items_center()
            .gap(px(6.0))
            .text_size(px(12.0))
            .text_color(Theme::text_disabled())
            .cursor_pointer()
            .hover(|s| s.border_color(Theme::border_strong()))
            .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                this.notify_unimplemented("预览画面缩放选项", window, cx);
            }))
            .child(label)
            .child(Icon::ChevronDown.render(16.0, Theme::text_disabled()))
    }

    /// 播放头所在位置最上层可见的视频/图片片段名。
    pub(crate) fn active_visual_clip_name(&self, time: f64) -> Option<String> {
        for track in &self.state.project.tracks {
            if track.kind != crate::timeline::model::TrackKind::Video || track.hidden {
                continue;
            }
            if let Some(clip) = track
                .clips
                .iter()
                .find(|c| time >= c.start_secs && time < c.end_secs())
            {
                return Some(clip.name.clone());
            }
        }
        None
    }
}

/// 计算画幅比例标签，例如 `16:9`。
pub fn aspect_label(width: u32, height: u32) -> String {
    fn gcd(mut a: u32, mut b: u32) -> u32 {
        while b != 0 {
            let t = a % b;
            a = b;
            b = t;
        }
        a.max(1)
    }
    let g = gcd(width.max(1), height.max(1));
    format!("{}:{}", width / g, height / g)
}

/// 逐帧步进辅助（供快捷键与按钮共用，当前播放头会被暂停）。
impl FrameTaleApp {
    pub(crate) fn step_frame(&mut self, frames: i64, _window: &mut Window, cx: &mut Context<Self>) {
        let duration = self.state.duration_secs();
        if duration <= 0.0 {
            return;
        }
        self.pause_playback(cx);
        let fps = self.state.project.settings.fps;
        self.state.timeline.playhead_secs =
            playback::step_frames(self.state.timeline.playhead_secs, frames, fps, duration);
        cx.notify();
    }
}
