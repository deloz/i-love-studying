//! Compact collapsible learner profile and aggregate credit/duration overview card.

use gpui::{AnyElement, Context, FontWeight, SharedString, div, prelude::*, px, rgb};
use ils_domain::progress::{format_credit, format_total_hours};
use rust_decimal::Decimal;

use crate::app_view::RootView;
use crate::components::metric_tile;
use crate::theme::{
    COLOR_BORDER, COLOR_CARD, COLOR_CARD_HOVER, COLOR_DIM, COLOR_MUTED, COLOR_SUBTLE_TEXT,
    COLOR_SURFACE_INSET, COLOR_TEXT_BRIGHT, format_clock_of_day, shared_str,
};

pub(crate) fn render_overview(view: &RootView, cx: &mut Context<'_, RootView>) -> AnyElement {
    let state = view.state();
    let collapsed = view.overview_collapsed();
    let (name, department): (SharedString, SharedString) = match &state.profile {
        Some(profile) => (
            shared_str(&profile.display_name),
            shared_str(&profile.department),
        ),
        None => (
            SharedString::from("--"),
            SharedString::from("登录后自动同步个人学习数据"),
        ),
    };
    let sync_text = if state.syncing {
        "同步中…".to_string()
    } else if let Some(ms) = state.synced_at {
        format!("同步于 {}", format_clock_of_day(ms))
    } else {
        "尚未同步".to_string()
    };

    let header = div()
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .gap_2()
        .w_full()
        .min_w(px(0.0))
        .px_3()
        .py_2()
        .child(
            div()
                .flex()
                .flex_row()
                .items_baseline()
                .gap_1p5()
                .flex_1()
                .min_w(px(0.0))
                .child(
                    div()
                        .flex_none()
                        .text_size(px(13.0))
                        .font_weight(FontWeight::BOLD)
                        .text_color(rgb(COLOR_TEXT_BRIGHT))
                        .child(name),
                )
                .child(
                    div()
                        .min_w(px(0.0))
                        .truncate()
                        .text_size(px(11.0))
                        .text_color(rgb(COLOR_MUTED))
                        .child(department),
                ),
        )
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap_2()
                .flex_none()
                .child(
                    div()
                        .text_size(px(11.0))
                        .text_color(rgb(COLOR_DIM))
                        .child(sync_text),
                )
                .child(
                    div()
                        .id("overview-toggle")
                        .px_1p5()
                        .py_0p5()
                        .rounded_md()
                        .text_size(px(11.0))
                        .text_color(rgb(COLOR_MUTED))
                        .cursor_pointer()
                        .hover(|style| {
                            style
                                .bg(rgb(COLOR_CARD_HOVER))
                                .text_color(rgb(COLOR_TEXT_BRIGHT))
                        })
                        .active(|style| style.opacity(0.8))
                        .child(if collapsed {
                            "展开 ▾"
                        } else {
                            "收起 ▴"
                        })
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.toggle_overview();
                            cx.notify();
                        })),
                ),
        );

    let body = if collapsed {
        div()
            .w_full()
            .min_w(px(0.0))
            .px_3()
            .py_1p5()
            .bg(rgb(COLOR_SURFACE_INSET))
            .border_t_1()
            .border_color(rgb(COLOR_BORDER))
            .text_size(px(11.5))
            .text_color(rgb(COLOR_SUBTLE_TEXT))
            .truncate()
            .child(format!(
                "得分 {} · 可学 {} 门 · 今日 {} · 已完成 {}/{}",
                format_credit(state.total_credit),
                state.learnable_count,
                format_total_hours(state.today_duration_sec),
                state.completed_courses,
                state.catalog_course_count
            ))
            .into_any_element()
    } else {
        div()
            .w_full()
            .min_w(px(0.0))
            .bg(rgb(COLOR_SURFACE_INSET))
            .border_t_1()
            .border_color(rgb(COLOR_BORDER))
            .flex()
            .flex_col()
            .child(metric_row(
                metric_tile("个人总得分", format_credit(state.total_credit), false),
                metric_tile(
                    "还可学习",
                    format_credit(state.remaining_credit),
                    state.remaining_credit > Decimal::ZERO,
                ),
                metric_tile(
                    "可学课程",
                    format!("{} 门", state.learnable_count),
                    state.learnable_count > 0,
                ),
            ))
            .child(
                div()
                    .w_full()
                    .border_t_1()
                    .border_color(rgb(COLOR_BORDER))
                    .child(metric_row(
                        metric_tile(
                            "总学时",
                            format_total_hours(state.total_duration_sec),
                            false,
                        ),
                        metric_tile(
                            "今日学时",
                            format_total_hours(state.today_duration_sec),
                            false,
                        ),
                        metric_tile(
                            "已完成课程",
                            format!(
                                "{} / {}",
                                state.completed_courses, state.catalog_course_count
                            ),
                            false,
                        ),
                    )),
            )
            .into_any_element()
    };

    div()
        .w_full()
        .min_w(px(0.0))
        .rounded_xl()
        .bg(rgb(COLOR_CARD))
        .border_1()
        .border_color(rgb(COLOR_BORDER))
        .overflow_hidden()
        .flex()
        .flex_col()
        .child(header)
        .child(body)
        .into_any_element()
}

fn metric_row(first: AnyElement, second: AnyElement, third: AnyElement) -> AnyElement {
    div()
        .flex()
        .flex_row()
        .items_stretch()
        .w_full()
        .min_w(px(0.0))
        .child(first)
        .child(div().flex_none().w(px(1.0)).bg(rgb(COLOR_BORDER)))
        .child(second)
        .child(div().flex_none().w(px(1.0)).bg(rgb(COLOR_BORDER)))
        .child(third)
        .into_any_element()
}
