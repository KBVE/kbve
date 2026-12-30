//! The drives we own (drives.json) and the `.kbve-drive.json` each carries,
//! by which a member finds one on macOS, Windows or Linux.

use anyhow::{Context, Result, bail};
use jiff::Timestamp;
use kbve_proto::kbve::platform::v1::{BackupDrive, BackupDrives, DriveMark};
use std::fs;
use std::path::{Path, PathBuf};

pub mod report;
#[cfg(windows)]
mod windows;

pub const MARK: &str = ".kbve-drive.json";

fn name_ok(name: &str) -> bool {
    let b = name.as_bytes();
    (1..=63).contains(&b.len())
        && b[0].is_ascii_lowercase()
        && b.iter()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || *c == b'-')
}

fn id_ok(id: &str) -> bool {
    id.len() == 32
        && id
            .bytes()
            .all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c))
}

pub fn load(path: &Path) -> Result<Vec<BackupDrive>> {
    let Ok(text) = fs::read_to_string(path) else {
        return Ok(Vec::new());
    };
    let doc: BackupDrives =
        kbve_proto::json::from_str(&text).with_context(|| path.display().to_string())?;
    let mut problems = Vec::new();
    for (i, d) in doc.drives.iter().enumerate() {
        if !name_ok(&d.name) {
            problems.push(format!(
                "drives[{i}]: name {:?} is not [a-z][a-z0-9-]",
                d.name
            ));
        }
        if !id_ok(&d.id) {
            problems.push(format!("{}: id is not 32 lowercase hex digits", d.name));
        }
        if d.home.is_empty() {
            problems.push(format!("{}: home is empty", d.name));
        }
        let before = &doc.drives[..i];
        if before.iter().any(|o| o.name == d.name) {
            problems.push(format!("{}: name is used twice", d.name));
        }
        if before.iter().any(|o| o.id == d.id) {
            problems.push(format!("{}: id is used twice", d.name));
        }
    }
    if !problems.is_empty() {
        bail!("{}: {}", path.display(), problems.join("; "));
    }
    Ok(doc.drives)
}

fn save(path: &Path, drives: &[BackupDrive]) -> Result<()> {
    let doc = BackupDrives {
        drives: drives.to_vec(),
    };
    let value = kbve_proto::json::to_value(&doc)?;
    let mut buf = Vec::new();
    let fmt = serde_json::ser::PrettyFormatter::with_indent(b"\t");
    serde::Serialize::serialize(
        &value,
        &mut serde_json::Serializer::with_formatter(&mut buf, fmt),
    )?;
    buf.push(b'\n');
    fs::write(path, buf)?;
    Ok(())
}

/// Every mounted volume root a drive could be at.
pub fn roots() -> Vec<PathBuf> {
    let mut out = Vec::new();
    let mut children = |dir: &Path| {
        if let Ok(read) = fs::read_dir(dir) {
            out.extend(read.flatten().map(|e| e.path()));
        }
    };
    if cfg!(target_os = "macos") {
        children(Path::new("/Volumes"));
    } else if cfg!(windows) {
        out.extend(('A'..='Z').map(|l| PathBuf::from(format!("{l}:\\"))));
    } else {
        let user = std::env::var("USER").unwrap_or_default();
        children(&Path::new("/media").join(&user));
        children(&Path::new("/run/media").join(&user));
        children(Path::new("/mnt"));
    }
    out
}

pub fn read_mark(root: &Path) -> Option<DriveMark> {
    let text = fs::read_to_string(root.join(MARK)).ok()?;
    kbve_proto::json::from_str(&text).ok()
}

/// Where `drive` is mounted now, among `roots`.
pub fn find(drive: &BackupDrive, roots: &[PathBuf]) -> Result<PathBuf> {
    for root in roots {
        let Some(mark) = read_mark(root) else {
            continue;
        };
        if mark.id == drive.id {
            return Ok(root.clone());
        }
        if mark.name == drive.name {
            bail!(
                "{} says it is {} but its id is not the one in drives.json",
                root.display(),
                drive.name
            );
        }
    }
    bail!("{} is not plugged in", drive.name)
}

/// Unmounts and powers off the drive at `root`, by each OS's own tool.
pub fn eject(root: &Path) -> Result<()> {
    let run = |cmd: &mut std::process::Command| -> Result<()> {
        let out = cmd
            .output()
            .with_context(|| format!("run {:?}", cmd.get_program()))?;
        if !out.status.success() {
            bail!(
                "{:?}: {}{}",
                cmd.get_program(),
                String::from_utf8_lossy(&out.stdout).trim(),
                String::from_utf8_lossy(&out.stderr).trim()
            );
        }
        Ok(())
    };
    if cfg!(target_os = "macos") {
        run(std::process::Command::new("diskutil")
            .arg("eject")
            .arg(root))?;
    } else if cfg!(windows) {
        #[cfg(windows)]
        windows::eject(root)?;
    } else {
        let out = std::process::Command::new("findmnt")
            .args(["-no", "SOURCE"])
            .arg(root)
            .output()?;
        let dev = String::from_utf8_lossy(&out.stdout).trim().to_owned();
        if dev.is_empty() {
            bail!("{} is not a mount point", root.display());
        }
        run(std::process::Command::new("udisksctl").args(["unmount", "-b", &dev]))?;
        run(std::process::Command::new("udisksctl").args(["power-off", "-b", &dev]))?;
    }
    for _ in 0..20 {
        if read_mark(root).is_none() {
            return Ok(());
        }
        std::thread::sleep(std::time::Duration::from_millis(500));
    }
    bail!(
        "{} is still mounted; close what has files open on it",
        root.display()
    )
}

