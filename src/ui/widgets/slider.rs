//! 滑杆控件。
//!
//! 通过画布绘制轨道、填充与滑块，点击轨道即可改变数值（真实交互）。

use std::cell::Cell;
use std::rc::Rc;

use gpui::prelude::*;
use gpui::{
    canvas, div, fill, point, px, size, App, Bounds, Div, InteractiveElement, Pixels, Stateful,
    Window,
};

use crate::core::theme::Theme;

/// 滑杆高度。
const TRACK_HEIGHT: f32 = 20.0;

/// 构建一个滑杆。
///
/// `fraction` 为 0..=1 的当前比例，`width` 为轨道宽度。
/// 点击后回调实际比例，由调用方决定如何写入状态。
pub fn slider(
    id: impl Into<gpui::ElementId>,
    theme: &Theme,
    fraction: f32,
    width: f32,
    on_change: impl Fn(f32, &mut Window, &mut App) + 'static,
) -> Stateful<Div> {
    let fraction = fraction.clamp(0.0, 1.0);
    let bounds_cell: Rc<Cell<Option<Bounds<Pixels>>>> = Rc::new(Cell::new(None));

    let paint_theme = theme.clone();
    let measure = bounds_cell.clone();
    let track = canvas(
        move |bounds, _window, _cx| {
            measure.set(Some(bounds));
            bounds
        },
        move |bounds, _state, window, _cx| {
            let center_y = bounds.center().y;
            let track_bounds = Bounds::new(
                point(bounds.left(), center_y - px(1.0)),
                size(bounds.size.width, px(2.0)),
            );
            window.paint_quad(fill(track_bounds, paint_theme.border).corner_radii(px(1.0)));

            let filled_width = bounds.size.width * fraction;
            if filled_width > px(0.0) {
                let filled = Bounds::new(
                    point(bounds.left(), center_y - px(1.0)),
                    size(filled_width, px(2.0)),
                );
                window.paint_quad(fill(filled, paint_theme.accent).corner_radii(px(1.0)));
            }

            let knob_center = bounds.left() + filled_width;
            let knob_radius = px(6.0);
            let knob = Bounds::new(
                point(knob_center - knob_radius, center_y - knob_radius),
                size(knob_radius * 2.0, knob_radius * 2.0),
            );
            window.paint_quad(
                fill(knob, paint_theme.text_primary)
                    .corner_radii(knob_radius)
                    .border_widths(px(2.0))
                    .border_color(paint_theme.accent),
            );
        },
    )
    .w_full()
    .h(px(TRACK_HEIGHT));

    let click_cell = bounds_cell.clone();
    div()
        .id(id.into())
        .flex()
        .items_center()
        .w(px(width))
        .h(px(TRACK_HEIGHT))
        .flex_shrink_0()
        .cursor_pointer()
        .child(track)
        .on_mouse_down(gpui::MouseButton::Left, move |event, window, cx| {
            if let Some(bounds) = click_cell.get() {
                let width = f32::from(bounds.size.width).max(1.0);
                let offset = f32::from(event.position.x - bounds.left());
                let value = (offset / width).clamp(0.0, 1.0);
                on_change(value, window, cx);
            }
        })
}
