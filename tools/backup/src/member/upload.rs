//! A member's sealed copies, as they sit on its drive, to a HOST destination:
//! `<path>/<target>/<member>/<YYYY-MM-DDTHHMMSSZ>/`, by sftp over wg, or by a plain copy when the host is this member.

use crate::{retention, store};
use anyhow::{Context, Result, bail};
use jiff::Timestamp;
use kbve_proto::kbve::platform::v1::{BackupOutcome, BackupRetention};
use std::fs;
use std::io::Write;
use std::net::{TcpStream, ToSocketAddrs};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

/// The far end of an upload, its paths written with `/`.
pub trait Far {
    /// Entry names in `dir`; none when it does not exist.
    fn names(&self, dir: &str) -> Result<Vec<String>>;
    /// Makes `dir` afresh, with its parents, holding `files`.
    fn put(&self, files: &[PathBuf], dir: &str) -> Result<()>;
    fn get(&self, file: &str, to: &Path) -> Result<()>;
    fn rename(&self, from: &str, to: &str) -> Result<()>;
    /// Removes `dir` and the files in it.
    fn remove(&self, dir: &str) -> Result<()>;
}

/// A directory this machine can write itself.
pub struct Dir;

impl Far for Dir {
    fn names(&self, dir: &str) -> Result<Vec<String>> {
        let Ok(read) = fs::read_dir(dir) else {
            return Ok(Vec::new());
        };
        read.map(|e| Ok(e?.file_name().to_string_lossy().into_owned()))
            .collect()
    }
    fn put(&self, files: &[PathBuf], dir: &str) -> Result<()> {
        let dir = Path::new(dir);
        if dir.exists() {
            fs::remove_dir_all(dir).with_context(|| format!("remove {}", dir.display()))?;
        }
        fs::create_dir_all(dir).with_context(|| format!("create {}", dir.display()))?;
        for f in files {
            let name = f.file_name().context("a file with no name")?;
            fs::copy(f, dir.join(name))
                .with_context(|| format!("copy {} to {}", f.display(), dir.display()))?;
        }
        Ok(())
    }
    fn get(&self, file: &str, to: &Path) -> Result<()> {
        fs::copy(file, to).with_context(|| format!("copy {file}"))?;
        Ok(())
    }
    fn rename(&self, from: &str, to: &str) -> Result<()> {
        fs::rename(from, to).with_context(|| format!("rename {from}"))
    }
    fn remove(&self, dir: &str) -> Result<()> {
        fs::remove_dir_all(dir).with_context(|| format!("remove {dir}"))
    }
}

/// Another member, through OpenSSH's `sftp`, which macOS, Linux and Windows
/// all ship. The login is whatever `~/.ssh/config` gives its wg address.
pub struct Sftp {
    pub to: String,
}

/// Whether anything listens where ssh would connect for `to`: a host that is
/// off, asleep or takes no logins is waited for, a login it refuses is a failure.
pub fn listens(to: &str) -> Result<bool> {
    let out = Command::new("ssh")
        .args(["-G", to])
        .output()
        .context("run ssh -G")?;
    let (host, port) = endpoint(&String::from_utf8_lossy(&out.stdout))
        .with_context(|| format!("ssh -G {to} names no host and port"))?;
    Ok(open(&host, port, Duration::from_secs(5)))
}

fn endpoint(config: &str) -> Option<(String, u16)> {
    let value = |key: &str| {
        config
            .lines()
            .find_map(|l| l.strip_prefix(key)?.strip_prefix(' '))
            .map(str::trim)
    };
    Some((value("hostname")?.to_owned(), value("port")?.parse().ok()?))
}

fn open(host: &str, port: u16, wait: Duration) -> bool {
    (host, port)
        .to_socket_addrs()
        .is_ok_and(|mut at| at.any(|a| TcpStream::connect_timeout(&a, wait).is_ok()))
}

