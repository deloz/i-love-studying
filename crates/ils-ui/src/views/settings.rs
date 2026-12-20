//! Three-part settings overlay with sticky header, scrollable grouped form, and sticky footer.

use gpui::{AnyElement, Context, FontWeight, div, prelude::*, px, rgb};
use ils_domain::{ALLOWED_COURSE_CHECK_MINS, ALLOWED_REFRESH_SECS};

use crate::app_view::RootView;
use crate::components::{ButtonSize, ButtonVariant, action_button, toggle_switch};
use crate::theme::{
    COLOR_ACCENT, COLOR_ACCENT_HOVER, COLOR_BORDER, COLOR_CARD, COLOR_CARD_HOVER,
    COLOR_DARK_ON_ACCENT_BTN, COLOR_DIM, COLOR_MUTED, COLOR_PANEL, COLOR_RED, COLOR_RED_BORDER,
    COLOR_RED_SOFT, COLOR_ROOT, COLOR_SURFACE_INSET, COLOR_TEXT, COLOR_TEXT_BRIGHT, mask_secret,
};

pub(crate) fn render_settings(view: &RootView, cx: &mut Context<'_, RootView>) -> AnyElement {
    let config = &view.state().config;
    let draft_refresh = view.draft_refresh();
    let draft_course_check_min = view.draft_course_check_min();
    let draft_auto_advance = view.draft_auto_advance();
    let draft_muted = view.draft_muted();
    let editing_account = view.editing_account();
    let form_error = view.config_form_error().cloned();
    let config_path_hint = view.config_path_hint().clone();

    let refresh_options = ALLOWED_REFRESH_SECS.into_iter().map(|sec| {
        let selected = draft_refresh == sec;
        let label = if sec == 0 {
            "关闭".to_string()
        } else {
            format!("{sec} 秒")
        };
        segment_option(format!("refresh-{sec}"), label, selected).on_click(cx.listener(
            move |this, _, _, cx| {
                this.set_draft_refresh(sec);
                cx.notify();
            },
        ))
    });

    let course_check_options = ALLOWED_COURSE_CHECK_MINS.into_iter().map(|min| {
        let selected = draft_course_check_min == min;
        let label = if min == 0 {
            "关闭".to_string()
        } else {
            format!("{min} 分钟")
        };
        segment_option(format!("course-check-{min}"), label, selected).on_click(cx.listener(
            move |this, _, _, cx| {
                this.set_draft_course_check_min(min);
                cx.notify();
            },
        ))
    });

    let header = div()
        .flex_none()
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .gap_2()
        .w_full()
        .px_4()
        .py_3()
        .bg(rgb(COLOR_ROOT))
        .border_b_1()
        .border_color(rgb(COLOR_BORDER))
        .child(
            div()
                .flex()
                .flex_row()
                .items_baseline()
                .gap_2()
                .child(
                    div()
                        .text_size(px(15.0))
                        .font_weight(FontWeight::BOLD)
                        .text_color(rgb(COLOR_TEXT_BRIGHT))
                        .child("设置"),
                )
                .child(
                    div()
                        .text_size(px(11.0))
                        .text_color(rgb(COLOR_DIM))
                        .child("按 Esc 可关闭"),
                ),
        )
        .child(
            action_button(
                "settings-close",
                "关闭",
                ButtonVariant::Secondary,
                ButtonSize::Sm,
                true,
            )
            .on_click(cx.listener(|this, _, window, cx| {
                this.close_settings_in_window(window, cx);
            })),
        );

    let account_card = div()
        .w_full()
        .min_w(px(0.0))
        .p_3()
        .rounded_xl()
        .bg(rgb(COLOR_CARD))
        .border_1()
        .border_color(rgb(COLOR_BORDER))
        .flex()
        .flex_col()
        .gap_2p5()
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .gap_2()
                .child(
                    div()
                        .text_size(px(12.5))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgb(COLOR_TEXT_BRIGHT))
                        .child("企业账号参数"),
                )
                .child(
                    action_button(
                        "settings-toggle-account-edit",
                        if editing_account { "取消" } else { "修改" },
                        ButtonVariant::Secondary,
                        ButtonSize::Sm,
                        true,
                    )
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.toggle_account_edit(window, cx);
                    })),
                ),
        )
        .when(!editing_account, |el| {
            el.child(
                div()
                    .flex()
                    .flex_col()
                    .gap_1p5()
                    .child(settings_value_row(
                        "应用 ID（appid）",
                        if config.appid.is_empty() {
                            "未配置".to_string()
                        } else {
                            config.appid.clone()
                        },
                    ))
                    .child(settings_value_row(
                        "企业 ID（corpid）",
                        if config.corpid.is_empty() {
                            "未配置".to_string()
                        } else {
                            mask_secret(&config.corpid)
                        },
                    ))
                    .child(settings_value_row(
                        "课程 AppID",
                        config.course_appid.clone(),
                    )),
            )
        })
        .when(editing_account, |el| {
            el.child(
                div()
                    .flex()
                    .flex_col()
                    .gap_2p5()
                    .child(form_field(
                        "企业 ID（corpid）",
                        view.corpid_input().clone().into_any_element(),
                    ))
                    .child(form_field(
                        "应用 ID（appid，课程页中为 parentid，勿填 35）",
                        view.appid_input().clone().into_any_element(),
                    ))
                    .child(form_field(
                        "课程 AppID（默认 35）",
                        view.course_appid_input().clone().into_any_element(),
                    ))
                    .when_some(form_error, |el, message| {
                        el.child(
                            div()
                                .px_2p5()
                                .py_2()
                                .rounded_lg()
                                .bg(rgb(COLOR_RED_SOFT))
                                .border_1()
                                .border_color(rgb(COLOR_RED_BORDER))
                                .text_size(px(11.5))
                                .text_color(rgb(COLOR_RED))
                                .child(format!("⚠ {message}")),
                        )
                    }),
            )
        })
        .child(
            div()
                .flex()
                .flex_col()
                .gap_0p5()
                .pt_1()
                .border_t_1()
                .border_color(rgb(COLOR_BORDER))
                .child(
                    div()
                        .text_size(px(11.0))
                        .text_color(rgb(COLOR_DIM))
                        .child("可直接粘贴 51vj 链接自动提取参数"),
                )
                .child(
                    div()
                        .w_full()
                        .min_w(px(0.0))
                        .truncate()
                        .text_size(px(11.0))
                        .text_color(rgb(COLOR_DIM))
                        .child(format!("配置文件：{config_path_hint}")),
                ),
        );

    let sync_card = div()
        .w_full()
        .min_w(px(0.0))
        .p_3()
        .rounded_xl()
        .bg(rgb(COLOR_CARD))
        .border_1()
        .border_color(rgb(COLOR_BORDER))
        .flex()
        .flex_col()
        .gap_3()
        .child(
            div()
                .text_size(px(12.5))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(rgb(COLOR_TEXT_BRIGHT))
                .child("同步与巡检策略"),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .gap_1p5()
                .child(
                    div()
                        .text_size(px(12.0))
                        .text_color(rgb(COLOR_TEXT))
                        .child("自动刷新间隔（课程进度）"),
                )
                .child(
                    div()
                        .w_full()
                        .p_1()
                        .rounded_lg()
                        .bg(rgb(COLOR_SURFACE_INSET))
                        .border_1()
                        .border_color(rgb(COLOR_BORDER))
                        .flex()
                        .flex_row()
                        .gap_1()
                        .children(refresh_options),
                ),
        )
        .child(div().h(px(1.0)).w_full().bg(rgb(COLOR_BORDER)))
        .child(
            div()
                .flex()
                .flex_col()
                .gap_1p5()
                .child(
                    div()
                        .text_size(px(12.0))
                        .text_color(rgb(COLOR_TEXT))
                        .child("自动检查新课并学习"),
                )
                .child(
                    div()
                        .text_size(px(11.5))
                        .text_color(rgb(COLOR_MUTED))
                        .child("登录后与学完后定时全量同步，有可学课程自动开播；手动或异常暂停时不抢播"),
                )
                .child(
                    div()
                        .w_full()
                        .p_1()
                        .rounded_lg()
                        .bg(rgb(COLOR_SURFACE_INSET))
                        .border_1()
                        .border_color(rgb(COLOR_BORDER))
                        .flex()
                        .flex_row()
                        .gap_1()
                        .children(course_check_options),
                ),
        );

    let playback_card = div()
        .w_full()
        .min_w(px(0.0))
        .p_3()
        .rounded_xl()
        .bg(rgb(COLOR_CARD))
        .border_1()
        .border_color(rgb(COLOR_BORDER))
        .flex()
        .flex_col()
        .gap_3()
        .child(
            div()
                .text_size(px(12.5))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(rgb(COLOR_TEXT_BRIGHT))
                .child("播放行为"),
        )
        .child(render_toggle_row(
            "toggle-auto-advance",
            "自动切换下一个课件",
            "自动确认在屏提示，进度 100% 后切换下一课件",
            draft_auto_advance,
            RootView::toggle_draft_auto_advance,
            cx,
        ))
        .child(div().h(px(1.0)).w_full().bg(rgb(COLOR_BORDER)))
        .child(render_toggle_row(
            "toggle-muted",
            "静音自动播放",
            "静音播放更稳定，后台也能自动起播",
            draft_muted,
            RootView::toggle_draft_muted,
            cx,
        ));

    let body = div()
        .id("settings-scroll")
        .flex_1()
        .min_h(px(0.0))
        .w_full()
        .min_w(px(0.0))
        .overflow_x_hidden()
        .overflow_y_scroll()
        .track_scroll(view.settings_scroll())
        .p_3()
        .flex()
        .flex_col()
        .gap_3()
        .child(account_card)
        .child(sync_card)
        .child(playback_card);

    let footer = div()
        .flex_none()
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .gap_2()
        .w_full()
        .px_4()
        .py_3()
        .bg(rgb(COLOR_ROOT))
        .border_t_1()
        .border_color(rgb(COLOR_BORDER))
        .child(
            action_button(
                "settings-reset",
                "恢复默认",
                ButtonVariant::Ghost,
                ButtonSize::Md,
                true,
            )
            .on_click(cx.listener(|this, _, _, cx| {
                this.reset_config();
                cx.notify();
            })),
        )
        .child(
            action_button(
                "settings-save",
                "保存设置",
                ButtonVariant::Primary,
                ButtonSize::Md,
                true,
            )
            .on_click(cx.listener(move |this, _, window, cx| {
                this.submit_settings(window, cx);
            })),
        );

    div()
        .absolute()
        .inset_0()
        .occlude()
        .bg(rgb(COLOR_PANEL))
        .flex()
        .flex_col()
        .child(header)
        .child(body)
        .child(footer)
        .into_any_element()
}

