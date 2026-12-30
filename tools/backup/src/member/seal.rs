//! A member's own files to a drive, as an AES 7z:
//! `<drive>/<path>/<target>/<member>/<YYYY-MM-DDTHHMMSSZ>/<target>.7z` beside a manifest.json.

use crate::store;
use anyhow::{Context, Result, bail};
use jiff::Timestamp;
use kbve_proto::kbve::platform::v1::{
    BackupDestination, BackupOutcome, BackupRecord, BackupTarget, LocalFilesSource,
};
use sevenz_rust2::encoder_options::{AesEncoderOptions, Lzma2Options};
use sevenz_rust2::{ArchiveEntry, ArchiveReader, ArchiveWriter, Password};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::{self, Read};
use std::path::{Path, PathBuf};

/// 7-Zip's own key stretching, 2^19 SHA-256 rounds; the library's default is 2^8.
const KDF_CYCLES_POWER: u8 = 19;
pub const MIN_PASSPHRASE: usize = 12;

/// Files to take, by `/`-separated name under home, and optional paths missing here.
pub fn collect(
    home: &Path,
    src: &LocalFilesSource,
) -> Result<(BTreeMap<String, PathBuf>, Vec<String>)> {
    let excluded = |rel: &str| {
        src.exclude.iter().any(|e| {
            let e = e.trim_end_matches('/');
            rel == e || rel.strip_prefix(e).is_some_and(|r| r.starts_with('/'))
        })
    };
    let mut files = BTreeMap::new();
    let mut missing = Vec::new();
    let wanted = src.paths.iter().map(|p| (p, true));
    for (path, required) in wanted.chain(src.optional_paths.iter().map(|p| (p, false))) {
        let root = home.join(path.trim_end_matches('/'));
        if fs::symlink_metadata(&root).is_err() {
            if required {
                bail!("{path} is not under {}", home.display());
            }
            missing.push(path.clone());
            continue;
        }
        for entry in walkdir::WalkDir::new(&root).follow_links(false) {
            let entry = entry?;
            if !entry.file_type().is_file() || os_clutter(&entry.file_name().to_string_lossy()) {
                continue;
            }
            let rel = entry
                .path()
                .strip_prefix(home)?
                .components()
                .map(|c| c.as_os_str().to_string_lossy())
                .collect::<Vec<_>>()
                .join("/");
            if !excluded(&rel) {
                files.insert(rel, entry.into_path());
            }
        }
    }
    Ok((files, missing))
}

/// What Finder, Explorer and macOS's AppleDouble leave beside real files.
fn os_clutter(name: &str) -> bool {
    name.starts_with("._")
        || name == ".DS_Store"
        || name.eq_ignore_ascii_case("Thumbs.db")
        || name.eq_ignore_ascii_case("desktop.ini")
}

struct Hashing<'a, R>(R, &'a mut Sha256);

impl<R: Read> Read for Hashing<'_, R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let n = self.0.read(buf)?;
        self.1.update(&buf[..n]);
        Ok(n)
    }
}

fn aes(passphrase: &str) -> AesEncoderOptions {
    let mut o = AesEncoderOptions::new(Password::from(passphrase));
    o.num_cycles_power = KDF_CYCLES_POWER;
    o
}

/// Writes the archive and returns each file's sha256 as it was read.
fn write(
    path: &Path,
    files: &BTreeMap<String, PathBuf>,
    passphrase: &str,
) -> Result<BTreeMap<String, String>> {
    let mut w = ArchiveWriter::create(path)?;
    w.set_content_methods(vec![
        aes(passphrase).into(),
        Lzma2Options::from_level(9).into(),
    ]);
    w.set_encrypt_header(true);
    let mut sums = BTreeMap::new();
    for (name, src) in files {
        let mut hash = Sha256::new();
        let file = File::open(src).with_context(|| format!("open {}", src.display()))?;
        w.push_archive_entry(
            ArchiveEntry::from_path(src, name.clone()),
            Some(Hashing(file, &mut hash)),
        )?;
        sums.insert(name.clone(), hex::encode(hash.finalize()));
    }
    w.finish()?;
    Ok(sums)
}

