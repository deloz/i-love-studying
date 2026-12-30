//! Cross-platform `WebView` host wrapping `WebView2`, `WKWebView`, and `WebKitGTK`.
//!
//! Coordinates persistent school-domain cookies via `SessionVault`, dirty-checked
//! bounds updates, and callback-free API dispatch using `apiAck` handshakes.

pub mod bounds;
pub mod bridge;
mod error;
mod platform;
pub mod session;

use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Instant;

use crossbeam_channel::Sender;
use ils_engine::{EngineMsg, SharedState, UiWakeup, WebViewLifecycleEvent};
use ils_storage::SessionVault;
use raw_window_handle::{HasWindowHandle, RawWindowHandle, WindowHandle};
use wry::{WebContext, WebView};

pub use bounds::{BoundsTracker, WebViewBounds};
pub use bridge::ApiDispatchQueue;
pub use error::WebViewError;

/// Copied raw native window handle used outside GPUI's mutable `App` borrow
/// for `WebViewHost::create` and native window visibility transitions so
/// synchronous OS window messages never re-enter GPUI.
#[derive(Clone, Copy, Debug)]
pub struct NativeParentHandle {
    raw: RawWindowHandle,
}

impl NativeParentHandle {
    /// Snapshot the raw handle of a live parent window.
    pub fn from_parent(parent: &impl HasWindowHandle) -> Result<Self, WebViewError> {
        let handle = parent
            .window_handle()
            .map_err(|err| WebViewError::WindowHandle(err.to_string()))?;
        Ok(Self {
            raw: handle.as_raw(),
        })
    }
}

impl HasWindowHandle for NativeParentHandle {
    fn window_handle(&self) -> Result<WindowHandle<'_>, raw_window_handle::HandleError> {
        // SAFETY: Caller guarantees the parent window remains alive on the UI
        // thread for the lifetime of `RootView` and its wakeup task.
        Ok(unsafe { WindowHandle::borrow_raw(self.raw) })
    }
}

#[derive(Clone, Debug)]
pub struct WebViewHostConfig {
    pub data_dir: Option<PathBuf>,
    pub home_url: String,
}

pub struct WebViewHost {
    webview: WebView,
    _context: Option<Box<WebContext>>,
    #[allow(dead_code)]
    platform: platform::PlatformState,
    bounds: BoundsTracker,
    dispatch: Arc<Mutex<ApiDispatchQueue>>,
    engine_tx: Sender<EngineMsg>,
    vault: SessionVault,
    visible: bool,
    memory_low: bool,
    home_url: String,
}

impl std::fmt::Debug for WebViewHost {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("WebViewHost")
            .field("visible", &self.visible)
            .field("memory_low", &self.memory_low)
            .field("home_url", &self.home_url)
            .finish_non_exhaustive()
    }
}

impl WebViewHost {
    /// Create a platform-appropriate `WebView`, restore persisted cookies, and navigate home.
    pub fn create(
        parent: &impl HasWindowHandle,
        config: WebViewHostConfig,
        vault: SessionVault,
        shared: &SharedState,
        engine_tx: &Sender<EngineMsg>,
        ui_tx: async_channel::Sender<UiWakeup>,
    ) -> Result<Self, WebViewError> {
        let dispatch = Arc::new(Mutex::new(ApiDispatchQueue::new()));

        let (webview, context, platform) =
            build_platform_webview(parent, &config, &dispatch, shared.clone(), engine_tx, ui_tx)?;

        let mut host = Self {
            webview,
            _context: context,
            platform,
            bounds: BoundsTracker::default(),
            dispatch,
            engine_tx: engine_tx.clone(),
            vault,
            visible: true,
            memory_low: false,
            home_url: config.home_url,
        };

        let (restored_cookies, restore_error) = match host.restore_cookies() {
            Ok(count) => {
                tracing::info!(restored = count, "restored school cookies into WebView");
                (count, None)
            }
            Err(err) => {
                let message = err.to_string();
                tracing::warn!(error = %message, "failed to restore persisted cookies");
                (0, Some(message))
            }
        };

        host.load_url(&host.home_url);
        let _ = engine_tx.send(EngineMsg::WebViewEvent(WebViewLifecycleEvent::Ready {
            restored_cookies,
            restore_error,
        }));
        Ok(host)
    }

