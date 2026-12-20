//! Cross-platform single-instance lock and zero-polling wake-up IPC.

#[cfg(target_os = "windows")]
mod windows;
#[cfg(target_os = "windows")]
pub use windows::{
    InstanceIpc, SingleInstance, query_existing_mutex, signal_existing_instance, signal_with_retry,
};

#[cfg(unix)]
mod unix;
#[cfg(unix)]
pub use unix::{InstanceIpc, SingleInstance, signal_existing_instance, signal_with_retry};
