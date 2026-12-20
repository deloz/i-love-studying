//! Chapter and expandable courseware progress view with unified course context card.

use gpui::{AnyElement, Context, FontWeight, div, prelude::*, px, rgb};
use ils_domain::catalog_view::{
    CHAPTER_PAGE_SIZE, COURSE_PAGE_SIZE, COURSEWARE_PAGE_SIZE, PageSlice, clamp_page,
    courseware_kind_label, flatten_chapter_coursewares,
};
use ils_domain::model::{CourseProgressItem, CourseStatus, LoginState};
use ils_domain::progress::{format_credit, percent_to_ratio_f32, round_integer};
use rust_decimal::Decimal;

use crate::app_view::{ListTab, PageTarget, RootView};
use crate::components::{
    BadgeTone, ButtonSize, ButtonVariant, action_button, progress_bar, status_badge,
};
use crate::theme::{
    COLOR_ACCENT, COLOR_AMBER, COLOR_AMBER_HOVER, COLOR_AMBER_SOFT, COLOR_BORDER,
    COLOR_BORDER_ACTIVE, COLOR_CARD, COLOR_CARD_ACTIVE, COLOR_CARD_HOVER, COLOR_DIM, COLOR_GREEN,
    COLOR_MUTED, COLOR_SURFACE_INSET, COLOR_TEXT, COLOR_TEXT_BRIGHT, format_clock, shared_str,
};
use crate::views::pager::{empty_list_card, render_pager};

