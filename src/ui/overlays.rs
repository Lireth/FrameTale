//! 浮层：下拉菜单、浮层提示（Toast）、模态面板。

use gpui::prelude::*;
use gpui::{div, px, Div, InteractiveElement, SharedString, Stateful};

use crate::core::commands::{menu_entries, Availability, CommandId, MenuEntry, MenuId};
use crate::core::icons::{icon, Icon};
use crate::core::state::AppState;
use crate::core::theme::{metrics, radius, weight, Theme, FONT_MONO};
use crate::engine::export::{ExportStage, BITRATE_PRESETS, FPS_PRESETS, RESOLUTION_PRESETS};
use crate::project::model::FPS_PRESETS as PROJECT_FPS_PRESETS;
use crate::project::model::RESOLUTION_PRESETS as PROJECT_RESOLUTION_PRESETS;
use crate::ui::nav::MENU_WIDTH;
use crate::ui::widgets::button::{icon_button, small_button, text_button, ButtonVariant};
use crate::ui::workbench::{ProjectForm, Workbench};
use crate::utils::clock::format_timestamp;
use crate::utils::format::format_bytes;
use crate::utils::timecode::format_clock;

/// 浮层提示类型。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ToastKind {
    Info,
    Warning,
}

/// 一条浮层提示。
#[derive(Clone, Debug)]
pub struct Toast {
    pub kind: ToastKind,
    pub title: SharedString,
    pub detail: SharedString,
}

impl Toast {
    /// 普通信息。
    pub fn info(title: impl Into<SharedString>, detail: impl Into<SharedString>) -> Self {
        Self {
            kind: ToastKind::Info,
            title: title.into(),
            detail: detail.into(),
        }
    }

    /// 警告 / 未实现提示。
    pub fn warning(title: impl Into<SharedString>, detail: impl Into<SharedString>) -> Self {
        Self {
            kind: ToastKind::Warning,
            title: title.into(),
            detail: detail.into(),
        }
    }
}

/// 模态面板类型。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Modal {
    About,
    ProjectInfo,
    Shortcuts,
    RecentProjects,
    NewProject,
    ProjectSettings,
    Export,
    Recovery,
    ConfirmQuit,
}

/// 项目表单的用途：新建或修改当前项目。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProjectFormMode {
    Create,
    Edit,
}

/// 渲染下拉菜单浮层。
pub fn menu_overlay(
    menu: MenuId,
    anchor_x: f32,
    state: &AppState,
    theme: &Theme,
    cx: &mut gpui::Context<Workbench>,
) -> Div {
    let backdrop = div()
        .id("menu-backdrop")
        .absolute()
        .inset_0()
        .on_mouse_down(
            gpui::MouseButton::Left,
            cx.listener(|this, _event, _window, cx| {
                this.close_menu(cx);
            }),
        );

    let mut panel = div()
        .id("menu-panel")
        .occlude()
        .absolute()
        .top(px(metrics::NAV_H - 2.0))
        .left(px((anchor_x - 8.0).max(8.0)))
        .w(px(MENU_WIDTH))
        .flex()
        .flex_col()
        .py(px(4.0))
        .rounded(px(radius::PANEL))
        .bg(theme.bg_panel)
        .border_1()
        .border_color(theme.border_strong)
        .shadow_lg();

    for entry in menu_entries(menu) {
        match entry {
            MenuEntry::Separator => {
                panel = panel.child(div().h(px(1.0)).mx(px(8.0)).my(px(4.0)).bg(theme.border));
            }
            MenuEntry::Command(command) => {
                panel = panel.child(menu_row(*command, state, theme, cx));
            }
        }
    }

    div().absolute().inset_0().child(backdrop).child(panel)
}

fn menu_row(
    command: CommandId,
    state: &AppState,
    theme: &Theme,
    cx: &mut gpui::Context<Workbench>,
) -> Stateful<Div> {
    let availability = command.availability(state);
    let implemented = availability.is_implemented();
    // 未实现的菜单项仍可点击，点击后给出明确的“尚未实现”提示。
    let clickable = implemented || matches!(availability, Availability::NotImplemented(_));

    let label_color = if !implemented {
        theme.text_secondary
    } else if availability.is_ready() {
        theme.text_primary
    } else {
        theme.text_disabled
    };

    let hover_bg = theme.bg_hover;
    let mut row = div()
        .id(("menu-row", command as usize))
        .flex()
        .items_center()
        .gap(px(8.0))
        .h(px(30.0))
        .mx(px(4.0))
        .px(px(10.0))
        .rounded(px(radius::CLIP))
        .text_size(px(13.0))
        .text_color(label_color)
        .child(command.label());

    if clickable {
        row = row
            .cursor_pointer()
            .hover(move |style| style.bg(hover_bg))
            .on_click(cx.listener(move |this, _event, window, cx| {
                this.close_menu(cx);
                this.dispatch(command, window, cx);
            }));
    }

    let trailing: Div = match availability {
        Availability::NotImplemented(_) => div()
            .flex_shrink_0()
            .px(px(6.0))
            .py(px(2.0))
            .rounded(px(3.0))
            .bg(theme.accent_dim)
            .text_size(px(10.0))
            .text_color(theme.accent_dim_text)
            .child("未实现"),
        Availability::Disabled(_) => div()
            .flex_shrink_0()
            .text_size(px(10.0))
            .text_color(theme.text_disabled)
            .child("不可用"),
        Availability::Ready => div()
            .flex_shrink_0()
            .font_family(FONT_MONO)
            .text_size(px(10.0))
            .text_color(theme.text_disabled)
            .child(command.shortcut().unwrap_or("").to_string()),
    };

    row.child(div().flex_1()).child(trailing)
}

