//! DevOps module for multi-agent coding assistant functionality.
//!
//! This module provides:
//! - Dependency detection (gh, tmux, docker)
//! - tmux session management
//! - Docker sandbox containers for isolated agent execution
//! - Git worktree management
//! - GitHub issue integration
//! - Agent orchestration
//! - Pipeline state tracking

pub mod actor;
pub mod agent_refs;
pub mod capacity;
pub mod ci_watch;
pub mod cleanup;
pub mod control;
mod dependencies;
pub mod detector;
pub mod dispatch;
pub mod docker;
pub(crate) mod docker_client;
pub mod forge;
pub mod launch;
pub mod master;
pub mod mrs;
pub mod notify;
pub mod operations;
pub mod orchestrator;
pub mod pipeline;
mod prompt;
pub mod relay;
pub mod research;
pub mod reviewers;
pub mod role;
pub(crate) mod sandbox;
pub mod stale;
pub mod tmux;
pub mod tmux_client;
pub mod unblock;
pub mod unionize;
pub mod usage;
pub mod voice;
pub mod worker_snapshot;
pub mod workflows;
pub mod worktree;

pub use dependencies::*;