impl Sftp {
    fn batch(&self, lines: &[String]) -> Result<String> {
        let mut child = Command::new("sftp")
            .args([
                "-q",
                "-b",
                "-",
                "-o",
                "BatchMode=yes",
                "-o",
                "ConnectTimeout=15",
            ])
            .arg(&self.to)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .context("run sftp")?;
        child
            .stdin
            .take()
            .context("sftp stdin")?
            .write_all((lines.join("\n") + "\n").as_bytes())?;
        let out = child.wait_with_output()?;
        if !out.status.success() {
            bail!(
                "sftp {}: {}",
                self.to,
                String::from_utf8_lossy(&out.stderr).trim()
            );
        }
        Ok(String::from_utf8_lossy(&out.stdout).into_owned())
    }
}

/// An sftp batch argument. Windows paths go with `/`, which its sftp reads,
/// because sftp takes `\` as an escape.
fn quote(p: &str) -> Result<String> {
    if p.contains(['"', '\n', '\r']) {
        bail!("{p:?} cannot go in an sftp batch");
    }
    Ok(format!("\"{}\"", p.replace('\\', "/")))
}

fn local(p: &Path) -> Result<String> {
    quote(&p.to_string_lossy())
}

/// `ls -1` output: one path per line, among sftp's echo of its own commands.
fn listed(out: &str) -> Vec<String> {
    out.lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with("sftp>"))
        .map(|l| l.rsplit('/').next().unwrap_or(l).to_owned())
        .filter(|n| n != "." && n != "..")
        .collect()
}

/// `-mkdir` for each folder from the top down; sftp has no `mkdir -p`.
fn mkdirs(dir: &str) -> Result<Vec<String>> {
    dir.match_indices('/')
        .map(|(i, _)| &dir[..i])
        .chain([dir])
        .filter(|p| !p.is_empty() && !p.ends_with('/'))
        .map(|p| Ok(format!("-mkdir {}", quote(p)?)))
        .collect()
}

impl Far for Sftp {
    fn names(&self, dir: &str) -> Result<Vec<String>> {
        Ok(listed(&self.batch(&[format!("-ls -1 {}", quote(dir)?)])?))
    }
    fn put(&self, files: &[PathBuf], dir: &str) -> Result<()> {
        let mut lines = vec![
            format!("-rm {}", quote(&format!("{dir}/*"))?),
            format!("-rmdir {}", quote(dir)?),
        ];
        lines.extend(mkdirs(dir)?);
        for f in files {
            let name = f.file_name().context("a file with no name")?;
            lines.push(format!(
                "put {} {}",
                local(f)?,
                quote(&format!("{dir}/{}", name.to_string_lossy()))?
            ));
        }
        self.batch(&lines).map(drop)
    }
    fn get(&self, file: &str, to: &Path) -> Result<()> {
        self.batch(&[format!("get {} {}", quote(file)?, local(to)?)])
            .map(drop)
    }
    fn rename(&self, from: &str, to: &str) -> Result<()> {
        self.batch(&[format!("rename {} {}", quote(from)?, quote(to)?)])
            .map(drop)
    }
    fn remove(&self, dir: &str) -> Result<()> {
        self.batch(&[
            format!("-rm {}", quote(&format!("{dir}/*"))?),
            format!("rmdir {}", quote(dir)?),
        ])
        .map(drop)
    }
}

pub struct Pushed {
    /// Stamps uploaded, or that would be on a dry run.
    pub copied: Vec<String>,
    pub present: usize,
    pub pruned: Result<Vec<String>>,
}

