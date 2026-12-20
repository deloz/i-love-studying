//! Collapsible runtime log drawer with inline clear action and aligned columns.

use gpui::{AnyElement, Context, FontWeight, div, prelude::*, px, rgb};
use ils_domain::model::LogLevel;

use crate::app_view::RootView;
use crate::components::{ButtonSize, ButtonVariant, action_button};
use crate::theme::{
    COLOR_AMBER_HOVER, COLOR_AMBER_SOFT, COLOR_BORDER, COLOR_CARD, COLOR_DIM, COLOR_MUTED,
    COLOR_RED, COLOR_RED_SOFT, COLOR_ROOT, COLOR_SURFACE_INSET, COLOR_TEXT, format_clock_of_day,
    shared_str,
};

pub(crate) fn render_logs(view: &RootView, cx: &mut Context<'_, RootView>) -> AnyElement {
    let state = view.state();
    let count = state.logs.len();
    let expanded = view.logs_expanded();

    let header = div()
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .gap_2()
        .w_full()
        .min_w(px(0.0))
        .px_3()
        .py_1p5()
        .child(
            div()
                .id("logs-toggle")
                .flex_1()
                .min_w(px(0.0))
                .min_h(px(26.0))
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .gap_2()
                .px_1()
                .rounded_md()
                .cursor_pointer()
                .hover(|style| style.bg(rgb(COLOR_CARD)))
                .active(|style| style.opacity(0.85))
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap_2()
                        .child(
                            div()
                                .text_size(px(12.0))
                                .font_weight(FontWeight::BOLD)
                                .text_color(rgb(COLOR_TEXT))
                                .child("运行日志"),
                        )
                        .child(
                            div()
                                .px_1p5()
                                .py_0p5()
                                .rounded_full()
                                .bg(rgb(COLOR_CARD))
                                .text_size(px(11.0))
                                .text_color(rgb(COLOR_MUTED))
                                .child(format!("{count}")),
                        ),
                )
                .child(
                    div()
                        .text_size(px(11.0))
                        .text_color(rgb(COLOR_DIM))
                        .child(if expanded { "▾ 收起" } else { "▸ 展开" }),
                )
                .on_click(cx.listener(|this, _, _, cx| {
                    this.toggle_logs();
                    cx.notify();
                })),
        )
        .when(expanded, |el| {
            el.child(
                action_button(
                    "logs-clear",
                    "清空",
                    ButtonVariant::Ghost,
                    ButtonSize::Sm,
                    count > 0,
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    if count > 0 {
                        this.clear_logs();
                        cx.notify();
                    }
                })),
            )
        });

    let mut panel = div()
        .flex()
        .flex_col()
        .flex_none()
        .w_full()
        .border_t_1()
        .border_color(rgb(COLOR_BORDER))
        .bg(rgb(COLOR_ROOT))
        .child(header);

    if expanded {
        let log_body = if count == 0 {
            div()
                .h(px(120.0))
                .w_full()
                .border_t_1()
                .border_color(rgb(COLOR_BORDER))
                .flex()
                .items_center()
                .justify_center()
                .text_size(px(12.0))
                .text_color(rgb(COLOR_DIM))
                .child("暂无运行日志")
                .into_any_element()
        } else {
            let log_lines = state.logs.iter().map(|entry| {
                let (tag_color, tag_surface, msg_color) = match entry.level {
                    LogLevel::Warn => (COLOR_AMBER_HOVER, COLOR_AMBER_SOFT, COLOR_AMBER_HOVER),
                    LogLevel::Error => (COLOR_RED, COLOR_RED_SOFT, COLOR_RED),
                    LogLevel::Info => (COLOR_MUTED, COLOR_SURFACE_INSET, COLOR_MUTED),
                };
                div()
                    .flex()
                    .flex_row()
                    .items_start()
                    .gap_2()
                    .w_full()
                    .px_2()
                    .py_1()
                    .rounded_sm()
                    .hover(|style| style.bg(rgb(COLOR_CARD)))
                    .child(
                        div()
                            .w(px(54.0))
                            .flex_none()
                            .text_size(px(11.0))
                            .text_color(rgb(COLOR_DIM))
                            .child(format_clock_of_day(entry.at)),
                    )
                    .child(
                        div()
                            .w(px(38.0))
                            .flex_none()
                            .flex()
                            .justify_center()
                            .py_0p5()
                            .rounded_sm()
                            .bg(rgb(tag_surface))
                            .text_size(px(10.0))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(rgb(tag_color))
                            .child(entry.level.as_str()),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.0))
                            .text_size(px(11.5))
                            .text_color(rgb(msg_color))
                            .child(shared_str(&entry.message)),
                    )
                    .into_any_element()
            });
            div()
                .id("logs-scroll")
                .h(px(210.0))
                .w_full()
                .border_t_1()
                .border_color(rgb(COLOR_BORDER))
                .overflow_x_hidden()
                .overflow_y_scroll()
                .track_scroll(view.log_scroll())
                .px_1()
                .py_1()
                .flex()
                .flex_col()
                .gap_0p5()
                .children(log_lines)
                .into_any_element()
        };
        panel = panel.child(log_body);
    }

    panel.into_any_element()
}
