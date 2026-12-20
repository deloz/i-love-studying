//! Compact borderless metric cell rendered inside the learner overview grid.

use gpui::{AnyElement, FontWeight, div, prelude::*, px, rgb};

use crate::theme::{COLOR_ACCENT_TEXT, COLOR_MUTED, COLOR_TEXT_BRIGHT};

pub(crate) fn metric_tile(label: &'static str, value: String, emphasized: bool) -> AnyElement {
    div()
        .flex()
        .flex_col()
        .gap_0p5()
        .flex_1()
        .min_w(px(0.0))
        .px_2p5()
        .py_1p5()
        .child(
            div()
                .text_size(px(11.0))
                .text_color(rgb(COLOR_MUTED))
                .truncate()
                .child(label),
        )
        .child(
            div()
                .text_size(px(15.0))
                .font_weight(FontWeight::BOLD)
                .text_color(rgb(if emphasized {
                    COLOR_ACCENT_TEXT
                } else {
                    COLOR_TEXT_BRIGHT
                }))
                .truncate()
                .child(value),
        )
        .into_any_element()
}
