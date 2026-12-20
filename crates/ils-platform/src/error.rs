//! Typed platform integration errors.

use thiserror::Error;

#[derive(Debug, Error)]
pub enum PlatformError {
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error("tray initialization failed: {0}")]
    TrayInit(String),
    #[error("window class registration failed: {0}")]
    WindowClass(String),
    #[error("failed to acquire system handle: {0}")]
    SystemHandle(String),
}
