use std::ffi::OsStr;

use super::*;

#[test]
fn windows_layout_unifies_under_local_app_data() {
    let local = Path::new(r"C:\Users\Demo\AppData\Local");
    let paths = AppPaths::for_windows(local);
    let root = local.join(APP_DIR_NAME);
    assert_eq!(paths.config_dir, root);
    assert_eq!(paths.data_dir, root);
    assert_eq!(paths.state_dir, root);
    assert_eq!(paths.config_file, root.join("config.json"));
    assert_eq!(paths.log_dir, root.join("logs"));
    assert_eq!(paths.session_vault_file, root.join("session_cookies.dat"));
    assert_eq!(paths.webview_data, Some(root.join("webview2")));
}

#[test]
fn macos_layout_uses_application_support_and_logs_without_webview_dir() {
    let home = Path::new("/Users/demo");
    let paths = AppPaths::for_macos(home);
    let support = home
        .join("Library")
        .join("Application Support")
        .join(APP_DIR_NAME);
    assert_eq!(paths.config_dir, support);
    assert_eq!(paths.data_dir, support);
    assert_eq!(paths.state_dir, support);
    assert_eq!(paths.config_file, support.join("config.json"));
    assert_eq!(
        paths.session_vault_file,
        support.join("session_cookies.dat")
    );
    assert_eq!(
        paths.log_dir,
        home.join("Library").join("Logs").join(APP_DIR_NAME)
    );
    assert_eq!(paths.webview_data, None);
}

#[test]
fn linux_layout_follows_xdg_defaults_and_ignores_relative_overrides() {
    let home = Path::new("/home/demo");
    let defaults = AppPaths::for_linux(home, None, None, None);
    let cfg = home.join(".config").join(APP_DIR_NAME);
    let data = home.join(".local").join("share").join(APP_DIR_NAME);
    let state = home.join(".local").join("state").join(APP_DIR_NAME);
    assert_eq!(defaults.config_dir, cfg);
    assert_eq!(defaults.config_file, cfg.join("config.json"));
    assert_eq!(defaults.data_dir, data);
    assert_eq!(defaults.state_dir, state);
    assert_eq!(defaults.log_dir, state.join("logs"));
    assert_eq!(
        defaults.session_vault_file,
        state.join("session_cookies.dat")
    );
    assert_eq!(defaults.webview_data, Some(data.join("webview")));

    let ignored = AppPaths::for_linux(
        home,
        Some(OsStr::new("relative/cfg")),
        Some(OsStr::new("")),
        Some(OsStr::new("./state")),
    );
    assert_eq!(ignored, defaults);

    let custom = AppPaths::for_linux(
        home,
        Some(OsStr::new("/custom/cfg")),
        Some(OsStr::new("/custom/data")),
        Some(OsStr::new("/custom/state")),
    );
    assert_eq!(
        custom.config_file,
        PathBuf::from("/custom/cfg")
            .join(APP_DIR_NAME)
            .join("config.json")
    );
    assert_eq!(
        custom.webview_data,
        Some(
            PathBuf::from("/custom/data")
                .join(APP_DIR_NAME)
                .join("webview")
        )
    );
    assert_eq!(
        custom.log_dir,
        PathBuf::from("/custom/state")
            .join(APP_DIR_NAME)
            .join("logs")
    );
    assert_eq!(
        custom.session_vault_file,
        PathBuf::from("/custom/state")
            .join(APP_DIR_NAME)
            .join("session_cookies.dat")
    );
}

#[test]
fn discover_returns_absolute_paths_and_expected_filenames() {
    let paths = AppPaths::discover();
    assert!(paths.config_dir.is_absolute());
    assert!(paths.log_dir.is_absolute());
    assert!(paths.session_vault_file.is_absolute());
    assert_eq!(
        paths.config_file.file_name(),
        Some(OsStr::new("config.json"))
    );
    assert_eq!(
        paths.session_vault_file.file_name(),
        Some(OsStr::new("session_cookies.dat"))
    );
    #[cfg(target_os = "windows")]
    {
        assert_eq!(paths.config_dir, paths.data_dir);
        assert_eq!(paths.log_dir, paths.data_dir.join("logs"));
        assert_eq!(paths.webview_data, Some(paths.data_dir.join("webview2")));
    }
}
