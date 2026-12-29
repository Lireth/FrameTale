//! 模态对话框：项目设置、键盘快捷键、关于 FrameTale。

use gpui::prelude::*;
use gpui::*;

use crate::core::commands::{CATALOG, CommandStatus};
use crate::core::state::{Dialog, ProjectSettingsDraft};
use crate::project::model::{FPS_OPTIONS, RESOLUTION_PRESETS};
use crate::ui::app::FrameTaleApp;
use crate::ui::icons::Icon;
use crate::ui::theme::Theme;
use crate::ui::widgets::{TextKeyOutcome, apply_text_keystroke, btn_primary, btn_secondary, tag};

impl FrameTaleApp {
    pub(crate) fn render_dialog(
        &self,
        dialog: Dialog,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let card = match &dialog {
            Dialog::ProjectSettings(draft) => {
                self.render_settings_dialog(draft.clone(), window, cx)
            }
            Dialog::Shortcuts => self.render_shortcuts_dialog(cx),
            Dialog::About => self.render_about_dialog(cx),
        };

        // 半透明遮罩：点击遮罩关闭对话框；点击卡片内部不冒泡
        div()
            .id("dialog-overlay")
            .occlude()
            .absolute()
            .inset_0()
            .flex()
            .items_center()
            .justify_center()
            .bg(rgba(0x00000099))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _: &MouseDownEvent, _, cx| {
                    this.close_dialog(cx);
                }),
            )
            .child(
                div()
                    .occlude()
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|_, _: &MouseDownEvent, _, cx| {
                            cx.stop_propagation();
                        }),
                    )
                    .child(card),
            )
    }

    fn dialog_shell(
        &self,
        title: &'static str,
        width: f32,
        body: AnyElement,
        footer: AnyElement,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        div()
            .w(px(width))
            .rounded(px(12.0))
            .bg(Theme::bg_panel())
            .border_1()
            .border_color(Theme::border())
            .shadow_xl()
            .flex()
            .flex_col()
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .px(px(20.0))
                    .pt(px(16.0))
                    .pb(px(12.0))
                    .child(
                        div()
                            .text_size(px(16.0))
                            .font_weight(Theme::WEIGHT_SEMIBOLD)
                            .text_color(Theme::text_primary())
                            .child(title),
                    )
                    .child(
                        div()
                            .id("dialog-close")
                            .size(px(26.0))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded(px(6.0))
                            .cursor_pointer()
                            .hover(|s| s.bg(Theme::bg_panel_2()))
                            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                                this.close_dialog(cx);
                            }))
                            .child(Icon::Close.render(14.0, Theme::text_secondary())),
                    ),
            )
            .child(
                div()
                    .px(px(20.0))
                    .pb(px(16.0))
                    .flex()
                    .flex_col()
                    .gap(px(12.0))
                    .child(body),
            )
            .child(
                div()
                    .px(px(20.0))
                    .py(px(12.0))
                    .border_t_1()
                    .border_color(Theme::border())
                    .flex()
                    .items_center()
                    .justify_end()
                    .gap(px(8.0))
                    .child(footer),
            )
    }

    // ------------------------------------------------------------------
    // 项目设置
    // ------------------------------------------------------------------

    fn render_settings_dialog(
        &self,
        draft: ProjectSettingsDraft,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let focused = self.focus_dialog_input.is_focused(window);
        let name_field = self.render_dialog_name_input(&draft, focused, cx);

        let presets = div().grid().grid_cols(2).gap(px(8.0)).children(
            RESOLUTION_PRESETS
                .iter()
                .enumerate()
                .map(|(index, preset)| {
                    let active = draft.width == preset.width && draft.height == preset.height;
                    div()
                        .id(("preset", index))
                        .h(px(34.0))
                        .px(px(10.0))
                        .rounded(px(6.0))
                        .border_1()
                        .border_color(if active {
                            Theme::accent()
                        } else {
                            Theme::border()
                        })
                        .bg(if active {
                            Theme::bg_panel_2()
                        } else {
                            Theme::bg_input()
                        })
                        .flex()
                        .items_center()
                        .gap(px(6.0))
                        .cursor_pointer()
                        .hover(|s| s.border_color(Theme::border_strong()))
                        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                            if let Some(Dialog::ProjectSettings(draft)) = &mut this.state.ui.dialog
                            {
                                draft.width = preset.width;
                                draft.height = preset.height;
                            }
                            cx.notify();
                        }))
                        .child(
                            div()
                                .flex_1()
                                .text_size(px(12.0))
                                .text_color(if active {
                                    Theme::text_primary()
                                } else {
                                    Theme::text_secondary()
                                })
                                .child(preset.label),
                        )
                        .when(active, |d| {
                            d.child(Icon::Check.render(14.0, Theme::accent()))
                        })
                }),
        );

        let fps_row =
            div()
                .flex()
                .items_center()
                .gap(px(8.0))
                .children(FPS_OPTIONS.iter().enumerate().map(|(index, fps)| {
                    let active = (draft.fps - *fps).abs() < 0.001;
                    div()
                        .id(("fps-option", index))
                        .h(px(32.0))
                        .flex_1()
                        .rounded(px(6.0))
                        .border_1()
                        .border_color(if active {
                            Theme::accent()
                        } else {
                            Theme::border()
                        })
                        .bg(if active {
                            Theme::bg_panel_2()
                        } else {
                            Theme::bg_input()
                        })
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_size(px(12.0))
                        .text_color(if active {
                            Theme::text_primary()
                        } else {
                            Theme::text_secondary()
                        })
                        .cursor_pointer()
                        .hover(|s| s.border_color(Theme::border_strong()))
                        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                            if let Some(Dialog::ProjectSettings(draft)) = &mut this.state.ui.dialog
                            {
                                draft.fps = *fps;
                            }
                            cx.notify();
                        }))
                        .child(format!("{} fps", fps))
                }));

        let body = div()
            .flex()
            .flex_col()
            .gap(px(12.0))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(6.0))
                    .child(field_label("项目名称"))
                    .child(name_field),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(6.0))
                    .child(field_label("分辨率"))
                    .child(presets),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(6.0))
                    .child(field_label("帧率"))
                    .child(fps_row),
            )
            .child(
                div()
                    .text_size(px(11.0))
                    .line_height(px(16.0))
                    .text_color(Theme::text_disabled())
                    .child("修改分辨率与帧率只会更新项目设置；已添加到时间线的片段时长保持不变。"),
            )
            .into_any_element();

        let footer = div()
            .flex()
            .items_center()
            .gap(px(8.0))
            .child(btn_secondary(
                "settings-cancel",
                "取消",
                None,
                false,
                cx.listener(|this, _: &ClickEvent, _, cx| {
                    this.close_dialog(cx);
                }),
            ))
            .child(btn_primary(
                "settings-confirm",
                "保存设置",
                Some(Icon::Check),
                None,
                cx.listener(|this, _: &ClickEvent, window, cx| {
                    this.confirm_project_settings(window, cx);
                }),
            ))
            .into_any_element();

        self.dialog_shell("项目设置", 460.0, body, footer, cx)
            .into_any_element()
    }

    fn render_dialog_name_input(
        &self,
        draft: &ProjectSettingsDraft,
        focused: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        div()
            .id("settings-name-input")
            .track_focus(&self.focus_dialog_input)
            .key_context("DialogInput")
            .h(px(36.0))
            .px(px(12.0))
            .rounded(px(6.0))
            .bg(Theme::bg_input())
            .border_1()
            .border_color(if focused {
                Theme::accent()
            } else {
                Theme::border()
            })
            .flex()
            .items_center()
            .gap(px(4.0))
            .cursor_text()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _: &MouseDownEvent, window, cx| {
                    window.focus(&this.focus_dialog_input, cx);
                    cx.notify();
                }),
            )
            .on_key_down(cx.listener(Self::on_dialog_input_key_down))
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.0))
                    .text_size(px(13.0))
                    .text_color(if draft.name.is_empty() {
                        Theme::text_disabled()
                    } else {
                        Theme::text_primary()
                    })
                    .truncate()
                    .child(if draft.name.is_empty() {
                        "输入项目名称".to_string()
                    } else {
                        draft.name.clone()
                    }),
            )
            .when(focused, |d| {
                d.child(
                    div()
                        .flex_none()
                        .w(px(1.5))
                        .h(px(18.0))
                        .bg(Theme::accent())
                        .opacity(0.85),
                )
            })
    }

    fn on_dialog_input_key_down(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(Dialog::ProjectSettings(draft)) = &mut self.state.ui.dialog else {
            return;
        };
        let outcome = apply_text_keystroke(&mut draft.name, event);
        match outcome {
            TextKeyOutcome::Edited => cx.notify(),
            TextKeyOutcome::Submit => self.confirm_project_settings(window, cx),
            TextKeyOutcome::Cancel => self.close_dialog(cx),
            TextKeyOutcome::Ignored => {}
        }
    }

    fn confirm_project_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(Dialog::ProjectSettings(draft)) = self.state.ui.dialog.clone() else {
            return;
        };
        let name = draft.name.trim().to_string();
        let name = if name.is_empty() {
            "未命名项目".to_string()
        } else {
            name
        };
        let width = draft.width.max(16);
        let height = draft.height.max(16);
        let fps = if draft.fps > 0.0 { draft.fps } else { 30.0 };

        let changed = self.state.project.name != name
            || self.state.project.settings.width != width
            || self.state.project.settings.height != height
            || (self.state.project.settings.fps - fps).abs() > 1e-6;

        if changed {
            self.state.mutate_project(|project| {
                project.name = name;
                project.settings.width = width;
                project.settings.height = height;
                project.settings.fps = fps;
            });
        }
        self.state.ui.dialog = None;
        window.focus(&self.focus_root, cx);
        if changed {
            self.push_and_dismiss_toast(
                crate::core::state::ToastKind::Success,
                "项目设置已更新",
                "新的名称、分辨率与帧率已写入项目。",
                cx,
            );
        }
        cx.notify();
    }

    // ------------------------------------------------------------------
    // 快捷键
    // ------------------------------------------------------------------

    fn render_shortcuts_dialog(&self, cx: &mut Context<Self>) -> AnyElement {
        let rows = CATALOG
            .iter()
            .filter(|spec| spec.status == CommandStatus::Implemented && !spec.shortcut.is_empty())
            .map(|spec| {
                div()
                    .h(px(26.0))
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(16.0))
                    .child(
                        div()
                            .text_size(px(12.0))
                            .text_color(Theme::text_primary())
                            .child(spec.label),
                    )
                    .child(
                        div()
                            .font_family(Theme::FONT_MONO)
                            .text_size(px(11.0))
                            .text_color(Theme::text_secondary())
                            .child(spec.shortcut),
                    )
            });

        let body = div()
            .flex()
            .flex_col()
            .gap(px(12.0))
            .child(div().flex().flex_col().gap(px(2.0)).children(rows))
            .child(
                div()
                    .text_size(px(11.0))
                    .line_height(px(16.0))
                    .text_color(Theme::text_disabled())
                    .child(
                        "提示：搜索框获得焦点时，字母与空格键用于输入文字，不会触发上述快捷键。",
                    ),
            )
            .into_any_element();

        let footer = div()
            .child(btn_primary(
                "shortcuts-close",
                "关闭",
                None,
                None,
                cx.listener(|this, _: &ClickEvent, _, cx| {
                    this.close_dialog(cx);
                }),
            ))
            .into_any_element();

        self.dialog_shell("键盘快捷键", 440.0, body, footer, cx)
            .into_any_element()
    }

    // ------------------------------------------------------------------
    // 关于
    // ------------------------------------------------------------------

    fn render_about_dialog(&self, cx: &mut Context<Self>) -> AnyElement {
        let body = div()
            .flex()
            .flex_col()
            .gap(px(12.0))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(12.0))
                    .child(Icon::Logo.render(40.0, Theme::accent()))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(2.0))
                            .child(
                                div()
                                    .text_size(px(20.0))
                                    .font_weight(Theme::WEIGHT_SEMIBOLD)
                                    .text_color(Theme::text_primary())
                                    .child("FrameTale 帧语"),
                            )
                            .child(
                                div()
                                    .font_family(Theme::FONT_MONO)
                                    .text_size(px(11.0))
                                    .text_color(Theme::accent())
                                    .child("EVERY FRAME TELLS A STORY."),
                            )
                            .child(
                                div()
                                    .text_size(px(11.0))
                                    .text_color(Theme::text_secondary())
                                    .child("Modern Desktop Video Editor"),
                            ),
                    ),
            )
            .child(div().h(px(1.0)).w_full().bg(Theme::border()))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(4.0))
                    .child(info_row("版本", format!("v{}", self.version)))
                    .child(info_row(
                        "界面",
                        "Rust · GPUI 0.3 原生窗口（无 WebView）".to_string(),
                    ))
                    .child(info_row(
                        "运行时",
                        "Tokio · Serde · UUID · tracing".to_string(),
                    ))
                    .child(info_row(
                        "FFmpeg",
                        format!(
                            "{}（{}）",
                            self.services.ffmpeg.short_status(),
                            self.services
                                .ffmpeg
                                .location
                                .clone()
                                .unwrap_or_else(|| "PATH".to_string())
                        ),
                    ))
                    .child(info_row(
                        "FFprobe",
                        format!(
                            "{}（{}）",
                            self.services.ffprobe.short_status(),
                            self.services
                                .ffprobe
                                .location
                                .clone()
                                .unwrap_or_else(|| "PATH".to_string())
                        ),
                    ))
                    .child(info_row(
                        "项目文件格式",
                        format!(
                            "v{}（.frametale / JSON）",
                            crate::project::model::PROJECT_FORMAT_VERSION
                        ),
                    )),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.0))
                    .child(tag("本轮范围", Theme::info()))
                    .child(
                        div()
                            .text_size(px(11.0))
                            .line_height(px(16.0))
                            .text_color(Theme::text_secondary())
                            .child("界面与基础架构；视频解码、预览渲染与导出尚未实现。"),
                    ),
            )
            .into_any_element();

        let footer = div()
            .child(btn_primary(
                "about-close",
                "关闭",
                None,
                None,
                cx.listener(|this, _: &ClickEvent, _, cx| {
                    this.close_dialog(cx);
                }),
            ))
            .into_any_element();

        self.dialog_shell("关于 FrameTale", 480.0, body, footer, cx)
            .into_any_element()
    }
}

fn field_label(text: &'static str) -> Div {
    div()
        .text_size(px(12.0))
        .text_color(Theme::text_secondary())
        .child(text)
}

fn info_row(label: &'static str, value: String) -> Div {
    div()
        .flex()
        .items_start()
        .gap(px(12.0))
        .child(
            div()
                .w(px(96.0))
                .flex_none()
                .text_size(px(12.0))
                .text_color(Theme::text_secondary())
                .child(label),
        )
        .child(
            div()
                .flex_1()
                .min_w(px(0.0))
                .text_size(px(12.0))
                .text_color(Theme::text_primary())
                .child(value),
        )
}
