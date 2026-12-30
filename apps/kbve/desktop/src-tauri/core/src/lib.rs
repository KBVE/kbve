//! The parts of the app that need no window, no Tauri and no speech engine, so that CI can test them on Linux.

pub mod alert_watch;
pub mod amy_staff;
pub mod auth;
pub mod caught;
pub mod context_mcp;
pub mod custom_words;
pub mod dash;
pub mod discord;
pub mod holding_lines;
pub mod iot;
#[cfg(test)]
mod log_guard;
pub mod pty;
pub mod report;
pub mod sidecar;
