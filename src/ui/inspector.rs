//! 右侧属性检查器：展示当前选中片段 / 素材 / 项目的真实信息。

use gpui::prelude::*;
use gpui::*;

use crate::core::commands::CommandId;
use crate::media::library::{MediaAsset, MediaKind};
use crate::timeline::model::{Clip, Track};
use crate::ui::app::FrameTaleApp;
use crate::ui::icons::Icon;
use crate::ui::theme::{Theme, layout};
use crate::ui::widgets::{btn_primary, btn_secondary, rule};
use crate::utils::format;
use crate::utils::time::{format_fps, format_timecode};

impl FrameTaleApp {
    pub(crate) fn render_inspector(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let body = if let Some((track, clip)) = self.state.selected_clip() {
            self.inspector_for_clip(track, clip, cx)
        } else if let Some(asset) = self.state.selected_asset() {
            self.inspector_for_asset(asset, cx)
        } else {
            self.inspector_for_project()
        };

        div()
            .flex_none()
            .w(px(layout::INSPECTOR_W))
            .h_full()
            .bg(Theme::bg_panel())
            .border_l_1()
            .border_color(Theme::border())
            .flex()
            .flex_col()
            .gap(px(6.0))
            .p(px(12.0))
            .overflow_hidden()
            .child(
                div()
                    .flex_none()
                    .h(px(22.0))
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .text_size(px(16.0))
                            .line_height(px(22.0))
                            .font_weight(Theme::WEIGHT_SEMIBOLD)
                            .child("属性"),
                    )
                    .child(
                        div()
                            .id("insp-more")
                            .size(px(22.0))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded(px(6.0))
                            .cursor_pointer()
                            .hover(|s| s.bg(Theme::bg_panel_2()))
                            .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                                this.notify_unimplemented("更多属性操作", window, cx);
                            }))
                            .child(Icon::More.render(14.0, Theme::text_secondary())),
                    ),
            )
            .child(
                div()
                    .id("inspector-scroll")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .flex()
                    .flex_col()
                    .gap(px(6.0))
                    .child(body),
            )
    }

    fn inspector_for_clip(&self, track: &Track, clip: &Clip, cx: &mut Context<Self>) -> AnyElement {
        let asset = self.state.project.asset(clip.asset_id);
        let fps = self.state.project.settings.fps;
        let kind_label = format!("{}片段", clip.kind.label());

        let mut sections: Vec<AnyElement> = Vec::new();

        sections.push(
            object_card(
                clip.kind,
                clip.name.clone(),
                format!("{kind_label} · {}", track.name),
            )
            .into_any_element(),
        );

        // 素材信息
        let mut asset_rows: Vec<AnyElement> = vec![
            prop_row("文件", clip.name.clone(), false).into_any_element(),
            prop_row("类型", clip.kind.label().to_string(), false).into_any_element(),
        ];
        if let Some(asset) = asset {
            asset_rows.push(
                prop_row("大小", format::format_bytes(asset.file_size), true).into_any_element(),
            );
            asset_rows
                .push(prop_row("路径", asset.path.display().to_string(), false).into_any_element());
        }
        sections.push(prop_group("素材信息", asset_rows).into_any_element());

        // 视频信息（素材为视频/图片且有探测数据时）
        if let Some(asset) = asset
            && asset.kind != MediaKind::Audio
        {
            let mut rows: Vec<AnyElement> = Vec::new();
            match (asset.width, asset.height) {
                (Some(w), Some(h)) => rows.push(
                    prop_row("分辨率", format::format_resolution(w, h), true).into_any_element(),
                ),
                _ => rows.push(prop_row("分辨率", "未知".to_string(), false).into_any_element()),
            }
            rows.push(
                prop_row(
                    "帧率",
                    asset
                        .frame_rate
                        .map(format_fps)
                        .unwrap_or_else(|| "—".to_string()),
                    true,
                )
                .into_any_element(),
            );
            rows.push(
                prop_row(
                    "编码",
                    asset
                        .video_codec
                        .as_deref()
                        .map(format::pretty_codec)
                        .unwrap_or_else(|| "—".to_string()),
                    true,
                )
                .into_any_element(),
            );
            rows.push(
                prop_row(
                    "容器",
                    asset
                        .container
                        .as_deref()
                        .map(format::pretty_container)
                        .unwrap_or_else(|| "—".to_string()),
                    true,
                )
                .into_any_element(),
            );
            sections.push(rule().into_any_element());
            sections.push(prop_group("视频信息", rows).into_any_element());
        }

        // 音频信息
        if let Some(asset) = asset
            && asset.kind != MediaKind::Image
            && asset.audio_codec.is_some()
        {
            let rows = vec![
                prop_row(
                    "编码",
                    asset
                        .audio_codec
                        .as_deref()
                        .map(format::pretty_codec)
                        .unwrap_or_else(|| "—".to_string()),
                    true,
                )
                .into_any_element(),
                prop_row(
                    "声道",
                    format::format_channels(
                        asset.channel_layout.as_deref(),
                        asset.channels.unwrap_or(0),
                    ),
                    false,
                )
                .into_any_element(),
                prop_row(
                    "采样率",
                    asset
                        .sample_rate
                        .map(format::format_sample_rate)
                        .unwrap_or_else(|| "—".to_string()),
                    true,
                )
                .into_any_element(),
            ];
            sections.push(rule().into_any_element());
            sections.push(prop_group("音频信息", rows).into_any_element());
        }

        // 片段位置
        sections.push(rule().into_any_element());
        sections.push(
            prop_group(
                "片段位置",
                vec![
                    prop_row("所在轨道", track.name.clone(), false).into_any_element(),
                    prop_row("起始时间", format_timecode(clip.start_secs, fps), true)
                        .into_any_element(),
                    prop_row("结束时间", format_timecode(clip.end_secs(), fps), true)
                        .into_any_element(),
                    prop_row("时长", format_timecode(clip.duration_secs, fps), true)
                        .into_any_element(),
                ],
            )
            .into_any_element(),
        );

        sections.push(rule().into_any_element());
        sections.push(
            prop_group(
                "入点 / 出点",
                vec![
                    prop_row("入点", format_timecode(clip.source_in_secs, fps), true)
                        .into_any_element(),
                    prop_row(
                        "出点",
                        format_timecode(clip.source_in_secs + clip.duration_secs, fps),
                        true,
                    )
                    .into_any_element(),
                ],
            )
            .into_any_element(),
        );

        // 操作
        sections.push(
            div()
                .pt(px(6.0))
                .child(btn_secondary(
                    "insp-remove-clip",
                    "从时间线移除",
                    Some(Icon::Trash),
                    false,
                    cx.listener(|this, _: &ClickEvent, window, cx| {
                        this.dispatch(CommandId::DeleteSelectedClip, window, cx);
                    }),
                ))
                .into_any_element(),
        );

        div()
            .flex()
            .flex_col()
            .gap(px(6.0))
            .children(sections)
            .into_any_element()
    }

    fn inspector_for_asset(&self, asset: &MediaAsset, cx: &mut Context<Self>) -> AnyElement {
        let mut sections: Vec<AnyElement> = Vec::new();
        sections.push(
            object_card(
                asset.kind,
                asset.name.clone(),
                format!("媒体素材 · {}", asset.kind.label()),
            )
            .into_any_element(),
        );

        if let Some(err) = &asset.probe_error {
            sections.push(
                div()
                    .p(px(8.0))
                    .rounded(px(6.0))
                    .border_1()
                    .border_color(Theme::warning().opacity(0.5))
                    .bg(Theme::warning().opacity(0.08))
                    .flex()
                    .gap(px(6.0))
                    .child(Icon::Warning.render(14.0, Theme::warning()))
                    .child(
                        div()
                            .flex_1()
                            .text_size(px(11.0))
                            .line_height(px(15.0))
                            .text_color(Theme::warning())
                            .child(format!("FFprobe 探测失败：{err}")),
                    )
                    .into_any_element(),
            );
        }

        sections.push(
            prop_group(
                "素材信息",
                vec![
                    prop_row("文件", asset.name.clone(), false).into_any_element(),
                    prop_row("类型", asset.kind.label().to_string(), false).into_any_element(),
                    prop_row("大小", format::format_bytes(asset.file_size), true)
                        .into_any_element(),
                    prop_row(
                        "时长",
                        asset
                            .duration_secs
                            .map(|d| format_timecode(d, self.state.project.settings.fps))
                            .unwrap_or_else(|| "—".to_string()),
                        true,
                    )
                    .into_any_element(),
                    prop_row("路径", asset.path.display().to_string(), false).into_any_element(),
                ],
            )
            .into_any_element(),
        );

        if asset.kind != MediaKind::Audio {
            let rows = vec![
                prop_row(
                    "分辨率",
                    match (asset.width, asset.height) {
                        (Some(w), Some(h)) => format::format_resolution(w, h),
                        _ => "未知".to_string(),
                    },
                    true,
                )
                .into_any_element(),
                prop_row(
                    "帧率",
                    asset
                        .frame_rate
                        .map(format_fps)
                        .unwrap_or_else(|| "—".to_string()),
                    true,
                )
                .into_any_element(),
                prop_row(
                    "编码",
                    asset
                        .video_codec
                        .as_deref()
                        .map(format::pretty_codec)
                        .unwrap_or_else(|| "—".to_string()),
                    true,
                )
                .into_any_element(),
                prop_row(
                    "容器",
                    asset
                        .container
                        .as_deref()
                        .map(format::pretty_container)
                        .unwrap_or_else(|| "—".to_string()),
                    true,
                )
                .into_any_element(),
                prop_row(
                    "码率",
                    asset
                        .bit_rate
                        .map(format::format_bitrate)
                        .unwrap_or_else(|| "—".to_string()),
                    true,
                )
                .into_any_element(),
            ];
            sections.push(rule().into_any_element());
            sections.push(prop_group("视频信息", rows).into_any_element());
        }

        if asset.kind != MediaKind::Image && asset.audio_codec.is_some() {
            let rows = vec![
                prop_row(
                    "编码",
                    asset
                        .audio_codec
                        .as_deref()
                        .map(format::pretty_codec)
                        .unwrap_or_else(|| "—".to_string()),
                    true,
                )
                .into_any_element(),
                prop_row(
                    "声道",
                    format::format_channels(
                        asset.channel_layout.as_deref(),
                        asset.channels.unwrap_or(0),
                    ),
                    false,
                )
                .into_any_element(),
                prop_row(
                    "采样率",
                    asset
                        .sample_rate
                        .map(format::format_sample_rate)
                        .unwrap_or_else(|| "—".to_string()),
                    true,
                )
                .into_any_element(),
            ];
            sections.push(rule().into_any_element());
            sections.push(prop_group("音频信息", rows).into_any_element());
        }

        sections.push(rule().into_any_element());
        sections.push(
            div()
                .pt(px(6.0))
                .child(btn_primary(
                    "insp-add-timeline",
                    "添加到时间线",
                    Some(Icon::Plus),
                    None,
                    cx.listener(|this, _: &ClickEvent, window, cx| {
                        this.dispatch(CommandId::AddSelectedAssetToTimeline, window, cx);
                    }),
                ))
                .into_any_element(),
        );

        div()
            .flex()
            .flex_col()
            .gap(px(6.0))
            .children(sections)
            .into_any_element()
    }

    fn inspector_for_project(&self) -> AnyElement {
        let project = &self.state.project;
        let settings = &project.settings;
        let fps = settings.fps;
        let kind_label = "项目";

        let sections = vec![
            object_card_project(
                project.name.clone(),
                format!("{kind_label} · {} 条轨道", project.tracks.len()),
            )
            .into_any_element(),
            prop_group(
                "项目信息",
                vec![
                    prop_row("项目名称", project.name.clone(), false).into_any_element(),
                    prop_row(
                        "分辨率",
                        format::format_resolution(settings.width, settings.height),
                        true,
                    )
                    .into_any_element(),
                    prop_row("帧率", format_fps(fps), true).into_any_element(),
                    prop_row(
                        "音频采样率",
                        format::format_sample_rate(settings.sample_rate),
                        true,
                    )
                    .into_any_element(),
                    prop_row(
                        "总时长",
                        format_timecode(project.duration_secs(), fps),
                        true,
                    )
                    .into_any_element(),
                ],
            )
            .into_any_element(),
            rule().into_any_element(),
            prop_group(
                "内容统计",
                vec![
                    prop_row("轨道", format!("{} 条", project.tracks.len()), true)
                        .into_any_element(),
                    prop_row("片段", format!("{} 个", project.clip_count()), true)
                        .into_any_element(),
                    prop_row("素材", format!("{} 项", project.media.len()), true)
                        .into_any_element(),
                ],
            )
            .into_any_element(),
            rule().into_any_element(),
            div()
                .text_size(px(11.0))
                .line_height(px(16.0))
                .text_color(Theme::text_disabled())
                .child("在媒体库或时间线中选择素材 / 片段，可在此查看真实属性。")
                .into_any_element(),
        ];

        div()
            .flex()
            .flex_col()
            .gap(px(6.0))
            .children(sections)
            .into_any_element()
    }
}

