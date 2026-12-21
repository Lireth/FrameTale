//! 搜索输入框。
//!
//! 这是一个真实的文本输入控件：支持键盘输入、中文输入法（通过
//! `EntityInputHandler`）、退格删除与一键全选后替换。
//! 输入变化通过 `TextChanged` 事件通知父视图。

use std::ops::Range;

use gpui::prelude::*;
use gpui::{
    canvas, div, px, App, Bounds, Context, CursorStyle, ElementId, ElementInputHandler, Entity,
    EntityInputHandler, EventEmitter, FocusHandle, Focusable, KeyDownEvent, Pixels, Render,
    SharedString, UTF16Selection, Window,
};

use crate::core::icons::{icon, Icon};
use crate::core::theme::{radius, Theme, FONT_MONO, FONT_UI};

/// 输入内容变化事件。
#[derive(Clone, Copy, Debug)]
pub struct TextChanged;

/// 搜索输入框。
///
/// 采用「末尾追加 + 全选替换」的简化编辑模型：
/// 光标始终位于文本末尾，输入法组合区间会被正确替换而不是重复追加。
pub struct TextField {
    focus_handle: FocusHandle,
    text: String,
    placeholder: SharedString,
    hint: Option<SharedString>,
    /// 元素 ID，界面中多个输入框必须不同。
    element_id: SharedString,
    /// 前置图标。
    leading_icon: Icon,
    /// 聚焦后第一次输入会替换全部内容。
    selected_all: bool,
    /// 输入法组合中的字节区间。
    marked_range: Option<Range<usize>>,
}

impl EventEmitter<TextChanged> for TextField {}

impl TextField {
    /// 创建输入框。
    pub fn new(
        placeholder: impl Into<SharedString>,
        hint: Option<SharedString>,
        cx: &mut Context<Self>,
    ) -> Self {
        Self {
            focus_handle: cx.focus_handle(),
            text: String::new(),
            placeholder: placeholder.into(),
            hint,
            element_id: SharedString::from("text-field"),
            leading_icon: Icon::Search,
            selected_all: false,
            marked_range: None,
        }
    }

    /// 指定元素 ID（同一界面内多个输入框需要唯一）。
    pub fn with_id(mut self, id: impl Into<SharedString>) -> Self {
        self.element_id = id.into();
        self
    }

    /// 指定前置图标。
    pub fn with_icon(mut self, icon: Icon) -> Self {
        self.leading_icon = icon;
        self
    }

    /// 当前文本。
    pub fn text(&self) -> &str {
        &self.text
    }

    /// 替换全部内容（打开表单时回填当前值）。
    pub fn set_text(&mut self, text: impl Into<String>, cx: &mut Context<Self>) {
        self.text = text.into();
        self.selected_all = false;
        self.marked_range = None;
        cx.notify();
    }

    /// 聚焦并全选，便于直接覆盖输入。
    pub fn focus_and_select_all(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.selected_all = true;
        window.focus(&self.focus_handle, cx);
        cx.notify();
    }

    fn after_edit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        window.notify_text_input_changed(&self.focus_handle);
        cx.emit(TextChanged);
        cx.notify();
    }

    /// 计算一次文本替换应作用的目标区间。
    fn replacement_range(&mut self, range_utf16: Option<Range<usize>>) -> Range<usize> {
        if self.selected_all {
            self.selected_all = false;
            self.text.clear();
            self.marked_range = None;
            return 0..0;
        }

        if let Some(range) = range_utf16 {
            return self.range_from_utf16(&range);
        }

        if let Some(range) = self.marked_range.take() {
            return range;
        }

        let end = self.text.len();
        end..end
    }

    fn range_from_utf16(&self, range: &Range<usize>) -> Range<usize> {
        let start = byte_index_from_utf16(&self.text, range.start);
        let end = byte_index_from_utf16(&self.text, range.end);
        start..end
    }

    fn range_to_utf16(&self, range: &Range<usize>) -> Range<usize> {
        let start = utf16_len(&self.text[..range.start.min(self.text.len())]);
        let end = utf16_len(&self.text[..range.end.min(self.text.len())]);
        start..end
    }

    fn delete_backward(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.selected_all {
            self.selected_all = false;
            if self.text.is_empty() {
                return;
            }
            self.text.clear();
            self.marked_range = None;
        } else if let Some(range) = self.marked_range.take() {
            self.text.replace_range(range, "");
        } else if self.text.pop().is_none() {
            return;
        }
        self.after_edit(window, cx);
    }
}

