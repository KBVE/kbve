//! GitLab reads shared by every process on the machine for a short while: the app, the CLI and
//! each agent's `handy` all read the same open MRs and issues, and GitLab rate-limits them as one.

use serde_json::Value;
use std::path::PathBuf;
use std::time::Duration;

/// How long a read is served to everyone before GitLab is asked again.
const FRESH: Duration = Duration::from_secs(60);
/// How old a read may be when GitLab is refusing with 429.
const STALE_OK: Duration = Duration::from_secs(15 * 60);

fn dir() -> Option<PathBuf> {
    let d = crate::devops::relay::state_dir().ok()?.join("forge-cache");
    std::fs::create_dir_all(&d).ok()?;
    Some(d)
}

fn file(key: &str) -> Option<PathBuf> {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    key.hash(&mut h);
    Some(dir()?.join(format!("{:016x}.json", h.finish())))
}

fn read(key: &str, max_age: Duration) -> Option<(Value, Option<u32>)> {
    let path = file(key)?;
    let age = std::fs::metadata(&path)
        .ok()?
        .modified()
        .ok()?
        .elapsed()
        .ok()?;
    if age > max_age {
        return None;
    }
    let v: Value = serde_json::from_slice(&std::fs::read(path).ok()?).ok()?;
    Some((
        v.get("value")?.clone(),
        v.get("pages")?.as_u64().map(|p| p as u32),
    ))
}

/// A GET for `key`, from the shared cache when fresh, else from `fetch`, kept for the others.
/// A rate-limited fetch falls back to a stale copy.
pub fn get(
    key: &str,
    fetch: impl FnOnce() -> Result<(Value, Option<u32>), String>,
) -> Result<(Value, Option<u32>), String> {
    if let Some(hit) = read(key, FRESH) {
        return Ok(hit);
    }
    match fetch() {
        Ok(got) => {
            if let Some(path) = file(key) {
                let body = serde_json::json!({ "value": got.0, "pages": got.1 });
                let tmp = path.with_extension("tmp");
                if std::fs::write(&tmp, body.to_string()).is_ok() {
                    let _ = std::fs::rename(tmp, path);
                }
            }
            Ok(got)
        }
        Err(e) if super::limit::is_refusal(&e) => read(key, STALE_OK).ok_or(e),
        Err(e) => Err(e),
    }
}

/// A write changes what the reads would say, so every kept read goes.
pub fn forget() {
    if let Some(d) = dir() {
        if let Ok(entries) = std::fs::read_dir(d) {
            for e in entries.flatten() {
                let _ = std::fs::remove_file(e.path());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    #[test]
    fn reads_are_shared_cleared_by_writes_and_kept_through_a_rate_limit() {
        let key = format!("test-{}", std::process::id());
        let calls = Cell::new(0);
        let fetch = || {
            calls.set(calls.get() + 1);
            Ok((serde_json::json!([1, 2]), Some(3)))
        };
        assert_eq!(
            get(&key, fetch).unwrap(),
            (serde_json::json!([1, 2]), Some(3))
        );
        assert_eq!(get(&key, fetch).unwrap().1, Some(3));
        assert_eq!(calls.get(), 1);
        forget();
        get(&key, fetch).unwrap();
        assert_eq!(calls.get(), 2);

        let key = format!("test-429-{}", std::process::id());
        get(&key, || Ok((serde_json::json!("old"), None))).unwrap();
        let path = file(&key).unwrap();
        let back = std::time::SystemTime::now() - Duration::from_secs(120);
        std::fs::File::options()
            .write(true)
            .open(&path)
            .unwrap()
            .set_modified(back)
            .unwrap();
        let got = get(&key, || Err("glab: HTTP 429".to_string())).unwrap();
        assert_eq!(got.0, serde_json::json!("old"));
        assert!(get(&key, || Err("glab: HTTP 500".to_string())).is_err());
    }
}