fn segment_option(
    id: impl Into<gpui::ElementId>,
    label: String,
    selected: bool,
) -> gpui::Stateful<gpui::Div> {
    div()
        .id(id)
        .flex_1()
        .min_w(px(0.0))
        .min_h(px(28.0))
        .px_1p5()
        .py_1()
        .rounded_md()
        .flex()
        .items_center()
        .justify_center()
        .bg(rgb(if selected {
            COLOR_ACCENT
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
            COLOR_DARK_ON_ACCENT_BTN
        } else {
            COLOR_MUTED
        }))
        .whitespace_nowrap()
        .cursor_pointer()
        .hover(|style| {
            style.bg(rgb(if selected {
                COLOR_ACCENT_HOVER
            } else {
                COLOR_CARD_HOVER
            }))
        })
        .active(|style| style.opacity(0.8))
        .child(label)
}

fn form_field(label: &'static str, input: AnyElement) -> AnyElement {
    div()
        .flex()
        .flex_col()
        .gap_1()
        .child(
            div()
                .text_size(px(11.5))
                .font_weight(FontWeight::MEDIUM)
                .text_color(rgb(COLOR_MUTED))
                .child(label),
        )
        .child(input)
        .into_any_element()
}

fn settings_value_row(label: &'static str, value: String) -> AnyElement {
    div()
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .gap_2()
        .child(
            div()
                .flex_none()
                .text_size(px(12.0))
                .text_color(rgb(COLOR_MUTED))
                .child(label),
        )
        .child(
            div()
                .min_w(px(0.0))
                .truncate()
                .text_size(px(12.0))
                .font_weight(FontWeight::MEDIUM)
                .text_color(rgb(COLOR_TEXT))
                .child(value),
        )
        .into_any_element()
}

fn render_toggle_row(
    id: &'static str,
    title: &'static str,
    subtitle: &'static str,
    enabled: bool,
    on_toggle: impl Fn(&mut RootView) + 'static,
    cx: &mut Context<'_, RootView>,
) -> AnyElement {
    div()
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .gap_3()
        .w_full()
        .min_w(px(0.0))
        .child(
            div()
                .flex()
                .flex_col()
                .gap_0p5()
                .flex_1()
                .min_w(px(0.0))
                .child(
                    div()
                        .text_size(px(12.5))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(rgb(COLOR_TEXT))
                        .child(title),
                )
                .child(
                    div()
                        .text_size(px(11.5))
                        .text_color(rgb(COLOR_MUTED))
                        .child(subtitle),
                ),
        )
        .child(
            toggle_switch(id, enabled).on_click(cx.listener(move |this, _, _, cx| {
                on_toggle(this);
                cx.notify();
            })),
        )
        .into_any_element()
}
