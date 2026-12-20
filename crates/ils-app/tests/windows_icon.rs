#![cfg(target_os = "windows")]

use std::ffi::OsStr;
use std::mem::size_of;
use std::os::windows::ffi::OsStrExt;
use std::ptr::{null_mut, without_provenance};

use windows_sys::Win32::Foundation::{FreeLibrary, HMODULE};
use windows_sys::Win32::Graphics::Gdi::{BITMAP, DeleteObject, GetObjectW};
use windows_sys::Win32::System::LibraryLoader::{
    FindResourceW, LOAD_LIBRARY_AS_DATAFILE, LoadLibraryExW,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    DestroyIcon, GetIconInfo, HICON, ICONINFO, IMAGE_ICON, LoadImageW, RT_GROUP_ICON, RT_MANIFEST,
};

struct DataModule(HMODULE);

impl Drop for DataModule {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: `self.0` was returned by `LoadLibraryExW` and is freed once on drop.
            unsafe {
                FreeLibrary(self.0);
            }
        }
    }
}

struct OwnedIcon(HICON);

impl Drop for OwnedIcon {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: `self.0` was returned by `LoadImageW` without `LR_SHARED`.
            unsafe {
                DestroyIcon(self.0);
            }
        }
    }
}

struct IconBitmaps(ICONINFO);

impl Drop for IconBitmaps {
    fn drop(&mut self) {
        if !self.0.hbmColor.is_null() {
            // SAFETY: `hbmColor` is an owned bitmap returned by `GetIconInfo`.
            unsafe {
                DeleteObject(self.0.hbmColor);
            }
        }
        if !self.0.hbmMask.is_null() {
            // SAFETY: `hbmMask` is an owned bitmap returned by `GetIconInfo`.
            unsafe {
                DeleteObject(self.0.hbmMask);
            }
        }
    }
}

#[test]
fn exe_embeds_app_icon_and_preserves_manifest() {
    let exe_path = env!("CARGO_BIN_EXE_i-love-studying");
    let wide_path: Vec<u16> = OsStr::new(exe_path)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();

    // SAFETY: `wide_path` is NUL-terminated and loaded strictly as a data file.
    let module = DataModule(unsafe {
        LoadLibraryExW(wide_path.as_ptr(), null_mut(), LOAD_LIBRARY_AS_DATAFILE)
    });
    assert!(
        !module.0.is_null(),
        "failed to load executable as datafile: {exe_path}"
    );

    let resource_id = without_provenance::<u16>(1);
    // SAFETY: `module.0` is a valid datafile module and `resource_id` is `MAKEINTRESOURCEW(1)`.
    let group_icon = unsafe { FindResourceW(module.0, resource_id, RT_GROUP_ICON) };
    assert!(
        !group_icon.is_null(),
        "expected RT_GROUP_ICON #1 to be embedded in {exe_path}"
    );

    // SAFETY: `module.0` is a valid datafile module and `resource_id` is `MAKEINTRESOURCEW(1)`.
    let manifest = unsafe { FindResourceW(module.0, resource_id, RT_MANIFEST) };
    assert!(
        !manifest.is_null(),
        "expected RT_MANIFEST #1 from gpui to remain embedded in {exe_path}"
    );

    for size in [16_i32, 32, 48, 128] {
        // SAFETY: `module.0` is valid and `LoadImageW` returns an unshared icon when flags == 0.
        let icon =
            OwnedIcon(unsafe { LoadImageW(module.0, resource_id, IMAGE_ICON, size, size, 0) });
        assert!(
            !icon.0.is_null(),
            "failed to load {size}x{size} icon resource #1 from {exe_path}"
        );

        let mut raw_info = ICONINFO::default();
        // SAFETY: `icon.0` is a live `HICON` and `raw_info` is writable.
        let got_info = unsafe { GetIconInfo(icon.0, &raw mut raw_info) };
        let info = IconBitmaps(raw_info);
        assert_ne!(got_info, 0, "GetIconInfo failed for {size}x{size} icon");
        assert!(
            !info.0.hbmColor.is_null(),
            "expected color bitmap for {size}x{size} icon"
        );

        let mut bitmap = BITMAP::default();
        let bitmap_bytes = i32::try_from(size_of::<BITMAP>()).unwrap_or(0);
        // SAFETY: `info.0.hbmColor` is a valid bitmap handle and `bitmap` matches `bitmap_bytes`.
        let copied = unsafe { GetObjectW(info.0.hbmColor, bitmap_bytes, (&raw mut bitmap).cast()) };
        assert!(copied > 0, "GetObjectW failed for {size}x{size} icon");
        assert_eq!(bitmap.bmWidth, size, "unexpected icon width");
        assert_eq!(bitmap.bmHeight, size, "unexpected icon height");
    }
}
