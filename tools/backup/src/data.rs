//! Where the rows, the drives, the inventory and the host jobs are read from.
//!
//! What is committed beside this crate is a sample with invented names, and each
//! default points at it. A deployment keeps its own outside the repository and
//! names it in the environment; README.md lists every variable.

use std::path::PathBuf;

fn var(name: &str) -> Option<PathBuf> {
    std::env::var_os(name)
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
}

/// `BACKUP_DATA_DIR`: the folder holding targets.json, drives.json and inventory.toml.
fn dir() -> PathBuf {
    var("BACKUP_DATA_DIR").unwrap_or_else(|| PathBuf::from("tools/backup"))
}

pub fn targets() -> PathBuf {
    dir().join("targets.json")
}

pub fn drives() -> PathBuf {
    dir().join("drives.json")
}

/// The wg inventory, of which only the port, the hub and the members are read.
pub fn inventory() -> PathBuf {
    dir().join("inventory.toml")
}

/// `BACKUP_HOST_JOBS`: the pipeline file whose `backup-host-<member>` jobs run the
/// host copies. Unset, `check` leaves the jobs and their runner tags unchecked.
pub fn host_jobs() -> Option<PathBuf> {
    var("BACKUP_HOST_JOBS")
}
