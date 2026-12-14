//! 浮层：下拉菜单、浮层提示（Toast）、模态面板。

use gpui::prelude::*;
use gpui::{div, px, Div, InteractiveElement, SharedString, Stateful};

use crate::core::commands::{menu_entries, Availability, CommandId, MenuEntry, MenuId};
use crate::core::icons::{icon, Icon};
use crate::core::state::AppState;
use crate::core::theme::{metrics, radius, weight, Theme, FONT_MONO};
use crate::project::model::{FPS_PRESETS, RESOLUTION_PRESETS};
use crate::ui::nav::MENU_WIDTH;
use crate::ui::widgets::button::{icon_button, text_button, ButtonVariant};
use crate::ui::workbench::{ProjectForm, Workbench};
use crate::utils::clock::format_timestamp;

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
    }

    // 表单类模态使用「取消 / 确认」，其余为单个关闭按钮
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
    for (width, height, label) in RESOLUTION_PRESETS {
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
    for fps in FPS_PRESETS {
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
                                .child("帧语 FrameTale"),
                        )
                        .child(
                            div()
                                .font_family(FONT_MONO)
                                .text_size(px(10.0))
                                .text_color(theme.accent)
                                .child("EVERY FRAME TELLS A STORY."),
                        ),
                ),
        )
        .child(
            div()
                .text_size(px(12.0))
                .text_color(theme.text_secondary)
                .child("Modern Desktop Video Editor · 面向普通用户与个人创作者的轻量级视频编辑器"),
        )
        .child(divider(theme))
        .child(info_row(theme, "版本", env!("CARGO_PKG_VERSION")))
        .child(info_row(
            theme,
            "界面框架",
            "GPUI 0.3.0（原生 GPU 渲染，无 WebView）",
        ))
        .child(info_row(theme, "技术栈", "Rust · Tokio · Serde · tracing"))
        .child(info_row(theme, "元数据", "FFprobe（外部可执行文件）"))
        .child(info_row(theme, "ffprobe 路径", &ffprobe))
        .child(
            div()
                .text_size(px(11.0))
                .text_color(theme.text_disabled)
                .child("当前版本完成界面与基础架构；片段剪辑、预览解码与导出将在后续阶段接入。"),
        )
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

fn divider(theme: &Theme) -> Div {
    div().h(px(1.0)).w_full().bg(theme.border)
}
