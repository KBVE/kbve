//! Copies on a host: `<path>/<target>/<YYYY-MM-DDTHHMMSSZ>/` with a manifest.json.

use crate::retention;
use anyhow::{Context, Result};
use jiff::{Timestamp, civil::DateTime, tz::TimeZone};
use kbve_proto::kbve::platform::v1::{BackupOutcome, BackupRecord, BackupRetention};
use sha2::{Digest, Sha256};
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};

const STAMP: &str = "%Y-%m-%dT%H%M%SZ";
pub const MANIFEST: &str = "manifest.json";
pub const PARTIAL: &str = ".partial";

pub fn stamp(t: Timestamp) -> String {
    t.to_zoned_datetime(TimeZone::UTC)
        .strftime(STAMP)
        .to_string()
}

pub fn parse_stamp(s: &str) -> Option<Timestamp> {
    let dt = DateTime::strptime(STAMP, s).ok()?;
    dt.to_zoned_datetime(TimeZone::UTC)
        .ok()
        .map(|z| z.timestamp())
}

pub struct Copy {
    pub at: Timestamp,
    pub dir: PathBuf,
    pub record: Option<BackupRecord>,
}

impl Copy {
    pub fn outcome(&self) -> BackupOutcome {
        self.record
            .as_ref()
            .map_or(BackupOutcome::Unspecified, |r| r.outcome())
    }
    /// A copy was made: a check may still have failed.
    pub fn made(&self) -> bool {
        matches!(
            self.outcome(),
            BackupOutcome::Succeeded | BackupOutcome::Degraded
        )
    }
}

pub fn read_record(dir: &Path) -> Option<BackupRecord> {
    let text = fs::read_to_string(dir.join(MANIFEST)).ok()?;
    kbve_proto::json::from_str(&text).ok()
}

/// Finished copies, newest first, and leftover partial directories.
pub fn list(target_dir: &Path) -> Result<(Vec<Copy>, Vec<PathBuf>)> {
    let mut copies = Vec::new();
    let mut partial = Vec::new();
    let Ok(read) = fs::read_dir(target_dir) else {
        return Ok((copies, partial));
    };
    for e in read {
        let e = e?;
        if !e.file_type()?.is_dir() {
            continue;
        }
        let name = e.file_name().to_string_lossy().into_owned();
        if name.strip_suffix(PARTIAL).and_then(parse_stamp).is_some() {
            partial.push(e.path());
        } else if let Some(at) = parse_stamp(&name) {
            copies.push(Copy {
                at,
                record: read_record(&e.path()),
                dir: e.path(),
            });
        }
    }
    copies.sort_by_key(|c| std::cmp::Reverse(c.at));
    Ok((copies, partial))
}

/// Removes what retention does not keep. Only ever called after a good copy,
/// so a run of failures never eats into the copies already there.
pub fn prune(
    target_dir: &Path,
    retention: &BackupRetention,
    now: Timestamp,
) -> Result<Vec<PathBuf>> {
    let (copies, partial) = list(target_dir)?;
    // A copy stamped ahead of the clock is left alone and not counted.
    let ahead = now.checked_add(jiff::ToSpan::hour(1)).unwrap_or(now);
    let good: Vec<&Copy> = copies
        .iter()
        .filter(|c| c.outcome() == BackupOutcome::Succeeded && c.at <= ahead)
        .collect();
    let Some(newest_good) = good.first().map(|c| c.at) else {
        return Ok(Vec::new());
    };
    let stamps: Vec<Timestamp> = good.iter().map(|c| c.at).collect();
    let kept = retention::keep(retention, &stamps, now);
    let mut gone: Vec<PathBuf> = good
        .iter()
        .enumerate()
        .filter(|(i, _)| !kept.contains(i))
        .map(|(_, c)| c.dir.clone())
        .collect();
    gone.extend(
        copies
            .iter()
            .filter(|c| {
                // Only what a manifest says failed: an unreadable one may be good.
                matches!(c.outcome(), BackupOutcome::Failed | BackupOutcome::Degraded)
                    && c.at < newest_good
            })
            .map(|c| c.dir.clone()),
    );
    gone.extend(partial);
    for dir in &gone {
        fs::remove_dir_all(dir).with_context(|| format!("remove {}", dir.display()))?;
    }
    Ok(gone)
}

/// macOS writes a `._` file beside each file it writes with xattrs to a FAT or
/// exFAT drive; only the archive and its manifest belong in a copy.
pub fn drop_apple_double(dir: &Path) -> Result<()> {
    for e in fs::read_dir(dir).with_context(|| format!("read {}", dir.display()))? {
        let e = e?;
        if e.file_type()?.is_file() && e.file_name().to_string_lossy().starts_with("._") {
            fs::remove_file(e.path()).with_context(|| format!("remove {}", e.path().display()))?;
        }
    }
    Ok(())
}