/// Uploads each good copy in `src` that `dir` lacks and its retention keeps,
/// reads the archive back against its manifest's sha256 before it takes its
/// stamp's name, then prunes `dir` to `retention`.
pub fn push(
    src: &Path,
    far: &dyn Far,
    dir: &str,
    archive: &str,
    retention: Option<&BackupRetention>,
    write: bool,
) -> Result<Pushed> {
    let (copies, _) = store::list(src)?;
    let good: Vec<&store::Copy> = copies
        .iter()
        .filter(|c| c.outcome() == BackupOutcome::Succeeded)
        .collect();
    let names = far.names(dir)?;
    // Only verified copies ever take a stamp's name there, so each is good.
    let mut there: Vec<Timestamp> = names.iter().filter_map(|n| store::parse_stamp(n)).collect();
    let mut partial: Vec<String> = names
        .iter()
        .filter(|n| {
            n.strip_suffix(store::PARTIAL)
                .and_then(store::parse_stamp)
                .is_some()
        })
        .cloned()
        .collect();
    let now = Timestamp::now();
    let mut stamps: Vec<Timestamp> = good.iter().map(|c| c.at).chain(there.clone()).collect();
    stamps.sort_by_key(|t| std::cmp::Reverse(*t));
    stamps.dedup();
    let kept: Vec<Timestamp> = match retention {
        Some(r) => retention::keep(r, &stamps, now)
            .into_iter()
            .map(|i| stamps[i])
            .collect(),
        None => stamps.clone(),
    };
    let (mut copied, mut present) = (Vec::new(), 0);
    for c in good {
        if there.contains(&c.at) {
            present += 1;
            continue;
        }
        if !kept.contains(&c.at) {
            continue;
        }
        if write {
            one(c, far, dir, archive)?;
            there.push(c.at);
        }
        copied.push(store::stamp(c.at));
    }
    // A retried stamp's `.partial` was renamed away by its upload.
    partial.retain(|p| {
        p.strip_suffix(store::PARTIAL)
            .is_none_or(|s| !copied.iter().any(|c| c == s))
    });
    let pruned = match retention {
        Some(r) if write && (present > 0 || !copied.is_empty()) => {
            prune(far, dir, r, &there, &partial, now)
        }
        _ => Ok(Vec::new()),
    };
    Ok(Pushed {
        copied,
        present,
        pruned,
    })
}

fn one(c: &store::Copy, far: &dyn Far, dir: &str, archive: &str) -> Result<()> {
    let record = c.record.as_ref().context("no manifest")?;
    let source = c.dir.join(archive);
    if store::sha256_file(&source)? != record.sha256 {
        bail!("{} does not match its manifest", source.display());
    }
    let stamp = store::stamp(c.at);
    let partial = format!("{dir}/{stamp}{}", store::PARTIAL);
    far.put(&[source, c.dir.join(store::MANIFEST)], &partial)?;
    let scratch = tempfile::tempdir().context("make a temp folder")?;
    let back = scratch.path().join(archive);
    far.get(&format!("{partial}/{archive}"), &back)?;
    if store::sha256_file(&back)? != record.sha256 {
        bail!("{partial}/{archive} did not upload intact");
    }
    far.rename(&partial, &format!("{dir}/{stamp}"))
}

fn prune(
    far: &dyn Far,
    dir: &str,
    retention: &BackupRetention,
    there: &[Timestamp],
    partial: &[String],
    now: Timestamp,
) -> Result<Vec<String>> {
    // A copy stamped ahead of the clock is left alone and not counted.
    let ahead = now.checked_add(jiff::ToSpan::hour(1)).unwrap_or(now);
    let mut stamps: Vec<Timestamp> = there.iter().copied().filter(|t| *t <= ahead).collect();
    stamps.sort_by_key(|t| std::cmp::Reverse(*t));
    stamps.dedup();
    let kept = retention::keep(retention, &stamps, now);
    let mut gone: Vec<String> = stamps
        .iter()
        .enumerate()
        .filter(|(i, _)| !kept.contains(i))
        .map(|(_, t)| format!("{dir}/{}", store::stamp(*t)))
        .collect();
    gone.extend(partial.iter().map(|p| format!("{dir}/{p}")));
    for g in &gone {
        far.remove(g)?;
    }
    Ok(gone)
}

#[cfg(test)]
mod tests {
    use super::*;
    use kbve_proto::kbve::platform::v1::{BackupRecord, BackupRetentionKind};