/// Opens with the passphrase and holds every entry to the sums taken while
/// writing; without it, not even the names may read.
fn verify(path: &Path, passphrase: &str, sums: &BTreeMap<String, String>) -> Result<()> {
    if ArchiveReader::open(path, Password::empty()).is_ok() {
        bail!("{} opens without the passphrase", path.display());
    }
    let mut r = ArchiveReader::open(path, Password::from(passphrase))?;
    let mut got = BTreeMap::new();
    r.for_each_entries(|entry, data| {
        let mut body = Vec::new();
        data.read_to_end(&mut body)?;
        got.insert(entry.name().to_owned(), hex::encode(Sha256::digest(&body)));
        Ok(true)
    })?;
    if &got != sums {
        bail!("{} does not read back as written", path.display());
    }
    Ok(())
}

pub fn target_dir(root: &Path, d: &BackupDestination, t: &BackupTarget, member: &str) -> PathBuf {
    let sub = d.drive.as_ref().map_or("", |v| v.path.as_str());
    root.join(sub).join(&t.name).join(member)
}

/// Whether `passphrase` opens the newest good copy, if there is one.
pub fn opens_last(dir: &Path, t: &BackupTarget, passphrase: &str) -> Result<Option<bool>> {
    let (copies, _) = store::list(dir)?;
    let Some(last) = copies
        .iter()
        .find(|c| c.outcome() == BackupOutcome::Succeeded)
    else {
        return Ok(None);
    };
    let path = last.dir.join(format!("{}.7z", t.name));
    Ok(Some(
        ArchiveReader::open(&path, Password::from(passphrase)).is_ok(),
    ))
}

pub struct Made {
    pub record: BackupRecord,
    pub files: usize,
    pub missing: Vec<String>,
    pub pruned: Result<Vec<PathBuf>>,
}

pub fn run(
    t: &BackupTarget,
    d: &BackupDestination,
    home: &Path,
    dir: &Path,
    member: &str,
    passphrase: &str,
) -> Result<Made> {
    let src = t.local_files.as_ref().context("no local_files")?;
    if !src.members.iter().any(|m| m == member) {
        bail!("{member} is not one of {}'s members", t.name);
    }
    let started = Timestamp::now();
    let (files, missing) = collect(home, src)?;
    if files.is_empty() {
        bail!("nothing to copy");
    }
    let stamp = store::stamp(started);
    let partial = dir.join(format!("{stamp}{}", store::PARTIAL));
    fs::create_dir_all(&partial).with_context(|| format!("create {}", partial.display()))?;
    let archive_path = partial.join(format!("{}.7z", t.name));

    let made = write(&archive_path, &files, passphrase)
        .and_then(|sums| verify(&archive_path, passphrase, &sums));
    let mut record = BackupRecord {
        manifest_version: 1,
        target: t.name.clone(),
        started_at: started.to_string(),
        finished_at: Timestamp::now().to_string(),
        source: format!("member:{member}"),
        location: format!(
            "drive:{}:{}/{}/{member}/{stamp}/",
            d.drive.as_ref().map_or("", |v| v.drive.as_str()),
            d.drive.as_ref().map_or("", |v| v.path.as_str()),
            t.name
        ),
        compression: d.compression,
        encryption: d.encryption.clone(),
        tools: vec![
            concat!("backup ", env!("CARGO_PKG_VERSION")).into(),
            "sevenz-rust2 0.27".into(),
        ],
        ..Default::default()
    };
    match made {
        Ok(()) => {
            record.set_outcome(BackupOutcome::Succeeded);
            record.bytes = fs::metadata(&archive_path)?.len();
            record.sha256 = store::sha256_file(&archive_path)?;
        }
        Err(e) => {
            record.set_outcome(BackupOutcome::Failed);
            record.error = Some(format!("{e:#}"));
        }
    }
    fs::write(
        partial.join(store::MANIFEST),
        serde_json::to_string_pretty(&kbve_proto::json::to_value(&record)?)? + "\n",
    )?;
    store::drop_apple_double(&partial)?;
    let final_dir = dir.join(&stamp);
    fs::rename(&partial, &final_dir)?;
    store::drop_apple_double(dir)?;
    let pruned = match (&d.retention, record.outcome()) {
        (Some(r), BackupOutcome::Succeeded) => store::prune(dir, r, Timestamp::now()),
        _ => Ok(Vec::new()),
    };
    Ok(Made {
        record,
        files: files.len(),
        missing,
        pruned,
    })
}

fn under(name: &str, list: &[String]) -> bool {
    list.iter().any(|p| {
        let p = p.trim_end_matches('/');
        name == p || name.strip_prefix(p).is_some_and(|r| r.starts_with('/'))
    })
}

