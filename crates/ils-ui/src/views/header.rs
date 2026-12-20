//! Top header bar with brand identity, login status badge, and compact toolbar actions.

use gpui::{AnyElement, Context, FontWeight, div, prelude::*, px, rgb};
use ils_domain::model::LoginState;

use crate::app_view::RootView;
use crate::components::{BadgeTone, ButtonSize, ButtonVariant, action_button, status_badge};
use crate::theme::{
    COLOR_ACCENT, COLOR_BORDER, COLOR_DARK_ON_ACCENT, COLOR_ROOT, COLOR_TEXT_BRIGHT,
};

pub(crate) fn render_header(view: &RootView, cx: &mut Context<'_, RootView>) -> AnyElement {
    let state = view.state();
    let login = state.login;
    let syncing = state.syncing;
    let login_tone = match login {
        LoginState::LoggedIn => BadgeTone::Success,
        LoginState::Booting | LoginState::VerifyingSession => BadgeTone::Neutral,
        LoginState::NeedConfig | LoginState::NeedLogin | LoginState::WaitingQr => {
            BadgeTone::Warning
        }
    };
    let login_glyph = match login {
        LoginState::LoggedIn => "●",
        LoginState::Booting | LoginState::VerifyingSession => "○",
        LoginState::NeedConfig | LoginState::NeedLogin | LoginState::WaitingQr => "▲",
    };

    div()
        .flex_none()
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .gap_2()
        .w_full()
        .min_w(px(0.0))
        .px_3()
        .py_2p5()
        .bg(rgb(COLOR_ROOT))
        .border_b_1()
        .border_color(rgb(COLOR_BORDER))
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap_2()
                .flex_1()
                .min_w(px(0.0))
                .child(
                    div()
                        .flex_none()
                        .w(px(26.0))
                        .h(px(26.0))
                        .rounded_lg()
                        .bg(rgb(COLOR_ACCENT))
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_size(px(14.0))
                        .font_weight(FontWeight::BOLD)
                        .text_color(rgb(COLOR_DARK_ON_ACCENT))
                        .child("学"),
                )
                .child(
                    div()
                        .min_w(px(0.0))
                        .truncate()
                        .text_size(px(15.0))
                        .font_weight(FontWeight::BOLD)
                        .text_color(rgb(COLOR_TEXT_BRIGHT))
                        .child("我爱学习"),
                ),
        )
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap_1p5()
                .flex_none()
                .child(status_badge(Some(login_glyph), login.label(), login_tone))
                .when(login != LoginState::NeedConfig, |el| {
                    el.child(
                        action_button(
                            "hdr-home",
                            "首页",
                            ButtonVariant::Secondary,
                            ButtonSize::Sm,
                            true,
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.reload_home();
                            cx.notify();
                        })),
                    )
                })
                .child(
                    action_button(
                        "hdr-refresh",
                        if syncing { "同步中…" } else { "刷新" },
                        ButtonVariant::Secondary,
                        ButtonSize::Sm,
                        !syncing,
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if !syncing {
                            this.sync_now(false);
                            cx.notify();
                        }
                    })),
                )
                .child(
                    action_button(
                        "hdr-settings",
                        "设置",
                        ButtonVariant::Secondary,
                        ButtonSize::Sm,
                        true,
                    )
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.open_settings_in_window(window, cx);
                    })),
                ),
        )
        .into_any_element()
}
