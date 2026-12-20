//! Windows `WebView2` configuration, portable Fixed Version detection, and memory-level controls.

use std::path::{Path, PathBuf};
use std::sync::mpsc;

use webview2_com::Microsoft::Web::WebView2::Win32::{
    COREWEBVIEW2_SCROLLBAR_STYLE_FLUENT_OVERLAY, CreateCoreWebView2EnvironmentWithOptions,
    GetAvailableCoreWebView2BrowserVersionString, ICoreWebView2Environment,
    ICoreWebView2EnvironmentOptions,
};
use webview2_com::{CoreWebView2EnvironmentOptions, CreateCoreWebView2EnvironmentCompletedHandler};
use windows::Win32::Foundation::{E_POINTER, E_UNEXPECTED};
use windows::Win32::Globalization::{
    GetUserDefaultUILanguage, LCIDToLocaleName, LOCALE_ALLOW_NEUTRAL_NAMES, MAX_LOCALE_NAME,
};
use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx};
use windows::core::{HSTRING, PCWSTR, PWSTR};
use wry::{
    MemoryUsageLevel, ScrollBarStyle, Theme, WebContext, WebView, WebViewBuilder,
    WebViewBuilderExtWindows, WebViewExtWindows,
};

use crate::error::WebViewError;

const PORTABLE_RUNTIME_DIR_NAME: &str = "webview2-runtime";
const PORTABLE_RUNTIME_ENV_VAR: &str = "ILS_WEBVIEW2_RUNTIME_DIR";
const WEBVIEW2_EXE_NAME: &str = "msedgewebview2.exe";

const WEBVIEW2_BROWSER_ARGS: &str = concat!(
    "--disable-features=msWebOOUI,msPdfOOUI,msSmartScreenProtection ",
    "--autoplay-policy=no-user-gesture-required ",
    "--disable-background-timer-throttling ",
    "--disable-backgrounding-occluded-windows ",
    "--disable-renderer-backgrounding"
);

/// Platform-specific state retained for the lifetime of a Windows `WebView2` instance.
#[derive(Debug, Default)]
pub(crate) struct PlatformState;

/// Resolve a candidate portable `WebView2` Fixed Version directory.
///
/// Accepts either a directory containing `msedgewebview2.exe` directly or a
/// container directory holding extracted versioned subdirectories such as
/// `Microsoft.WebView2.FixedVersionRuntime.<ver>.x64/`.
pub(crate) fn resolve_portable_runtime_dir(candidate: &Path) -> Option<PathBuf> {
    if !candidate.is_dir() {
        return None;
    }
    if candidate.join(WEBVIEW2_EXE_NAME).is_file() {
        return Some(candidate.to_path_buf());
    }
    let mut subdirs: Vec<PathBuf> = std::fs::read_dir(candidate)
        .ok()?
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| path.is_dir() && path.join(WEBVIEW2_EXE_NAME).is_file())
        .collect();
    subdirs.sort();
    subdirs.pop()
}

/// Choose a portable runtime directory from an explicit env override or the
/// `webview2-runtime/` sibling beside the executable.
pub(crate) fn detect_portable_runtime_dir_from(
    env_override: Option<&Path>,
    exe_dir: Option<&Path>,
) -> Option<PathBuf> {
    if let Some(dir) = env_override
        && let Some(resolved) = resolve_portable_runtime_dir(dir)
    {
        return Some(resolved);
    }
    if let Some(dir) = exe_dir {
        return resolve_portable_runtime_dir(&dir.join(PORTABLE_RUNTIME_DIR_NAME));
    }
    None
}

fn find_portable_runtime_dir() -> Option<PathBuf> {
    let env_override = std::env::var_os(PORTABLE_RUNTIME_ENV_VAR)
        .filter(|val| !val.is_empty())
        .map(|val| {
            let path = PathBuf::from(val);
            if path.is_relative()
                && let Ok(cwd) = std::env::current_dir()
            {
                cwd.join(path)
            } else {
                path
            }
        });
    let exe_dir = std::env::current_exe()
        .ok()
        .and_then(|path| path.parent().map(Path::to_path_buf));
    detect_portable_runtime_dir_from(env_override.as_deref(), exe_dir.as_deref())
}

