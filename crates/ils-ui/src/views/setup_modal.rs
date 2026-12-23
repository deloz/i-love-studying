//! Blocking first-launch setup modal prompting for `corpid` and `appid`.

use gpui::{AnyElement, Context, FontWeight, div, prelude::*, px, rgb, rgba};

use crate::app_view::RootView;
use crate::components::{ButtonSize, ButtonVariant, action_button};
use crate::theme::{
    COLOR_ACCENT, COLOR_ACCENT_TEXT, COLOR_BORDER, COLOR_BORDER_ACTIVE, COLOR_CARD,
    COLOR_DARK_ON_ACCENT, COLOR_DIM, COLOR_MUTED, COLOR_PANEL, COLOR_RED, COLOR_RED_BORDER,
    COLOR_RED_SOFT, COLOR_ROOT, COLOR_SUBTLE_TEXT, COLOR_TEXT_BRIGHT,
};

pub(crate) fn render_setup_modal(view: &RootView, cx: &mut Context<'_, RootView>) -> AnyElement {
    let config_path_hint = view.config_path_hint().clone();
    let error = view.config_form_error().cloned();

    div()
        .absolute()
        .inset_0()
        .occlude()
        .bg(rgba(0x0206_17d8))
        .flex()
        .items_center()
        .justify_center()
        .p_6()
        .child(
            div()
                .id("setup-modal-card")
                .w(px(480.0))
                .max_w_full()
                .max_h_full()
                .overflow_y_scroll()
                .shadow_2xl()
                .p_6()
                .rounded_xl()
                .bg(rgb(COLOR_PANEL))
                .border_1()
                .border_color(rgb(COLOR_BORDER_ACTIVE))
                .flex()
                .flex_col()
                .gap_4()
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap_3()
                        .child(
                            div()
                                .flex_none()
                                .w(px(34.0))
                                .h(px(34.0))
                                .rounded_lg()
                                .bg(rgb(COLOR_ACCENT))
                                .flex()
                                .items_center()
                                .justify_center()
                                .text_size(px(17.0))
                                .font_weight(FontWeight::BOLD)
                                .text_color(rgb(COLOR_DARK_ON_ACCENT))
                                .child("学"),
                        )
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .gap_0p5()
                                .child(
                                    div()
                                        .text_size(px(17.0))
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(rgb(COLOR_TEXT_BRIGHT))
                                        .child("配置企业学院参数"),
                                )
                                .child(
                                    div()
                                        .text_size(px(12.0))
                                        .text_color(rgb(COLOR_MUTED))
                                        .child("首次启动需填写企业 ID（corpid）与应用 ID（appid），保存后进入扫码登录。"),
                                ),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_3p5()
                        .child(required_field(
                            "企业 ID（corpid）",
                            view.corpid_input().clone().into_any_element(),
                        ))
                        .child(required_field(
                            "应用 ID（appid，学院首页参数，非课程模块 35）",
                            view.appid_input().clone().into_any_element(),
                        )),
                )
                .child(
                    div()
                        .p_3()
                        .rounded_lg()
                        .bg(rgb(COLOR_CARD))
                        .border_1()
                        .border_color(rgb(COLOR_BORDER))
                        .flex()
                        .flex_col()
                        .gap_1p5()
                        .child(
                            div()
                                .text_size(px(11.5))
                                .text_color(rgb(COLOR_MUTED))
                                .child("可直接粘贴学院首页或课程链接自动提取参数（课程页中 parentid 即为 appid）："),
                        )
                        .child(
                            div()
                                .px_2()
                                .py_1p5()
                                .rounded_md()
                                .bg(rgb(COLOR_ROOT))
                                .text_size(px(11.5))
                                .text_color(rgb(COLOR_ACCENT_TEXT))
                                .child("https://qy.51vj.cn/app/home/school?appid=1003&corpid=wp..."),
                        )
                        .child(
                            div()
                                .w_full()
                                .min_w(px(0.0))
                                .truncate()
                                .text_size(px(11.0))
                                .text_color(rgb(COLOR_DIM))
                                .child(format!("保存位置：{config_path_hint}")),
                        ),
                )
                .when_some(error, |el, message| {
                    el.child(
                        div()
                            .px_3()
                            .py_2()
                            .rounded_lg()
                            .bg(rgb(COLOR_RED_SOFT))
                            .border_1()
                            .border_color(rgb(COLOR_RED_BORDER))
                            .text_size(px(12.0))
                            .text_color(rgb(COLOR_RED))
                            .child(format!("⚠ {message}")),
                    )
                })
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .justify_end()
                        .gap_2()
                        .child(
                            action_button(
                                "setup-quit",
                                "退出",
                                ButtonVariant::Secondary,
                                ButtonSize::Md,
                                true,
                            )
                            .on_click(cx.listener(|this, _, _, _cx| {
                                this.request_quit();
                            })),
                        )
                        .child(
                            action_button(
                                "setup-save",
                                "保存并进入登录",
                                ButtonVariant::Primary,
                                ButtonSize::Md,
                                true,
                            )
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.submit_setup_config(window, cx);
                            })),
                        ),
                ),
        )
        .into_any_element()
}

fn required_field(label: &'static str, input: AnyElement) -> AnyElement {
    div()
        .flex()
        .flex_col()
        .gap_1()
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap_1()
                .text_size(px(12.0))
                .font_weight(FontWeight::MEDIUM)
                .text_color(rgb(COLOR_SUBTLE_TEXT))
                .child(label)
                .child(div().text_color(rgb(COLOR_RED)).child("*")),
        )
        .child(input)
        .into_any_element()
}
