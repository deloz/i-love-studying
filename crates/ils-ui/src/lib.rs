//! Pure native GPUI 0.3.0 interface for the i-love-studying desktop client.
//!
//! Renders the control panel from lock-free `UiSnapshot` reads and syncs
//! `WebView` host geometry through a `gpui::canvas` prepaint probe.

#![forbid(unsafe_code)]

mod app_view;
mod components;
pub mod theme;
mod views;

pub use app_view::{RootView, RootViewConfig};
pub use components::register_text_input_keybindings;
pub use theme::{LEFT_PANEL_W, MIN_WINDOW_H, MIN_WINDOW_W, WINDOW_H, WINDOW_W};
