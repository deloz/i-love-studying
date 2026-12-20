//! Typed storage error definitions.

use thiserror::Error;

#[derive(Debug, Error)]
pub enum StorageError {
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error("JSON serialization error: {0}")]
    Json(#[from] serde_json::Error),
    #[error("session vault decryption or encryption failed: {0}")]
    Crypto(String),
    #[error("session vault format is invalid or corrupted")]
    InvalidVaultFormat,
}