    /// Update native `WebView` bounds only when geometry changed meaningfully.
    pub fn sync_bounds(&mut self, next: WebViewBounds) {
        #[cfg(target_os = "linux")]
        if self.platform.is_companion {
            return;
        }
        if self.bounds.update(next)
            && let Err(err) = self.webview.set_bounds(next.to_wry_rect())
        {
            tracing::debug!(error = %err, "failed to update WebView bounds");
        }
    }

    /// Force the next `sync_bounds` call to reapply native geometry (e.g. after DPI change).
    pub fn invalidate_bounds(&mut self) {
        self.bounds.invalidate();
    }

    /// Toggle `WebView` visibility without destroying its session or DOM.
    pub fn set_visible(&mut self, visible: bool) {
        if self.visible == visible {
            return;
        }
        self.visible = visible;
        #[cfg(target_os = "linux")]
        if let Some(window) = &self.platform.companion_window {
            use gtk::prelude::WidgetExt;
            if visible {
                window.show();
            } else {
                window.hide();
            }
            return;
        }
        if let Err(err) = self.webview.set_visible(visible) {
            tracing::debug!(error = %err, visible, "failed to toggle WebView visibility");
        }
    }

    /// Hint the underlying browser engine to shed memory while hidden or minimized.
    pub fn set_memory_low(&mut self, low: bool) {
        if self.memory_low == low {
            return;
        }
        self.memory_low = low;
        #[cfg(target_os = "windows")]
        platform::windows::set_memory_low(&self.webview, low);
    }

    /// Navigate to `url`.
    pub fn load_url(&self, url: &str) {
        if let Err(err) = self.webview.load_url(url) {
            let error = err.to_string();
            tracing::warn!(url, error = %error, "failed to navigate WebView");
            let _ = self.engine_tx.send(EngineMsg::WebViewEvent(
                WebViewLifecycleEvent::NavigationFailed {
                    url: url.to_string(),
                    error,
                },
            ));
        }
    }

    /// Reload the current page.
    pub fn reload(&self) {
        if let Err(err) = self.webview.reload() {
            let error = err.to_string();
            tracing::warn!(error = %error, "failed to reload WebView");
            let url = self.webview.url().unwrap_or_else(|_| self.home_url.clone());
            let _ = self.engine_tx.send(EngineMsg::WebViewEvent(
                WebViewLifecycleEvent::NavigationFailed { url, error },
            ));
        }
    }

    /// Evaluate JavaScript in the main frame without relying on return callbacks.
    pub fn eval(&self, js: &str) {
        if js.is_empty() {
            return;
        }
        if let Err(err) = self.webview.evaluate_script(js) {
            tracing::debug!(error = %err, "WebView script evaluation failed");
        }
    }

    /// Enqueue an API call to dispatch once the page agent is ready.
    pub fn enqueue_api(&self, id: u64, url: String) {
        if let Ok(mut queue) = self.dispatch.lock() {
            queue.enqueue(id, url);
        }
        self.flush_api_queue();
    }

    /// Dispatch any pending or timed-out unacked API scripts to the page agent.
    pub fn flush_api_queue(&self) {
        let scripts = match self.dispatch.lock() {
            Ok(mut queue) => queue.collect_dispatch_scripts(Instant::now()),
            Err(_) => return,
        };
        for script in scripts {
            self.eval(&script);
        }
    }

    /// Earliest instant an unacked API call should be retried.
    #[must_use]
    pub fn next_retry_deadline(&self) -> Option<Instant> {
        self.dispatch.lock().ok()?.next_retry_deadline()
    }

    /// Restore school-domain cookies from the encrypted vault into the `WebView`.
    pub fn restore_cookies(&mut self) -> Result<usize, WebViewError> {
        session::restore_cookies_to_webview(&self.webview, &mut self.vault)
    }

