//! Library facade for `zenkai-ui`.
//!
//! Exports the modular Rust application core, runtime supervisor, typed IPC
//! bridge, platform abstractions, webview helpers, and novel parser for both
//! the `zenkai-ui` binary and headless integration / fuzz test harnesses.

pub mod app;
pub mod bridge;
pub mod novel;
pub mod platform;
pub mod runtime;
pub mod webview;
