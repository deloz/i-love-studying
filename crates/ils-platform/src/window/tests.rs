use raw_window_handle::{HandleError, HasWindowHandle, WindowHandle};

use super::{apply_native_window_icon, hide_native_window, show_native_window};

struct UnavailableWindow;

impl HasWindowHandle for UnavailableWindow {
    fn window_handle(&self) -> Result<WindowHandle<'_>, HandleError> {
        Err(HandleError::Unavailable)
    }
}

#[test]
fn unavailable_handle_returns_false() {
    assert!(!apply_native_window_icon(&UnavailableWindow));
    assert!(!hide_native_window(&UnavailableWindow));
    assert!(!show_native_window(&UnavailableWindow));
}

#[cfg(not(target_os = "windows"))]
#[test]
fn non_windows_returns_false() {
    assert!(!apply_native_window_icon(&UnavailableWindow));
    assert!(!hide_native_window(&UnavailableWindow));
    assert!(!show_native_window(&UnavailableWindow));
}

#[cfg(target_os = "windows")]
mod win32_checks {
    use std::num::NonZeroIsize;
    use std::ptr::{null, null_mut};

    use raw_window_handle::{
        HandleError, HasWindowHandle, RawWindowHandle, Win32WindowHandle, WindowHandle,
    };
    use windows_sys::Win32::Foundation::{HWND, WPARAM};
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DestroyWindow, ICON_BIG, ICON_SMALL, IDI_APPLICATION, IMAGE_ICON,
        IsIconic, IsWindow, IsWindowVisible, IsZoomed, LR_SHARED, LoadImageW, SW_MAXIMIZE,
        SW_MINIMIZE, SW_RESTORE, SW_SHOW, SW_SHOWNOACTIVATE, SendMessageW, ShowWindow, WM_GETICON,
        WS_EX_NOACTIVATE, WS_OVERLAPPEDWINDOW,
    };

    use super::super::windows::{apply_window_icons, restore_show_cmd};
    use super::super::{hide_native_window, show_native_window};

    struct RawHwnd(HWND);

    fn borrow_hwnd<'a>(hwnd: HWND) -> Result<WindowHandle<'a>, HandleError> {
        let Some(non_zero) = NonZeroIsize::new(hwnd as isize) else {
            return Err(HandleError::Unavailable);
        };
        let raw = RawWindowHandle::Win32(Win32WindowHandle::new(non_zero));
        // SAFETY: Tests only pass handles owned by the current test scope.
        Ok(unsafe { WindowHandle::borrow_raw(raw) })
    }

    impl HasWindowHandle for RawHwnd {
        fn window_handle(&self) -> Result<WindowHandle<'_>, HandleError> {
            borrow_hwnd(self.0)
        }
    }

    struct TestWindow(HWND);

    impl TestWindow {
        fn create() -> Self {
            let class_name: Vec<u16> = "STATIC\0".encode_utf16().collect();
            let title: Vec<u16> = "ils-window-test\0".encode_utf16().collect();
            // SAFETY: Passing `null()` returns the current module handle.
            let instance = unsafe { GetModuleHandleW(null()) };
            // SAFETY: Class and title buffers are NUL-terminated for the call duration.
            let hwnd = unsafe {
                CreateWindowExW(
                    WS_EX_NOACTIVATE,
                    class_name.as_ptr(),
                    title.as_ptr(),
                    WS_OVERLAPPEDWINDOW,
                    0,
                    0,
                    240,
                    160,
                    null_mut(),
                    null_mut(),
                    instance,
                    null(),
                )
            };
            assert!(!hwnd.is_null(), "CreateWindowExW returned null HWND");
            Self(hwnd)
        }
    }

    impl HasWindowHandle for TestWindow {
        fn window_handle(&self) -> Result<WindowHandle<'_>, HandleError> {
            borrow_hwnd(self.0)
        }
    }

    impl Drop for TestWindow {
        fn drop(&mut self) {
            // SAFETY: Only destroy `self.0` if it is still a live window.
            unsafe {
                if IsWindow(self.0) != 0 {
                    DestroyWindow(self.0);
                }
            }
        }
    }

    #[test]
    fn restore_show_cmd_handles_all_visibility_states() {
        assert_eq!(restore_show_cmd(true, true), Some(SW_RESTORE));
        assert_eq!(restore_show_cmd(true, false), Some(SW_RESTORE));
        assert_eq!(restore_show_cmd(false, false), Some(SW_SHOW));
        assert_eq!(restore_show_cmd(false, true), None);
    }

    #[test]
    fn win32_hide_and_show_preserve_state_without_minimizing() {
        let win = TestWindow::create();
        let hwnd = win.0;

        // SAFETY: `hwnd` is alive for the duration of this test.
        unsafe {
            ShowWindow(hwnd, SW_SHOWNOACTIVATE);
            assert_ne!(IsWindowVisible(hwnd), 0);
            assert_eq!(IsIconic(hwnd), 0);
        }

        assert!(hide_native_window(&win));
        // SAFETY: `hwnd` is alive for the duration of this test.
        unsafe {
            assert_eq!(IsWindowVisible(hwnd), 0);
            assert_eq!(IsIconic(hwnd), 0);
        }

        assert!(show_native_window(&win));
        // SAFETY: `hwnd` is alive for the duration of this test.
        unsafe {
            assert_ne!(IsWindowVisible(hwnd), 0);
            assert_eq!(IsIconic(hwnd), 0);
        }
        assert!(!show_native_window(&win));

        // Maximize, hide, and restore should preserve the maximized state.
        // SAFETY: `hwnd` is alive for the duration of this test.
        unsafe {
            ShowWindow(hwnd, SW_MAXIMIZE);
            assert_ne!(IsZoomed(hwnd), 0);
        }
        assert!(hide_native_window(&win));
        // SAFETY: `hwnd` is alive for the duration of this test.
        unsafe {
            assert_eq!(IsWindowVisible(hwnd), 0);
        }
        assert!(show_native_window(&win));
        // SAFETY: `hwnd` is alive for the duration of this test.
        unsafe {
            assert_ne!(IsWindowVisible(hwnd), 0);
            assert_ne!(IsZoomed(hwnd), 0);
        }

        // Restore to normal, minimize, and verify show restores from iconic state.
        // SAFETY: `hwnd` is alive for the duration of this test.
        unsafe {
            ShowWindow(hwnd, SW_RESTORE);
            ShowWindow(hwnd, SW_MINIMIZE);
            assert_ne!(IsIconic(hwnd), 0);
        }
        assert!(show_native_window(&win));
        // SAFETY: `hwnd` is alive for the duration of this test.
        unsafe {
            assert_ne!(IsWindowVisible(hwnd), 0);
            assert_eq!(IsIconic(hwnd), 0);
        }

        // Minimize then hide (e.g. closing from taskbar while minimized) still restores cleanly.
        // SAFETY: `hwnd` is alive for the duration of this test.
        unsafe {
            ShowWindow(hwnd, SW_MINIMIZE);
            assert_ne!(IsIconic(hwnd), 0);
        }
        assert!(hide_native_window(&win));
        // SAFETY: `hwnd` is alive for the duration of this test.
        unsafe {
            assert_eq!(IsWindowVisible(hwnd), 0);
            assert_ne!(IsIconic(hwnd), 0);
        }
        assert!(show_native_window(&win));
        // SAFETY: `hwnd` is alive for the duration of this test.
        unsafe {
            assert_ne!(IsWindowVisible(hwnd), 0);
            assert_eq!(IsIconic(hwnd), 0);
        }

        // Destroyed handles must safely return `false`.
        let stale = RawHwnd(hwnd);
        // SAFETY: `hwnd` is owned by `win`; `TestWindow::drop` guards with `IsWindow`.
        unsafe {
            DestroyWindow(hwnd);
        }
        assert!(!hide_native_window(&stale));
        assert!(!show_native_window(&stale));
    }

    #[test]
    fn win32_apply_window_icons_sets_big_and_small_icons() {
        let win = TestWindow::create();
        let hwnd = win.0;

        // SAFETY: Loading built-in shared system icons does not transfer ownership.
        let big = unsafe { LoadImageW(null_mut(), IDI_APPLICATION, IMAGE_ICON, 32, 32, LR_SHARED) };
        // SAFETY: Loading built-in shared system icons does not transfer ownership.
        let small =
            unsafe { LoadImageW(null_mut(), IDI_APPLICATION, IMAGE_ICON, 16, 16, LR_SHARED) };
        assert!(!big.is_null());
        assert!(!small.is_null());

        assert!(apply_window_icons(hwnd, big, small));
        // SAFETY: `hwnd` is alive for the duration of this test.
        let got_big = unsafe { SendMessageW(hwnd, WM_GETICON, ICON_BIG as WPARAM, 0) };
        // SAFETY: `hwnd` is alive for the duration of this test.
        let got_small = unsafe { SendMessageW(hwnd, WM_GETICON, ICON_SMALL as WPARAM, 0) };
        assert_eq!(got_big, big as isize);
        assert_eq!(got_small, small as isize);

        // Passing null handles must be a no-op and preserve existing icons.
        assert!(!apply_window_icons(hwnd, null_mut(), null_mut()));
        assert_eq!(
            // SAFETY: `hwnd` is alive for the duration of this test.
            unsafe { SendMessageW(hwnd, WM_GETICON, ICON_BIG as WPARAM, 0) },
            big as isize
        );
        assert_eq!(
            // SAFETY: `hwnd` is alive for the duration of this test.
            unsafe { SendMessageW(hwnd, WM_GETICON, ICON_SMALL as WPARAM, 0) },
            small as isize
        );

        // Destroyed windows must safely return `false`.
        // SAFETY: `hwnd` is owned by `win`; `TestWindow::drop` guards with `IsWindow`.
        unsafe {
            DestroyWindow(hwnd);
        }
        assert!(!apply_window_icons(hwnd, big, small));
    }
}
