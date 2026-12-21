//! 右侧属性检查器：按当前选择展示素材信息、视频 / 音频属性与片段位置。

use gpui::prelude::*;
use gpui::{div, img, px, Div, InteractiveElement, ObjectFit};

use crate::core::icons::{icon, Icon};
use crate::core::state::{AppState, Selection};
use crate::core::theme::{metrics, radius, weight, Theme, FONT_MONO};
use crate::media::model::{MediaAsset, MediaKind};
use crate::timeline::model::{Clip, Track, TrackKind};
use crate::ui::widgets::button::{icon_button, small_button};
use crate::ui::workbench::Workbench;
use crate::utils::clock::format_timestamp;
use crate::utils::format::format_bytes;
use crate::utils::timecode::{format_clock, format_duration, format_timecode};

/// 渲染属性面板。
pub fn render(state: &AppState, theme: &Theme, cx: &mut gpui::Context<Workbench>) -> Div {
    let panel = div()
        .flex()
        .flex_col()
        .gap(px(6.0))
        .w(px(metrics::INSPECTOR_W))
        .h_full()
        .flex_shrink_0()
        .bg(theme.bg_panel)
        .border_l_1()
        .border_color(theme.border)
        .p(px(12.0))
        .overflow_hidden();

    let has_selection = !matches!(state.selection, Selection::None);
    let header = div()
        .flex()
        .items_center()
        .justify_between()
        .h(px(22.0))
        .child(
            div()
                .text_size(px(16.0))
                .font_weight(weight::SEMIBOLD)
                .text_color(theme.text_primary)
                .child("属性"),
        )
        .child(if has_selection {
            icon_button("inspector-reset", theme, Icon::Reset, true, false).on_click(cx.listener(
                |this, _event, _window, cx| {
                    this.clear_selection(cx);
                },
            ))
        } else {
            icon_button("inspector-reset", theme, Icon::Reset, false, false)
        });

    let mut body = div()
        .id("inspector-body")
        .flex()
        .flex_col()
        .gap(px(6.0))
        .flex_1()
        .min_h_0()
        .overflow_y_scroll();

    match &state.selection {
        Selection::None => {
            body = body.child(empty_state(theme));
        }
        Selection::Asset(id) => {
            if let Some(asset) = state.media.find(*id) {
                body = body
                    .child(object_card(
                        theme,
                        asset.name.clone(),
                        format!("{}素材", asset.kind.label()),
                        asset.kind.icon(),
                    ))
                    .child(divider(theme))
                    .child(asset_sections(asset, theme));
            } else {
                body = body.child(empty_state(theme));
            }
        }
        Selection::Track(id) => {
            if let Some(track) = state.timeline.track(*id) {
                let icon = match track.kind {
                    TrackKind::Overlay => Icon::Layers,
                    TrackKind::Video => Icon::Film,
                    TrackKind::Audio => Icon::Audio,
                };
                let kind_label = match track.kind {
                    TrackKind::Overlay => "叠加轨道",
                    TrackKind::Video => "主视频轨道",
                    TrackKind::Audio => "音频轨道",
                };
                body = body
                    .child(object_card(
                        theme,
                        track.name.clone(),
                        kind_label.to_string(),
                        icon,
                    ))
                    .child(divider(theme))
                    .child(track_sections(state, track, theme));
            } else {
                body = body.child(empty_state(theme));
            }
        }
        Selection::Clips(refs) => {
            if refs.len() == 1 {
                let clip_ref = refs[0];
                if let Some((track, clip)) = state.timeline.find_clip(clip_ref.clip_id) {
                    body = body
                        .child(object_card(
                            theme,
                            clip.name.clone(),
                            format!("{}片段 · {}", clip.kind.label(), track.name),
                            clip.kind.icon(),
                        ))
                        .child(divider(theme))
                        .child(clip_sections(state, track, clip, theme, cx));
                } else {
                    body = body.child(empty_state(theme));
                }
            } else if refs.is_empty() {
                body = body.child(empty_state(theme));
            } else {
                body = body.child(multi_clip_sections(state, refs, theme));
            }
        }
    }

    panel.child(header).child(body)
}