/// The same, in `dir` and each folder above it up to the drive's `root`.
pub fn drop_apple_double_up(dir: &Path, root: &Path) -> Result<()> {
    for d in dir.ancestors().take_while(|d| d.starts_with(root)) {
        if d.is_dir() {
            drop_apple_double(d)?;
        }
    }
    Ok(())
}

/// sha256 of a file as stored.
pub fn sha256_file(path: &Path) -> Result<String> {
    let mut file = fs::File::open(path).with_context(|| format!("open {}", path.display()))?;
    let mut hash = Sha256::new();
    let mut buf = vec![0; 1 << 16];
    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hash.update(&buf[..n]);
    }
    Ok(hex::encode(hash.finalize()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use kbve_proto::kbve::platform::v1::BackupRetentionKind;

    fn put(root: &Path, at: &str, outcome: BackupOutcome) {
        let dir = root.join(at);
        fs::create_dir_all(&dir).unwrap();
        let r = BackupRecord {
            manifest_version: 1,
            target: "t".into(),
            outcome: outcome as i32,
            ..Default::default()
        };
        fs::write(
            dir.join(MANIFEST),
            kbve_proto::json::to_value(&r).unwrap().to_string(),
        )
        .unwrap();
    }

    #[test]
    fn stamps_round_trip() {
        let t: Timestamp = "2026-11-26T09:30:05Z".parse().unwrap();
        assert_eq!(stamp(t), "2026-11-26T093005Z");
        assert_eq!(parse_stamp("2026-11-26T093005Z"), Some(t));
        assert_eq!(parse_stamp("2026-11-26"), None);
    }

    #[test]
    fn prune_keeps_retention_and_drops_stale_failures_and_partials() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        for d in 20..=26 {
            put(
                root,
                &format!("2026-11-{d}T093000Z"),
                BackupOutcome::Succeeded,
            );
        }
        put(root, "2026-11-23T120000Z", BackupOutcome::Failed);
        put(root, "2026-11-26T120000Z", BackupOutcome::Failed);
        fs::create_dir(root.join("2026-11-22T093000Z.partial")).unwrap();
        fs::create_dir(root.join("notes")).unwrap();

        let r = BackupRetention {
            kind: BackupRetentionKind::Gfs as i32,
            daily: Some(3),
            weekly: Some(1),
            monthly: Some(1),
            ..Default::default()
        };
        prune(root, &r, "2026-11-26T13:00:00Z".parse().unwrap()).unwrap();

        let mut left: Vec<String> = fs::read_dir(root)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        left.sort();
        assert_eq!(
            left,
            [
                "2026-11-24T093000Z",
                "2026-11-25T093000Z",
                "2026-11-26T093000Z",
                "2026-11-26T120000Z",
                "notes"
            ]
        );
    }

    #[test]
    fn prune_leaves_unreadable_and_future_copies() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        put(root, "2026-11-26T093000Z", BackupOutcome::Succeeded);
        let odd = root.join("2026-11-20T093000Z");
        fs::create_dir_all(&odd).unwrap();
        fs::write(
            odd.join(MANIFEST),
            r#"{"target":"t","outcome":"BACKUP_OUTCOME_SUCCEEDED","from_a_newer_engine":1}"#,
        )
        .unwrap();
        put(root, "2027-06-01T093000Z", BackupOutcome::Succeeded);
        let r = BackupRetention {
            kind: BackupRetentionKind::Gfs as i32,
            daily: Some(1),
            ..Default::default()
        };
        let gone = prune(root, &r, "2026-11-26T10:00:00Z".parse().unwrap()).unwrap();
        assert!(gone.is_empty(), "{gone:?}");
    }

    #[test]
    fn apple_double_goes_up_to_the_root_and_no_further() {
        let d = tempfile::tempdir().unwrap();
        let root = d.path().join("drive");
        let dir = root.join("backup/t/host-a");
        fs::create_dir_all(&dir).unwrap();
        for at in [
            d.path(),
            &root,
            &root.join("backup"),
            &root.join("backup/t"),
            &dir,
        ] {
            fs::write(at.join("._x"), "").unwrap();
        }
        drop_apple_double_up(&dir, &root).unwrap();
        assert!(d.path().join("._x").exists(), "above the drive is not ours");
        assert!(!root.join("._x").exists());
        assert!(!root.join("backup/t/._x").exists());
        assert!(!dir.join("._x").exists());
    }

    #[test]
    fn prune_without_a_good_copy_removes_nothing() {
        let dir = tempfile::tempdir().unwrap();
        put(dir.path(), "2026-11-25T093000Z", BackupOutcome::Failed);
        put(dir.path(), "2026-11-24T093000Z", BackupOutcome::Degraded);
        let r = BackupRetention {
            kind: BackupRetentionKind::Gfs as i32,
            daily: Some(1),
            ..Default::default()
        };
        assert!(prune(dir.path(), &r, Timestamp::now()).unwrap().is_empty());
    }
}
