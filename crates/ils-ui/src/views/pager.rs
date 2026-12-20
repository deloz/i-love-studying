//! Reusable pagination controls for course, chapter, courseware, and catalog lists.

use gpui::{AnyElement, Context, FontWeight, div, prelude::*, px, rgb};
use ils_domain::catalog_view::PageSlice;

use crate::app_view::{PageTarget, RootView};
use crate::components::{ButtonSize, ButtonVariant, action_button};
use crate::theme::{
    COLOR_BORDER, COLOR_CARD, COLOR_DIM, COLOR_MUTED, COLOR_TEXT, COLOR_TEXT_BRIGHT,
};

pub(crate) fn render_pager(
    slice: PageSlice,
    id: &'static str,
    target: PageTarget,
    cx: &mut Context<'_, RootView>,
) -> AnyElement {
    if slice.total == 0 {
        return div().into_any_element();
    }
    if slice.total_pages <= 1 {
        return div()
            .w_full()
            .min_w(px(0.0))
            .py_1()
            .flex()
            .justify_center()
            .text_size(px(11.0))
            .text_color(rgb(COLOR_DIM))
            .child(format!("共 {} 条", slice.total))
            .into_any_element();
    }

    let can_prev = slice.has_prev();
    let can_next = slice.has_next();
    div()
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .w_full()
        .min_w(px(0.0))
        .gap_2()
        .pt_1()
        .child(
            div()
                .text_size(px(11.0))
                .text_color(rgb(COLOR_MUTED))
                .child(format!(
                    "第 {}–{} 条 · 共 {} 条",
                    slice.start + 1,
                    slice.end,
                    slice.total
                )),
        )
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap_1p5()
                .flex_none()
                .child(
                    action_button(
                        format!("{id}-prev"),
                        "‹ 上一页",
                        ButtonVariant::Secondary,
                        ButtonSize::Sm,
                        can_prev,
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if this.page_prev(target) {
                            cx.notify();
                        }
                    })),
                )
                .child(
                    div()
                        .px_1()
                        .text_size(px(11.5))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgb(COLOR_TEXT))
                        .child(format!("{} / {}", slice.page_number, slice.total_pages)),
                )
                .child(
                    action_button(
                        format!("{id}-next"),
                        "下一页 ›",
                        ButtonVariant::Secondary,
                        ButtonSize::Sm,
                        can_next,
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if this.page_next(target, slice.total_pages) {
                            cx.notify();
                        }
                    })),
                ),
        )
        .into_any_element()
}

pub(crate) fn empty_list_card(title: &'static str, message: &'static str) -> AnyElement {
    div()
        .w_full()
        .min_w(px(0.0))
        .p_4()
        .rounded_xl()
        .bg(rgb(COLOR_CARD))
        .border_1()
        .border_color(rgb(COLOR_BORDER))
        .flex()
        .flex_col()
        .gap_1p5()
        .child(
            div()
                .text_size(px(13.0))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(rgb(COLOR_TEXT_BRIGHT))
                .child(title),
        )
        .child(
            div()
                .text_size(px(12.0))
                .text_color(rgb(COLOR_MUTED))
                .child(message),
        )
        .into_any_element()
}