/// A `/`-separated name that stays under home on every OS.
fn safe(name: &str) -> bool {
    !name.is_empty()
        && !name.contains(['\\', ':'])
        && name
            .split('/')
            .all(|c| !c.is_empty() && c != "." && c != "..")
}

/// The newest good copy in `dir`, checked against its manifest's sha256.
pub fn newest(dir: &Path, t: &BackupTarget) -> Result<(PathBuf, BackupRecord)> {
    let (copies, _) = store::list(dir)?;
    let copy = copies
        .into_iter()
        .find(|c| c.outcome() == BackupOutcome::Succeeded)
        .with_context(|| format!("no good copy in {}", dir.display()))?;
    let record = copy.record.context("no manifest")?;
    let path = copy.dir.join(format!("{}.7z", t.name));
    if store::sha256_file(&path)? != record.sha256 {
        bail!("{} does not match its manifest", path.display());
    }
    Ok((path, record))
}

#[derive(Default)]
pub struct Restored {
    pub written: Vec<String>,
    pub same: Vec<String>,
    pub differs: Vec<String>,
    /// member_only files sealed on another member.
    pub held: Vec<String>,
}

/// Puts a copy sealed on `from` back under `home` on `here`. A file already
/// there that differs is left alone unless `overwrite`; nothing is written
/// unless `write`.
#[allow(clippy::too_many_arguments)]
pub fn restore(
    archive: &Path,
    passphrase: &str,
    src: &LocalFilesSource,
    from: &str,
    here: &str,
    home: &Path,
    write: bool,
    overwrite: bool,
) -> Result<Restored> {
    let mut r = ArchiveReader::open(archive, Password::from(passphrase))
        .map_err(|_| anyhow::anyhow!("the passphrase does not open {}", archive.display()))?;
    let mut entries = BTreeMap::new();
    r.for_each_entries(|e, data| {
        if !e.is_directory() {
            let mut body = Vec::new();
            data.read_to_end(&mut body)?;
            entries.insert(e.name().to_owned(), body);
        }
        Ok(true)
    })?;
    let taken: Vec<String> = src
        .paths
        .iter()
        .chain(&src.optional_paths)
        .cloned()
        .collect();
    let mut out = Restored::default();
    for (name, body) in &entries {
        if !safe(name) || !under(name, &taken) {
            bail!(
                "{} holds {name:?}, which the row does not take",
                archive.display()
            );
        }
        if from != here && under(name, &src.member_only) {
            out.held.push(name.clone());
            continue;
        }
        let dest = name.split('/').fold(home.to_path_buf(), |p, c| p.join(c));
        match fs::read(&dest) {
            Ok(have) if have == *body => {
                out.same.push(name.clone());
                continue;
            }
            Ok(_) if !overwrite => {
                out.differs.push(name.clone());
                continue;
            }
            _ => {}
        }
        if write {
            put(&dest, body)?;
        }
        out.written.push(name.clone());
    }
    Ok(out)
}

