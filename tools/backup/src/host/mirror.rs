//! A host's good copies, byte for byte, onto a plugged-in drive:
//! `<drive>/<path>/<target>/<host>/<YYYY-MM-DDTHHMMSSZ>/`, the same layout a member seal uses.

use crate::{retention, store};
use anyhow::{Context, Result, bail};
use jiff::Timestamp;
use kbve_proto::kbve::platform::v1::{BackupOutcome, BackupRetention, BackupRetentionKind};
use std::fs;
use std::path::{Path, PathBuf};

pub struct Mirrored {
    /// Stamps copied, or that would be on a dry run.
    pub copied: Vec<String>,
    pub present: usize,
    pub pruned: Result<Vec<PathBuf>>,
}

/// Copies each good copy in `src` that `dst` lacks, checks the archive against
/// its manifest's sha256, then prunes `dst` to `retention`.
pub fn run(
    src: &Path,
    dst: &Path,
    archive: &str,
    retention: Option<&BackupRetention>,
    write: bool,
) -> Result<Mirrored> {
    let (mut copies, _) = store::list(src)?;
    // Archives from before the row went ADDITIVE stay on the host until its records replace them.
    if retention.is_some_and(|r| r.kind() == BackupRetentionKind::Additive) {
        copies.retain(|c| c.dir.join(archive).is_file());
    }
    let (have, _) = store::list(dst)?;
    let now = Timestamp::now();
    let mut stamps: Vec<Timestamp> = copies
        .iter()
        .chain(&have)
        .filter(|c| c.outcome() == BackupOutcome::Succeeded)
        .map(|c| c.at)
        .collect();
    stamps.sort_by_key(|t| std::cmp::Reverse(*t));
    stamps.dedup();
    // Only what the drive keeps crosses, or a prune would undo the next run's copy.
    let kept: Vec<Timestamp> = match retention {
        Some(r) => retention::keep(r, &stamps, now)
            .into_iter()
            .map(|i| stamps[i])
            .collect(),
        None => stamps.clone(),
    };
    let mut copied = Vec::new();
    let mut present = 0;
    for c in copies
        .iter()
        .filter(|c| c.outcome() == BackupOutcome::Succeeded)
    {
        let stamp = store::stamp(c.at);
        if have.iter().any(|h| h.at == c.at && h.made()) {
            present += 1;
            continue;
        }
        if !kept.contains(&c.at) {
            continue;
        }
        if write {
            one(c, dst, &stamp, archive)?;
        }
        copied.push(stamp);
    }
    let pruned = match retention {
        Some(r) if write && (present > 0 || !copied.is_empty()) => store::prune(dst, r, now),
        _ => Ok(Vec::new()),
    };
    Ok(Mirrored {
        copied,
        present,
        pruned,
    })
}

fn one(c: &store::Copy, dst: &Path, stamp: &str, archive: &str) -> Result<()> {
    let record = c.record.as_ref().context("no manifest")?;
    let source = c.dir.join(archive);
    if store::sha256_file(&source)? != record.sha256 {
        bail!("{} does not match its manifest", source.display());
    }
    let partial = dst.join(format!("{stamp}{}", store::PARTIAL));
    if partial.exists() {
        fs::remove_dir_all(&partial).with_context(|| format!("remove {}", partial.display()))?;
    }
    fs::create_dir_all(&partial).with_context(|| format!("create {}", partial.display()))?;
    for name in [archive, store::MANIFEST] {
        fs::copy(c.dir.join(name), partial.join(name))
            .with_context(|| format!("copy {} to {}", name, partial.display()))?;
    }
    if store::sha256_file(&partial.join(archive))? != record.sha256 {
        bail!("{} did not copy intact", partial.join(archive).display());
    }
    store::drop_apple_double(&partial)?;
    fs::rename(&partial, dst.join(stamp))?;
    store::drop_apple_double(dst)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use kbve_proto::kbve::platform::v1::BackupRecord;

    fn put(root: &Path, at: &str, outcome: BackupOutcome, body: &str, sha: Option<&str>) {
        let dir = root.join(at);
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("archive.tar.zst"), body).unwrap();
        let sha = sha.map_or_else(
            || store::sha256_file(&dir.join("archive.tar.zst")).unwrap(),
            str::to_owned,
        );
        let r = BackupRecord {
            manifest_version: 1,
            target: "t".into(),
            outcome: outcome as i32,
            sha256: sha,
            ..Default::default()
        };
        fs::write(
            dir.join(store::MANIFEST),
            kbve_proto::json::to_value(&r).unwrap().to_string(),
        )
        .unwrap();
    }

    fn names(dir: &Path) -> Vec<String> {
        let mut v: Vec<String> = fs::read_dir(dir)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        v.sort();
        v
    }

    #[test]
    fn good_copies_cross_once_and_failures_stay_behind() {
        let (src, dst) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        put(
            src.path(),
            "2026-11-14T093000Z",
            BackupOutcome::Succeeded,
            "a",
            None,
        );
        put(
            src.path(),
            "2026-11-15T093000Z",
            BackupOutcome::Failed,
            "b",
            None,
        );
        put(
            src.path(),
            "2026-11-16T093000Z",
            BackupOutcome::Succeeded,
            "c",
            None,
        );
        fs::create_dir(src.path().join("2026-11-16T120000Z.partial")).unwrap();

        let dry = run(src.path(), dst.path(), "archive.tar.zst", None, false).unwrap();
        assert_eq!(dry.copied, ["2026-11-16T093000Z", "2026-11-14T093000Z"]);
        assert!(names(dst.path()).is_empty(), "a dry run writes nothing");

        let m = run(src.path(), dst.path(), "archive.tar.zst", None, true).unwrap();
        assert_eq!(m.copied.len(), 2);
        assert_eq!(
            names(dst.path()),
            ["2026-11-14T093000Z", "2026-11-16T093000Z"]
        );
        assert_eq!(
            names(&dst.path().join("2026-11-16T093000Z")),
            ["archive.tar.zst", "manifest.json"]
        );

        let again = run(src.path(), dst.path(), "archive.tar.zst", None, true).unwrap();
        assert!(again.copied.is_empty());
        assert_eq!(again.present, 2);
    }

    #[test]
    fn a_copy_that_does_not_match_its_manifest_is_refused() {
        let (src, dst) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        put(
            src.path(),
            "2026-11-16T093000Z",
            BackupOutcome::Succeeded,
            "c",
            Some("00"),
        );
        assert!(run(src.path(), dst.path(), "archive.tar.zst", None, true).is_err());
        assert!(!dst.path().join("2026-11-16T093000Z").exists());
    }

    #[test]
    fn the_drive_keeps_its_own_retention() {
        let (src, dst) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        for d in 10..=16 {
            put(
                src.path(),
                &format!("2026-11-{d}T093000Z"),
                BackupOutcome::Succeeded,
                &d.to_string(),
                None,
            );
        }
        let r = BackupRetention {
            kind: BackupRetentionKind::Gfs as i32,
            daily: Some(2),
            ..Default::default()
        };
        let m = run(src.path(), dst.path(), "archive.tar.zst", Some(&r), true).unwrap();
        assert_eq!(m.copied, ["2026-11-16T093000Z", "2026-11-15T093000Z"]);
        assert_eq!(
            names(dst.path()),
            ["2026-11-15T093000Z", "2026-11-16T093000Z"]
        );
        let again = run(src.path(), dst.path(), "archive.tar.zst", Some(&r), true).unwrap();
        assert!(again.copied.is_empty(), "{:?}", again.copied);
    }
}