fn prop_row(label: &'static str, value: String, mono: bool) -> Div {
    let mut dd = div()
        .flex_1()
        .min_w(px(0.0))
        .text_right()
        .text_size(px(12.0))
        .text_color(Theme::text_primary())
        .truncate()
        .child(value);
    if mono {
        dd = dd
            .font_family(Theme::FONT_MONO)
            .text_color(Theme::text_primary());
    }
    div()
        .h(px(20.0))
        .flex()
        .items_center()
        .gap(px(8.0))
        .child(
            div()
                .w(px(88.0))
                .flex_none()
                .text_size(px(12.0))
                .text_color(Theme::text_secondary())
                .child(label),
        )
        .child(dd)
}

fn prop_group(title: &'static str, rows: Vec<AnyElement>) -> Div {
    div()
        .flex()
        .flex_col()
        .gap(px(3.0))
        .child(
            div()
                .text_size(px(11.0))
                .line_height(px(16.0))
                .font_weight(Theme::WEIGHT_MEDIUM)
                .text_color(Theme::text_secondary())
                .child(title),
        )
        .children(rows)
}

fn object_card(kind: MediaKind, name: String, subtitle: String) -> Div {
    let (a, b) = match kind {
        MediaKind::Video => (rgb(0x22303C), rgb(0x33465A)),
        MediaKind::Audio => (rgb(0x22322D), rgb(0x2E4740)),
        MediaKind::Image => (rgb(0x2A2F38), rgb(0x3B424E)),
    };
    div()
        .flex_none()
        .h(px(34.0))
        .px(px(6.0))
        .rounded(px(6.0))
        .bg(Theme::bg_panel_2())
        .flex()
        .items_center()
        .gap(px(8.0))
        .child(
            div()
                .flex_none()
                .w(px(42.0))
                .h(px(24.0))
                .rounded(px(3.0))
                .bg(linear_gradient(
                    135.0,
                    linear_color_stop(a, 0.0),
                    linear_color_stop(b, 1.0),
                )),
        )
        .child(
            div()
                .flex_1()
                .min_w(px(0.0))
                .flex()
                .flex_col()
                .child(
                    div()
                        .text_size(px(12.0))
                        .line_height(px(15.0))
                        .font_weight(Theme::WEIGHT_MEDIUM)
                        .text_color(Theme::text_primary())
                        .truncate()
                        .child(name),
                )
                .child(
                    div()
                        .text_size(px(10.0))
                        .line_height(px(13.0))
                        .text_color(Theme::text_secondary())
                        .truncate()
                        .child(subtitle),
                ),
        )
}

fn object_card_project(name: String, subtitle: String) -> Div {
    div()
        .flex_none()
        .h(px(34.0))
        .px(px(6.0))
        .rounded(px(6.0))
        .bg(Theme::bg_panel_2())
        .flex()
        .items_center()
        .gap(px(8.0))
        .child(
            div()
                .flex_none()
                .w(px(42.0))
                .h(px(24.0))
                .rounded(px(3.0))
                .flex()
                .items_center()
                .justify_center()
                .bg(Theme::bg_primary())
                .child(Icon::Logo.render(14.0, Theme::accent())),
        )
        .child(
            div()
                .flex_1()
                .min_w(px(0.0))
                .flex()
                .flex_col()
                .child(
                    div()
                        .text_size(px(12.0))
                        .line_height(px(15.0))
                        .font_weight(Theme::WEIGHT_MEDIUM)
                        .text_color(Theme::text_primary())
                        .truncate()
                        .child(name),
                )
                .child(
                    div()
                        .text_size(px(10.0))
                        .line_height(px(13.0))
                        .text_color(Theme::text_secondary())
                        .truncate()
                        .child(subtitle),
                ),
        )
}