/// Written beside, owner-only on unix, then renamed into place.
fn put(dest: &Path, body: &[u8]) -> Result<()> {
    let parent = dest.parent().context("no parent")?;
    fs::create_dir_all(parent).with_context(|| format!("create {}", parent.display()))?;
    let tmp = dest.with_file_name(format!(
        "{}.kbve-restore",
        dest.file_name().context("no file name")?.to_string_lossy()
    ));
    let mut o = fs::OpenOptions::new();
    o.write(true).create(true).truncate(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut o, 0o600);
    io::Write::write_all(&mut o.open(&tmp)?, body)?;
    fs::rename(&tmp, dest).with_context(|| format!("write {}", dest.display()))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row() -> BackupTarget {
        let row = serde_json::json!({
            "name": "member-secrets", "durability": "BACKUP_DURABILITY_IRREPLACEABLE",
            "runner": "BACKUP_RUNNER_MEMBER", "schedule": {"cron": "0 12 * * 0"},
            "destinations": [{
                "kind": "BACKUP_DESTINATION_KIND_DRIVE",
                "drive": {"drive": "usb-drive-1", "path": "backup"},
                "retention": {"kind": "BACKUP_RETENTION_KIND_GFS", "daily": 2},
                "compression": {"algorithm": "BACKUP_COMPRESSION_ALGORITHM_LZMA2"},
                "encryption": {"mode": "BACKUP_ENCRYPTION_MODE_SEVENZIP_AES"}
            }],
            "source_kind": "BACKUP_SOURCE_KIND_LOCAL_FILES",
            "local_files": {
                "paths": [".ssh"], "optional_paths": [".config/gh", ".nowhere"],
                "exclude": [".ssh/agent"], "members": ["host-b"],
                "member_only": [".config/gh"]
            }
        });
        kbve_proto::backup::check(row).unwrap_or_else(|p| panic!("{p:?}"))
    }

    fn home() -> tempfile::TempDir {
        let h = tempfile::tempdir().unwrap();
        fs::create_dir_all(h.path().join(".ssh/agent")).unwrap();
        fs::write(h.path().join(".ssh/id_ed25519"), "private").unwrap();
        fs::write(h.path().join(".ssh/agent/sock"), "x").unwrap();
        fs::write(h.path().join(".ssh/agentless"), "kept").unwrap();
        fs::create_dir_all(h.path().join(".config/gh")).unwrap();
        fs::write(h.path().join(".config/gh/hosts.yml"), "token").unwrap();
        for junk in [".DS_Store", "._id_ed25519", "Thumbs.db", "desktop.ini"] {
            fs::write(h.path().join(".ssh").join(junk), "junk").unwrap();
        }
        h
    }

    #[test]
    fn collect_takes_paths_skips_excludes_and_notes_missing_optionals() {
        let h = home();
        let (files, missing) = collect(h.path(), row().local_files.as_ref().unwrap()).unwrap();
        let names: Vec<&str> = files.keys().map(String::as_str).collect();
        assert_eq!(
            names,
            [".config/gh/hosts.yml", ".ssh/agentless", ".ssh/id_ed25519"]
        );
        assert_eq!(missing, [".nowhere"]);
    }

    #[test]
    fn apple_double_files_leave_a_copy_and_everything_else_stays() {
        let d = tempfile::tempdir().unwrap();
        fs::write(d.path().join("._member-secrets.7z"), "xattrs").unwrap();
        fs::write(d.path().join("member-secrets.7z"), "sealed").unwrap();
        fs::write(d.path().join("manifest.json"), "{}").unwrap();
        fs::create_dir(d.path().join("._kept-dir")).unwrap();
        store::drop_apple_double(d.path()).unwrap();
        let mut left: Vec<String> = fs::read_dir(d.path())
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        left.sort();
        assert_eq!(left, ["._kept-dir", "manifest.json", "member-secrets.7z"]);
    }

    #[test]
    fn a_required_path_missing_fails() {
        let h = tempfile::tempdir().unwrap();
        assert!(collect(h.path(), row().local_files.as_ref().unwrap()).is_err());
    }

    #[test]
    fn a_copy_lands_sealed_and_reads_back_with_its_passphrase_only() {
        let h = home();
        let drive = tempfile::tempdir().unwrap();
        let t = row();
        let d = &t.destinations[0];
        let dir = target_dir(drive.path(), d, &t, "host-b");
        assert!(dir.ends_with("backup/member-secrets/host-b"));

        let pass = "correct horse battery";
        let made = run(&t, d, h.path(), &dir, "host-b", pass).unwrap();
        assert_eq!(
            made.record.outcome(),
            BackupOutcome::Succeeded,
            "{:?}",
            made.record.error
        );
        assert_eq!(made.files, 3);

        let (copies, partial) = store::list(&dir).unwrap();
        assert!(partial.is_empty());
        let archive = copies[0].dir.join("member-secrets.7z");
        let bytes = fs::read(&archive).unwrap();
        assert!(
            !bytes.windows(7).any(|w| w == b"private"),
            "plaintext in the archive"
        );
        assert!(
            !bytes.windows(10).any(|w| w == b"id_ed25519"),
            "a file name in the archive"
        );
        assert!(ArchiveReader::open(&archive, Password::from("wrong")).is_err());

        assert_eq!(opens_last(&dir, &t, pass).unwrap(), Some(true));
        assert_eq!(opens_last(&dir, &t, "another one").unwrap(), Some(false));
    }

    /// Held to the real 7-Zip where one is installed.
    #[test]
    fn seven_zip_opens_it_with_the_passphrase_and_not_without() {
        let Ok(bin) = std::process::Command::new("7z").arg("i").output() else {
            return;
        };
        assert!(bin.status.success());
        let h = home();
        let drive = tempfile::tempdir().unwrap();
        let t = row();
        let dir = target_dir(drive.path(), &t.destinations[0], &t, "host-b");
        run(
            &t,
            &t.destinations[0],
            h.path(),
            &dir,
            "host-b",
            "correct horse battery",
        )
        .unwrap();
        let archive = store::list(&dir).unwrap().0[0]
            .dir
            .join("member-secrets.7z");
        let seven = |pass: &str| {
            std::process::Command::new("7z")
                .args(["t", &format!("-p{pass}")])
                .arg(&archive)
                .output()
                .unwrap()
        };
        let good = seven("correct horse battery");
        assert!(
            good.status.success(),
            "{}",
            String::from_utf8_lossy(&good.stdout)
        );
        assert!(String::from_utf8_lossy(&good.stdout).contains("Files: 3"));
        assert!(!seven("wrong").status.success());
    }

    #[test]
    fn a_member_the_row_does_not_name_is_refused() {
        let h = home();
        let drive = tempfile::tempdir().unwrap();
        let t = row();
        let dir = target_dir(drive.path(), &t.destinations[0], &t, "host-c");
        assert!(run(&t, &t.destinations[0], h.path(), &dir, "host-c", "x").is_err());
    }

    #[test]
    fn a_restore_onto_another_member_holds_back_its_own_files_and_keeps_what_differs() {
        let h = home();
        let drive = tempfile::tempdir().unwrap();
        let t = row();
        let src = t.local_files.as_ref().unwrap();
        let dir = target_dir(drive.path(), &t.destinations[0], &t, "host-b");
        let pass = "correct horse battery";
        run(&t, &t.destinations[0], h.path(), &dir, "host-b", pass).unwrap();
        let (archive, _) = newest(&dir, &t).unwrap();

        let other = tempfile::tempdir().unwrap();
        fs::create_dir_all(other.path().join(".ssh")).unwrap();
        fs::write(other.path().join(".ssh/agentless"), "theirs").unwrap();
        assert!(
            restore(
                &archive,
                "wrong",
                src,
                "host-b",
                "host-d",
                other.path(),
                true,
                false
            )
            .is_err()
        );

        let looked = restore(
            &archive,
            pass,
            src,
            "host-b",
            "host-d",
            other.path(),
            false,
            false,
        )
        .unwrap();
        assert_eq!(looked.written, [".ssh/id_ed25519"]);
        assert!(
            !other.path().join(".ssh/id_ed25519").exists(),
            "a look wrote"
        );

        let r = restore(
            &archive,
            pass,
            src,
            "host-b",
            "host-d",
            other.path(),
            true,
            false,
        )
        .unwrap();
        assert_eq!(r.written, [".ssh/id_ed25519"]);
        assert_eq!(r.differs, [".ssh/agentless"]);
        assert_eq!(r.held, [".config/gh/hosts.yml"]);
        assert_eq!(
            fs::read_to_string(other.path().join(".ssh/id_ed25519")).unwrap(),
            "private"
        );
        assert_eq!(
            fs::read_to_string(other.path().join(".ssh/agentless")).unwrap(),
            "theirs"
        );
        assert!(!other.path().join(".config/gh/hosts.yml").exists());
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = fs::metadata(other.path().join(".ssh/id_ed25519"))
                .unwrap()
                .permissions()
                .mode();
            assert_eq!(mode & 0o077, 0, "readable by others");
        }

        let again = restore(
            &archive,
            pass,
            src,
            "host-b",
            "host-d",
            other.path(),
            true,
            false,
        )
        .unwrap();
        assert_eq!(again.same, [".ssh/id_ed25519"]);
        let home_again = restore(
            &archive,
            pass,
            src,
            "host-b",
            "host-b",
            other.path(),
            true,
            true,
        )
        .unwrap();
        assert_eq!(
            home_again.written,
            [".config/gh/hosts.yml", ".ssh/agentless"]
        );
    }

    #[test]
    fn names_that_leave_home_are_unsafe() {
        for bad in [
            "",
            "/etc/x",
            "../x",
            ".ssh/../../x",
            "C:/x",
            ".ssh\\x",
            ".ssh//x",
            "./x",
        ] {
            assert!(!safe(bad), "{bad:?}");
        }
        assert!(safe(".ssh/id_ed25519"));
    }
}
