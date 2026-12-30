//! What to say when a sidecar cannot run or answers with bad JSON.

fn sidecar_not_built(what: &str, path: &std::path::Path) -> String {
    format!(
        "{what} unavailable: run `moon run kbve-desktop:build-sidecars` (nothing at {})",
        path.display()
    )
}

/// Why `what` cannot run, when its sidecar was never built.
pub fn sidecar_missing(what: &str, path: &std::path::Path) -> Option<String> {
    (!path.is_file()).then(|| sidecar_not_built(what, path))
}

/// Spawn failure text; a sidecar that was never built says how to build it.
pub fn sidecar_spawn_error(what: &str, path: &std::path::Path, e: std::io::Error) -> String {
    if e.kind() == std::io::ErrorKind::NotFound {
        sidecar_not_built(what, path)
    } else {
        format!("Failed to spawn the sidecar for {what}: {e}")
    }
}

/// What is wrong with the JSON and where; serde's own message quotes the content.
pub fn json_fault(e: &serde_json::Error) -> String {
    format!("{:?} error at column {}", e.classify(), e.column())
}

#[cfg(test)]
mod tests {
    use super::sidecar_spawn_error;
    use std::io::{Error, ErrorKind};
    use std::path::Path;

    #[test]
    fn a_missing_sidecar_names_the_build_task() {
        let msg = sidecar_spawn_error(
            "Discord voice",
            Path::new("sidecars/discord-sidecar-x"),
            Error::from(ErrorKind::NotFound),
        );
        assert!(msg.contains("build-sidecars"), "{msg}");
        let other = sidecar_spawn_error(
            "Local TTS",
            Path::new("x"),
            Error::from(ErrorKind::PermissionDenied),
        );
        assert!(other.starts_with("Failed to spawn"), "{other}");
    }
}
