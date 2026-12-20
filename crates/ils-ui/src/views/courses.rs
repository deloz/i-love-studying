//! Filterable, sortable, paginated enrolled courses view backed by memoized indices.

use gpui::{AnyElement, Context, FontWeight, div, prelude::*, px, rgb};
use ils_domain::catalog_view::{
    COURSE_PAGE_SIZE, CourseFilter, CourseSort, clamp_page, status_label,
};
use ils_domain::model::{CourseStatus, LoginState, RunStatus};
use ils_domain::progress::{format_credit, percent_to_ratio_f32, round_integer};
use rust_decimal::Decimal;

use crate::app_view::{PageTarget, RootView};
use crate::components::{
    BadgeTone, ButtonSize, ButtonVariant, action_button, progress_bar, status_badge,
};
use crate::theme::{
    COLOR_ACCENT, COLOR_ACCENT_SOFT, COLOR_ACCENT_TEXT, COLOR_BORDER, COLOR_BORDER_ACTIVE,
    COLOR_CARD, COLOR_CARD_ACTIVE, COLOR_CARD_HOVER, COLOR_DIM, COLOR_GREEN, COLOR_MUTED,
    COLOR_SUBTLE_TEXT, COLOR_SURFACE_INSET, COLOR_TEXT, COLOR_TEXT_BRIGHT, shared_str,
};
use crate::views::pager::{empty_list_card, render_pager};

pub(crate) fn render_courses(view: &mut RootView, cx: &mut Context<'_, RootView>) -> AnyElement {
    let filter = view.course_filter();
    let sort = view.course_sort();
    let indices_len = view.filtered_course_indices().len();
    let mut page = view.course_page();
    let page_slice = clamp_page(&mut page, COURSE_PAGE_SIZE, indices_len);

    let mut section = div()
        .flex()
        .flex_col()
        .gap_2()
        .w_full()
        .min_w(px(0.0))
        .child(render_filter_bar(filter, sort, indices_len, cx));

    let state = view.state();
    if indices_len == 0 {
        section = section.child(empty_list_card(
            "课程列表",
            if state.login == LoginState::LoggedIn {
                "暂无符合条件的课程，可切换筛选条件或点击右上角「刷新」同步。"
            } else {
                "登录成功后会自动同步课程进度。"
            },
        ));
        return section.into_any_element();
    }

    let page_indices: Vec<usize> = view
        .filtered_course_indices()
        .get(page_slice.start..page_slice.end)
        .unwrap_or(&[])
        .to_vec();

    let state = view.state();
    let running_title = if state.run.status() == RunStatus::Running {
        state.run.course_title.as_ref()
    } else {
        ""
    };

    let cards = page_indices.into_iter().filter_map(|idx| {
        let course = state.courses.get(idx)?;
        let is_current = !running_title.is_empty() && running_title == course.name.as_ref();
        let (badge_glyph, badge_tone) = match course.status {
            CourseStatus::Completed => ("✓", BadgeTone::Success),
            CourseStatus::InProgress => ("●", BadgeTone::Accent),
            CourseStatus::NotStarted => ("○", BadgeTone::Neutral),
        };
        let percent = course
            .progress_percent
            .clamp(Decimal::ZERO, Decimal::ONE_HUNDRED);
        let bar_ratio = percent_to_ratio_f32(percent);
        let bar_color = if course.status == CourseStatus::Completed {
            COLOR_GREEN
        } else {
            COLOR_ACCENT
        };
        let study_plan_id = course.study_plan_id;
        let location_line = if !course.current_chapter_title.is_empty()
            || !course.current_courseware_title.is_empty()
        {
            Some(format!(
                "{} / {}",
                course.current_chapter_title, course.current_courseware_title
            ))
        } else {
            None
        };

        let card = div()
            .w_full()
            .min_w(px(0.0))
            .overflow_hidden()
            .p_3()
            .rounded_xl()
            .bg(rgb(if is_current {
                COLOR_CARD_ACTIVE
            } else {
                COLOR_CARD
            }))
            .border_1()
            .border_color(rgb(if is_current {
                COLOR_BORDER_ACTIVE
            } else {
                COLOR_BORDER
            }))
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
                            .flex_1()
                            .min_w(px(0.0))
                            .truncate()
                            .text_size(px(13.0))
                            .font_weight(FontWeight::BOLD)
                            .text_color(rgb(COLOR_TEXT_BRIGHT))
                            .child(shared_str(&course.name)),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap_1()
                            .flex_none()
                            .when(is_current, |el| {
                                el.child(status_badge(Some("▶"), "播放中", BadgeTone::Success))
                            })
                            .child(status_badge(
                                Some(badge_glyph),
                                status_label(course.status),
                                badge_tone,
                            )),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap_2p5()
                    .w_full()
                    .min_w(px(0.0))
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.0))
                            .child(progress_bar(bar_ratio, 6.0, bar_color)),
                    )
                    .child(
                        div()
                            .flex_none()
                            .text_size(px(11.5))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(rgb(COLOR_TEXT))
                            .child(format!("{}%", round_integer(percent))),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_0p5()
                    .w_full()
                    .min_w(px(0.0))
                    .when_some(location_line, |el, line| {
                        el.child(
                            div()
                                .w_full()
                                .min_w(px(0.0))
                                .truncate()
                                .text_size(px(11.5))
                                .text_color(rgb(COLOR_SUBTLE_TEXT))
                                .child(line),
                        )
                    })
                    .child(
                        div()
                            .w_full()
                            .min_w(px(0.0))
                            .truncate()
                            .text_size(px(11.0))
                            .text_color(rgb(COLOR_MUTED))
                            .child(format!(
                                "章节 {}/{} · 课件 {}/{} · 学分 {}/{}",
                                course.completed_chapters,
                                course.total_chapters,
                                course.completed_sections,
                                course.total_sections,
                                format_credit(course.earned_credit),
                                format_credit(course.max_credit)
                            )),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_end()
                    .gap_1p5()
                    .w_full()
                    .min_w(px(0.0))
                    .child(
                        action_button(
                            format!("open-chapters-{study_plan_id}"),
                            "章节",
                            ButtonVariant::Secondary,
                            ButtonSize::Sm,
                            true,
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.select_chapter_course(study_plan_id);
                            cx.notify();
                        })),
                    )
                    .child(
                        action_button(
                            format!("launch-{study_plan_id}"),
                            if course.status == CourseStatus::Completed {
                                "复习"
                            } else {
                                "继续学习"
                            },
                            ButtonVariant::SoftAccent,
                            ButtonSize::Sm,
                            true,
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.launch_course(study_plan_id, None);
                            cx.notify();
                        })),
                    ),
            );
        Some(card.into_any_element())
    });

    section =
        section
            .children(cards)
            .child(render_pager(page_slice, "course", PageTarget::Courses, cx));
    section.into_any_element()
}

