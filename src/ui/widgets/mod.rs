//! 可复用控件与通用元素辅助。

pub mod button;
pub mod slider;
pub mod text_field;

use gpui::ElementId;

/// 由字符串前缀与可显示标识组装 `ElementId`。
///
/// GPUI 只对 `(&str, usize/u32/u64)` 提供转换，UUID 等标识需要先格式化为字符串。
pub fn element_id(prefix: &str, id: impl std::fmt::Display) -> ElementId {
    ElementId::Name(format!("{prefix}-{id}").into())
}
