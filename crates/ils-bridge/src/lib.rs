//! Local HTTP control bridge serving `/health`, `/logs`, `/log`, `/clear`, and `/command`.
//!
//! State reads go through `ArcSwap` without blocking the engine or UI threads.

#![forbid(unsafe_code)]

pub mod error;
mod routes;
pub mod server;

pub use error::BridgeError;
pub use server::{BridgeHandle, bind_server, spawn_bridge};
