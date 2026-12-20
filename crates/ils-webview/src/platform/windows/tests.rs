use std::fs;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use super::*;

fn temp_dir(tag: &str) -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    std::env::temp_dir().join(format!("ils-wv2-test-{}-{tag}-{nanos}", std::process::id()))
}

#[test]
fn resolves_direct_portable_runtime_folder() {
    let dir = temp_dir("direct");
    assert!(fs::create_dir_all(&dir).is_ok());
    assert!(fs::write(dir.join(WEBVIEW2_EXE_NAME), b"").is_ok());

    assert_eq!(resolve_portable_runtime_dir(&dir), Some(dir.clone()));

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn resolves_nested_versioned_subfolder_and_picks_latest() {
    let dir = temp_dir("nested");
    let older = dir.join("Microsoft.WebView2.FixedVersionRuntime.130.0.2849.46.x64");
    let newer = dir.join("Microsoft.WebView2.FixedVersionRuntime.131.0.2903.51.x64");
    let empty = dir.join("Microsoft.WebView2.FixedVersionRuntime.999.0.0.0.x64");
    assert!(fs::create_dir_all(&older).is_ok());
    assert!(fs::create_dir_all(&newer).is_ok());
    assert!(fs::create_dir_all(&empty).is_ok());
    assert!(fs::write(older.join(WEBVIEW2_EXE_NAME), b"").is_ok());
    assert!(fs::write(newer.join(WEBVIEW2_EXE_NAME), b"").is_ok());

    assert_eq!(resolve_portable_runtime_dir(&dir), Some(newer));

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn returns_none_for_missing_or_empty_folder() {
    let missing = temp_dir("missing");
    assert_eq!(resolve_portable_runtime_dir(&missing), None);

    let empty = temp_dir("empty");
    assert!(fs::create_dir_all(&empty).is_ok());
    assert_eq!(resolve_portable_runtime_dir(&empty), None);

    let _ = fs::remove_dir_all(&empty);
}

#[test]
fn env_override_takes_precedence_and_falls_back_to_exe_sibling() {
    let root = temp_dir("precedence");
    let override_dir = root.join("override");
    let exe_dir = root.join("bin");
    let sibling_dir = exe_dir.join(PORTABLE_RUNTIME_DIR_NAME);
    let invalid_override = root.join("invalid");

    assert!(fs::create_dir_all(&override_dir).is_ok());
    assert!(fs::create_dir_all(&sibling_dir).is_ok());
    assert!(fs::write(override_dir.join(WEBVIEW2_EXE_NAME), b"").is_ok());
    assert!(fs::write(sibling_dir.join(WEBVIEW2_EXE_NAME), b"").is_ok());

    assert_eq!(
        detect_portable_runtime_dir_from(Some(&override_dir), Some(&exe_dir)),
        Some(override_dir)
    );
    assert_eq!(
        detect_portable_runtime_dir_from(Some(&invalid_override), Some(&exe_dir)),
        Some(sibling_dir.clone())
    );
    assert_eq!(
        detect_portable_runtime_dir_from(None, Some(&exe_dir)),
        Some(sibling_dir)
    );
    assert_eq!(detect_portable_runtime_dir_from(None, None), None);

    let _ = fs::remove_dir_all(&root);
}