/// 渲染浮层提示。
pub fn toast_view(toast: &Toast, theme: &Theme, cx: &mut gpui::Context<Workbench>) -> Div {
    let (icon_kind, accent) = match toast.kind {
        ToastKind::Info => (Icon::Info, theme.info),
        ToastKind::Warning => (Icon::Warning, theme.warning),
    };

    div()
        .absolute()
        .right(px(16.0))
        .bottom(px(metrics::STATUS_H + 12.0))
        .w(px(340.0))
        .flex()
        .items_start()
        .gap(px(10.0))
        .p(px(10.0))
        .rounded(px(radius::PANEL))
        .bg(theme.bg_panel)
        .border_1()
        .border_color(theme.border_strong)
        .shadow_lg()
        .child(icon(icon_kind, 16.0, accent))
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(2.0))
                .flex_1()
                .min_w_0()
                .child(
                    div()
                        .text_size(px(12.0))
                        .font_weight(weight::MEDIUM)
                        .text_color(theme.text_primary)
                        .child(toast.title.clone()),
                )
                .child(
                    div()
                        .text_size(px(11.0))
                        .text_color(theme.text_secondary)
                        .child(toast.detail.clone()),
                ),
        )
        .child(
            icon_button("toast-close", theme, Icon::Close, true, false).on_click(cx.listener(
                |this, _event, _window, cx| {
                    this.dismiss_toast(cx);
                },
            )),
        )
}

/// 把原始报错截断成一行（多行 stderr 只保留首行要点），避免面板被英文日志刷屏。
fn truncate_detail(detail: &str, limit: usize) -> String {
    let first_line = detail.lines().next().unwrap_or("").trim();
    let text = if first_line.is_empty() { detail.trim() } else { first_line };
    if text.chars().count() <= limit {
        return text.to_string();
    }
    let mut truncated: String = text.chars().take(limit).collect();
    truncated.push('…');
    truncated
}

/// 渲染模态面板。
pub fn modal_view(
    modal: Modal,
    state: &AppState,
    form: &ProjectForm,
    theme: &Theme,
    cx: &mut gpui::Context<Workbench>,
) -> Div {
    let backdrop = div()
        .id("modal-backdrop")
        .absolute()
        .inset_0()
        .bg(gpui::rgba(0x00000088))
        .on_mouse_down(
            gpui::MouseButton::Left,
            cx.listener(|this, _event, _window, cx| {
                this.close_modal(cx);
            }),
        );

    let title = match modal {
        Modal::About => "关于帧语",
        Modal::ProjectInfo => "项目信息",
        Modal::Shortcuts => "快捷键一览",
        Modal::RecentProjects => "最近打开的项目",
        Modal::NewProject => "新建项目",
        Modal::ProjectSettings => "项目设置",
        Modal::Export => "导出视频",
        Modal::Recovery => "恢复自动保存",
        Modal::ConfirmQuit => "退出 FrameTale",
    };

    let mut card = div()
        .id("modal-card")
        .occlude()
        .absolute()
        .top(px(110.0))
        .left(px(0.0))
        .right(px(0.0))
        .mx_auto()
        .w(px(560.0))
        .flex()
        .flex_col()
        .gap(px(12.0))
        .p(px(20.0))
        .rounded(px(radius::MODAL))
        .bg(theme.bg_panel)
        .border_1()
        .border_color(theme.border_strong)
        .shadow_lg()
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .text_size(px(16.0))
                        .font_weight(weight::SEMIBOLD)
                        .text_color(theme.text_primary)
                        .child(title),
                )
                .child(
                    icon_button("modal-close", theme, Icon::Close, true, false).on_click(
                        cx.listener(|this, _event, _window, cx| {
                            this.close_modal(cx);
                        }),
                    ),
                ),
        );

    match modal {
        Modal::About => card = card.child(about_body(state, theme)),
        Modal::ProjectInfo => card = card.child(project_info_body(state, theme)),
        Modal::Shortcuts => card = card.child(shortcuts_body(state, theme)),
        Modal::RecentProjects => {
            card = card.child(recent_body(state, theme, cx));
        }
        Modal::NewProject => {
            card = card.child(project_form_body(
                state,
                form,
                ProjectFormMode::Create,
                theme,
                cx,
            ))
        }
        Modal::ProjectSettings => {
            card = card.child(project_form_body(
                state,
                form,
                ProjectFormMode::Edit,
                theme,
                cx,
            ))
        }
        Modal::Export => card = card.child(export_body(state, theme, cx)),
        Modal::Recovery => card = card.child(recovery_body(state, theme, cx)),
        Modal::ConfirmQuit => card = card.child(confirm_quit_body(state, theme)),
    }

    // 表单类模态使用「取消 / 确认」，导出面板自带操作按钮，其余为单个关闭按钮
    if matches!(modal, Modal::NewProject | Modal::ProjectSettings) {
        let mode = if modal == Modal::NewProject {
            ProjectFormMode::Create
        } else {
            ProjectFormMode::Edit
        };
        card = card.child(
            div()
                .flex()
                .justify_end()
                .gap(px(8.0))
                .child(
                    text_button(
                        "modal-cancel",
                        theme,
                        "取消",
                        None,
                        ButtonVariant::Ghost,
                        true,
                    )
                    .on_click(cx.listener(|this, _event, _window, cx| {
                        this.close_modal(cx);
                    })),
                )
                .child(
                    text_button(
                        "modal-confirm",
                        theme,
                        if mode == ProjectFormMode::Create {
                            "创建项目"
                        } else {
                            "应用设置"
                        },
                        None,
                        ButtonVariant::Primary,
                        true,
                    )
                    .on_click(cx.listener(move |this, _event, _window, cx| {
                        this.submit_project_form(mode, cx);
                    })),
                ),
        );
    } else if modal == Modal::Export {
        // 导出面板的按钮在内容区，随任务状态变化。
    } else if modal == Modal::ConfirmQuit {
        card = card.child(
            div()
                .flex()
                .justify_end()
                .gap(px(8.0))
                .child(
                    text_button("quit-cancel", theme, "取消", None, ButtonVariant::Ghost, true)
                        .on_click(cx.listener(|this, _event, _window, cx| {
                            this.close_modal(cx);
                        })),
                )
                .child(
                    text_button(
                        "quit-discard",
                        theme,
                        "不保存退出",
                        None,
                        ButtonVariant::Secondary,
                        true,
                    )
                    .on_click(cx.listener(|this, _event, _window, cx| {
                        this.confirm_quit_discard(cx);
                    })),
                )
                .child(
                    text_button(
                        "quit-save",
                        theme,
                        "保存并退出",
                        Some(Icon::Save),
                        ButtonVariant::Primary,
                        true,
                    )
                    .on_click(cx.listener(|this, _event, _window, cx| {
                        this.confirm_quit_save(cx);
                    })),
                ),
        );
    } else {
        card = card.child(div().flex().justify_end().child(
            text_button("modal-ok", theme, "关闭", None, ButtonVariant::Ghost, true).on_click(
                cx.listener(|this, _event, _window, cx| {
                    this.close_modal(cx);
                }),
            ),
        ));
    }

    div().absolute().inset_0().child(backdrop).child(card)
}

