//! Cross-platform OS integration: display backend probing, single-instance IPC,
//! and event-driven system tray presentation.

pub mod display;
pub mod error;
pub mod single_instance;
pub mod tray;
pub mod window;

pub use display::{LinuxDisplayMode, detect_linux_display};
pub use error::PlatformError;
pub use single_instance::{
    InstanceIpc, SingleInstance, signal_existing_instance, signal_with_retry,
};
pub use tray::{TrayController, TrayEventState};
pub use window::{apply_native_window_icon, hide_native_window, show_native_window};
