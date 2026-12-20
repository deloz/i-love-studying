//! Linux `WebKitGTK` host supporting X11/XWayland embedding and pure Wayland
//! companion-window mode, with SQLite cookie persistence and ITP disabled.

use std::path::Path;

use crossbeam_channel::Sender;
use gtk::prelude::{GtkWindowExt, WidgetExt};
use ils_engine::{EngineMsg, WebViewLifecycleEvent};
use ils_platform::LinuxDisplayMode;
use raw_window_handle::{HasWindowHandle, RawWindowHandle, WindowHandle, XlibWindowHandle};
use webkit2gtk::{
    CookieAcceptPolicy, CookieManagerExt, CookiePersistentStorage, WebContextExt, WebViewExt,
    WebsiteDataManagerExt,
};
use wry::{WebContext, WebView, WebViewBuilder, WebViewBuilderExtUnix, WebViewExtUnix};

use crate::bounds::WebViewBounds;
use crate::error::WebViewError;
use crate::platform::glib_pump::GlibPump;

/// Platform-specific state retained for a Linux `WebKitGTK` instance.
pub(crate) struct PlatformState {
    pub(crate) companion_window: Option<gtk::Window>,
    pub(crate) _pump: GlibPump,
    pub(crate) is_companion: bool,
}

impl std::fmt::Debug for PlatformState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PlatformState")
            .field("is_companion", &self.is_companion)
            .finish_non_exhaustive()
    }
}

/// Create a persistent `WebContext` anchored to the application's `WebKitGTK` data directory.
pub(crate) fn create_context(data_dir: Option<&Path>) -> WebContext {
    WebContext::new(data_dir.map(Path::to_path_buf))
}

struct XlibWindowAdapter {
    raw: RawWindowHandle,
}

impl XlibWindowAdapter {
    fn from_parent(parent: &impl HasWindowHandle) -> Result<Self, WebViewError> {
        let handle = parent
            .window_handle()
            .map_err(|err| WebViewError::WindowHandle(err.to_string()))?;
        let raw = match handle.as_raw() {
            RawWindowHandle::Xcb(xcb) => RawWindowHandle::Xlib(XlibWindowHandle::new(
                std::ffi::c_ulong::from(xcb.window.get()),
            )),
            other => other,
        };
        Ok(Self { raw })
    }
}

impl HasWindowHandle for XlibWindowAdapter {
    fn window_handle(&self) -> Result<WindowHandle<'_>, raw_window_handle::HandleError> {
        // SAFETY: `self.raw` borrows the live parent window handle for the duration of `build_as_child`.
        Ok(unsafe { WindowHandle::borrow_raw(self.raw) })
    }
}

/// Build the `WebKitGTK` webview either embedded in the X11 parent or inside a
/// companion GTK window on pure Wayland compositors.
pub(crate) fn build_linux(
    builder: WebViewBuilder<'_>,
    parent: &impl HasWindowHandle,
    data_dir: Option<&Path>,
    display_mode: &LinuxDisplayMode,
    engine_tx: Sender<EngineMsg>,
    ui_tx: async_channel::Sender<ils_engine::UiWakeup>,
) -> Result<(WebView, PlatformState), WebViewError> {
    let (webview, companion_window, is_companion) = match display_mode {
        LinuxDisplayMode::EmbeddedX11 { .. } => {
            let adapter = XlibWindowAdapter::from_parent(parent)?;
            let wv = builder.build_as_child(&adapter)?;
            // Reconcile initial bounds because `build_as_child` uses X11 scale factor
            // while subsequent `set_bounds` calls use GTK's scale factor.
            let initial = WebViewBounds {
                x: 0.0,
                y: 0.0,
                width: 960.0,
                height: 640.0,
                scale_factor: 1.0,
            };
            let _ = wv.set_bounds(initial.to_wry_rect());
            (wv, None, false)
        }
        LinuxDisplayMode::CompanionWayland { .. } => {
            let window = gtk::Window::new(gtk::WindowType::Toplevel);
            window.set_title("我爱学习 · 浏览器");
            window.set_icon_name(Some("i-love-studying"));
            window.set_default_size(1100, 740);
            window.set_decorated(true);
            let wv = builder.build_gtk(&window)?;
            window.show_all();
            (wv, Some(window), true)
        }
        LinuxDisplayMode::Headless => {
            return Err(WebViewError::UnsupportedDisplay);
        }
    };

    configure_webkit_persistence(&webview, data_dir, engine_tx);

    let pump = GlibPump::start(ui_tx);
    Ok((
        webview,
        PlatformState {
            companion_window,
            _pump: pump,
            is_companion,
        },
    ))
}

/// Disable ITP and switch `WebKitGTK` cookie storage from text to SQLite.
fn configure_webkit_persistence(
    webview: &WebView,
    data_dir: Option<&Path>,
    engine_tx: Sender<EngineMsg>,
) {
    let webkit_view = webview.webview();
    if let Some(ctx) = webkit_view.context() {
        if let Some(data_mgr) = ctx.website_data_manager() {
            data_mgr.set_itp_enabled(false);
        }
        if let Some(cookie_mgr) = ctx.cookie_manager() {
            cookie_mgr.set_accept_policy(CookieAcceptPolicy::Always);
            if let Some(dir) = data_dir {
                let sqlite_path = dir.join("cookies.sqlite");
                if let Some(path_str) = sqlite_path.to_str() {
                    cookie_mgr.set_persistent_storage(path_str, CookiePersistentStorage::Sqlite);
                }
            }
        }
    }
    webkit_view.connect_web_process_terminated(move |_view, reason| {
        tracing::warn!(?reason, "WebKitGTK web process terminated");
        let _ = engine_tx.send(EngineMsg::WebViewEvent(
            WebViewLifecycleEvent::ProcessTerminated,
        ));
    });
}