/// 自动保存恢复面板：列出可恢复的自动保存，逐项提供「恢复 / 丢弃」。
fn recovery_body(state: &AppState, theme: &Theme, cx: &mut gpui::Context<Workbench>) -> Div {
    let mut body = div().flex().flex_col().gap(px(10.0)).w_full();

    let intro = if state.crashed_last_run {
        "上次运行没有正常退出。以下自动保存可以恢复，恢复后请立即另存为正式项目。"
    } else {
        "以下是本机保留的自动保存副本。恢复后不会覆盖项目主文件，需要你另存确认。"
    };
    body = body.child(
        div()
            .text_size(px(12.0))
            .text_color(theme.text_secondary)
            .child(intro),
    );

    if state.recovery.is_empty() {
        return body.child(
            div()
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap(px(6.0))
                .w_full()
                .py(px(32.0))
                .rounded(px(radius::PANEL))
                .border_1()
                .border_dashed()
                .border_color(theme.border)
                .child(icon(Icon::Clock, 22.0, theme.text_disabled))
                .child(
                    div()
                        .text_size(px(12.0))
                        .text_color(theme.text_secondary)
                        .child("没有可恢复的自动保存"),
                ),
        );
    }

    for entry in &state.recovery {
        let item = entry.clone();
        let discard = entry.clone();
        let source = entry
            .project_path
            .as_ref()
            .map(|path| path.to_string_lossy().to_string())
            .unwrap_or_else(|| "（未保存过的新项目）".to_string());
        let source_hint = if entry.source_is_newer() {
            // 项目主文件比自动保存新：恢复前必须先提醒，避免用旧内容覆盖新进度。
            format!("{source}（项目文件已比这份自动保存更新）")
        } else if entry.source_exists() {
            source
        } else if entry.project_path.is_some() {
            format!("{source}（原文件已不在这里）")
        } else {
            source
        };

        let restore_button = small_button(
            crate::ui::widgets::element_id("recovery-restore", entry.project_id),
            theme,
            "恢复",
            Some(Icon::Reset),
            true,
        )
        .on_click(cx.listener(move |this, _event, _window, cx| {
            this.restore_autosave(item.clone(), cx);
        }));

        let discard_button = small_button(
            crate::ui::widgets::element_id("recovery-discard", entry.project_id),
            theme,
            "丢弃",
            None,
            true,
        )
        .on_click(cx.listener(move |this, _event, _window, cx| {
            this.discard_autosave(discard.clone(), cx);
        }));

        body = body.child(
            div()
                .flex()
                .items_center()
                .gap(px(10.0))
                .p(px(10.0))
                .w_full()
                .rounded(px(radius::CONTROL))
                .bg(theme.bg_panel_2)
                .border_1()
                .border_color(theme.border)
                .child(icon(Icon::Clock, 16.0, theme.accent))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(2.0))
                        .flex_1()
                        .min_w_0()
                        .child(
                            div()
                                .text_size(px(12.0))
                                .text_color(theme.text_primary)
                                .truncate()
                                .child(entry.project_name.clone()),
                        )
                        .child(
                            div()
                                .font_family(FONT_MONO)
                                .text_size(px(10.0))
                                .text_color(theme.text_disabled)
                                .truncate()
                                .child(format!(
                                    "{} · {}",
                                    crate::utils::clock::format_relative_time(entry.saved_at_ms),
                                    source_hint
                                )),
                        ),
                )
                .child(restore_button)
                .child(discard_button),
        );
    }

    body
}

/// 退出前确认：未保存的修改会丢失。
fn confirm_quit_body(state: &AppState, theme: &Theme) -> Div {
    let name = state.project.name.clone();
    let clips: usize = state
        .timeline
        .tracks
        .iter()
        .map(|track| track.clips.len())
        .sum();

    div()
        .flex()
        .flex_col()
        .gap(px(8.0))
        .child(
            div()
                .text_size(px(13.0))
                .text_color(theme.text_primary)
                .child(format!("「{name}」还有未保存的修改")),
        )
        .child(
            div()
                .text_size(px(12.0))
                .text_color(theme.text_secondary)
                .child(format!(
                    "当前时间线有 {clips} 个片段。选择「保存并退出」会先写入项目文件；选择「不保存退出」会丢弃这些修改。"
                )),
        )
}