fn render_filter_bar(
    filter: CourseFilter,
    sort: CourseSort,
    total_count: usize,
    cx: &mut Context<'_, RootView>,
) -> AnyElement {
    let sort_label = match sort {
        CourseSort::Default => "⇅ 默认",
        CourseSort::ProgressAsc => "↑ 进度升序",
        CourseSort::ProgressDesc => "↓ 进度降序",
        CourseSort::Name => "A-Z 名称",
    };

    let options = [
        ("filter-all", CourseFilter::All, "全部"),
        ("filter-in-progress", CourseFilter::InProgress, "学习中"),
        ("filter-completed", CourseFilter::Completed, "已完成"),
    ];

    let segmented = div()
        .flex()
        .flex_row()
        .items_center()
        .gap_0p5()
        .p_0p5()
        .rounded_lg()
        .bg(rgb(COLOR_SURFACE_INSET))
        .border_1()
        .border_color(rgb(COLOR_BORDER))
        .children(options.into_iter().map(|(id, target, label)| {
            let selected = filter == target;
            div()
                .id(id)
                .px_2()
                .py_1()
                .rounded_md()
                .bg(rgb(if selected {
                    COLOR_ACCENT_SOFT
                } else {
                    COLOR_SURFACE_INSET
                }))
                .text_size(px(11.5))
                .font_weight(if selected {
                    FontWeight::SEMIBOLD
                } else {
                    FontWeight::MEDIUM
                })
                .text_color(rgb(if selected {
                    COLOR_ACCENT_TEXT
                } else {
                    COLOR_MUTED
                }))
                .whitespace_nowrap()
                .cursor_pointer()
                .hover(|style| {
                    style.bg(rgb(if selected {
                        COLOR_ACCENT_SOFT
                    } else {
                        COLOR_CARD_HOVER
                    }))
                })
                .active(|style| style.opacity(0.8))
                .child(label)
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.set_course_filter(target);
                    cx.notify();
                }))
        }));

    div()
        .w_full()
        .min_w(px(0.0))
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .gap_2()
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap_2()
                .min_w(px(0.0))
                .child(segmented)
                .child(
                    div()
                        .flex_none()
                        .text_size(px(11.0))
                        .text_color(rgb(COLOR_DIM))
                        .whitespace_nowrap()
                        .child(format!("{total_count} 门")),
                ),
        )
        .child(
            action_button(
                "course-sort",
                sort_label,
                ButtonVariant::Ghost,
                ButtonSize::Sm,
                true,
            )
            .on_click(cx.listener(|this, _, _, cx| {
                this.cycle_course_sort();
                cx.notify();
            })),
        )
        .into_any_element()
}
