//! Cross-platform native window visibility and icon helpers.

use raw_window_handle::HasWindowHandle;

#[cfg(target_os = "windows")]
mod windows;

/// Apply the embedded application icon to a native window at its current DPI.
///
/// Returns `true` when the platform backend applied at least one icon handle,
/// or `false` when unavailable or unsupported on the current platform.
pub fn apply_native_window_icon(window: &impl HasWindowHandle) -> bool {
    #[cfg(target_os = "windows")]
    {
        windows::apply_native_window_icon(window)
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = window;
        false
    }
}

/// Hide the native window from the desktop and taskbar without minimizing it.
///
/// Returns `true` when the platform backend hid the window natively, or `false`
/// when the caller should fall back to framework-level hiding.
#[must_use]
pub fn hide_native_window(window: &impl HasWindowHandle) -> bool {
    #[cfg(target_os = "windows")]
    {
        windows::hide_native_window(window)
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = window;
        false
    }
}

/// Restore a hidden or minimized native window while preserving maximized state.
///
/// Returns `true` when a native visibility transition was performed.
pub fn show_native_window(window: &impl HasWindowHandle) -> bool {
    #[cfg(target_os = "windows")]
    {
        windows::show_native_window(window)
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = window;
        false
    }
}

#[cfg(test)]
mod tests;
