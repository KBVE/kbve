//! Files named by their own sha256, as Git LFS keeps them: each is stored once,
//! under `<target>/objects/`, and none is ever removed. A run's record holds an
//! index of them rather than an archive.

use crate::store;
use anyhow::{Context, Result, bail};
use kbve_proto::kbve::platform::v1::{BackupDestination, BackupRetentionKind};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::Command;

pub const DIR: &str = "objects";
/// `<sha256> <bytes>` for every object held, sorted.
pub const INDEX: &str = "objects.txt";
const PART: &str = ".part";

pub fn additive(d: &BackupDestination) -> bool {
    d.retention
        .is_some_and(|r| r.kind() == BackupRetentionKind::Additive)
}

fn is_oid(s: &str) -> bool {
    s.len() == 64 && s.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

/// The object a file under `root` is: its path is the hash cut into folders, or its name is.
pub fn oid_of(root: &str, path: &str) -> Option<String> {
    let rel = path.strip_prefix(root)?.trim_start_matches('/');
    let joined = rel.replace('/', "");
    if is_oid(&joined) {
        return Some(joined);
    }
    let name = rel.rsplit('/').next()?;
    is_oid(name).then(|| name.to_owned())
}

fn place(root: &Path, oid: &str) -> PathBuf {
    root.join(&oid[..2]).join(&oid[2..4]).join(oid)
}

/// Stores `source` as `oid`; false, with nothing stored, when its bytes are not that object.
pub fn put(root: &Path, oid: &str, source: &mut impl Read) -> Result<bool> {
    let to = place(root, oid);
    let dir = to.parent().context("an object has a folder")?;
    fs::create_dir_all(dir).with_context(|| format!("create {}", dir.display()))?;
    let part = dir.join(format!("{oid}{PART}"));
    let mut file = fs::File::create(&part).with_context(|| format!("create {}", part.display()))?;
    let mut hash = Sha256::new();
    let mut buf = vec![0; 1 << 16];
    loop {
        let n = source.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hash.update(&buf[..n]);
        file.write_all(&buf[..n])?;
    }
    file.sync_all()?;
    drop(file);
    if hex::encode(hash.finalize()) != oid {
        fs::remove_file(&part)?;
        return Ok(false);
    }
    fs::rename(&part, &to).with_context(|| format!("store {}", to.display()))?;
    Ok(true)
}

#[derive(Default)]
pub struct Held {
    /// Every object whose bytes match its name, and its size.
    pub good: BTreeMap<String, u64>,
    pub damaged: BTreeSet<String>,
}

/// Reads and hashes every object under `root`.
pub fn held(root: &Path) -> Result<Held> {
    let mut out = Held::default();
    if !root.exists() {
        return Ok(out);
    }
    for e in walkdir::WalkDir::new(root) {
        let e = e.with_context(|| format!("read {}", root.display()))?;
        let name = e.file_name().to_string_lossy().into_owned();
        if !e.file_type().is_file() || !is_oid(&name) || e.path() != place(root, &name) {
            continue;
        }
        // A sector that cannot be read is damage to repair, not a reason to stop.
        match store::sha256_file(e.path()) {
            Ok(sum) if sum == name => {
                out.good.insert(name, e.metadata()?.len());
            }
            _ => {
                out.damaged.insert(name);
            }
        }
    }
    Ok(out)
}

/// The index of `good` written into `dir`: its sha256, and the bytes of all it lists.
pub fn write_index(dir: &Path, good: &BTreeMap<String, u64>) -> Result<(String, u64)> {
    let mut text = String::new();
    for (oid, size) in good {
        let _ = writeln!(text, "{oid} {size}");
    }
    let path = dir.join(INDEX);
    fs::write(&path, text).with_context(|| format!("write {}", path.display()))?;
    Ok((store::sha256_file(&path)?, good.values().sum()))
}

/// Every LFS object the commit checked out at `repo` points at.
pub fn needed(repo: &Path) -> Result<BTreeSet<String>> {
    let out = Command::new("git")
        .arg("-C")
        .arg(repo)
        .args(["grep", "-h", "--full-name", "--all-match"])
        .args(["-e", "^version https://git-lfs.github.com/spec/v1$", "--or"])
        .args(["-e", "^oid sha256:[0-9a-f]*$", "HEAD", "--", ":/"])
        .output()
        .context("start git")?;
    let oids: BTreeSet<String> = String::from_utf8_lossy(&out.stdout)
        .lines()
        .filter_map(|l| l.strip_prefix("oid sha256:"))
        .filter(|o| is_oid(o))
        .map(str::to_owned)
        .collect();
    if oids.is_empty() {
        bail!(
            "no LFS pointer found in {}: {}",
            repo.display(),
            String::from_utf8_lossy(&out.stderr).trim()
        );
    }
    Ok(oids)
}

/// What a check found, with the first few named.
pub fn name_some(what: &str, oids: &[&String]) -> Option<String> {
    let first: Vec<&str> = oids.iter().take(3).map(|o| o.as_str()).collect();
    (!oids.is_empty()).then(|| format!("{} {what}: {}", oids.len(), first.join(", ")))
}

/// macOS leaves a `._` file beside each folder it makes on exFAT, not only beside files.
fn sweep_apple_double(root: &Path) -> Result<()> {
    for e in walkdir::WalkDir::new(root) {
        let e = e.with_context(|| format!("read {}", root.display()))?;
        if e.file_type().is_file() && e.file_name().to_string_lossy().starts_with("._") {
            fs::remove_file(e.path()).with_context(|| format!("remove {}", e.path().display()))?;
        }
    }
    Ok(())
}

pub struct Mirrored {
    /// Objects copied, or that would be on a dry run.
    pub copied: usize,
    pub present: usize,
    /// On the drive, damaged there, and with no good copy on the host.
    pub lost: Vec<String>,
}

/// Copies to `dst` each object in `src` that `dst` lacks or holds damaged.
pub fn mirror(src: &Path, dst: &Path, write: bool) -> Result<Mirrored> {
    let there = held(dst)?;
    let mut out = Mirrored {
        copied: 0,
        present: there.good.len(),
        lost: Vec::new(),
    };
    let here = held(src)?;
    if let Some(p) = name_some("damaged", &here.damaged.iter().collect::<Vec<_>>()) {
        bail!("{} holds {p}", src.display());
    }
    for oid in here.good.keys().filter(|o| !there.good.contains_key(*o)) {
        if write {
            let from = place(src, oid);
            let mut file =
                fs::File::open(&from).with_context(|| format!("open {}", from.display()))?;
            if !put(dst, oid, &mut file)? {
                bail!("{oid} did not copy intact");
            }
        }
        out.copied += 1;
    }
    if write {
        sweep_apple_double(dst)?;
    }
    out.lost = there
        .damaged
        .into_iter()
        .filter(|o| !here.good.contains_key(o))
        .collect();
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn oid(body: &str) -> String {
        hex::encode(Sha256::digest(body))
    }

    fn store_all(root: &Path, bodies: &[&str]) {
        for b in bodies {
            assert!(put(root, &oid(b), &mut b.as_bytes()).unwrap());
        }
    }

    #[test]
    fn an_object_is_known_by_its_folders_or_its_name() {
        let o = oid("a");
        let cut = format!("/data/lfs/{}/{}/{}", &o[..2], &o[2..4], &o[4..]);
        assert_eq!(oid_of("/data/lfs", &cut).as_ref(), Some(&o));
        let whole = format!("/data/lfs/{}/{}/{o}", &o[..2], &o[2..4]);
        assert_eq!(oid_of("/data/lfs", &whole).as_ref(), Some(&o));
        assert_eq!(oid_of("/data/lfs", "/data/lfs/tmp/upload-1"), None);
        assert_eq!(oid_of("/data/lfs", &format!("/data/other/{o}")), None);
    }

    #[test]
    fn bytes_that_are_not_the_object_are_not_stored() {
        let dir = tempfile::tempdir().unwrap();
        assert!(!put(dir.path(), &oid("a"), &mut &b"b"[..]).unwrap());
        assert!(held(dir.path()).unwrap().good.is_empty());
        store_all(dir.path(), &["a"]);
        assert!(!put(dir.path(), &oid("a"), &mut &b"b"[..]).unwrap());
        assert_eq!(
            held(dir.path()).unwrap().good,
            BTreeMap::from([(oid("a"), 1)]),
            "a bad arrival leaves the good one"
        );
    }

    #[test]
    fn a_drive_gains_what_it_lacks_is_repaired_and_loses_nothing() {
        let (src, dst) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        store_all(src.path(), &["a", "b", "c"]);
        store_all(dst.path(), &["a", "b", "only here"]);
        fs::write(dst.path().join("._ca"), "").unwrap();
        fs::write(place(dst.path(), &oid("b")), "rot").unwrap();

        let dry = mirror(src.path(), dst.path(), false).unwrap();
        assert_eq!((dry.copied, dry.present), (2, 2));
        assert_eq!(held(dst.path()).unwrap().damaged.len(), 1);

        let m = mirror(src.path(), dst.path(), true).unwrap();
        assert_eq!((m.copied, m.lost.len()), (2, 0));
        assert!(!dst.path().join("._ca").exists());
        let after = held(dst.path()).unwrap();
        assert!(after.damaged.is_empty());
        let all: BTreeSet<String> = ["a", "b", "c", "only here"].map(oid).into();
        assert_eq!(after.good.into_keys().collect::<BTreeSet<_>>(), all);

        fs::write(place(dst.path(), &oid("only here")), "rot").unwrap();
        let m = mirror(src.path(), dst.path(), true).unwrap();
        assert_eq!(m.lost, [oid("only here")]);
        fs::write(place(src.path(), &oid("a")), "rot").unwrap();
        assert!(mirror(src.path(), dst.path(), true).is_err());
    }
}
