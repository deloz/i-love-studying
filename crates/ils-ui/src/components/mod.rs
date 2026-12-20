//! Reusable pure-GPUI layout primitives and `WebView` geometry slot.

pub(crate) mod badge;
pub(crate) mod button;
pub(crate) mod metric_tile;
pub(crate) mod progress_bar;
pub(crate) mod switch;
pub(crate) mod text_input;
pub(crate) mod webview_slot;

pub(crate) use badge::{BadgeTone, status_badge};
pub(crate) use button::{ButtonSize, ButtonVariant, action_button};
pub(crate) use metric_tile::metric_tile;
pub(crate) use progress_bar::progress_bar;
pub(crate) use switch::toggle_switch;
pub use text_input::register_text_input_keybindings;
pub(crate) use webview_slot::render_webview_slot;
