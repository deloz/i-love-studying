//! Collapsible runtime log drawer with inline clear action and aligned columns.

use gpui::{AnyElement, Context, FontWeight, div, prelude::*, px, rgb};
use ils_domain::model::{LogLevel, UiSnapshot};
use ils_domain::urls::{format_appid_for_log, mask_secret, redact_url_for_log};

use crate::app_view::RootView;
use crate::components::{ButtonSize, ButtonVariant, action_button};
use crate::theme::{
    COLOR_AMBER_HOVER, COLOR_AMBER_SOFT, COLOR_BORDER, COLOR_CARD, COLOR_DIM, COLOR_MUTED,
    COLOR_RED, COLOR_RED_SOFT, COLOR_ROOT, COLOR_SURFACE_INSET, COLOR_TEXT, format_clock_of_day,
    shared_str,
};

/// Build a redacted plain-text diagnostic report suitable for clipboard export.
#[must_use]
pub(crate) fn format_diagnostic_logs(snapshot: &UiSnapshot, log_dir_hint: &str) -> String {
    let mut lines = Vec::with_capacity(snapshot.logs.len().saturating_add(7));
    lines.push(format!(
        "我爱学习 诊断日志 v{} ({}/{})",
        env!("CARGO_PKG_VERSION"),
        std::env::consts::OS,
        std::env::consts::ARCH
    ));
    lines.push(format!(
        "登录状态: {} ({})",
        snapshot.login.label(),
        snapshot.login.as_str()
    ));
    let page_url = if snapshot.page_url.trim().is_empty() {
        "-".to_string()
    } else {
        redact_url_for_log(&snapshot.page_url)
    };
    let page_title = if snapshot.page_title.trim().is_empty() {
        "-"
    } else {
        snapshot.page_title.as_ref()
    };
    lines.push(format!("当前页面: {page_url} ({page_title})"));
    lines.push(format!(
        "配置摘要: corpid={}, appid={}, courseAppid={}",
        mask_secret(&snapshot.config.corpid),
        format_appid_for_log(&snapshot.config.appid),
        format_appid_for_log(&snapshot.config.course_appid)
    ));
    lines.push(format!("日志目录: {log_dir_hint}"));
    lines.push(format!("--- 日志条目 ({}) ---", snapshot.logs.len()));
    for entry in snapshot.logs.iter() {
        let level = match entry.level {
            LogLevel::Info => "INFO",
            LogLevel::Warn => "WARN",
            LogLevel::Error => "ERROR",
        };
        lines.push(format!(
            "{} [{level}] [{}] {}",
            format_clock_of_day(entry.at),
            entry.source,
            entry.message
        ));
    }
    lines.join("\n")
}

pub(crate) fn render_logs(view: &RootView, cx: &mut Context<'_, RootView>) -> AnyElement {
    let state = view.state();
    let count = state.logs.len();
    let expanded = view.logs_expanded();
    let copied = view.logs_copied();
    let log_dir_hint = view.log_dir_hint().clone();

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
                    "logs-copy",
                    if copied { "已复制" } else { "复制" },
                    ButtonVariant::Ghost,
                    ButtonSize::Sm,
                    true,
                )
                .on_click(cx.listener(|this, _, _, cx| {
                    this.copy_diagnostic_logs(cx);
                })),
            )
            .child(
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
        panel = panel.child(log_body).child(
            div()
                .w_full()
                .min_w(px(0.0))
                .px_3()
                .py_1()
                .border_t_1()
                .border_color(rgb(COLOR_BORDER))
                .truncate()
                .text_size(px(10.5))
                .text_color(rgb(COLOR_DIM))
                .child(format!("日志目录：{log_dir_hint}")),
        );
    }

    panel.into_any_element()
}

#[cfg(test)]
mod tests;