impl Focusable for TextField {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl EntityInputHandler for TextField {
    fn text_for_range(
        &mut self,
        range_utf16: Range<usize>,
        _adjusted_range: &mut Option<Range<usize>>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<String> {
        let start = byte_index_from_utf16(&self.text, range_utf16.start);
        let end = byte_index_from_utf16(&self.text, range_utf16.end);
        Some(self.text[start..end].to_string())
    }

    fn selected_text_range(
        &mut self,
        _ignore_disabled_input: bool,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        let length = self.text.encode_utf16().count();
        let range = if self.selected_all {
            0..length
        } else {
            length..length
        };
        Some(UTF16Selection {
            range,
            reversed: false,
        })
    }

    fn marked_text_range(
        &self,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<Range<usize>> {
        self.marked_range
            .as_ref()
            .map(|range| self.range_to_utf16(range))
    }

    fn unmark_text(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.marked_range.take().is_some() {
            window.notify_text_input_changed(&self.focus_handle);
            cx.notify();
        }
    }

    fn replace_text_in_range(
        &mut self,
        range_utf16: Option<Range<usize>>,
        text: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let range = self.replacement_range(range_utf16);
        if text.is_empty() && range.is_empty() {
            return;
        }
        self.text.replace_range(range, text);
        self.marked_range = None;
        self.after_edit(window, cx);
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        range_utf16: Option<Range<usize>>,
        new_text: &str,
        _new_selected_range_utf16: Option<Range<usize>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let range = self.replacement_range(range_utf16);
        let start = range.start;
        self.text.replace_range(range, new_text);
        self.marked_range = if new_text.is_empty() {
            None
        } else {
            Some(start..start + new_text.len())
        };
        self.after_edit(window, cx);
    }

    fn bounds_for_range(
        &mut self,
        _range_utf16: Range<usize>,
        _element_bounds: Bounds<Pixels>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        None
    }

    fn character_index_for_point(
        &mut self,
        _point: gpui::Point<Pixels>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<usize> {
        None
    }
}

impl Render for TextField {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = Theme::global(cx).clone();
        let focused = self.focus_handle.is_focused(window);
        let text = self.text.clone();
        let placeholder = self.placeholder.clone();
        let hint = self.hint.clone();
        let element_id = self.element_id.clone();
        let leading_icon = self.leading_icon;
        let is_empty = text.is_empty();

        let focus_handle = self.focus_handle.clone();
        let entity: Entity<Self> = cx.entity();
        let input_area = canvas(
            |_bounds, _window, _cx| {},
            move |bounds, _state, window, cx| {
                window.handle_input(
                    &focus_handle,
                    ElementInputHandler::new(bounds, entity.clone()),
                    cx,
                );
            },
        )
        .absolute()
        .inset_0();

        let mut text_row = div()
            .flex()
            .items_center()
            .gap(px(1.0))
            .min_w_0()
            .flex_1()
            .overflow_hidden();

        if is_empty {
            text_row = text_row.child(
                div()
                    .text_size(px(12.0))
                    .text_color(theme.text_disabled)
                    .child(placeholder),
            );
        } else {
            text_row = text_row.child(
                div()
                    .min_w_0()
                    .truncate()
                    .text_size(px(12.0))
                    .text_color(theme.text_primary)
                    .child(text),
            );
        }

        if focused {
            text_row = text_row.child(div().w(px(1.5)).h(px(14.0)).bg(theme.accent));
        }

        let mut container = div()
            .id(ElementId::Name(element_id))
            .relative()
            .flex()
            .items_center()
            .gap(px(6.0))
            .h(px(28.0))
            .px(px(8.0))
            .rounded(px(radius::CONTROL))
            .bg(theme.bg_input)
            .border_1()
            .border_color(if focused {
                theme.border_strong
            } else {
                theme.border
            })
            .font_family(FONT_UI)
            .cursor(CursorStyle::IBeam)
            .track_focus(&self.focus_handle)
            .on_mouse_down(
                gpui::MouseButton::Left,
                cx.listener(|this, _event, window, cx| {
                    this.selected_all = false;
                    window.focus(&this.focus_handle, cx);
                    cx.notify();
                }),
            )
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                match event.keystroke.key.as_str() {
                    "backspace" => this.delete_backward(window, cx),
                    "escape" => {
                        if this.selected_all {
                            this.selected_all = false;
                            cx.notify();
                        }
                    }
                    _ => {}
                }
            }))
            .child(icon(leading_icon, 16.0, theme.text_secondary))
            .child(text_row)
            .child(input_area);

        if let Some(hint) = hint {
            container = container.child(
                div()
                    .flex_shrink_0()
                    .font_family(FONT_MONO)
                    .text_size(px(11.0))
                    .text_color(theme.text_disabled)
                    .child(hint),
            );
        }

        container
    }
}

fn byte_index_from_utf16(text: &str, utf16_index: usize) -> usize {
    let mut utf16_count = 0;
    for (byte_index, ch) in text.char_indices() {
        if utf16_count >= utf16_index {
            return byte_index;
        }
        utf16_count += ch.len_utf16();
    }
    text.len()
}

fn utf16_len(text: &str) -> usize {
    text.encode_utf16().count()
}