    /// Persist valid school-domain cookies from the `WebView` into the vault if changed.
    pub fn snapshot_cookies(&mut self) -> Result<bool, WebViewError> {
        session::snapshot_cookies_from_webview(&self.webview, &mut self.vault)
    }

    /// Clear all stored cookies in the vault (e.g. on confirmed session expiry).
    pub fn clear_cookies_vault(&mut self) -> Result<(), WebViewError> {
        Ok(self.vault.clear()?)
    }

    /// Drain pending GLib/GTK events on Linux; no-op on Windows and macOS.
    pub fn drain_platform_events(&self) {
        #[cfg(target_os = "linux")]
        platform::glib_pump::GlibPump::drain_pending();
    }

    /// Returns `true` when running in pure Wayland companion-window mode on Linux.
    #[must_use]
    pub fn is_companion_window(&self) -> bool {
        #[cfg(target_os = "linux")]
        {
            self.platform.is_companion
        }
        #[cfg(not(target_os = "linux"))]
        {
            false
        }
    }

    /// Bring the companion browser window to the front on pure Wayland.
    pub fn show_companion(&self) {
        #[cfg(target_os = "linux")]
        if let Some(window) = &self.platform.companion_window {
            use gtk::prelude::GtkWindowExt;
            window.present();
        }
    }
}

#[cfg(target_os = "windows")]
fn build_platform_webview(
    parent: &impl HasWindowHandle,
    config: &WebViewHostConfig,
    dispatch: &Arc<Mutex<ApiDispatchQueue>>,
    shared: SharedState,
    engine_tx: &Sender<EngineMsg>,
    ui_tx: async_channel::Sender<UiWakeup>,
) -> Result<(WebView, Option<Box<WebContext>>, platform::PlatformState), WebViewError> {
    let portable_runtime = platform::windows::resolve_runtime()?;
    let mut ctx = Box::new(platform::windows::create_context(
        config.data_dir.as_deref(),
    ));
    let builder =
        platform::configure_base_builder(Some(&mut *ctx), dispatch, shared, engine_tx, ui_tx);
    let builder = platform::windows::configure_windows(
        builder,
        portable_runtime.as_deref(),
        config.data_dir.as_deref(),
    )?;
    let webview = builder.build_as_child(parent)?;
    Ok((webview, Some(ctx), platform::PlatformState))
}

#[cfg(target_os = "macos")]
fn build_platform_webview(
    parent: &impl HasWindowHandle,
    _config: &WebViewHostConfig,
    dispatch: &Arc<Mutex<ApiDispatchQueue>>,
    shared: SharedState,
    engine_tx: &Sender<EngineMsg>,
    ui_tx: async_channel::Sender<UiWakeup>,
) -> Result<(WebView, Option<Box<WebContext>>, platform::PlatformState), WebViewError> {
    let builder = platform::configure_base_builder(None, dispatch, shared, engine_tx, ui_tx);
    let builder = platform::macos::configure_macos(builder, engine_tx.clone());
    let webview = builder.build_as_child(parent)?;
    Ok((webview, None, platform::PlatformState))
}

#[cfg(target_os = "linux")]
fn build_platform_webview(
    parent: &impl HasWindowHandle,
    config: &WebViewHostConfig,
    dispatch: &Arc<Mutex<ApiDispatchQueue>>,
    shared: SharedState,
    engine_tx: &Sender<EngineMsg>,
    ui_tx: async_channel::Sender<UiWakeup>,
) -> Result<(WebView, Option<Box<WebContext>>, platform::PlatformState), WebViewError> {
    let display_mode = ils_platform::detect_linux_display();
    let mut ctx = Box::new(platform::linux::create_context(config.data_dir.as_deref()));
    let builder = platform::configure_base_builder(
        Some(&mut *ctx),
        dispatch,
        shared,
        engine_tx,
        ui_tx.clone(),
    );
    let (webview, state) = platform::linux::build_linux(
        builder,
        parent,
        config.data_dir.as_deref(),
        &display_mode,
        engine_tx.clone(),
        ui_tx,
    )?;
    Ok((webview, Some(ctx), state))
}
