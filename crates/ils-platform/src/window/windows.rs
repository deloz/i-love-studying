use std::ptr::{null, without_provenance};

use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use windows_sys::Win32::Foundation::{HANDLE, HMODULE, HWND, LPARAM, WPARAM};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::HiDpi::{GetDpiForWindow, GetSystemMetricsForDpi};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    GetSystemMetrics, ICON_BIG, ICON_SMALL, IMAGE_ICON, IsIconic, IsWindow, IsWindowVisible,
    LR_DEFAULTSIZE, LR_SHARED, LoadImageW, SHOW_WINDOW_CMD, SM_CXICON, SM_CXSMICON, SM_CYICON,
    SM_CYSMICON, SW_HIDE, SW_RESTORE, SW_SHOW, SYSTEM_METRICS_INDEX, SendMessageW, ShowWindow,
    WM_SETICON,
};

pub(crate) const APP_ICON_RESOURCE_ID: u16 = 1;

pub(crate) const fn restore_show_cmd(is_iconic: bool, is_visible: bool) -> Option<SHOW_WINDOW_CMD> {
    if is_iconic {
        Some(SW_RESTORE)
    } else if !is_visible {
        Some(SW_SHOW)
    } else {
        None
    }
}

fn extract_hwnd(window: &impl HasWindowHandle) -> Option<HWND> {
    let handle = window.window_handle().ok()?;
    match handle.as_raw() {
        RawWindowHandle::Win32(win32) => Some(win32.hwnd.get() as HWND),
        _ => None,
    }
}

pub(crate) fn hide_native_window(window: &impl HasWindowHandle) -> bool {
    let Some(hwnd) = extract_hwnd(window) else {
        return false;
    };
    // SAFETY: Validate that `hwnd` still refers to a live window before calling Win32 APIs.
    if unsafe { IsWindow(hwnd) } == 0 {
        return false;
    }
    // SAFETY: `hwnd` is verified live above; `SW_HIDE` hides it without minimizing.
    unsafe {
        ShowWindow(hwnd, SW_HIDE);
    }
    true
}

pub(crate) fn show_native_window(window: &impl HasWindowHandle) -> bool {
    let Some(hwnd) = extract_hwnd(window) else {
        return false;
    };
    // SAFETY: Validate that `hwnd` still refers to a live window before calling Win32 APIs.
    if unsafe { IsWindow(hwnd) } == 0 {
        return false;
    }
    // SAFETY: `hwnd` is verified live above.
    let is_iconic = unsafe { IsIconic(hwnd) } != 0;
    // SAFETY: `hwnd` is verified live above.
    let is_visible = unsafe { IsWindowVisible(hwnd) } != 0;
    if let Some(cmd) = restore_show_cmd(is_iconic, is_visible) {
        // SAFETY: `hwnd` is verified live above and `cmd` is a valid `SW_*` command.
        unsafe {
            ShowWindow(hwnd, cmd);
        }
        true
    } else {
        false
    }
}

fn icon_metric(dpi: u32, metric: SYSTEM_METRICS_INDEX) -> i32 {
    // SAFETY: `metric` is a valid `SM_*` icon metric and `dpi` is a positive DPI value.
    let scaled = unsafe { GetSystemMetricsForDpi(metric, dpi) };
    if scaled > 0 {
        return scaled;
    }
    // SAFETY: `metric` is a valid `SM_*` icon metric.
    unsafe { GetSystemMetrics(metric) }.max(0)
}

fn load_shared_icon(module: HMODULE, resource_id: u16, width: i32, height: i32) -> HANDLE {
    let flags = if width == 0 || height == 0 {
        LR_DEFAULTSIZE | LR_SHARED
    } else {
        LR_SHARED
    };
    let name = without_provenance::<u16>(usize::from(resource_id));
    // SAFETY: `module` is a live module handle, `name` is `MAKEINTRESOURCEW(resource_id)`,
    // and `LR_SHARED` hands icon lifetime management to the OS.
    unsafe { LoadImageW(module, name, IMAGE_ICON, width, height, flags) }
}

pub(crate) fn apply_window_icons(hwnd: HWND, big_icon: HANDLE, small_icon: HANDLE) -> bool {
    // SAFETY: Validate that `hwnd` still refers to a live window before sending messages.
    if unsafe { IsWindow(hwnd) } == 0 {
        return false;
    }
    let mut applied = false;
    if !big_icon.is_null() {
        // SAFETY: `hwnd` is verified live and `big_icon` is a non-null icon handle.
        unsafe {
            SendMessageW(hwnd, WM_SETICON, ICON_BIG as WPARAM, big_icon as LPARAM);
        }
        applied = true;
    }
    if !small_icon.is_null() {
        // SAFETY: `hwnd` is verified live and `small_icon` is a non-null icon handle.
        unsafe {
            SendMessageW(hwnd, WM_SETICON, ICON_SMALL as WPARAM, small_icon as LPARAM);
        }
        applied = true;
    }
    applied
}

pub(crate) fn apply_native_window_icon(window: &impl HasWindowHandle) -> bool {
    let Some(hwnd) = extract_hwnd(window) else {
        return false;
    };
    // SAFETY: Validate that `hwnd` still refers to a live window before calling Win32 APIs.
    if unsafe { IsWindow(hwnd) } == 0 {
        return false;
    }
    // SAFETY: Passing `null()` returns the current executable module handle.
    let module = unsafe { GetModuleHandleW(null()) };
    if module.is_null() {
        return false;
    }
    // SAFETY: `hwnd` is verified live above.
    let raw_dpi = unsafe { GetDpiForWindow(hwnd) };
    let dpi = if raw_dpi == 0 { 96 } else { raw_dpi };

    let big_w = icon_metric(dpi, SM_CXICON);
    let big_h = icon_metric(dpi, SM_CYICON);
    let small_w = icon_metric(dpi, SM_CXSMICON);
    let small_h = icon_metric(dpi, SM_CYSMICON);

    let big_icon = load_shared_icon(module, APP_ICON_RESOURCE_ID, big_w, big_h);
    let small_icon = load_shared_icon(module, APP_ICON_RESOURCE_ID, small_w, small_h);
    apply_window_icons(hwnd, big_icon, small_icon)
}
