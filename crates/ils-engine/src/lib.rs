//! Event-driven study automation engine using lock-free `ArcSwap` snapshots.
//!
//! All timers are scheduled by computing the earliest active deadline and
//! blocking on `crossbeam_channel::Receiver::recv_deadline`, eliminating
//! periodic polling wakeups when idle.

#![forbid(unsafe_code)]

pub mod agent_dispatch;
mod bridge_dispatch;
pub mod command;
pub mod engine;
mod login;
mod playback;
mod sync;

pub use agent_dispatch::{
    AgentEventPayload, AgentIdentityPayload, AgentMessage, AgentRoutePayload, AgentStatusPayload,
    AgentVideoPayload, parse_agent_message,
};
pub use command::{
    ApiReply, BridgeReply, EngineMsg, SharedState, UiAction, UiEffect, UiWakeup, WebViewCmd,
    WebViewLifecycleEvent,
};
pub use engine::{StudyEngine, initial_ui_snapshot};
