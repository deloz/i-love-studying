//! Standardized per-OS directories following Windows `LocalAppData`, Apple, and XDG v0.8 rules.

use std::ffi::OsStr;
use std::path::{Path, PathBuf};

/// Application directory name shared across Windows, macOS, and Linux.
pub const APP_DIR_NAME: &str = "i-love-studying";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AppPaths {
    pub config_dir: PathBuf,
    pub config_file: PathBuf,
    pub data_dir: PathBuf,
    pub state_dir: PathBuf,
    pub log_dir: PathBuf,
    pub session_vault_file: PathBuf,
    pub webview_data: Option<PathBuf>,
}

fn fallback_base_dir() -> PathBuf {
    std::env::temp_dir()
}

fn xdg_dir(raw: Option<&OsStr>) -> Option<PathBuf> {
    let value = raw?;
    // Check leading `/` on encoded bytes so XDG validation behaves identically in cross-OS tests.
    if value.as_encoded_bytes().first() == Some(&b'/') {
        Some(PathBuf::from(value))
    } else {
        None
    }
}

impl AppPaths {
    /// Build standardized Windows paths unified under `%LOCALAPPDATA%\i-love-studying`.
    #[must_use]
    pub fn for_windows(local_app_data: &Path) -> Self {
        let base = local_app_data.join(APP_DIR_NAME);
        Self {
            config_file: base.join("config.json"),
            config_dir: base.clone(),
            data_dir: base.clone(),
            state_dir: base.clone(),
            log_dir: base.join("logs"),
            session_vault_file: base.join("session_cookies.dat"),
            webview_data: Some(base.join("webview2")),
        }
    }

    /// Build standardized macOS paths under `~/Library/Application Support` and `~/Library/Logs`.
    ///
    /// Leaves `webview_data` as `None` because `WKWebView` persists data via a fixed
    /// `WKWebsiteDataStore` identifier rather than a caller-managed directory.
    #[must_use]
    pub fn for_macos(home_dir: &Path) -> Self {
        let app_dir = home_dir
            .join("Library")
            .join("Application Support")
            .join(APP_DIR_NAME);
        let log_dir = home_dir.join("Library").join("Logs").join(APP_DIR_NAME);
        Self {
            config_file: app_dir.join("config.json"),
            config_dir: app_dir.clone(),
            data_dir: app_dir.clone(),
            state_dir: app_dir.clone(),
            log_dir,
            session_vault_file: app_dir.join("session_cookies.dat"),
            webview_data: None,
        }
    }

    /// Build standardized Linux paths adhering to XDG Base Directory Specification v0.8.
    ///
    /// Empty or relative `XDG_*` values are ignored and fall back to the documented defaults.
    #[must_use]
    pub fn for_linux(
        home_dir: &Path,
        xdg_config_home: Option<&OsStr>,
        xdg_data_home: Option<&OsStr>,
        xdg_state_home: Option<&OsStr>,
    ) -> Self {
        let config_dir = xdg_dir(xdg_config_home)
            .unwrap_or_else(|| home_dir.join(".config"))
            .join(APP_DIR_NAME);
        let data_dir = xdg_dir(xdg_data_home)
            .unwrap_or_else(|| home_dir.join(".local").join("share"))
            .join(APP_DIR_NAME);
        let state_dir = xdg_dir(xdg_state_home)
            .unwrap_or_else(|| home_dir.join(".local").join("state"))
            .join(APP_DIR_NAME);
        Self {
            config_file: config_dir.join("config.json"),
            config_dir,
            webview_data: Some(data_dir.join("webview")),
            data_dir,
            log_dir: state_dir.join("logs"),
            session_vault_file: state_dir.join("session_cookies.dat"),
            state_dir,
        }
    }

    /// Discover platform-standard locations for configuration, logs, `WebView` data,
    /// and the protected session cookie vault.
    #[must_use]
    pub fn discover() -> Self {
        #[cfg(target_os = "windows")]
        {
            let local_app_data = dirs::data_local_dir().unwrap_or_else(fallback_base_dir);
            Self::for_windows(&local_app_data)
        }
        #[cfg(target_os = "macos")]
        {
            let home_dir = dirs::home_dir().unwrap_or_else(fallback_base_dir);
            Self::for_macos(&home_dir)
        }
        #[cfg(not(any(target_os = "windows", target_os = "macos")))]
        {
            let home_dir = dirs::home_dir().unwrap_or_else(fallback_base_dir);
            let xdg_config = std::env::var_os("XDG_CONFIG_HOME");
            let xdg_data = std::env::var_os("XDG_DATA_HOME");
            let xdg_state = std::env::var_os("XDG_STATE_HOME");
            Self::for_linux(
                &home_dir,
                xdg_config.as_deref(),
                xdg_data.as_deref(),
                xdg_state.as_deref(),
            )
        }
    }
}

#[cfg(test)]
mod tests;
