//! Reusable rounded progress track and fill bar.

use gpui::{AnyElement, div, prelude::*, px, relative, rgb};

use crate::theme::COLOR_BORDER;

pub(crate) fn progress_bar(ratio: f32, height: f32, fill_color: u32) -> AnyElement {
    div()
        .w_full()
        .min_w(px(0.0))
        .h(px(height))
        .rounded_full()
        .bg(rgb(COLOR_BORDER))
        .overflow_hidden()
        .child(
            div()
                .h_full()
                .w(relative(ratio.clamp(0.0, 1.0)))
                .rounded_full()
                .bg(rgb(fill_color)),
        )
        .into_any_element()
}