pub(crate) fn render_chapters_view(
    view: &mut RootView,
    cx: &mut Context<'_, RootView>,
) -> AnyElement {
    let state = view.state().clone();
    let Some(plan_id) = view.chapter_plan_id() else {
        return empty_list_card(
            "章节进度",
            if state.login == LoginState::LoggedIn {
                "暂无章节数据，点击右上角「刷新」重新同步。"
            } else {
                "登录成功后会自动同步课程章节。"
            },
        );
    };
    let Some(course) = state
        .courses
        .iter()
        .find(|course| course.study_plan_id == plan_id)
    else {
        return empty_list_card("章节进度", "未找到所选课程。");
    };

    let ordered_indices = view.filtered_course_indices().to_vec();
    let ordered_plan_ids: Vec<i64> = ordered_indices
        .iter()
        .filter_map(|&idx| state.courses.get(idx).map(|c| c.study_plan_id))
        .collect();
    let mut course_page = view.course_page();
    let course_slice = clamp_page(&mut course_page, COURSE_PAGE_SIZE, ordered_plan_ids.len());
    let active_index = ordered_plan_ids
        .iter()
        .position(|&id| id == plan_id)
        .unwrap_or(0);

    let context_card = render_course_context_card(
        course,
        plan_id,
        &ordered_plan_ids,
        active_index,
        course_slice,
        cx,
    );

    let mut section = div()
        .flex()
        .flex_col()
        .gap_2()
        .w_full()
        .min_w(px(0.0))
        .child(context_card);

    let chapters = &course.chapters;
    if chapters.is_empty() {
        section = section.child(empty_list_card(
            "章节列表",
            "该课程暂未获取到章节数据，点击右上角「刷新」重试。",
        ));
        return section.into_any_element();
    }

    let mut chapter_page = view.chapter_page();
    let chapter_slice = clamp_page(&mut chapter_page, CHAPTER_PAGE_SIZE, chapters.len());
    let expanded_id = view.expanded_chapter_id();
    let ware_page = view.chapterware_page();

    let chapter_cards = chapters
        .get(chapter_slice.start..chapter_slice.end)
        .unwrap_or(&[])
        .iter()
        .enumerate()
        .map(|(offset, chapter)| {
            let chapter_number = chapter_slice.start + offset + 1;
            let chapter_id = chapter.id;
            let expanded = expanded_id == Some(chapter_id);
            let chapter_percent = if chapter.total_count > 0 {
                (Decimal::from(chapter.completed_count) * Decimal::ONE_HUNDRED
                    / Decimal::from(chapter.total_count))
                .clamp(Decimal::ZERO, Decimal::ONE_HUNDRED)
            } else {
                Decimal::ZERO
            };
            let chapter_bar_ratio = percent_to_ratio_f32(chapter_percent);
            let (chapter_color, badge_glyph, badge_label, badge_tone) = if chapter.finished {
                (COLOR_GREEN, "✓", "已完成", BadgeTone::Success)
            } else {
                (COLOR_ACCENT, "●", "进行中", BadgeTone::Accent)
            };

            let mut card = div()
                .w_full()
                .min_w(px(0.0))
                .overflow_hidden()
                .rounded_xl()
                .bg(rgb(COLOR_CARD))
                .border_1()
                .border_color(rgb(if expanded {
                    COLOR_BORDER_ACTIVE
                } else {
                    COLOR_BORDER
                }))
                .flex()
                .flex_col()
                .child(
                    div()
                        .id(format!("chapter-toggle-{chapter_id}"))
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap_2()
                        .w_full()
                        .min_w(px(0.0))
                        .px_3()
                        .py_2p5()
                        .cursor_pointer()
                        .hover(|style| style.bg(rgb(COLOR_CARD_HOVER)))
                        .active(|style| style.opacity(0.85))
                        .child(
                            div()
                                .flex_none()
                                .w(px(24.0))
                                .h(px(24.0))
                                .rounded_md()
                                .bg(rgb(COLOR_SURFACE_INSET))
                                .border_1()
                                .border_color(rgb(COLOR_BORDER))
                                .flex()
                                .items_center()
                                .justify_center()
                                .text_size(px(11.0))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(rgb(COLOR_MUTED))
                                .child(format!("{chapter_number:02}")),
                        )
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .gap_0p5()
                                .flex_1()
                                .min_w(px(0.0))
                                .child(
                                    div()
                                        .w_full()
                                        .min_w(px(0.0))
                                        .truncate()
                                        .text_size(px(12.5))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(rgb(COLOR_TEXT_BRIGHT))
                                        .child(shared_str(&chapter.title)),
                                )
                                .child(
                                    div()
                                        .text_size(px(11.0))
                                        .text_color(rgb(COLOR_MUTED))
                                        .child(format!(
                                            "已完成 {}/{} · {}%",
                                            chapter.completed_count,
                                            chapter.total_count,
                                            round_integer(chapter_percent)
                                        )),
                                ),
                        )
                        .child(status_badge(Some(badge_glyph), badge_label, badge_tone))
                        .child(
                            div()
                                .flex_none()
                                .w(px(14.0))
                                .flex()
                                .justify_center()
                                .text_size(px(11.5))
                                .text_color(rgb(COLOR_MUTED))
                                .child(if expanded { "▾" } else { "▸" }),
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.toggle_chapter(chapter_id);
                            cx.notify();
                        })),
                )
                .child(
                    div()
                        .w_full()
                        .min_w(px(0.0))
                        .px_3()
                        .pb_2()
                        .child(progress_bar(chapter_bar_ratio, 4.0, chapter_color)),
                );

            if expanded {
                let coursewares = flatten_chapter_coursewares(std::slice::from_ref(chapter));
                let mut page = ware_page;
                let ware_slice = clamp_page(&mut page, COURSEWARE_PAGE_SIZE, coursewares.len());
                let ware_rows = coursewares
                    .get(ware_slice.start..ware_slice.end)
                    .unwrap_or(&[])
                    .iter()
                    .map(|courseware| {
                        let is_exam = courseware.kind == 7;
                        let percent = courseware
                            .progress_percent
                            .clamp(Decimal::ZERO, Decimal::ONE_HUNDRED);
                        let ware_bar_ratio = percent_to_ratio_f32(percent);
                        let color = if courseware.finished {
                            COLOR_GREEN
                        } else if is_exam {
                            COLOR_AMBER
                        } else {
                            COLOR_ACCENT
                        };
                        let courseware_id = courseware.id;
                        div()
                            .w_full()
                            .min_w(px(0.0))
                            .flex()
                            .flex_col()
                            .gap_1p5()
                            .px_3()
                            .py_2()
                            .border_t_1()
                            .border_color(rgb(COLOR_BORDER))
                            .child(
                                div()
                                    .flex()
                                    .flex_row()
                                    .items_center()
                                    .gap_2()
                                    .w_full()
                                    .min_w(px(0.0))
                                    .child(
                                        div()
                                            .flex_none()
                                            .px_1p5()
                                            .py_0p5()
                                            .rounded_md()
                                            .bg(rgb(if is_exam {
                                                COLOR_AMBER_SOFT
                                            } else {
                                                COLOR_CARD
                                            }))
                                            .border_1()
                                            .border_color(rgb(if is_exam {
                                                COLOR_AMBER_SOFT
                                            } else {
                                                COLOR_BORDER
                                            }))
                                            .text_size(px(10.5))
                                            .font_weight(FontWeight::MEDIUM)
                                            .text_color(rgb(if is_exam {
                                                COLOR_AMBER_HOVER
                                            } else {
                                                COLOR_MUTED
                                            }))
                                            .child(courseware_kind_label(courseware.kind)),
                                    )
                                    .child(
                                        div()
                                            .flex_1()
                                            .min_w(px(0.0))
                                            .truncate()
                                            .text_size(px(12.0))
                                            .text_color(rgb(COLOR_TEXT))
                                            .child(shared_str(&courseware.title)),
                                    )
                                    .when(!is_exam, |el| {
                                        el.child(
                                            action_button(
                                                format!("play-{courseware_id}"),
                                                "播放",
                                                ButtonVariant::SoftAccent,
                                                ButtonSize::Sm,
                                                true,
                                            )
                                            .on_click(
                                                cx.listener(move |this, _, _, cx| {
                                                    this.launch_course(
                                                        plan_id,
                                                        Some(courseware_id),
                                                    );
                                                    cx.notify();
                                                }),
                                            ),
                                        )
                                    }),
                            )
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
                                        div().text_size(px(11.0)).text_color(rgb(COLOR_DIM)).child(
                                            format!(
                                                "{} / {}",
                                                format_clock(courseware.study_duration_sec),
                                                format_clock(courseware.duration_sec)
                                            ),
                                        ),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(11.0))
                                            .font_weight(FontWeight::MEDIUM)
                                            .text_color(rgb(if courseware.finished {
                                                COLOR_GREEN
                                            } else if is_exam {
                                                COLOR_AMBER_HOVER
                                            } else {
                                                COLOR_TEXT
                                            }))
                                            .child(format!(
                                                "{} · {}%",
                                                if courseware.finished {
                                                    "已完成"
                                                } else if is_exam {
                                                    "考试"
                                                } else {
                                                    "未完成"
                                                },
                                                round_integer(percent)
                                            )),
                                    ),
                            )
                            .child(progress_bar(ware_bar_ratio, 3.0, color))
                    });

                card = card.child(
                    div()
                        .w_full()
                        .min_w(px(0.0))
                        .bg(rgb(COLOR_SURFACE_INSET))
                        .flex()
                        .flex_col()
                        .pb_1()
                        .children(ware_rows)
                        .when(ware_slice.total_pages > 1, |el| {
                            el.child(div().px_3().pt_1().pb_2().child(render_pager(
                                ware_slice,
                                "courseware",
                                PageTarget::Coursewares {
                                    plan_id,
                                    chapter_id,
                                },
                                cx,
                            )))
                        }),
                );
            }
            card.into_any_element()
        });

    section = section
        .child(div().flex().flex_col().gap_2().children(chapter_cards))
        .child(render_pager(
            chapter_slice,
            "chapter",
            PageTarget::Chapters { plan_id },
            cx,
        ));
    section.into_any_element()
}

