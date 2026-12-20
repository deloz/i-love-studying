//! Typed error definitions for the local HTTP control bridge.

use thiserror::Error;

#[derive(Debug, Error)]
pub enum BridgeError {
    #[error("failed to bind local HTTP bridge: {0}")]
    BindFailed(String),
    #[error("failed to spawn HTTP bridge worker thread: {0}")]
    SpawnFailed(#[from] std::io::Error),
}