/// 最近打开项目列表。
fn recent_body(state: &AppState, theme: &Theme, cx: &mut gpui::Context<Workbench>) -> Div {
    if state.recent.is_empty() {
        return div()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(px(6.0))
            .w_full()
            .py(px(36.0))
            .rounded(px(radius::PANEL))
            .border_1()
            .border_dashed()
            .border_color(theme.border)
            .child(icon(Icon::Folder, 22.0, theme.text_disabled))
            .child(
                div()
                    .text_size(px(12.0))
                    .text_color(theme.text_secondary)
                    .child("还没有打开过项目"),
            )
            .child(
                div()
                    .text_size(px(11.0))
                    .text_color(theme.text_disabled)
                    .child("新建或打开一个 .frametale 项目后会出现在这里"),
            );
    }

    let mut list = div().flex().flex_col().gap(px(2.0));
    for entry in &state.recent.entries {
        let exists = entry.exists();
        let hover_bg = theme.bg_panel_2;
        let name = entry.name.clone();
        let path = entry.path.to_string_lossy().to_string();
        let opened = format_timestamp(entry.opened_at_ms);
        let target = entry.path.clone();

        let mut row = div()
            .id(SharedString::from(format!("recent-{opened}-{path}")))
            .flex()
            .items_center()
            .gap(px(8.0))
            .h(px(38.0))
            .px(px(8.0))
            .rounded(px(radius::CONTROL))
            .child(icon(
                Icon::Folder,
                14.0,
                if exists {
                    theme.text_secondary
                } else {
                    theme.warning
                },
            ))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .min_w_0()
                    .flex_1()
                    .child(
                        div()
                            .text_size(px(12.0))
                            .text_color(if exists {
                                theme.text_primary
                            } else {
                                theme.text_secondary
                            })
                            .truncate()
                            .child(name),
                    )
                    .child(
                        div()
                            .text_size(px(10.0))
                            .text_color(theme.text_disabled)
                            .truncate()
                            .child(path),
                    ),
            )
            .child(
                div()
                    .flex_shrink_0()
                    .font_family(FONT_MONO)
                    .text_size(px(10.0))
                    .text_color(if exists {
                        theme.text_disabled
                    } else {
                        theme.warning
                    })
                    .child(if exists {
                        opened
                    } else {
                        "文件不存在".to_string()
                    }),
            );

        if exists {
            row = row
                .cursor_pointer()
                .hover(move |style| style.bg(hover_bg))
                .on_click(cx.listener(move |this, _event, _window, cx| {
                    this.open_recent_project(target.clone(), cx);
                }));
        }

        list = list.child(row);
    }

    list
}

/// 项目表单：名称 + 分辨率预设 + 帧率预设。
fn project_form_body(
    state: &AppState,
    form: &ProjectForm,
    mode: ProjectFormMode,
    theme: &Theme,
    cx: &mut gpui::Context<Workbench>,
) -> Div {
    let name_row = div()
        .flex()
        .items_center()
        .gap(px(10.0))
        .child(
            div()
                .w(px(72.0))
                .flex_shrink_0()
                .text_size(px(12.0))
                .text_color(theme.text_secondary)
                .child("项目名称"),
        )
        .child(div().flex_1().child(form.name.clone()));

    let mut resolution_chips = div().flex().flex_wrap().gap(px(6.0));
    for (width, height, label) in PROJECT_RESOLUTION_PRESETS {
        let active = form.width == width && form.height == height;
        resolution_chips = resolution_chips.child(preset_chip(
            SharedString::from(format!("preset-{width}x{height}")),
            &format!("{width} × {height} · {label}"),
            active,
            theme,
            cx.listener(move |this, _event, _window, cx| {
                this.set_project_resolution(width, height, cx);
            }),
        ));
    }

    let mut fps_chips = div().flex().flex_wrap().gap(px(6.0));
    for fps in PROJECT_FPS_PRESETS {
        let active = (form.fps - fps).abs() < 0.01;
        fps_chips = fps_chips.child(preset_chip(
            SharedString::from(format!("fps-{fps}")),
            &format!("{fps:.0} fps"),
            active,
            theme,
            cx.listener(move |this, _event, _window, cx| {
                this.set_project_fps(fps, cx);
            }),
        ));
    }

    let summary = div()
        .font_family(FONT_MONO)
        .text_size(px(11.0))
        .text_color(theme.text_secondary)
        .child(format!(
            "当前：{} × {} · {:.0} fps · 48 kHz 立体声",
            form.width, form.height, form.fps
        ));

    let mut body = div()
        .flex()
        .flex_col()
        .gap(px(10.0))
        .child(name_row)
        .child(form_section(theme, "项目分辨率", resolution_chips))
        .child(form_section(theme, "项目帧率", fps_chips))
        .child(summary);

    if mode == ProjectFormMode::Create {
        let mut hint = div()
            .text_size(px(11.0))
            .text_color(theme.text_disabled)
            .child("新项目会清空当前媒体库与时间线，项目格式为 .frametale。");
        if state.dirty {
            hint = div()
                .flex()
                .items_start()
                .gap(px(6.0))
                .p(px(8.0))
                .rounded(px(radius::CONTROL))
                .bg(theme.bg_input)
                .child(icon(Icon::Warning, 12.0, theme.warning))
                .child(
                    div()
                        .flex_1()
                        .text_size(px(11.0))
                        .text_color(theme.text_secondary)
                        .child("当前项目有未保存的更改，创建新项目会丢弃这些更改。"),
                );
        }
        body = body.child(hint);
    } else {
        body = body.child(
            div()
                .text_size(px(11.0))
                .text_color(theme.text_disabled)
                .child("修改分辨率与帧率会影响后续导出，已导入素材保持不变。"),
        );
    }

    body
}