/// Detect a portable Fixed Version `WebView2` runtime or verify the system
/// Evergreen runtime is installed.
///
/// Returns `Ok(Some(dir))` when a valid portable runtime directory should be
/// used, or `Ok(None)` when falling back to system Evergreen `WebView2`.
pub(crate) fn resolve_runtime() -> Result<Option<PathBuf>, WebViewError> {
    if let Some(dir) = find_portable_runtime_dir() {
        let folder = HSTRING::from(dir.as_os_str());
        let mut version_info = PWSTR::null();
        // SAFETY: `folder` stays alive for the duration of the loader call and
        // `version_info` is freed by `take_pwstr` only on success.
        let check = unsafe {
            GetAvailableCoreWebView2BrowserVersionString(
                PCWSTR::from_raw(folder.as_ptr()),
                &raw mut version_info,
            )
        };
        match check {
            Ok(()) => {
                let version = webview2_com::take_pwstr(version_info);
                tracing::info!(
                    version,
                    path = %dir.display(),
                    "detected portable WebView2 runtime"
                );
                return Ok(Some(dir));
            }
            Err(err) => {
                tracing::warn!(
                    error = %err,
                    path = %dir.display(),
                    "portable WebView2 runtime check failed; falling back to system Evergreen runtime"
                );
            }
        }
    }

    match wry::webview_version() {
        Ok(version) => {
            tracing::info!(version, "detected Evergreen WebView2 runtime");
            Ok(None)
        }
        Err(_) => Err(WebViewError::RuntimeMissing),
    }
}

/// Create a `WebView2` environment bound to a portable Fixed Version runtime directory.
fn create_portable_environment(
    browser_dir: &Path,
    data_dir: Option<&Path>,
) -> Result<ICoreWebView2Environment, WebViewError> {
    // SAFETY: `WebView2` environment creation requires COM STA on the UI thread;
    // ignoring `RPC_E_CHANGED_MODE` matches `wry`'s initialization behavior.
    let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };

    let browser_folder = HSTRING::from(browser_dir.as_os_str());
    let data_directory = data_dir.map_or_default(|dir| HSTRING::from(dir.as_os_str()));

    let (tx, rx) = mpsc::channel();
    let options = CoreWebView2EnvironmentOptions::default();

    // SAFETY: `options` is freshly constructed and exclusively owned here before
    // being handed off to `CreateCoreWebView2EnvironmentWithOptions`.
    let env_result = unsafe {
        options.set_additional_browser_arguments(WEBVIEW2_BROWSER_ARGS.to_string());
        options.set_scroll_bar_style(COREWEBVIEW2_SCROLLBAR_STYLE_FLUENT_OVERLAY);

        let lcid = GetUserDefaultUILanguage();
        let mut lang = [0_u16; MAX_LOCALE_NAME as usize];
        let written =
            LCIDToLocaleName(u32::from(lcid), Some(&mut lang), LOCALE_ALLOW_NEUTRAL_NAMES);
        if written > 1
            && let Some(slice) = lang.get(..(written - 1) as usize)
        {
            options.set_language(String::from_utf16_lossy(slice));
        }

        CreateCoreWebView2EnvironmentWithOptions(
            PCWSTR::from_raw(browser_folder.as_ptr()),
            PCWSTR::from_raw(data_directory.as_ptr()),
            &ICoreWebView2EnvironmentOptions::from(options),
            &CreateCoreWebView2EnvironmentCompletedHandler::create(Box::new(
                move |error_code, environment| {
                    let result = (|| -> webview2_com::Result<ICoreWebView2Environment> {
                        error_code?;
                        environment.ok_or_else(|| windows::core::Error::from(E_POINTER).into())
                    })();
                    tx.send(result)
                        .map_err(|_| windows::core::Error::from(E_UNEXPECTED))
                },
            )),
        )
    };
    if let Err(err) = env_result {
        return Err(WebViewError::BuildFailed(wry::Error::WebView2Error(
            webview2_com::Error::WindowsError(err),
        )));
    }

    match webview2_com::wait_with_pump(rx) {
        Ok(Ok(env)) => Ok(env),
        Ok(Err(err)) | Err(err) => Err(WebViewError::BuildFailed(wry::Error::WebView2Error(err))),
    }
}

/// Create a persistent `WebContext` anchored to the application's `WebView2` profile directory.
pub(crate) fn create_context(data_dir: Option<&Path>) -> WebContext {
    WebContext::new(data_dir.map(Path::to_path_buf))
}

/// Apply Windows `WebView2` dark theme, overlay scrollbars, autoplay browser args,
/// and an optional portable Fixed Version environment.
pub(crate) fn configure_windows<'a>(
    mut builder: WebViewBuilder<'a>,
    portable_runtime: Option<&Path>,
    data_dir: Option<&Path>,
) -> Result<WebViewBuilder<'a>, WebViewError> {
    if let Some(runtime_dir) = portable_runtime {
        let env = create_portable_environment(runtime_dir, data_dir)?;
        builder = builder.with_environment(env);
    }
    Ok(builder
        .with_theme(Theme::Dark)
        .with_scroll_bar_style(ScrollBarStyle::FluentOverlay)
        .with_additional_browser_args(WEBVIEW2_BROWSER_ARGS))
}

/// Toggle `WebView2` memory usage level when the host window is hidden or minimized.
pub(crate) fn set_memory_low(webview: &WebView, low: bool) {
    let level = if low {
        MemoryUsageLevel::Low
    } else {
        MemoryUsageLevel::Normal
    };
    if let Err(err) = webview.set_memory_usage_level(level) {
        tracing::debug!(error = %err, low, "failed to update WebView2 memory usage level");
    }
}

#[cfg(test)]
mod tests;