fn render_course_context_card(
    course: &CourseProgressItem,
    plan_id: i64,
    ordered_plan_ids: &[i64],
    active_index: usize,
    course_slice: PageSlice,
    cx: &mut Context<'_, RootView>,
) -> AnyElement {
    let playable_coursewares = course
        .chapters
        .iter()
        .flat_map(|chapter| chapter.coursewares.iter())
        .filter(|courseware| courseware.kind != 7)
        .count();
    let course_percent = course
        .progress_percent
        .clamp(Decimal::ZERO, Decimal::ONE_HUNDRED);
    let course_bar_ratio = percent_to_ratio_f32(course_percent);
    let bar_color = if course.status == CourseStatus::Completed {
        COLOR_GREEN
    } else {
        COLOR_ACCENT
    };

    div()
        .w_full()
        .min_w(px(0.0))
        .p_3()
        .rounded_xl()
        .bg(rgb(COLOR_CARD_ACTIVE))
        .border_1()
        .border_color(rgb(COLOR_BORDER_ACTIVE))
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
                        .min_w(px(0.0))
                        .child(
                            div()
                                .id("chapters-back-courses")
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
                                .child("← 课程")
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.set_list_tab(ListTab::Courses);
                                    cx.notify();
                                })),
                        )
                        .child(
                            div()
                                .text_size(px(11.0))
                                .text_color(rgb(COLOR_DIM))
                                .truncate()
                                .child(format!(
                                    "第 {} / {} 门",
                                    active_index + 1,
                                    ordered_plan_ids.len()
                                )),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap_1p5()
                        .flex_none()
                        .child(chapter_course_nav_button(
                            "chapter-course-prev",
                            "‹ 上一门",
                            -1,
                            ordered_plan_ids,
                            active_index,
                            course_slice,
                            cx,
                        ))
                        .child(chapter_course_nav_button(
                            "chapter-course-next",
                            "下一门 ›",
                            1,
                            ordered_plan_ids,
                            active_index,
                            course_slice,
                            cx,
                        )),
                ),
        )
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
                        .text_size(px(13.5))
                        .font_weight(FontWeight::BOLD)
                        .text_color(rgb(COLOR_TEXT_BRIGHT))
                        .child(shared_str(&course.name)),
                )
                .child(
                    action_button(
                        format!("chapters-launch-{plan_id}"),
                        if course.status == CourseStatus::Completed {
                            "复习课程"
                        } else {
                            "继续学习"
                        },
                        ButtonVariant::Primary,
                        ButtonSize::Sm,
                        true,
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.launch_course(plan_id, None);
                        cx.notify();
                    })),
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
                .child(div().flex_1().min_w(px(0.0)).child(progress_bar(
                    course_bar_ratio,
                    6.0,
                    bar_color,
                )))
                .child(
                    div()
                        .flex_none()
                        .text_size(px(11.5))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgb(COLOR_TEXT))
                        .child(format!("{}%", round_integer(course_percent))),
                ),
        )
        .child(
            div()
                .w_full()
                .min_w(px(0.0))
                .truncate()
                .text_size(px(11.0))
                .text_color(rgb(COLOR_MUTED))
                .child(format!(
                    "{} 章 · {} 课件（{} 视频） · 学分 {}/{}",
                    course.total_chapters,
                    course.total_sections,
                    playable_coursewares,
                    format_credit(course.earned_credit),
                    format_credit(course.max_credit)
                )),
        )
        .into_any_element()
}

fn chapter_course_nav_button(
    id: &'static str,
    label: &'static str,
    delta: i32,
    plan_ids: &[i64],
    active_index: usize,
    page_slice: PageSlice,
    cx: &mut Context<'_, RootView>,
) -> AnyElement {
    let total = plan_ids.len();
    let enabled = if delta < 0 {
        active_index > 0
    } else {
        active_index + 1 < total
    };
    let target_plan = if enabled {
        let next_idx = if delta < 0 {
            active_index.saturating_sub(1)
        } else {
            active_index.saturating_add(1).min(total.saturating_sub(1))
        };
        plan_ids.get(next_idx).copied().map(|pid| (pid, next_idx))
    } else {
        None
    };

    action_button(id, label, ButtonVariant::Secondary, ButtonSize::Sm, enabled)
        .on_click(cx.listener(move |this, _, _, cx| {
            if let Some((next_plan, next_index)) = target_plan {
                this.select_chapter_course(next_plan);
                let target_page = next_index / COURSE_PAGE_SIZE;
                if target_page != page_slice.page_index {
                    this.set_course_page(target_page);
                }
                cx.notify();
            }
        }))
        .into_any_element()
}
