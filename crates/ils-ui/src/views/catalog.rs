//! Paginated course catalog view sorted with unstarted courses first.

use gpui::{AnyElement, Context, FontWeight, div, prelude::*, px, rgb};
use ils_domain::catalog_view::{CATALOG_PAGE_SIZE, clamp_page};
use ils_domain::model::{CatalogCourseItem, CourseStatus, LoginState};
use ils_domain::progress::format_credit;

use crate::app_view::{PageTarget, RootView};
use crate::components::{BadgeTone, ButtonSize, ButtonVariant, action_button, status_badge};
use crate::theme::{COLOR_BORDER, COLOR_CARD, COLOR_MUTED, COLOR_TEXT_BRIGHT, shared_str};
use crate::views::pager::{empty_list_card, render_pager};

pub(crate) fn render_catalog(view: &RootView, cx: &mut Context<'_, RootView>) -> AnyElement {
    let state = view.state();
    let mut courses: Vec<&CatalogCourseItem> = state.catalog_courses.iter().collect();
    courses.sort_by(|a, b| {
        a.history_status
            .is_some()
            .cmp(&b.history_status.is_some())
            .then_with(|| a.name.cmp(&b.name))
    });
    let mut page = view.catalog_page();
    let page_slice = clamp_page(&mut page, CATALOG_PAGE_SIZE, courses.len());

    let mut section = div()
        .flex()
        .flex_col()
        .gap_2()
        .w_full()
        .min_w(px(0.0))
        .child(
            div()
                .flex()
                .flex_row()
                .items_baseline()
                .justify_between()
                .gap_2()
                .w_full()
                .min_w(px(0.0))
                .px_0p5()
                .child(
                    div()
                        .text_size(px(12.5))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgb(COLOR_TEXT_BRIGHT))
                        .child("课程目录"),
                )
                .child(
                    div()
                        .text_size(px(11.0))
                        .text_color(rgb(COLOR_MUTED))
                        .truncate()
                        .child(format!(
                            "共 {} 门 · 可学 {} 门 · 待学 {} 学分",
                            state.catalog_courses.len(),
                            state.catalog_learnable_count,
                            format_credit(state.catalog_obtainable_credit)
                        )),
                ),
        );

    if courses.is_empty() {
        section = section.child(empty_list_card(
            "目录列表",
            if state.login == LoginState::LoggedIn {
                "暂无课程目录数据，点击右上角「刷新」重新同步。"
            } else {
                "登录成功后会自动同步课程目录。"
            },
        ));
        return section.into_any_element();
    }

    let rows = courses
        .get(page_slice.start..page_slice.end)
        .unwrap_or(&[])
        .iter()
        .map(|course| {
            let study_plan_id = course.study_plan_id;
            let status = course.history_status;
            let (glyph, badge, tone) = match status {
                Some(CourseStatus::Completed) => ("✓", "已完成", BadgeTone::Success),
                Some(CourseStatus::InProgress) => ("●", "学习中", BadgeTone::Accent),
                Some(CourseStatus::NotStarted) | None => ("○", "待学习", BadgeTone::Neutral),
            };
            div()
                .id(format!("catalog-{study_plan_id}"))
                .w_full()
                .min_w(px(0.0))
                .overflow_hidden()
                .p_3()
                .rounded_xl()
                .bg(rgb(COLOR_CARD))
                .border_1()
                .border_color(rgb(COLOR_BORDER))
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
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(rgb(COLOR_TEXT_BRIGHT))
                                .child(shared_str(&course.name)),
                        )
                        .child(status_badge(Some(glyph), badge, tone)),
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
                                .text_size(px(11.5))
                                .text_color(rgb(COLOR_MUTED))
                                .child(format!(
                                    "{} 个课件 · {} 学分",
                                    course.total_sections,
                                    format_credit(course.max_credit)
                                )),
                        )
                        .child(
                            action_button(
                                format!("catalog-launch-{study_plan_id}"),
                                if status == Some(CourseStatus::Completed) {
                                    "复习"
                                } else {
                                    "开始学习"
                                },
                                ButtonVariant::SoftAccent,
                                ButtonSize::Sm,
                                true,
                            )
                            .on_click(cx.listener(
                                move |this, _, _, cx| {
                                    this.launch_course(study_plan_id, None);
                                    cx.notify();
                                },
                            )),
                        ),
                )
                .into_any_element()
        });

    section =
        section
            .children(rows)
            .child(render_pager(page_slice, "catalog", PageTarget::Catalog, cx));
    section.into_any_element()
}