/// (free to this user, total) bytes of the volume at `root`.
#[cfg(windows)]
pub fn space(root: &Path) -> Result<(u64, u64)> {
    windows::space(root)
}

/// (free to this user, total) bytes of the volume at `root`.
#[cfg(unix)]
// u64 to u64 on Linux, where clippy calls it useless; u32 to u64 on macOS.
#[allow(clippy::useless_conversion)]
pub fn space(root: &Path) -> Result<(u64, u64)> {
    use std::os::unix::ffi::OsStrExt;
    let path = std::ffi::CString::new(root.as_os_str().as_bytes())?;
    // SAFETY: `path` is NUL-terminated and `s` is a zeroed statvfs statvfs(3) fills.
    let s = unsafe {
        let mut s: libc::statvfs = std::mem::zeroed();
        if libc::statvfs(path.as_ptr(), &mut s) != 0 {
            bail!(
                "space on {}: {}",
                root.display(),
                std::io::Error::last_os_error()
            );
        }
        s
    };
    let unit = u64::from(s.f_frsize);
    Ok((u64::from(s.f_bavail) * unit, u64::from(s.f_blocks) * unit))
}

/// `usb-drive` becomes the next free `usb-drive-<n>`; a name
/// already ending in a number is taken as given.
pub fn next_name(asked: &str, drives: &[BackupDrive]) -> String {
    let numbered = asked
        .rsplit_once('-')
        .is_some_and(|(_, n)| !n.is_empty() && n.bytes().all(|c| c.is_ascii_digit()));
    if numbered {
        return asked.to_owned();
    }
    (1..)
        .map(|n| format!("{asked}-{n}"))
        .find(|n| !drives.iter().any(|d| &d.name == n))
        .unwrap_or_default()
}

/// Marks the drive at `root` and adds it to the registry at `file`.
pub fn enroll(
    root: &Path,
    asked: &str,
    home: &str,
    notes: &str,
    file: &Path,
) -> Result<BackupDrive> {
    if let Some(mark) = read_mark(root) {
        bail!("{} is already {} ({})", root.display(), mark.name, mark.id);
    }
    let mut drives = load(file)?;
    let name = next_name(asked, &drives);
    if !name_ok(&name) {
        bail!("{name:?} is not a drive name: lowercase letters, digits and -");
    }
    if drives.iter().any(|d| d.name == name) {
        bail!("{name} is already enrolled");
    }
    let mut raw = [0u8; 16];
    getrandom::fill(&mut raw).map_err(|e| anyhow::anyhow!("no randomness: {e}"))?;
    let drive = BackupDrive {
        name: name.clone(),
        id: hex::encode(raw),
        home: home.to_owned(),
        enrolled_at: Timestamp::now().to_string(),
        notes: notes.to_owned(),
        ..Default::default()
    };
    let mark = DriveMark {
        id: drive.id.clone(),
        name,
    };
    fs::write(
        root.join(MARK),
        serde_json::to_string_pretty(&kbve_proto::json::to_value(&mark)?)? + "\n",
    )
    .with_context(|| format!("write {}", root.join(MARK).display()))?;
    drives.push(drive.clone());
    save(file, &drives)?;
    Ok(drive)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn enroll_numbers_marks_and_finds_by_id() {
        let reg = tempfile::tempdir().unwrap();
        let file = reg.path().join("drives.json");
        let (a, b) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let one = enroll(a.path(), "usb-drive", "host-b", "", &file).unwrap();
        let two = enroll(b.path(), "usb-drive", "host-c", "", &file).unwrap();
        assert_eq!(
            (one.name.as_str(), two.name.as_str()),
            ("usb-drive-1", "usb-drive-2")
        );
        assert_ne!(one.id, two.id);
        assert!(
            enroll(a.path(), "other", "host-b", "", &file).is_err(),
            "marked twice"
        );

        let drives = load(&file).unwrap();
        assert_eq!(drives.len(), 2);
        let roots = vec![b.path().to_path_buf(), a.path().to_path_buf()];
        assert_eq!(find(&drives[0], &roots).unwrap(), a.path());
        assert_eq!(find(&drives[1], &roots).unwrap(), b.path());
    }

    #[test]
    fn a_drive_wearing_anothers_name_is_refused() {
        let reg = tempfile::tempdir().unwrap();
        let file = reg.path().join("drives.json");
        let a = tempfile::tempdir().unwrap();
        let real = enroll(a.path(), "usb-drive-1", "host-b", "", &file).unwrap();
        let fake = tempfile::tempdir().unwrap();
        fs::write(
            fake.path().join(MARK),
            r#"{"id":"00000000000000000000000000000000","name":"usb-drive-1"}"#,
        )
        .unwrap();
        assert!(find(&real, &[fake.path().to_path_buf()]).is_err());
        assert!(find(&real, &[]).is_err());
    }

    #[test]
    fn names_already_numbered_are_kept() {
        assert_eq!(next_name("usb-ssd-4", &[]), "usb-ssd-4");
        assert_eq!(next_name("usb-ssd", &[]), "usb-ssd-1");
    }
}
