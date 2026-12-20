//! Underline tab switcher for courses, chapters, and catalog views.

use gpui::{AnyElement, Context, FontWeight, div, prelude::*, px, rgb};

use crate::app_view::{ListTab, RootView};
use crate::theme::{
    COLOR_ACCENT, COLOR_ACCENT_SOFT, COLOR_ACCENT_TEXT, COLOR_BORDER, COLOR_CARD, COLOR_MUTED,
    COLOR_SURFACE_INSET, COLOR_TEXT, COLOR_TEXT_BRIGHT,
};

pub(crate) fn render_tabs(view: &RootView, cx: &mut Context<'_, RootView>) -> AnyElement {
    let state = view.state();
    let tabs = [
        (ListTab::Courses, Some(state.courses.len())),
        (ListTab::Chapters, None),
        (ListTab::Catalog, Some(state.catalog_courses.len())),
    ];

    div()
        .w_full()
        .min_w(px(0.0))
        .flex()
        .flex_row()
        .items_stretch()
        .gap_1()
        .border_b_1()
        .border_color(rgb(COLOR_BORDER))
        .children(tabs.into_iter().map(|(tab, count)| {
            let selected = view.list_tab() == tab;
            div()
                .id(format!("tab-{}", tab.label()))
                .relative()
                .flex_1()
                .min_w(px(0.0))
                .min_h(px(34.0))
                .flex()
                .flex_row()
                .items_center()
                .justify_center()
                .gap_1p5()
                .px_2()
                .py_1p5()
                .rounded_t_md()
                .bg(rgb(if selected {
                    COLOR_SURFACE_INSET
                } else {
                    crate::theme::COLOR_PANEL
                }))
                .text_size(px(12.5))
                .font_weight(if selected {
                    FontWeight::SEMIBOLD
                } else {
                    FontWeight::MEDIUM
                })
                .text_color(rgb(if selected {
                    COLOR_TEXT_BRIGHT
                } else {
                    COLOR_MUTED
                }))
                .cursor_pointer()
                .hover(|style| {
                    style
                        .bg(rgb(if selected {
                            COLOR_SURFACE_INSET
                        } else {
                            COLOR_CARD
                        }))
                        .text_color(rgb(if selected {
                            COLOR_TEXT_BRIGHT
                        } else {
                            COLOR_TEXT
                        }))
                })
                .active(|style| style.opacity(0.8))
                .child(tab.label())
                .when_some(count, |el, n| {
                    el.child(
                        div()
                            .px_1p5()
                            .py_0p5()
                            .rounded_full()
                            .bg(rgb(if selected {
                                COLOR_ACCENT_SOFT
                            } else {
                                COLOR_CARD
                            }))
                            .text_size(px(11.0))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(rgb(if selected {
                                COLOR_ACCENT_TEXT
                            } else {
                                COLOR_MUTED
                            }))
                            .child(format!("{n}")),
                    )
                })
                .when(selected, |el| {
                    el.child(
                        div()
                            .absolute()
                            .bottom_0()
                            .left_2()
                            .right_2()
                            .h(px(2.0))
                            .rounded_full()
                            .bg(rgb(COLOR_ACCENT)),
                    )
                })
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.set_list_tab(tab);
                    cx.notify();
                }))
        }))
        .into_any_element()
}