    fn put(root: &Path, at: &str, outcome: BackupOutcome, body: &str, sha: Option<&str>) {
        let dir = root.join(at);
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("t.7z"), body).unwrap();
        let sha = sha.map_or_else(
            || store::sha256_file(&dir.join("t.7z")).unwrap(),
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
        let mut v = Dir.names(&dir.to_string_lossy()).unwrap();
        v.sort();
        v
    }

    fn far(root: &Path) -> String {
        root.join("member-secrets/host-b")
            .to_string_lossy()
            .replace('\\', "/")
    }

    #[test]
    fn a_host_that_does_not_listen_is_told_from_one_that_does() {
        let on = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = on.local_addr().unwrap().port();
        let config = format!("user example\nhostname 127.0.0.1\nport {port}\nportfoo 1\n");
        let (host, at) = endpoint(&config).unwrap();
        assert_eq!((host.as_str(), at), ("127.0.0.1", port));
        assert!(open(&host, at, Duration::from_secs(1)));
        // Not `at` once closed: a child another test starts can still hold its listener.
        assert!(!open(&host, 1, Duration::from_secs(1)));
        assert_eq!(endpoint("user example\n"), None);
    }

    #[test]
    fn good_copies_go_up_once_and_failures_stay_behind() {
        let (src, host) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        put(
            src.path(),
            "2026-12-06T120000Z",
            BackupOutcome::Succeeded,
            "a",
            None,
        );
        put(
            src.path(),
            "2026-12-13T120000Z",
            BackupOutcome::Failed,
            "b",
            None,
        );
        put(
            src.path(),
            "2026-12-14T120000Z",
            BackupOutcome::Succeeded,
            "c",
            None,
        );
        let dir = far(host.path());

        let dry = push(src.path(), &Dir, &dir, "t.7z", None, false).unwrap();
        assert_eq!(dry.copied, ["2026-12-14T120000Z", "2026-12-06T120000Z"]);
        assert!(!Path::new(&dir).exists(), "a dry run writes nothing");

        let p = push(src.path(), &Dir, &dir, "t.7z", None, true).unwrap();
        assert_eq!(p.copied.len(), 2);
        let dir_path = Path::new(&dir);
        assert_eq!(
            names(dir_path),
            ["2026-12-06T120000Z", "2026-12-14T120000Z"]
        );
        assert_eq!(
            names(&dir_path.join("2026-12-14T120000Z")),
            ["manifest.json", "t.7z"]
        );

        let again = push(src.path(), &Dir, &dir, "t.7z", None, true).unwrap();
        assert!(again.copied.is_empty());
        assert_eq!(again.present, 2);
    }

    #[test]
    fn a_copy_that_does_not_match_its_manifest_never_goes_up() {
        let (src, host) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        put(
            src.path(),
            "2026-12-14T120000Z",
            BackupOutcome::Succeeded,
            "c",
            Some("00"),
        );
        let dir = far(host.path());
        assert!(push(src.path(), &Dir, &dir, "t.7z", None, true).is_err());
        assert!(names(Path::new(&dir)).is_empty());
    }

    #[test]
    fn the_host_keeps_its_own_retention_and_loses_a_dead_upload() {
        let (src, host) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        for d in 10..=16 {
            put(
                src.path(),
                &format!("2026-12-{d}T120000Z"),
                BackupOutcome::Succeeded,
                &d.to_string(),
                None,
            );
        }
        let dir = far(host.path());
        fs::create_dir_all(Path::new(&dir).join("2026-12-09T120000Z.partial")).unwrap();
        let r = BackupRetention {
            kind: BackupRetentionKind::Gfs as i32,
            daily: Some(2),
            ..Default::default()
        };
        let p = push(src.path(), &Dir, &dir, "t.7z", Some(&r), true).unwrap();
        assert_eq!(p.copied, ["2026-12-16T120000Z", "2026-12-15T120000Z"]);
        assert_eq!(p.pruned.unwrap().len(), 1, "the dead .partial");
        assert_eq!(
            names(Path::new(&dir)),
            ["2026-12-15T120000Z", "2026-12-16T120000Z"]
        );
    }