fn empty_state(theme: &Theme) -> Div {
    div()
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap(px(8.0))
        .w_full()
        .py(px(40.0))
        .rounded(px(radius::PANEL))
        .border_1()
        .border_dashed()
        .border_color(theme.border)
        .child(icon(Icon::Grid, 22.0, theme.text_disabled))
        .child(
            div()
                .text_size(px(12.0))
                .text_color(theme.text_secondary)
                .child("未选择任何对象"),
        )
        .child(
            div()
                .text_size(px(11.0))
                .text_color(theme.text_disabled)
                .child("在媒体库或时间线中选择一项"),
        )
}

fn object_card(theme: &Theme, name: String, subtitle: String, kind: Icon) -> Div {
    div()
        .flex()
        .items_center()
        .gap(px(8.0))
        .p(px(6.0))
        .rounded(px(radius::CONTROL))
        .bg(theme.bg_panel_2)
        .child(
            div()
                .w(px(42.0))
                .h(px(24.0))
                .flex_shrink_0()
                .rounded(px(3.0))
                .bg(theme.bg_input)
                .flex()
                .items_center()
                .justify_center()
                .child(icon(kind, 14.0, theme.text_secondary)),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .min_w_0()
                .flex_1()
                .child(
                    div()
                        .text_size(px(12.0))
                        .font_weight(weight::MEDIUM)
                        .text_color(theme.text_primary)
                        .truncate()
                        .child(name),
                )
                .child(
                    div()
                        .text_size(px(10.0))
                        .text_color(theme.text_secondary)
                        .truncate()
                        .child(subtitle),
                ),
        )
}

fn divider(theme: &Theme) -> Div {
    div().h(px(1.0)).w_full().bg(theme.border).flex_shrink_0()
}

fn section_title(theme: &Theme, title: &str) -> Div {
    div()
        .pt(px(6.0))
        .text_size(px(11.0))
        .font_weight(weight::MEDIUM)
        .text_color(theme.text_secondary)
        .child(title.to_string())
}

fn prop_row(theme: &Theme, label: &str, value: String, mono: bool) -> Div {
    let mut value_el = div()
        .flex_1()
        .min_w_0()
        .truncate()
        .text_size(px(12.0))
        .text_color(theme.text_primary)
        .text_align(gpui::TextAlign::Right);

    if mono {
        value_el = value_el.font_family(FONT_MONO);
    }

    div()
        .flex()
        .items_center()
        .gap(px(8.0))
        .h(px(20.0))
        .child(
            div()
                .w(px(88.0))
                .flex_shrink_0()
                .text_size(px(12.0))
                .text_color(theme.text_secondary)
                .child(label.to_string()),
        )
        .child(value_el.child(value))
}

