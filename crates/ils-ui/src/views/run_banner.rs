//! Automation status banner with start/pause controls and live video progress.

use gpui::{AnyElement, Context, FontWeight, div, prelude::*, px, rgb};
use ils_domain::catalog_view::format_video_progress;
use ils_domain::model::{LoginState, RunStatus};
use ils_domain::progress::percent_to_ratio_f32;
use rust_decimal::Decimal;

use crate::app_view::RootView;
use crate::components::{
    BadgeTone, ButtonSize, ButtonVariant, action_button, progress_bar, status_badge,
};
use crate::theme::{
    COLOR_ACCENT, COLOR_BORDER, COLOR_BORDER_ACTIVE, COLOR_CARD, COLOR_GREEN, COLOR_MUTED,
    COLOR_SUBTLE_TEXT, COLOR_TEXT, COLOR_TEXT_BRIGHT, format_hm_of_day,
};

pub(crate) fn render_run_banner(view: &RootView, cx: &mut Context<'_, RootView>) -> AnyElement {
    let state = view.state();
    let run = &state.run;
    let status = run.status();
    let (status_glyph, status_label, status_tone) = match status {
        RunStatus::Idle => ("○", "未开始", BadgeTone::Neutral),
        RunStatus::Running => ("▶", "运行中", BadgeTone::Success),
        RunStatus::Paused if run.message.starts_with("复习观看：") => {
            ("▶", "复习观看", BadgeTone::Accent)
        }
        RunStatus::Paused => ("⏸", "已暂停", BadgeTone::Warning),
        RunStatus::Completed if run.watching_new_courses => ("◎", "巡检待命", BadgeTone::Accent),
        RunStatus::Completed => ("✓", "已完成", BadgeTone::Accent),
    };
    let is_running = status == RunStatus::Running;
    let can_start = state.login == LoginState::LoggedIn && !is_running && !state.syncing;
    let can_pause = is_running || run.watching_new_courses;

    let secondary_meta = if status == RunStatus::Completed && run.watching_new_courses {
        run.next_course_check_at.map_or_else(
            || "自动巡检中".to_string(),
            |ms| format!("下次巡检 {}", format_hm_of_day(ms)),
        )
    } else if run.completed_count > 0 {
        format!("已切 {} 个", run.completed_count)
    } else {
        String::new()
    };

    let raw_message = if run.message.is_empty() {
        if state.login == LoginState::NeedConfig {
            "完成企业参数配置并扫码登录后可启动自动轮换。".to_string()
        } else if state.login == LoginState::LoggedIn {
            if run.watching_new_courses {
                "已开启自动巡检，检测到可学课程将自动开播。".to_string()
            } else {
                "点击「启动」自动播放未完成课件，学完自动切换下一个。".to_string()
            }
        } else {
            "扫码登录后可启动自动轮换。".to_string()
        }
    } else {
        run.message.to_string()
    };
    let running_courseware = if !run.course_title.is_empty() && !run.courseware_title.is_empty() {
        format!("{} · {}", run.course_title, run.courseware_title)
    } else {
        String::new()
    };
    let message = if !running_courseware.is_empty() && raw_message == running_courseware {
        String::new()
    } else {
        raw_message
    };

    let percent_value = run.percent.or_else(|| {
        (run.video_duration > Decimal::ONE).then(|| {
            (run.video_time * Decimal::ONE_HUNDRED / run.video_duration)
                .clamp(Decimal::ZERO, Decimal::ONE_HUNDRED)
        })
    });
    let progress_text = format_video_progress(run);
    let bar_ratio = percent_to_ratio_f32(percent_value.unwrap_or(Decimal::ZERO));

    let mut content = div()
        .flex_1()
        .min_w(px(0.0))
        .p_3()
        .flex()
        .flex_col()
        .gap_2()
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .gap_2()
                .w_full()
                .min_w(px(0.0))
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap_2()
                        .flex_1()
                        .min_w(px(0.0))
                        .child(status_badge(Some(status_glyph), status_label, status_tone))
                        .when(!secondary_meta.is_empty(), |el| {
                            el.child(
                                div()
                                    .min_w(px(0.0))
                                    .truncate()
                                    .text_size(px(11.0))
                                    .text_color(rgb(COLOR_MUTED))
                                    .child(secondary_meta),
                            )
                        }),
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
                                "run-start",
                                if state.syncing && !is_running {
                                    "同步中"
                                } else {
                                    "启动"
                                },
                                ButtonVariant::Success,
                                ButtonSize::Sm,
                                can_start,
                            )
                            .on_click(cx.listener(
                                move |this, _, _, cx| {
                                    if can_start {
                                        this.start_run();
                                        cx.notify();
                                    }
                                },
                            )),
                        )
                        .child(
                            action_button(
                                "run-pause",
                                "暂停",
                                ButtonVariant::Warning,
                                ButtonSize::Sm,
                                can_pause,
                            )
                            .on_click(cx.listener(
                                move |this, _, _, cx| {
                                    if can_pause {
                                        this.pause_run();
                                        cx.notify();
                                    }
                                },
                            )),
                        ),
                ),
        )
        .when(!message.is_empty(), |el| {
            el.child(
                div()
                    .text_size(px(12.0))
                    .text_color(rgb(COLOR_SUBTLE_TEXT))
                    .child(message),
            )
        });

    if !running_courseware.is_empty() {
        content = content.child(
            div()
                .w_full()
                .min_w(px(0.0))
                .text_size(px(12.5))
                .font_weight(FontWeight::BOLD)
                .text_color(rgb(COLOR_TEXT_BRIGHT))
                .truncate()
                .child(running_courseware),
        );
    }

    if !run.route_key.is_empty() {
        content = content
            .child(progress_bar(
                bar_ratio,
                6.0,
                if is_running {
                    COLOR_GREEN
                } else {
                    COLOR_ACCENT
                },
            ))
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .gap_2()
                    .w_full()
                    .min_w(px(0.0))
                    .child(
                        div()
                            .flex_none()
                            .text_size(px(11.5))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(rgb(COLOR_TEXT))
                            .child(progress_text),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap_1p5()
                            .flex_none()
                            .when(run.idle_check, |el| {
                                el.child(status_badge(Some("✓"), "已在屏确认", BadgeTone::Accent))
                            })
                            .when(run.manual_paused, |el| {
                                el.child(status_badge(Some("⏸"), "手动暂停", BadgeTone::Warning))
                            }),
                    ),
            );
    }

    div()
        .w_full()
        .min_w(px(0.0))
        .rounded_xl()
        .bg(rgb(COLOR_CARD))
        .border_1()
        .border_color(rgb(if is_running {
            COLOR_BORDER_ACTIVE
        } else {
            COLOR_BORDER
        }))
        .overflow_hidden()
        .flex()
        .flex_row()
        .when(is_running, |el| {
            el.child(div().flex_none().w(px(3.0)).bg(rgb(COLOR_GREEN)))
        })
        .child(content)
        .into_any_element()
}
