//! Typed errors for cross-platform `WebView` hosting.

use thiserror::Error;

#[derive(Debug, Error)]
pub enum WebViewError {
    #[error("WebView2 Runtime is not installed and no portable webview2-runtime/ folder was found")]
    RuntimeMissing,
    #[error("no graphical display server (X11 or Wayland) is available")]
    UnsupportedDisplay,
    #[error("failed to resolve native window handle: {0}")]
    WindowHandle(String),
    #[error("WebView build failed: {0}")]
    BuildFailed(#[from] wry::Error),
    #[error("session storage error: {0}")]
    Storage(#[from] ils_storage::StorageError),
    #[error("WebView script evaluation failed: {0}")]
    EvalFailed(String),
}
