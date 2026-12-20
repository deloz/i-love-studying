//! Pure domain models, boundary parsers, URL builders, and progress policies.
//!
//! This crate performs no I/O and forbids unsafe code. Display strings and
//! snapshot collections use reference-counted shared storage (`Arc<str>` and
//! `Arc<[T]>`) so UI updates and HTTP bridge reads avoid deep cloning.

#![forbid(unsafe_code)]

pub mod catalog_view;
pub mod config;
pub mod error;
pub mod model;
pub mod parse;
pub mod progress;
pub mod scheduler_policy;
pub mod tray_summary;
pub mod urls;

pub use config::{
    ALLOWED_COURSE_CHECK_MINS, ALLOWED_REFRESH_SECS, DEFAULT_COURSE_APPID,
    DEFAULT_COURSE_CHECK_MIN, SchoolConfig,
};
pub use error::{ConfigError, DomainError, ParseError};
pub use model::*;
pub use rust_decimal::Decimal;
