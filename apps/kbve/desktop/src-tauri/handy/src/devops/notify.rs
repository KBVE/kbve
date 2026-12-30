//! A macOS notification for the owner.

use std::process::Command;

pub fn owner(title: &str, body: &str) {
    let result = Command::new("osascript")
        .args([
            "-e",
            "on run argv",
            "-e",
            "display notification (item 2 of argv) with title \"KBVE\" subtitle (item 1 of argv)",
            "-e",
            "end run",
            "--",
            title,
            body,
        ])
        .output();
    if let Err(e) = result {
        log::warn!("notification failed: {}", e);
    }
}