fn form_section(theme: &Theme, title: &str, content: Div) -> Div {
    div()
        .flex()
        .flex_col()
        .gap(px(6.0))
        .child(
            div()
                .text_size(px(11.0))
                .font_weight(weight::MEDIUM)
                .text_color(theme.text_secondary)
                .child(title.to_string()),
        )
        .child(content)
}

fn preset_chip(
    id: SharedString,
    label: &str,
    active: bool,
    theme: &Theme,
    on_click: impl Fn(&gpui::ClickEvent, &mut gpui::Window, &mut gpui::App) + 'static,
) -> Stateful<Div> {
    let hover_bg = theme.bg_hover;
    div()
        .id(gpui::ElementId::Name(id))
        .flex()
        .items_center()
        .justify_center()
        .h(px(28.0))
        .px(px(10.0))
        .rounded(px(radius::CONTROL))
        .border_1()
        .border_color(if active { theme.accent } else { theme.border })
        .bg(if active {
            theme.bg_panel_2
        } else {
            theme.bg_input
        })
        .text_size(px(12.0))
        .text_color(if active {
            theme.text_primary
        } else {
            theme.text_secondary
        })
        .cursor_pointer()
        .hover(move |style| style.bg(hover_bg))
        .on_click(on_click)
        .child(label.to_string())
}

fn about_body(state: &AppState, theme: &Theme) -> Div {
    let ffprobe = state
        .ffprobe
        .as_ref()
        .map(|probe| probe.path.to_string_lossy().to_string())
        .unwrap_or_else(|| "未检测到（可在 PATH 或程序目录放置 ffprobe.exe）".to_string());
    let ffmpeg = state
        .ffmpeg
        .as_ref()
        .map(|binary| binary.path.to_string_lossy().to_string())
        .unwrap_or_else(|| "未检测到（可在 PATH 或程序目录放置 ffmpeg.exe）".to_string());

    div()
        .flex()
        .flex_col()
        .gap(px(10.0))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(10.0))
                .child(icon(Icon::Logo, 32.0, theme.accent))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .child(
                            div()
                                .text_size(px(18.0))
                                .font_weight(weight::SEMIBOLD)
                                .text_color(theme.text_primary)
                                .child("FrameTale 帧语"),
                        )
                        .child(
                            div()
                                .font_family(FONT_MONO)
                                .text_size(px(10.0))
                                .text_color(theme.accent)
                                .child("FRAMETALE VIDEO EDITOR"),
                        ),
                ),
        )
        .child(
            div()
                .text_size(px(12.0))
                .text_color(theme.text_secondary)
                .child("Windows 桌面视频剪辑软件 · Modern Desktop Video Editor"),
        )
        .child(divider(theme))
        .child(info_row(
            theme,
            "版本",
            &format!(
                "{} · {}",
                env!("CARGO_PKG_VERSION"),
                if cfg!(debug_assertions) {
                    "调试构建"
                } else {
                    "正式发布构建"
                }
            ),
        ))
        .child(info_row(
            theme,
            "界面框架",
            "GPUI 0.3.0（原生 GPU 渲染，无 WebView）",
        ))
        .child(info_row(theme, "技术栈", "Rust · Tokio · Serde · tracing"))
        .child(info_row(theme, "ffprobe 路径", &ffprobe))
        .child(info_row(theme, "ffmpeg 路径", &ffmpeg))
        .child(
            div()
                .text_size(px(11.0))
                .text_color(theme.text_disabled)
                .child("FFmpeg / FFprobe 作为外部程序调用，未打包进本软件；分发与商用请遵守其 LGPL / GPL 许可。"),
        )
        .child(info_row(theme, "许可", "FrameTale 本体：MIT"))
}

fn project_info_body(state: &AppState, theme: &Theme) -> Div {
    let path = state
        .project
        .path
        .as_ref()
        .map(|path| path.to_string_lossy().to_string())
        .unwrap_or_else(|| "尚未保存".to_string());

    div()
        .flex()
        .flex_col()
        .gap(px(4.0))
        .child(info_row(theme, "项目名称", &state.project.name))
        .child(info_row(theme, "项目 ID", &state.project.id.to_string()))
        .child(info_row(
            theme,
            "画幅",
            &format!(
                "{}（{}）",
                state.project.resolution_label(),
                state.project.settings.aspect_ratio_label()
            ),
        ))
        .child(info_row(
            theme,
            "帧率",
            &crate::utils::format::format_fps(state.project.settings.fps),
        ))
        .child(info_row(
            theme,
            "音频",
            &format!(
                "{} · {}",
                state.project.settings.channel_label(),
                state.project.settings.sample_rate_label()
            ),
        ))
        .child(info_row(
            theme,
            "轨道 / 素材",
            &format!(
                "{} 条轨道 · {} 个素材",
                state.timeline.track_count(),
                state.media.assets.len()
            ),
        ))
        .child(info_row(theme, "保存位置", &path))
        .child(info_row(
            theme,
            "创建时间",
            &format_timestamp(state.project.created_at_ms),
        ))
        .child(info_row(
            theme,
            "修改时间",
            &format_timestamp(state.project.modified_at_ms),
        ))
}

