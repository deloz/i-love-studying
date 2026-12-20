//! Protected cross-platform session cookie vault for `*.51vj.cn` domains.
//!
//! Windows encrypts the vault payload with DPAPI scoped to the current user.
//! Unix platforms enforce `0700` parent directories and `0600` atomic writes.

use std::fs;
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};

use chrono::Utc;
use ils_domain::model::{PersistedCookie, is_school_cookie_domain};

use crate::config_store::write_atomic;
use crate::error::StorageError;

const VAULT_MAGIC_DPAPI: &[u8; 5] = b"ILSD1";
const VAULT_MAGIC_PLAIN: &[u8; 5] = b"ILSP1";

#[derive(Debug)]
pub struct SessionVault {
    path: PathBuf,
    last_saved_hash: Option<u64>,
}

impl SessionVault {
    #[must_use]
    pub fn new(path: PathBuf) -> Self {
        Self {
            path,
            last_saved_hash: None,
        }
    }

    #[must_use]
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Filter to school-domain, unexpired cookies and return a canonical hash.
    #[must_use]
    pub fn normalize_cookies(cookies: &[PersistedCookie], now_unix: i64) -> Vec<PersistedCookie> {
        let mut filtered: Vec<PersistedCookie> = cookies
            .iter()
            .filter(|c| {
                !c.name.is_empty() && is_school_cookie_domain(&c.domain) && c.is_valid_at(now_unix)
            })
            .cloned()
            .collect();
        filtered.sort_by(|a, b| {
            a.domain
                .cmp(&b.domain)
                .then_with(|| a.path.cmp(&b.path))
                .then_with(|| a.name.cmp(&b.name))
        });
        filtered.dedup_by(|a, b| a.domain == b.domain && a.path == b.path && a.name == b.name);
        filtered
    }

    /// Load and validate persisted cookies from disk. Missing vaults return empty.
    pub fn load(&mut self) -> Result<Vec<PersistedCookie>, StorageError> {
        if !self.path.exists() {
            return Ok(Vec::new());
        }
        let raw = fs::read(&self.path)?;
        let json_bytes = decode_payload(&raw)?;
        let cookies: Vec<PersistedCookie> = serde_json::from_slice(&json_bytes)?;
        let valid = Self::normalize_cookies(&cookies, Utc::now().timestamp());
        self.last_saved_hash = Some(hash_cookies(&valid));
        Ok(valid)
    }

    /// Persist cookies only when the normalized set differs from the last saved snapshot.
    /// Returns `Ok(true)` when disk storage was updated.
    pub fn save_if_changed(&mut self, cookies: &[PersistedCookie]) -> Result<bool, StorageError> {
        let normalized = Self::normalize_cookies(cookies, Utc::now().timestamp());
        if normalized.is_empty() {
            return Ok(false);
        }
        let digest = hash_cookies(&normalized);
        if self.last_saved_hash == Some(digest) {
            return Ok(false);
        }
        let json_bytes = serde_json::to_vec(&normalized)?;
        let encoded = encode_payload(&json_bytes)?;
        write_atomic(&self.path, &encoded, true)?;
        self.last_saved_hash = Some(digest);
        Ok(true)
    }

    /// Remove the persisted session vault after a confirmed logout or auth loss.
    pub fn clear(&mut self) -> Result<(), StorageError> {
        self.last_saved_hash = None;
        if self.path.exists() {
            fs::remove_file(&self.path)?;
        }
        Ok(())
    }
}

fn hash_cookies(cookies: &[PersistedCookie]) -> u64 {
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    cookies.hash(&mut hasher);
    hasher.finish()
}

#[cfg_attr(not(target_os = "windows"), allow(clippy::unnecessary_wraps))]
fn encode_payload(json_bytes: &[u8]) -> Result<Vec<u8>, StorageError> {
    #[cfg(target_os = "windows")]
    {
        let encrypted = crate::dpapi::protect(json_bytes)?;
        let mut out = Vec::with_capacity(VAULT_MAGIC_DPAPI.len() + encrypted.len());
        out.extend_from_slice(VAULT_MAGIC_DPAPI);
        out.extend_from_slice(&encrypted);
        Ok(out)
    }
    #[cfg(not(target_os = "windows"))]
    {
        let mut out = Vec::with_capacity(VAULT_MAGIC_PLAIN.len() + json_bytes.len());
        out.extend_from_slice(VAULT_MAGIC_PLAIN);
        out.extend_from_slice(json_bytes);
        Ok(out)
    }
}

fn decode_payload(raw: &[u8]) -> Result<Vec<u8>, StorageError> {
    let Some((magic, body)) = raw.split_at_checked(5) else {
        return Err(StorageError::InvalidVaultFormat);
    };
    #[cfg(target_os = "windows")]
    if magic == VAULT_MAGIC_DPAPI {
        return crate::dpapi::unprotect(body);
    }
    #[cfg(not(target_os = "windows"))]
    let _ = VAULT_MAGIC_DPAPI;
    if magic == VAULT_MAGIC_PLAIN {
        return Ok(body.to_vec());
    }
    Err(StorageError::InvalidVaultFormat)
}

#[cfg(test)]
mod tests;
