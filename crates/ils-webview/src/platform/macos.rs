//! macOS `WKWebView` persistent data-store and termination-handler configuration.

use crossbeam_channel::Sender;
use ils_engine::{EngineMsg, WebViewLifecycleEvent};
use wry::{WebViewBuilder, WebViewBuilderExtDarwin};

/// Fixed UUID bytes identifying this app's persistent `WKWebsiteDataStore` on macOS 14+.
///
/// `WebContext::new(Some(dir))` is a no-op on macOS; without a stable identifier
/// `WKWebView` uses the shared default store instead of an isolated persistent store.
const ILS_DARWIN_DATA_STORE_ID: [u8; 16] = [
    0x69, 0x6c, 0x73, 0x2d, 0x73, 0x74, 0x75, 0x64, 0x79, 0x2d, 0x76, 0x31, 0x00, 0x00, 0x00, 0x01,
];

/// Platform-specific state retained for the lifetime of a macOS `WKWebView` instance.
#[derive(Debug, Default)]
pub(crate) struct PlatformState;

/// Apply `WKWebView` data store identifier, first-mouse click-through, and crash handler.
pub(crate) fn configure_macos(
    builder: WebViewBuilder<'_>,
    engine_tx: Sender<EngineMsg>,
) -> WebViewBuilder<'_> {
    builder
        .with_data_store_identifier(ILS_DARWIN_DATA_STORE_ID)
        .with_accept_first_mouse(true)
        .with_on_web_content_process_terminate_handler(move || {
            tracing::warn!("WKWebView web content process terminated");
            let _ = engine_tx.send(EngineMsg::WebViewEvent(
                WebViewLifecycleEvent::ProcessTerminated,
            ));
        })
}