fn shortcuts_body(state: &AppState, theme: &Theme) -> Div {
    let mut list = div().flex().flex_col().gap(px(2.0));

    for command in crate::core::commands::shortcuts() {
        let availability = command.availability(state);
        let shortcut = command.shortcut().unwrap_or("—");
        let trailing = match availability {
            Availability::NotImplemented(_) => "未实现".to_string(),
            Availability::Disabled(_) => "不可用".to_string(),
            Availability::Ready => shortcut.to_string(),
        };
        let color = if availability.is_implemented() {
            theme.text_primary
        } else {
            theme.text_disabled
        };

        list = list.child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .h(px(24.0))
                .px(px(6.0))
                .rounded(px(radius::CLIP))
                .child(
                    div()
                        .text_size(px(12.0))
                        .text_color(color)
                        .child(command.label()),
                )
                .child(
                    div()
                        .font_family(FONT_MONO)
                        .text_size(px(11.0))
                        .text_color(theme.text_secondary)
                        .child(trailing),
                ),
        );
    }

    list
}

fn info_row(theme: &Theme, label: &str, value: &str) -> Div {
    div()
        .flex()
        .items_start()
        .gap(px(12.0))
        .child(
            div()
                .w(px(88.0))
                .flex_shrink_0()
                .text_size(px(12.0))
                .text_color(theme.text_secondary)
                .child(label.to_string()),
        )
        .child(
            div()
                .flex_1()
                .text_size(px(12.0))
                .text_color(theme.text_primary)
                .child(value.to_string()),
        )
}

/// 导出面板：未开始时显示参数，运行中 / 结束后显示进度与校验结果。
fn export_body(state: &AppState, theme: &Theme, cx: &mut gpui::Context<Workbench>) -> Div {
    let export = &state.export;
    if export.is_running() || export.report.is_some() || export.is_finished() {
        export_progress_body(state, theme, cx)
    } else {
        export_settings_body(state, theme, cx)
    }
}

fn export_settings_body(state: &AppState, theme: &Theme, cx: &mut gpui::Context<Workbench>) -> Div {
    let export = &state.export;
    let settings = &export.settings;
    let duration = state.timeline.content_duration_ms();
    let clip_count: usize = state
        .timeline
        .tracks
        .iter()
        .map(|track| track.clips.len())
        .sum();

    let summary = div()
        .flex()
        .flex_col()
        .gap(px(3.0))
        .child(
            div()
                .text_size(px(12.0))
                .text_color(theme.text_secondary)
                .child(format!(
                    "时间线 {} · {clip_count} 个片段 · 预览与导出使用同一套入点 / 位置数据",
                    format_clock(duration)
                )),
        )
        .child(
            div()
                .font_family(FONT_MONO)
                .text_size(px(11.0))
                .text_color(theme.text_disabled)
                .child(format!(
                    "{} · {} · {} kbps · 预计 {}",
                    settings.resolution_label(),
                    crate::utils::format::format_fps(settings.fps),
                    settings.bitrate_kbps,
                    format_bytes(settings.estimated_size_bytes(duration))
                )),
        );

    let portrait = settings.height > settings.width;
    let mut resolution_chips = div().flex().flex_wrap().gap(px(6.0));
    for short_edge in RESOLUTION_PRESETS {
        let (width, height) = crate::engine::export::preset_dims(short_edge, portrait);
        let active = settings.width.min(settings.height) == short_edge;
        resolution_chips = resolution_chips.child(preset_chip(
            SharedString::from(format!("export-res-{short_edge}")),
            &format!("{short_edge}p · {width} × {height}"),
            active,
            theme,
            cx.listener(move |this, _event, _window, cx| {
                this.set_export_resolution(short_edge, cx);
            }),
        ));
    }

    let mut fps_chips = div().flex().flex_wrap().gap(px(6.0));
    for fps in FPS_PRESETS {
        let active = (settings.fps - fps).abs() < 0.01;
        fps_chips = fps_chips.child(preset_chip(
            SharedString::from(format!("export-fps-{fps}")),
            &format!("{fps:.0} fps"),
            active,
            theme,
            cx.listener(move |this, _event, _window, cx| {
                this.set_export_fps(fps, cx);
            }),
        ));
    }

    let mut bitrate_chips = div().flex().flex_wrap().gap(px(6.0));
    for (kbps, label) in BITRATE_PRESETS {
        let active = settings.bitrate_kbps == kbps;
        bitrate_chips = bitrate_chips.child(preset_chip(
            SharedString::from(format!("export-bitrate-{kbps}")),
            label,
            active,
            theme,
            cx.listener(move |this, _event, _window, cx| {
                this.set_export_bitrate(kbps, cx);
            }),
        ));
    }

    let (encoder_text, hardware_ready) = export_encoder_hint(state);
    let encoder_row = div()
        .flex()
        .items_center()
        .gap(px(6.0))
        .child(icon(
            Icon::Video,
            13.0,
            if hardware_ready {
                theme.success
            } else {
                theme.text_secondary
            },
        ))
        .child(
            div()
                .flex_1()
                .text_size(px(11.0))
                .text_color(theme.text_secondary)
                .child(encoder_text),
        );

    let output_text = export
        .output
        .as_ref()
        .map(|path| path.to_string_lossy().to_string())
        .unwrap_or_else(|| "未选择输出位置".to_string());
    let output_exists = export
        .output
        .as_ref()
        .map(|path| path.exists())
        .unwrap_or(false);

    let output_row = div()
        .flex()
        .items_center()
        .gap(px(8.0))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .font_family(FONT_MONO)
                .text_size(px(11.0))
                .text_color(theme.text_primary)
                .child(output_text),
        )
        .child(
            small_button("export-browse", theme, "选择…", Some(Icon::Folder), true).on_click(
                cx.listener(|this, _event, _window, cx| {
                    this.pick_export_output(cx);
                }),
            ),
        );

    let mut body = div().flex().flex_col().gap(px(10.0)).child(summary);

    // 摘要由后台计算并缓存在 `ExportState` 里：面板重绘不再重建渲染计划
    // （1 万片段的计划构建约 0.4 秒，逐帧重建会让界面直接卡住）。
    match (&state.export.summary, state.export.summary_pending) {
        (Some(summary), _) => {
            if let Some(error) = &summary.error {
                body = body.child(status_row(
                    theme,
                    &format!("当前时间线无法导出：{error}"),
                    theme.warning,
                ));
            } else {
                let stale = if summary.edit_seq == state.edit_seq {
                    ""
                } else {
                    " · 时间线已变化，开始导出时会重新分析"
                };
                body = body.child(
                    div()
                        .text_size(px(10.0))
                        .text_color(theme.text_disabled)
                        .child(format!(
                            "画面层（底 → 顶）：{} · 混合音频 {} 段 · 总时长 {}{stale}",
                            summary.layers,
                            summary.audio_segments,
                            format_clock(summary.duration_ms)
                        )),
                );
            }
        }
        (None, _) => {
            body = body.child(
                div()
                    .text_size(px(10.0))
                    .text_color(theme.text_disabled)
                    .child("正在分析时间线…"),
            );
        }
    }

    body = body
        .child(form_section(theme, "分辨率", resolution_chips))
        .child(form_section(theme, "帧率", fps_chips))
        .child(form_section(theme, "视频码率（H.264）", bitrate_chips))
        .child(form_section(theme, "编码器", encoder_row))
        .child(form_section(theme, "输出位置", output_row));

    // 不可用的硬件编码器附上原因：先给中文结论，再附截断后的原始报错（便于排查驱动）。
    if let Some(probes) = &export.probes {
        let failed: Vec<String> = probes
            .iter()
            .filter(|probe| !probe.usable && probe.encoder.is_hardware())
            .map(|probe| {
                format!(
                    "{}：当前环境不可用（{}）",
                    probe.encoder.label(),
                    truncate_detail(&probe.detail, 80)
                )
            })
            .collect();
        if !failed.is_empty() {
            body = body.child(
                div()
                    .text_size(px(10.0))
                    .text_color(theme.text_disabled)
                    .child(failed.join(" · ")),
            );
        }
    }

    if output_exists {
        body = body.child(status_row(
            theme,
            if export.overwrite_armed {
                "文件已存在：再次点击「确认覆盖并导出」将替换该文件"
            } else {
                "输出文件已存在，开始导出前需要确认覆盖"
            },
            theme.warning,
        ));
    }
    if let Some(error) = &export.error {
        body = body.child(status_row(theme, error, theme.warning));
    }
    if state.ffmpeg.is_none() {
        body = body.child(status_row(
            theme,
            "未检测到 ffmpeg：请把 ffmpeg.exe 放入 PATH 或程序目录",
            theme.danger,
        ));
    }

    let can_start = state.ffmpeg.is_some() && export.output.is_some();
    let start_label = if output_exists && !export.overwrite_armed {
        "确认覆盖并导出"
    } else {
        "开始导出"
    };

    let mut start_button = text_button(
        "export-start",
        theme,
        start_label,
        Some(Icon::Export),
        ButtonVariant::Primary,
        can_start,
    );
    if can_start {
        start_button = start_button.on_click(cx.listener(|this, _event, _window, cx| {
            this.start_export(cx);
        }));
    }

    body.child(
        div()
            .flex()
            .justify_end()
            .gap(px(8.0))
            .child(
                text_button(
                    "export-cancel",
                    theme,
                    "取消",
                    None,
                    ButtonVariant::Ghost,
                    true,
                )
                .on_click(cx.listener(|this, _event, _window, cx| {
                    this.close_modal(cx);
                })),
            )
            .child(start_button),
    )
}

