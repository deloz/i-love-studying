//! Platform path discovery, atomic configuration storage, rotating logs, and cookie vault.

pub mod config_store;
#[cfg(target_os = "windows")]
mod dpapi;
pub mod error;
pub mod log_store;
pub mod paths;
pub mod session_store;

pub use config_store::{load_config, save_config_atomic};
pub use error::StorageError;
pub use log_store::LogStore;
pub use paths::AppPaths;
pub use session_store::SessionVault;
