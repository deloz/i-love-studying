//! Linux display server detection supporting X11/XWayland embedded mode and
//! pure Wayland companion-window mode.

use std::ffi::OsString;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LinuxDisplayMode {
    /// Embed `WebKitGTK` as a child window inside GPUI on X11 or `XWayland`.
    EmbeddedX11 { display: OsString },
    /// Run GPUI natively on Wayland and host `WebKitGTK` in a companion GTK window.
    CompanionWayland { wayland_display: OsString },
    /// Neither X11 nor Wayland display socket is configured.
    Headless,
}

/// Pure, testable display server selection helper.
///
/// Prefers `DISPLAY` (X11 / `XWayland`) for single-window embedding unless
/// `ILS_DISPLAY_BACKEND=wayland` is explicitly set. Falls back cleanly to
/// `CompanionWayland` when only `WAYLAND_DISPLAY` is available.
#[must_use]
pub fn detect_linux_display_from(
    display: Option<OsString>,
    wayland_display: Option<OsString>,
    force_mode: Option<&str>,
) -> LinuxDisplayMode {
    let display = display.filter(|v| !v.is_empty());
    let wayland = wayland_display.filter(|v| !v.is_empty());
    let forced = force_mode
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_ascii_lowercase);

    match forced.as_deref() {
        Some("wayland") => {
            if let Some(wl) = wayland {
                return LinuxDisplayMode::CompanionWayland {
                    wayland_display: wl,
                };
            }
        }
        Some("x11") => {
            if let Some(d) = display {
                return LinuxDisplayMode::EmbeddedX11 { display: d };
            }
        }
        _ => {}
    }

    if let Some(d) = display {
        LinuxDisplayMode::EmbeddedX11 { display: d }
    } else if let Some(wl) = wayland {
        LinuxDisplayMode::CompanionWayland {
            wayland_display: wl,
        }
    } else {
        LinuxDisplayMode::Headless
    }
}

/// Detect the active Linux display server from the process environment.
#[must_use]
pub fn detect_linux_display() -> LinuxDisplayMode {
    let force_owned = std::env::var("ILS_DISPLAY_BACKEND").ok();
    detect_linux_display_from(
        std::env::var_os("DISPLAY"),
        std::env::var_os("WAYLAND_DISPLAY"),
        force_owned.as_deref(),
    )
}

#[cfg(test)]
mod tests;