fn asset_sections(asset: &MediaAsset, theme: &Theme) -> Div {
    let mut sections = div().flex().flex_col().gap(px(3.0));

    // 缩略图预览：只展示真实生成的缓存，没有就保持空白，不伪造画面
    if let Some(path) = asset.thumbnail.as_ref().filter(|path| path.is_file()) {
        sections = sections.child(
            div()
                .w_full()
                .h(px(140.0))
                .rounded(px(radius::CONTROL))
                .overflow_hidden()
                .bg(theme.bg_input)
                .child(
                    img(path.clone())
                        .w_full()
                        .h_full()
                        .object_fit(ObjectFit::Contain),
                ),
        );
    }

    sections = sections
        .child(section_title(theme, "素材信息"))
        .child(prop_row(
            theme,
            "类型",
            asset.kind.label().to_string(),
            false,
        ))
        .child(prop_row(
            theme,
            "时长",
            asset
                .duration_ms
                .map(format_duration)
                .unwrap_or_else(|| "未知".to_string()),
            true,
        ))
        .child(prop_row(theme, "大小", format_bytes(asset.file_size), true))
        .child(prop_row(
            theme,
            "导入时间",
            format_timestamp(asset.imported_at_ms),
            true,
        ));

    if asset.source_modified_ms > 0 {
        sections = sections.child(prop_row(
            theme,
            "修改时间",
            format_timestamp(asset.source_modified_ms),
            true,
        ));
    }

    if asset.kind != crate::media::model::MediaKind::Audio {
        sections = sections
            .child(divider(theme))
            .child(section_title(theme, "视频信息"))
            .child(prop_row(theme, "分辨率", asset.resolution_label(), true))
            .child(prop_row(theme, "帧率", asset.fps_label(), true))
            .child(prop_row(
                theme,
                "编码",
                asset
                    .video_codec
                    .clone()
                    .unwrap_or_else(|| "未知".to_string()),
                true,
            ));
    }

    let has_audio =
        asset.audio_codec.is_some() || asset.kind == crate::media::model::MediaKind::Audio;
    if has_audio {
        sections = sections
            .child(divider(theme))
            .child(section_title(theme, "音频信息"))
            .child(prop_row(
                theme,
                "声道",
                match asset.channels {
                    Some(1) => "单声道 1.0".to_string(),
                    Some(2) => "立体声 2.0".to_string(),
                    Some(n) => format!("{n} 声道"),
                    None => "未知".to_string(),
                },
                false,
            ))
            .child(prop_row(
                theme,
                "采样率",
                asset
                    .sample_rate
                    .map(|rate| format!("{:.1} kHz", rate as f64 / 1000.0))
                    .unwrap_or_else(|| "未知".to_string()),
                true,
            ))
            .child(prop_row(
                theme,
                "编码",
                asset
                    .audio_codec
                    .clone()
                    .unwrap_or_else(|| "未知".to_string()),
                true,
            ));
    }

    sections = sections
        .child(divider(theme))
        .child(section_title(theme, "文件"))
        .child(prop_row(theme, "位置", path_label(asset), true))
        .child(prop_row(
            theme,
            "状态",
            if asset.path.as_os_str().is_empty() {
                "占位素材".to_string()
            } else if asset.missing {
                "源文件缺失".to_string()
            } else if asset.file_exists() {
                "已找到源文件".to_string()
            } else {
                "源文件缺失".to_string()
            },
            false,
        ));

    if asset.missing {
        sections = sections.child(note_row(
            theme,
            "源文件已丢失：该素材无法预览或导出，请重新导入或恢复文件后再打开项目。",
        ));
    }

    if let Some(note) = &asset.note {
        sections = sections.child(note_row(theme, note));
    }

    sections
}

fn path_label(asset: &MediaAsset) -> String {
    if asset.path.as_os_str().is_empty() {
        "—".to_string()
    } else {
        asset.path.to_string_lossy().to_string()
    }
}

fn track_sections(state: &AppState, track: &Track, theme: &Theme) -> Div {
    let kind_label = match track.kind {
        TrackKind::Overlay => "叠加层",
        TrackKind::Video => "主视频",
        TrackKind::Audio => "音频",
    };

    div()
        .flex()
        .flex_col()
        .gap(px(3.0))
        .child(section_title(theme, "轨道信息"))
        .child(prop_row(theme, "类型", kind_label.to_string(), false))
        .child(prop_row(
            theme,
            "片段数",
            track.clips.len().to_string(),
            true,
        ))
        .child(prop_row(
            theme,
            "内容时长",
            format_clock(track.content_end_ms()),
            true,
        ))
        .child(divider(theme))
        .child(section_title(theme, "轨道状态"))
        .child(prop_row(
            theme,
            "可见",
            if track.hidden { "已隐藏" } else { "可见" }.to_string(),
            false,
        ))
        .child(prop_row(
            theme,
            "静音",
            if track.muted {
                "已静音"
            } else {
                "未静音"
            }
            .to_string(),
            false,
        ))
        .child(prop_row(
            theme,
            "锁定",
            if track.locked {
                "已锁定"
            } else {
                "未锁定"
            }
            .to_string(),
            false,
        ))
        .child(
            div()
                .pt(px(6.0))
                .text_size(px(10.0))
                .text_color(theme.text_disabled)
                .child(format!(
                    "项目帧率 {:.0} fps · 工程 {}",
                    state.project.settings.fps,
                    state.project.resolution_label()
                )),
        )
}

