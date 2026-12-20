//! Cookie conversion and vault synchronization across `WebView2`, `WKWebView`, and `WebKitGTK`.

use chrono::Utc;
use ils_domain::model::{CookieSameSite, PersistedCookie, is_school_cookie_domain};
use ils_storage::SessionVault;
use wry::cookie::{Cookie, Expiration, SameSite, time::OffsetDateTime};

use crate::error::WebViewError;

/// Fallback persistence TTL for session cookies (30 days) so restarts keep SSO login alive.
const SESSION_COOKIE_TTL_SECS: i64 = 30 * 24 * 3600;

#[must_use]
pub fn from_wry_cookie(cookie: &Cookie<'_>, now_unix: i64) -> Option<PersistedCookie> {
    let domain = cookie.domain()?.trim().to_string();
    if !is_school_cookie_domain(&domain) || cookie.name().is_empty() {
        return None;
    }
    let (expires_unix, is_session) = match cookie.expires() {
        Some(Expiration::DateTime(dt)) => (Some(dt.unix_timestamp()), false),
        Some(Expiration::Session) | None => (Some(now_unix + SESSION_COOKIE_TTL_SECS), true),
    };
    let same_site = match cookie.same_site() {
        Some(SameSite::Strict) => CookieSameSite::Strict,
        Some(SameSite::None) => CookieSameSite::None,
        Some(SameSite::Lax) | None => CookieSameSite::Lax,
    };
    Some(PersistedCookie {
        name: cookie.name().to_string(),
        value: cookie.value().to_string(),
        domain,
        path: cookie.path().unwrap_or("/").to_string(),
        expires_unix,
        is_session,
        http_only: cookie.http_only().unwrap_or(false),
        secure: cookie.secure().unwrap_or(false),
        same_site,
    })
}

#[must_use]
pub fn to_wry_cookie(persisted: &PersistedCookie) -> Cookie<'static> {
    let mut builder = Cookie::build((persisted.name.clone(), persisted.value.clone()))
        .domain(persisted.domain.clone())
        .path(if persisted.path.is_empty() {
            "/".to_string()
        } else {
            persisted.path.clone()
        })
        .http_only(persisted.http_only)
        .secure(persisted.secure)
        .same_site(match persisted.same_site {
            CookieSameSite::Strict => SameSite::Strict,
            CookieSameSite::None => SameSite::None,
            CookieSameSite::Lax => SameSite::Lax,
        });
    if let Some(ts) = persisted.expires_unix
        && let Ok(dt) = OffsetDateTime::from_unix_timestamp(ts)
    {
        builder = builder.expires(dt);
    }
    builder.build()
}

/// Restore missing school-domain cookies from `vault` into `webview` before first navigation.
pub fn restore_cookies_to_webview(
    webview: &wry::WebView,
    vault: &mut SessionVault,
) -> Result<usize, WebViewError> {
    let stored = vault.load()?;
    if stored.is_empty() {
        return Ok(0);
    }
    // Use `cookies()` instead of `cookies_for_url()` so macOS WKWebView returns `.51vj.cn` cookies.
    let existing = webview.cookies().unwrap_or_default();
    let mut restored = 0_usize;
    for persisted in &stored {
        let already_present = existing.iter().any(|c| {
            c.name() == persisted.name
                && c.domain()
                    .is_some_and(|d| d.eq_ignore_ascii_case(&persisted.domain))
                && c.path().unwrap_or("/") == persisted.path
        });
        if !already_present {
            let wry_cookie = to_wry_cookie(persisted);
            if webview.set_cookie(&wry_cookie).is_ok() {
                restored += 1;
            }
        }
    }
    Ok(restored)
}

/// Snapshot valid school-domain cookies from `webview` into `vault` if changed.
pub fn snapshot_cookies_from_webview(
    webview: &wry::WebView,
    vault: &mut SessionVault,
) -> Result<bool, WebViewError> {
    let now_unix = Utc::now().timestamp();
    let all = webview.cookies()?;
    let persisted: Vec<PersistedCookie> = all
        .iter()
        .filter_map(|cookie| from_wry_cookie(cookie, now_unix))
        .collect();
    Ok(vault.save_if_changed(&persisted)?)
}

#[cfg(test)]
mod tests;
