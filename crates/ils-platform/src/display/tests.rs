use std::ffi::OsString;

use super::*;

#[test]
fn prefers_x11_or_xwayland_when_both_are_present() {
    let mode = detect_linux_display_from(
        Some(OsString::from(":0")),
        Some(OsString::from("wayland-0")),
        None,
    );
    assert_eq!(
        mode,
        LinuxDisplayMode::EmbeddedX11 {
            display: OsString::from(":0")
        }
    );
}

#[test]
fn falls_back_to_companion_wayland_without_display() {
    let mode = detect_linux_display_from(None, Some(OsString::from("wayland-1")), None);
    assert_eq!(
        mode,
        LinuxDisplayMode::CompanionWayland {
            wayland_display: OsString::from("wayland-1")
        }
    );
}

#[test]
fn respects_explicit_wayland_override() {
    let mode = detect_linux_display_from(
        Some(OsString::from(":0")),
        Some(OsString::from("wayland-0")),
        Some("wayland"),
    );
    assert_eq!(
        mode,
        LinuxDisplayMode::CompanionWayland {
            wayland_display: OsString::from("wayland-0")
        }
    );
}

#[test]
fn reports_headless_when_no_display_socket_exists() {
    assert_eq!(
        detect_linux_display_from(None, None, None),
        LinuxDisplayMode::Headless
    );
    assert_eq!(
        detect_linux_display_from(Some(OsString::new()), Some(OsString::new()), None),
        LinuxDisplayMode::Headless
    );
}
