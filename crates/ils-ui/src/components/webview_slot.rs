//! `WebView` slot component backed by a `gpui::canvas` prepaint bounds probe.

use gpui::{AnyElement, Context, FontWeight, canvas, div, prelude::*, px, rgb};
use ils_webview::WebViewBounds;

use crate::app_view::RootView;
use crate::components::{ButtonSize, ButtonVariant, action_button};
use crate::theme::{
    COLOR_AMBER_HOVER, COLOR_AMBER_SOFT, COLOR_BORDER, COLOR_CARD, COLOR_MUTED, COLOR_NOTICE_BG,
    COLOR_NOTICE_TEXT, COLOR_ROOT, COLOR_TEXT_BRIGHT,
};

pub(crate) fn render_webview_slot(view: &RootView, cx: &mut Context<'_, RootView>) -> AnyElement {
    if let Some(error) = view.webview_error() {
        return render_error_fallback(error, cx);
    }
    if view.is_companion_webview() {
        return render_companion_placeholder(cx);
    }

    let slot_state = view.webview_slot_state();
    let ui_tx = view.ui_tx().clone();
    let probe = canvas(
        move |bounds, window, _cx| {
            let scale = f64::from(window.scale_factor());
            let next = WebViewBounds {
                x: f64::from(bounds.origin.x.as_f32()),
                y: f64::from(bounds.origin.y.as_f32()),
                width: f64::from(bounds.size.width.as_f32()),
                height: f64::from(bounds.size.height.as_f32()),
                scale_factor: scale,
            };
            // Never call into GPUI entity updates or native Win32/COM APIs during prepaint.
            if slot_state.borrow_mut().queue_bounds(next) {
                let _ = ui_tx.try_send(ils_engine::UiWakeup::SyncWebView);
            }
        },
        |_, (), _, _| {},
    )
    .size_full();

    div()
        .flex_1()
        .min_w(px(0.0))
        .h_full()
        .bg(rgb(COLOR_ROOT))
        .child(probe)
        .into_any_element()
}

fn render_companion_placeholder(cx: &mut Context<'_, RootView>) -> AnyElement {
    div()
        .flex_1()
        .min_w(px(0.0))
        .h_full()
        .bg(rgb(COLOR_ROOT))
        .flex()
        .items_center()
        .justify_center()
        .p_6()
        .child(
            div()
                .max_w(px(420.0))
                .p_5()
                .rounded_xl()
                .bg(rgb(COLOR_CARD))
                .border_1()
                .border_color(rgb(COLOR_BORDER))
                .shadow_lg()
                .flex()
                .flex_col()
                .gap_3()
                .child(
                    div()
                        .text_size(px(15.0))
                        .font_weight(FontWeight::BOLD)
                        .text_color(rgb(COLOR_TEXT_BRIGHT))
                        .child("独立浏览器窗口模式（Wayland）"),
                )
                .child(
                    div()
                        .text_size(px(12.5))
                        .text_color(rgb(COLOR_MUTED))
                        .child(
                            "当前 Linux 会话为纯 Wayland，内置浏览器运行在独立 GTK 窗口中，登录状态与播放控制已完全同步。",
                        ),
                )
                .child(
                    div().flex().flex_row().child(
                        action_button(
                            "show-companion-webview",
                            "唤出浏览器窗口",
                            ButtonVariant::Primary,
                            ButtonSize::Md,
                            true,
                        )
                        .on_click(cx.listener(|this, _, _, _cx| {
                            this.show_companion_webview();
                        })),
                    ),
                ),
        )
        .into_any_element()
}

fn render_error_fallback(error: &str, cx: &mut Context<'_, RootView>) -> AnyElement {
    let hint = if cfg!(target_os = "windows") {
        "请确认已安装 Microsoft Edge WebView2 Runtime（Evergreen），或将 Fixed Version 解压至程序同目录的 webview2-runtime/ 后重启应用。"
    } else if cfg!(target_os = "macos") {
        "请确认系统 WKWebView 组件正常后重试。"
    } else {
        "请确认图形会话（X11/Wayland）有效；若未使用官方 AppImage，请确认已安装 WebKitGTK 4.1 后重试。"
    };
    div()
        .flex_1()
        .min_w(px(0.0))
        .h_full()
        .bg(rgb(COLOR_ROOT))
        .flex()
        .items_center()
        .justify_center()
        .p_6()
        .child(
            div()
                .max_w(px(460.0))
                .p_5()
                .rounded_xl()
                .bg(rgb(COLOR_NOTICE_BG))
                .border_1()
                .border_color(rgb(COLOR_AMBER_SOFT))
                .shadow_lg()
                .flex()
                .flex_col()
                .gap_3()
                .child(
                    div()
                        .text_size(px(15.0))
                        .font_weight(FontWeight::BOLD)
                        .text_color(rgb(COLOR_AMBER_HOVER))
                        .child("⚠ 内置浏览器初始化失败"),
                )
                .child(
                    div()
                        .text_size(px(12.5))
                        .text_color(rgb(COLOR_NOTICE_TEXT))
                        .child(error.to_string()),
                )
                .child(
                    div()
                        .text_size(px(12.5))
                        .text_color(rgb(COLOR_MUTED))
                        .child(hint),
                )
                .child(
                    div().flex().flex_row().child(
                        action_button(
                            "retry-webview-reload",
                            "重试刷新",
                            ButtonVariant::Secondary,
                            ButtonSize::Md,
                            true,
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.reload_home();
                            cx.notify();
                        })),
                    ),
                ),
        )
        .into_any_element()
}