fn export_progress_body(state: &AppState, theme: &Theme, cx: &mut gpui::Context<Workbench>) -> Div {
    let export = &state.export;
    let progress = &export.progress;
    let report = export.report.as_ref();
    let running = export.is_running();
    let fraction = progress.fraction();
    let percent = (fraction * 100.0).round() as i32;

    let bar_color = match progress.stage {
        ExportStage::Failed => theme.danger,
        ExportStage::Cancelled => theme.text_disabled,
        ExportStage::Completed => theme.success,
        _ => theme.accent,
    };

    let stage_text = match progress.encoder {
        Some(encoder) if progress.stage == ExportStage::Encoding => {
            format!("{} · {}", progress.stage.label(), encoder.label())
        }
        _ => progress.stage.label().to_string(),
    };

    let bar = div()
        .w_full()
        .h(px(6.0))
        .rounded(px(3.0))
        .bg(theme.bg_panel_2)
        .overflow_hidden()
        .child(
            div()
                .h_full()
                .w(px(520.0 * fraction))
                .rounded(px(3.0))
                .bg(bar_color),
        );

    let stats = div()
        .flex()
        .items_center()
        .justify_between()
        .font_family(FONT_MONO)
        .text_size(px(11.0))
        .text_color(theme.text_secondary)
        .child(format!(
            "已处理 {} / {}",
            format_clock(progress.processed_ms),
            format_clock(progress.total_ms)
        ))
        .child(format!("{percent}%"));

    let mut body = div()
        .flex()
        .flex_col()
        .gap(px(10.0))
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .text_size(px(13.0))
                        .font_weight(weight::MEDIUM)
                        .text_color(if progress.stage == ExportStage::Failed {
                            theme.danger
                        } else {
                            theme.text_primary
                        })
                        .child(stage_text),
                )
                .child(
                    div()
                        .font_family(FONT_MONO)
                        .text_size(px(11.0))
                        .text_color(theme.text_disabled)
                        .child(if progress.speed > 0.0 {
                            format!("{:.2}x · {:.1} fps", progress.speed, progress.fps)
                        } else if progress.frame > 0 {
                            format!("{} 帧", progress.frame)
                        } else {
                            String::new()
                        }),
                ),
        )
        .child(bar)
        .child(stats);

    if !progress.message.is_empty() {
        body = body.child(
            div()
                .text_size(px(11.0))
                .text_color(theme.text_secondary)
                .child(progress.message.clone()),
        );
    }
    if let Some(error) = &export.error {
        body = body.child(status_row(theme, error, theme.danger));
    }

    if let Some(report) = report {
        body = body
            .child(divider(theme))
            .child(
                div()
                    .text_size(px(11.0))
                    .font_weight(weight::MEDIUM)
                    .text_color(theme.text_secondary)
                    .child("导出结果"),
            )
            .child(info_row(
                theme,
                "输出文件",
                &report.output.to_string_lossy(),
            ))
            .child(info_row(theme, "编码器", report.encoder.label()))
            .child(info_row(
                theme,
                "时间线时长",
                &format_clock(report.duration_ms),
            ))
            .child(info_row(theme, "文件大小", &format_bytes(report.file_size)))
            .child(info_row(
                theme,
                "耗时",
                &format!("{:.1} 秒", report.elapsed_ms as f64 / 1000.0),
            ));

        if let Some(reason) = &report.fallback_reason {
            body = body.child(status_row(theme, reason, theme.warning));
        }

        body = body.child(
            div().flex().flex_col().gap(px(2.0)).child(
                div()
                    .text_size(px(11.0))
                    .font_weight(weight::MEDIUM)
                    .text_color(theme.text_secondary)
                    .child(if report.verify.verified {
                        "FFprobe 校验"
                    } else {
                        "FFprobe 校验（未执行）"
                    }),
            ),
        );

        let mut items = div().flex().flex_col().gap(px(2.0));
        for item in &report.verify.items {
            items = items.child(
                div()
                    .flex()
                    .items_start()
                    .gap(px(6.0))
                    .child(icon(
                        if item.ok { Icon::Check } else { Icon::Close },
                        12.0,
                        if item.ok { theme.success } else { theme.danger },
                    ))
                    .child(
                        div()
                            .flex_1()
                            .text_size(px(11.0))
                            .text_color(theme.text_secondary)
                            .child(format!("{}：{}", item.label, item.detail)),
                    ),
            );
        }
        body = body.child(items);

        if !report.verify.verified {
            body = body.child(status_row(
                theme,
                "未检测到 ffprobe，未能校验输出文件；建议安装 ffprobe 后重新导出",
                theme.warning,
            ));
        }
        if !report.warnings.is_empty() {
            body = body.child(status_row(
                theme,
                &format!("{}（共 {} 条）", report.warnings[0], report.warnings.len()),
                theme.warning,
            ));
        }
    }

    let mut actions = div().flex().justify_end().gap(px(8.0));
    if running {
        actions = actions.child(
            text_button(
                "export-cancel-run",
                theme,
                "取消导出",
                None,
                ButtonVariant::Ghost,
                true,
            )
            .on_click(cx.listener(|this, _event, _window, cx| {
                this.cancel_export(cx);
            })),
        );
    } else {
        actions = actions.child(
            text_button(
                "export-again",
                theme,
                "再次导出",
                None,
                ButtonVariant::Primary,
                true,
            )
            .on_click(cx.listener(|this, _event, _window, cx| {
                this.reset_export_panel(cx);
            })),
        );
    }
    actions = actions.child(
        text_button(
            "export-close",
            theme,
            "关闭",
            None,
            ButtonVariant::Ghost,
            true,
        )
        .on_click(cx.listener(|this, _event, _window, cx| {
            this.close_modal(cx);
        })),
    );
    body.child(actions)
}