fn clip_sections(
    state: &AppState,
    track: &Track,
    clip: &Clip,
    theme: &Theme,
    cx: &mut gpui::Context<Workbench>,
) -> Div {
    let fps = state.project.settings.fps;
    let asset = clip
        .asset_id
        .and_then(|asset_id| state.media.find(asset_id));
    let mut sections = div().flex().flex_col().gap(px(3.0));

    sections = sections
        .child(section_title(theme, "片段位置"))
        .child(prop_row(
            theme,
            "起始时间",
            format_timecode(clip.start_ms, fps),
            true,
        ))
        .child(prop_row(
            theme,
            "结束时间",
            format_timecode(clip.end_ms(), fps),
            true,
        ))
        .child(prop_row(
            theme,
            "时长",
            format_clock(clip.duration_ms),
            true,
        ))
        .child(prop_row(
            theme,
            "源入点",
            format_timecode(clip.source_in_ms, fps),
            true,
        ))
        .child(prop_row(
            theme,
            "源出点",
            format_timecode(clip.source_out_ms(), fps),
            true,
        ))
        .child(prop_row(theme, "轨道", track.name.clone(), false))
        .child(prop_row(
            theme,
            "轨道类型",
            track.kind.label().to_string(),
            false,
        ))
        .child(prop_row(
            theme,
            "轨道锁定",
            if track.locked {
                "已锁定"
            } else {
                "未锁定"
            }
            .to_string(),
            false,
        ));

    if let Some(asset) = asset {
        sections = sections
            .child(divider(theme))
            .child(section_title(theme, "源素材"))
            .child(prop_row(theme, "名称", asset.name.clone(), false))
            .child(prop_row(theme, "分辨率", asset.resolution_label(), true))
            .child(prop_row(theme, "帧率", asset.fps_label(), true))
            .child(prop_row(theme, "编码", asset.codec_label(), true));

        if let Some(note) = &asset.note {
            sections = sections.child(note_row(theme, note));
        }
    }

    // 音频：音量调整与音视频分离。
    sections = sections
        .child(divider(theme))
        .child(section_title(theme, "音频"));

    let has_audio_stream = asset
        .map(|asset| asset.audio_codec.is_some())
        .unwrap_or(clip.kind == MediaKind::Audio);
    let editable = !track.locked;

    if clip.kind == MediaKind::Image {
        sections = sections.child(prop_row(theme, "音频", "图片没有音频".to_string(), false));
    } else {
        sections = sections
            .child(prop_row(
                theme,
                "音量",
                format!("{}%", clip.volume_percent()),
                true,
            ))
            .child(volume_controls(clip, editable, theme, cx));

        if clip.kind == MediaKind::Audio {
            sections = sections.child(prop_row(
                theme,
                "来源",
                "音频轨道片段（参与混音）".to_string(),
                false,
            ));
        } else {
            sections = sections.child(prop_row(
                theme,
                "内嵌音频",
                if !has_audio_stream {
                    "素材没有音频流".to_string()
                } else if clip.audio_enabled {
                    "启用（参与混音）".to_string()
                } else {
                    "已分离 / 已关闭".to_string()
                },
                false,
            ));

            if has_audio_stream && clip.audio_enabled && editable {
                sections = sections.child(
                    div().flex().justify_end().child(
                        small_button(
                            crate::ui::widgets::element_id("clip-separate", clip.id),
                            theme,
                            "分离音频",
                            Some(Icon::Volume),
                            true,
                        )
                        .on_click(cx.listener(
                            |this, _event, _window, cx| {
                                this.separate_selected_audio(cx);
                            },
                        )),
                    ),
                );
            }
        }
    }

    sections = sections
        .child(divider(theme))
        .child(section_title(theme, "画面"))
        .child(prop_row(theme, "缩放", "100%".to_string(), true))
        .child(prop_row(theme, "适配方式", "适应画布".to_string(), false))
        .child(
            div()
                .pt(px(4.0))
                .text_size(px(10.0))
                .text_color(theme.text_disabled)
                .child("画面变换与关键帧将在后续版本接入"),
        );

    sections
}