    #[test]
    fn a_retried_upload_is_not_pruned_as_its_own_dead_partial() {
        let (src, host) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        for d in 14..=15 {
            put(
                src.path(),
                &format!("2026-12-{d}T120000Z"),
                BackupOutcome::Succeeded,
                &d.to_string(),
                None,
            );
        }
        let dir = far(host.path());
        fs::create_dir_all(Path::new(&dir).join("2026-12-14T120000Z.partial")).unwrap();
        fs::create_dir_all(Path::new(&dir).join("2026-12-01T120000Z.partial")).unwrap();
        let r = BackupRetention {
            kind: BackupRetentionKind::Gfs as i32,
            daily: Some(7),
            ..Default::default()
        };
        let p = push(src.path(), &Dir, &dir, "t.7z", Some(&r), true).unwrap();
        assert_eq!(p.copied, ["2026-12-15T120000Z", "2026-12-14T120000Z"]);
        assert_eq!(
            p.pruned.unwrap(),
            [format!("{dir}/2026-12-01T120000Z.partial")]
        );
        assert_eq!(
            names(Path::new(&dir)),
            ["2026-12-14T120000Z", "2026-12-15T120000Z"]
        );
    }

    /// `Dir`, whose read-backs wait until both uploads have fetched theirs.
    struct Together<'a>(&'a std::sync::Barrier);

    impl Far for Together<'_> {
        fn names(&self, dir: &str) -> Result<Vec<String>> {
            Dir.names(dir)
        }
        fn put(&self, files: &[PathBuf], dir: &str) -> Result<()> {
            Dir.put(files, dir)
        }
        fn get(&self, file: &str, to: &Path) -> Result<()> {
            let got = Dir.get(file, to);
            self.0.wait();
            got
        }
        fn rename(&self, from: &str, to: &str) -> Result<()> {
            Dir.rename(from, to)
        }
        fn remove(&self, dir: &str) -> Result<()> {
            Dir.remove(dir)
        }
    }

    #[test]
    fn two_uploads_of_one_stamp_and_name_do_not_share_a_file() {
        let both = std::sync::Barrier::new(2);
        let upload = |body: &str| {
            let (src, host) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
            put(
                src.path(),
                "2026-12-14T120000Z",
                BackupOutcome::Succeeded,
                body,
                None,
            );
            let dir = far(host.path());
            push(src.path(), &Together(&both), &dir, "t.7z", None, true).map(|p| p.copied)
        };
        let (a, b) = std::thread::scope(|s| {
            let a = s.spawn(|| upload("a"));
            let b = s.spawn(|| upload("b"));
            (a.join().unwrap(), b.join().unwrap())
        });
        assert_eq!(a.unwrap(), ["2026-12-14T120000Z"]);
        assert_eq!(b.unwrap(), ["2026-12-14T120000Z"]);
    }

    #[test]
    fn sftp_batches_quote_and_list() {
        assert_eq!(
            quote(r"C:\Users\example\x.7z").unwrap(),
            "\"C:/Users/example/x.7z\""
        );
        assert!(quote("a\"b").is_err());
        assert!(quote("a\nrm b").is_err());
        assert_eq!(
            mkdirs("/Users/example/b").unwrap(),
            [
                "-mkdir \"/Users\"",
                "-mkdir \"/Users/example\"",
                "-mkdir \"/Users/example/b\""
            ]
        );
        let out = "sftp> -ls -1 \"/x/member-secrets/host-b\"\n/x/member-secrets/host-b/2026-12-14T120000Z\n/x/member-secrets/host-b/2026-12-15T120000Z.partial\n";
        assert_eq!(
            listed(out),
            ["2026-12-14T120000Z", "2026-12-15T120000Z.partial"]
        );
    }
}
