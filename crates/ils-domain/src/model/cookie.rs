use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CookieSameSite {
    #[default]
    Lax,
    Strict,
    None,
}

/// Serializable representation of a browser cookie persisted in the session vault.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PersistedCookie {
    pub name: String,
    pub value: String,
    pub domain: String,
    pub path: String,
    pub expires_unix: Option<i64>,
    pub is_session: bool,
    pub http_only: bool,
    pub secure: bool,
    pub same_site: CookieSameSite,
}

impl PersistedCookie {
    /// Returns `true` if this cookie has not expired relative to `now_unix`.
    #[must_use]
    pub fn is_valid_at(&self, now_unix: i64) -> bool {
        match self.expires_unix {
            Some(exp) => exp > now_unix,
            None => true,
        }
    }
}

/// Matches `51vj.cn` and its subdomains (leading dot allowed).
#[must_use]
pub fn is_school_cookie_domain(domain: &str) -> bool {
    let trimmed = domain.trim().trim_start_matches('.').to_ascii_lowercase();
    trimmed == "51vj.cn" || trimmed.ends_with(".51vj.cn")
}