/// 音量快捷按钮：-10% / 重置 / +10%。
fn volume_controls(
    clip: &Clip,
    enabled: bool,
    theme: &Theme,
    cx: &mut gpui::Context<Workbench>,
) -> Div {
    let mut row = div().flex().items_center().gap(px(6.0));

    let mut down = small_button(
        crate::ui::widgets::element_id("clip-volume-down", clip.id),
        theme,
        "-10%",
        None,
        enabled,
    );
    let mut reset = small_button(
        crate::ui::widgets::element_id("clip-volume-reset", clip.id),
        theme,
        "重置",
        None,
        enabled,
    );
    let mut up = small_button(
        crate::ui::widgets::element_id("clip-volume-up", clip.id),
        theme,
        "+10%",
        None,
        enabled,
    );

    if enabled {
        down = down.on_click(cx.listener(|this, _event, _window, cx| {
            this.adjust_clip_volume(-0.1, cx);
        }));
        reset = reset.on_click(cx.listener(|this, _event, _window, cx| {
            this.reset_clip_volume(cx);
        }));
        up = up.on_click(cx.listener(|this, _event, _window, cx| {
            this.adjust_clip_volume(0.1, cx);
        }));
    }

    row = row.child(down).child(reset).child(up);
    row
}

fn note_row(theme: &Theme, note: &str) -> Div {
    div()
        .flex()
        .items_start()
        .gap(px(6.0))
        .mt(px(4.0))
        .p(px(6.0))
        .rounded(px(radius::CONTROL))
        .bg(theme.bg_input)
        .child(icon(Icon::Info, 12.0, theme.warning))
        .child(
            div()
                .flex_1()
                .text_size(px(10.0))
                .text_color(theme.text_secondary)
                .child(note.to_string()),
        )
}

/// 多选片段时的汇总信息。
fn multi_clip_sections(
    state: &AppState,
    refs: &[crate::core::state::ClipRef],
    theme: &Theme,
) -> Div {
    let mut total_ms = 0;
    let mut tracks = std::collections::HashSet::new();
    for clip_ref in refs {
        if let Some(clip) = state.timeline.clip(clip_ref.track_id, clip_ref.clip_id) {
            total_ms += clip.duration_ms;
            tracks.insert(clip_ref.track_id);
        }
    }

    div()
        .flex()
        .flex_col()
        .gap(px(3.0))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(8.0))
                .p(px(6.0))
                .rounded(px(radius::CONTROL))
                .bg(theme.bg_panel_2)
                .child(
                    div()
                        .w(px(42.0))
                        .h(px(24.0))
                        .flex_shrink_0()
                        .rounded(px(3.0))
                        .bg(theme.bg_input)
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(icon(Icon::Layers, 14.0, theme.text_secondary)),
                )
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .min_w_0()
                        .flex_1()
                        .child(
                            div()
                                .text_size(px(12.0))
                                .font_weight(weight::MEDIUM)
                                .text_color(theme.text_primary)
                                .child(format!("已选择 {} 个片段", refs.len())),
                        )
                        .child(
                            div()
                                .text_size(px(10.0))
                                .text_color(theme.text_secondary)
                                .child("多选编辑"),
                        ),
                ),
        )
        .child(section_title(theme, "汇总"))
        .child(prop_row(
            theme,
            "片段数量",
            format!("{} 个", refs.len()),
            true,
        ))
        .child(prop_row(theme, "总时长", format_clock(total_ms), true))
        .child(prop_row(
            theme,
            "涉及轨道",
            format!("{} 条", tracks.len()),
            true,
        ))
        .child(note_row(
            theme,
            "拖动可整体移动；Ctrl C / Ctrl V 复制粘贴；Ctrl D 复制一份；Delete 删除",
        ))
}
