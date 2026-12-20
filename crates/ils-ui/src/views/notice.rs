//! Login guidance banner and transient status notices.

use gpui::{AnyElement, Context, FontWeight, div, prelude::*, px, rgb};
use ils_domain::model::LoginState;

use crate::app_view::RootView;
use crate::theme::{
    COLOR_AMBER, COLOR_AMBER_BG_HOVER, COLOR_AMBER_HOVER, COLOR_AMBER_SOFT, COLOR_BORDER_ACTIVE,
    COLOR_CARD, COLOR_NOTICE_BG, COLOR_NOTICE_BTN_TEXT, COLOR_NOTICE_TEXT, COLOR_SUBTLE_TEXT,
    shared_str,
};

pub(crate) fn render_notice_card(
    view: &RootView,
    cx: &mut Context<'_, RootView>,
) -> Option<AnyElement> {
    let state = view.state();
    let login = state.login;
    if login != LoginState::LoggedIn {
        let (title, detail) = match login {
            LoginState::NeedConfig => (
                "等待配置企业参数",
                "请先填写企业 ID（corpid）与应用 ID（appid），保存后即可进入企业微信扫码登录。",
            ),
            LoginState::Booting => (
                "正在打开企业学院…",
                "首次启动会自动跳转到企业微信扫码登录页，请稍候。",
            ),
            LoginState::VerifyingSession => (
                "正在验证登录状态…",
                "检测到会话可能波动，正在进行二次校验，请勿关闭窗口。",
            ),
            LoginState::NeedLogin => (
                "等待扫码登录",
                "请在右侧使用企业微信扫描二维码登录，登录后会自动同步学习数据。",
            ),
            LoginState::WaitingQr => (
                "请用企业微信扫码",
                "二维码显示在右侧页面，扫码成功后会自动返回学院并同步进度。",
            ),
            LoginState::LoggedIn => ("", ""),
        };
        return Some(
            div()
                .w_full()
                .min_w(px(0.0))
                .rounded_lg()
                .bg(rgb(COLOR_NOTICE_BG))
                .border_1()
                .border_color(rgb(COLOR_AMBER_SOFT))
                .overflow_hidden()
                .flex()
                .flex_row()
                .child(div().flex_none().w(px(3.0)).bg(rgb(COLOR_AMBER)))
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.0))
                        .p_2p5()
                        .flex()
                        .flex_col()
                        .gap_1p5()
                        .child(
                            div()
                                .text_size(px(12.5))
                                .font_weight(FontWeight::BOLD)
                                .text_color(rgb(COLOR_AMBER_HOVER))
                                .child(format!("⚠ {title}")),
                        )
                        .child(
                            div()
                                .text_size(px(11.5))
                                .text_color(rgb(COLOR_NOTICE_TEXT))
                                .child(detail),
                        )
                        .when(login != LoginState::NeedConfig, |el| {
                            el.child(
                                div().flex().flex_row().pt_0p5().child(
                                    div()
                                        .id("reload-home")
                                        .px_3()
                                        .py_1()
                                        .min_h(px(26.0))
                                        .rounded_md()
                                        .bg(rgb(COLOR_AMBER_SOFT))
                                        .border_1()
                                        .border_color(rgb(COLOR_AMBER))
                                        .flex()
                                        .items_center()
                                        .text_size(px(11.5))
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_color(rgb(COLOR_NOTICE_BTN_TEXT))
                                        .cursor_pointer()
                                        .hover(|style| style.bg(rgb(COLOR_AMBER_BG_HOVER)))
                                        .active(|style| style.opacity(0.8))
                                        .child("重新打开登录页")
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.reload_home();
                                            cx.notify();
                                        })),
                                ),
                            )
                        }),
                )
                .into_any_element(),
        );
    }

    state.notice.as_ref().map(|notice| {
        div()
            .w_full()
            .min_w(px(0.0))
            .px_3()
            .py_2()
            .rounded_lg()
            .bg(rgb(COLOR_CARD))
            .border_1()
            .border_color(rgb(COLOR_BORDER_ACTIVE))
            .text_size(px(11.5))
            .text_color(rgb(COLOR_SUBTLE_TEXT))
            .child(format!("ℹ {}", shared_str(notice)))
            .into_any_element()
    })
}
