//! Shared `WebView` builder configuration across Windows, macOS, and Linux.

use std::sync::{Arc, Mutex};

use crossbeam_channel::Sender;
use ils_domain::urls::is_allowed_in_app_url;
use ils_engine::{
    AgentMessage, ApiReply, EngineMsg, SharedState, UiWakeup, WebViewCmd, WebViewLifecycleEvent,
    parse_agent_message,
};
use wry::{
    BackgroundThrottlingPolicy, NewWindowResponse, PageLoadEvent, WebContext, WebViewBuilder,
};

use crate::bridge::ApiDispatchQueue;

#[cfg(target_os = "linux")]
pub(crate) mod glib_pump;
#[cfg(target_os = "linux")]
pub(crate) mod linux;
#[cfg(target_os = "macos")]
pub(crate) mod macos;
#[cfg(target_os = "windows")]
pub(crate) mod windows;

#[cfg(target_os = "linux")]
pub(crate) use linux::PlatformState;
#[cfg(target_os = "macos")]
pub(crate) use macos::PlatformState;
#[cfg(target_os = "windows")]
pub(crate) use windows::PlatformState;

pub(crate) const AGENT_JS: &str = include_str!("../../assets/agent.js");
pub(crate) const DARK_BG_RGBA: (u8, u8, u8, u8) = (0x0b, 0x12, 0x20, 0xff);

fn is_http_url(url: &str) -> bool {
    url.get(..7)
        .is_some_and(|prefix| prefix.eq_ignore_ascii_case("http://"))
        || url
            .get(..8)
            .is_some_and(|prefix| prefix.eq_ignore_ascii_case("https://"))
}

/// Build the common cross-platform `WebViewBuilder` configuration.
///
/// Starts on `about:blank` so persisted cookies can be restored before the
/// first real navigation to the school origin.
pub(crate) fn configure_base_builder<'a>(
    context: Option<&'a mut WebContext>,
    dispatch: &Arc<Mutex<ApiDispatchQueue>>,
    shared: SharedState,
    engine_tx: &Sender<EngineMsg>,
    ui_tx: async_channel::Sender<UiWakeup>,
) -> WebViewBuilder<'a> {
    let builder = match context {
        Some(ctx) => WebViewBuilder::new_with_web_context(ctx),
        None => WebViewBuilder::new(),
    };

    let ipc_dispatch = Arc::clone(dispatch);
    let ipc_engine_tx = engine_tx.clone();
    let ipc_ui_tx = ui_tx.clone();
    let load_dispatch = Arc::clone(dispatch);
    let load_engine_tx = engine_tx.clone();
    let nav_engine_tx = engine_tx.clone();
    let popup_engine_tx = engine_tx.clone();
    let nav_ui_tx = ui_tx;

    builder
        .with_url("about:blank")
        .with_background_color(DARK_BG_RGBA)
        .with_autoplay(true)
        .with_background_throttling(BackgroundThrottlingPolicy::Disabled)
        .with_initialization_script(AGENT_JS)
        .with_navigation_handler(move |url| {
            if is_http_url(&url) {
                let _ = nav_engine_tx.send(EngineMsg::WebViewEvent(
                    WebViewLifecycleEvent::NavigationStarting { url },
                ));
            }
            true
        })
        .with_new_window_req_handler(move |url, _features| {
            if is_allowed_in_app_url(&url) {
                tracing::info!(url, "redirecting popup URL into main WebView");
                let _ = popup_engine_tx.send(EngineMsg::WebViewEvent(
                    WebViewLifecycleEvent::PopupRedirected { url: url.clone() },
                ));
                let _ = nav_ui_tx.try_send(UiWakeup::WebViewCmd(WebViewCmd::Navigate(url)));
            } else {
                tracing::warn!(url, "blocked disallowed popup URL");
                let _ = popup_engine_tx.send(EngineMsg::WebViewEvent(
                    WebViewLifecycleEvent::PopupBlocked { url },
                ));
            }
            NewWindowResponse::Deny
        })
        .with_on_page_load_handler(move |event, url| match event {
            PageLoadEvent::Started => {
                if let Ok(mut queue) = load_dispatch.lock() {
                    queue.set_agent_ready(false);
                }
            }
            PageLoadEvent::Finished => {
                if is_http_url(&url) {
                    let _ = load_engine_tx.send(EngineMsg::WebViewEvent(
                        WebViewLifecycleEvent::PageLoadFinished { url },
                    ));
                }
            }
        })
        .with_ipc_handler(move |req| {
            let body = req.body();
            let Ok(msg) = parse_agent_message(body) else {
                tracing::debug!("ignored unparseable agent IPC payload");
                return;
            };
            let mut flush_needed = false;
            let mut delivered_direct = false;
            if let Ok(mut queue) = ipc_dispatch.lock() {
                match &msg {
                    AgentMessage::Hello { .. } | AgentMessage::Status(_) => {
                        queue.set_agent_ready(true);
                        flush_needed = true;
                    }
                    AgentMessage::ApiAck { id } => {
                        queue.mark_acked(*id);
                    }
                    AgentMessage::ApiResult {
                        id,
                        ok,
                        data,
                        error_kind,
                        message,
                    } => {
                        let parsed_id = match id {
                            serde_json::Value::Number(num) => num.as_u64(),
                            serde_json::Value::String(text) => text.parse::<u64>().ok(),
                            _ => None,
                        };
                        if let Some(call_id) = parsed_id {
                            queue.mark_completed(call_id);
                            let reply = if *ok {
                                ApiReply::Ok(data.clone().unwrap_or(serde_json::Value::Null))
                            } else {
                                ApiReply::Err {
                                    kind: error_kind
                                        .clone()
                                        .unwrap_or_else(|| "network".to_string()),
                                    message: message
                                        .clone()
                                        .unwrap_or_else(|| "请求失败".to_string()),
                                }
                            };
                            let _ = shared.deliver_api_reply(call_id, reply);
                            delivered_direct = true;
                        }
                    }
                    AgentMessage::Route { .. }
                    | AgentMessage::Event(_)
                    | AgentMessage::Pong
                    | AgentMessage::Unknown => {}
                }
            }
            if flush_needed {
                let _ = ipc_ui_tx.try_send(UiWakeup::WebViewCmd(WebViewCmd::Eval(String::new())));
            }
            if !delivered_direct {
                let _ = ipc_engine_tx.send(EngineMsg::Agent(msg));
            }
        })
}