/// 编码器提示与「是否有硬件编码可用」。
fn export_encoder_hint(state: &AppState) -> (String, bool) {
    let export = &state.export;
    if state.ffmpeg.is_none() {
        return ("未检测到 ffmpeg，无法导出".to_string(), false);
    }
    if export.probing {
        return ("正在检测硬件编码能力（真实编码验证）…".to_string(), false);
    }
    let Some(probes) = &export.probes else {
        return ("待检测".to_string(), false);
    };

    let hardware: Vec<&str> = probes
        .iter()
        .filter(|probe| probe.usable && probe.encoder.is_hardware())
        .map(|probe| probe.encoder.label())
        .collect();
    let software = probes
        .iter()
        .any(|probe| probe.usable && !probe.encoder.is_hardware());

    if !software {
        return ("没有可用的 H.264 编码器，无法导出".to_string(), false);
    }
    if hardware.is_empty() {
        return (
            "libx264（未检测到可用的硬件编码器，将使用软件编码）".to_string(),
            false,
        );
    }
    (
        format!(
            "优先使用 {}；初始化失败自动回退 libx264",
            hardware.join(" / ")
        ),
        true,
    )
}

/// 一行状态提示（警告 / 错误）。
fn status_row(theme: &Theme, text: &str, color: gpui::Rgba) -> Div {
    div()
        .flex()
        .items_start()
        .gap(px(6.0))
        .p(px(8.0))
        .rounded(px(radius::CONTROL))
        .bg(theme.bg_input)
        .child(icon(Icon::Warning, 12.0, color))
        .child(
            div()
                .flex_1()
                .text_size(px(11.0))
                .text_color(theme.text_secondary)
                .child(text.to_string()),
        )
}

fn divider(theme: &Theme) -> Div {
    div().h(px(1.0)).w_full().bg(theme.border)
}
