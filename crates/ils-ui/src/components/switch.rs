//! Capsule toggle switch pairing thumb position, track color, and explicit state text.

use gpui::{Div, FontWeight, Stateful, div, prelude::*, px, rgb};

use crate::theme::{
    COLOR_BORDER_CONTROL, COLOR_CARD_HOVER, COLOR_GREEN, COLOR_GREEN_HOVER, COLOR_MUTED,
    COLOR_TEXT_BRIGHT,
};

pub(crate) fn toggle_switch(id: &'static str, enabled: bool) -> Stateful<Div> {
    let track = div()
        .w(px(34.0))
        .h(px(18.0))
        .rounded_full()
        .p(px(2.0))
        .flex()
        .flex_row()
        .items_center()
        .when(enabled, |el| el.justify_end().bg(rgb(COLOR_GREEN)))
        .when(!enabled, |el| {
            el.justify_start().bg(rgb(COLOR_BORDER_CONTROL))
        })
        .child(
            div()
                .w(px(14.0))
                .h(px(14.0))
                .rounded_full()
                .bg(rgb(COLOR_TEXT_BRIGHT)),
        );

    div()
        .id(id)
        .flex_none()
        .flex()
        .flex_row()
        .items_center()
        .gap_2()
        .px_1p5()
        .py_1()
        .rounded_md()
        .cursor_pointer()
        .hover(|style| style.bg(rgb(COLOR_CARD_HOVER)))
        .active(|style| style.opacity(0.8))
        .child(track)
        .child(
            div()
                .text_size(px(11.5))
                .font_weight(FontWeight::MEDIUM)
                .text_color(rgb(if enabled {
                    COLOR_GREEN_HOVER
                } else {
                    COLOR_MUTED
                }))
                .child(if enabled { "已开启" } else { "已关闭" }),
        )
}
