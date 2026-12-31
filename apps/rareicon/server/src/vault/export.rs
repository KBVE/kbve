//! A copy of the save sent down a pipe while the world on it goes on writing:
//! what a backup carries off the node.

use std::fmt;
use std::fs::{self, File, TryLockError};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use super::sqlite::{copy_out, size};

/// What a copy must leave free on the volume, so the live save can still grow.
const SPARE: u64 = 512 * 1024 * 1024;

const PREFIX: &str = "export-";

#[derive(Debug)]
pub enum Unsent {
    Sqlite(rusqlite::Error),
    Io(io::Error),
    /// Another export is on the volume.
    Busy,
    /// Bytes the copy needs, spare included, and bytes there are.
    NoRoom {
        need: u64,
        free: u64,
    },
}

impl fmt::Display for Unsent {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Unsent::Sqlite(fault) => write!(f, "{fault}"),
            Unsent::Io(fault) => write!(f, "{fault}"),
            Unsent::Busy => write!(f, "another export is running"),
            Unsent::NoRoom { need, free } => {
                write!(
                    f,
                    "the volume has {free} bytes free and a copy needs {need}"
                )
            }
        }
    }
}

impl From<rusqlite::Error> for Unsent {
    fn from(fault: rusqlite::Error) -> Self {
        Unsent::Sqlite(fault)
    }
}

impl From<io::Error> for Unsent {
    fn from(fault: io::Error) -> Self {
        Unsent::Io(fault)
    }
}

/// Sends the save at `live` to `out` as one consistent SQLite file. A failure
/// can come after some bytes have gone: only an `Ok` means `out` has it all.
pub fn send(live: &Path, out: &mut impl Write) -> Result<(), Unsent> {
    send_with(live, out, free_on)
}

fn send_with(
    live: &Path,
    out: &mut impl Write,
    free: impl Fn(&Path) -> io::Result<u64>,
) -> Result<(), Unsent> {
    let need = size(live)?.saturating_add(SPARE);
    let dir = beside(live);
    let _alone = alone(dir)?;
    sweep(dir, live)?;
    let free = free(dir)?;
    if free < need {
        return Err(Unsent::NoRoom { need, free });
    }

    let copy = Copy(dir.join(format!("{PREFIX}{}.sqlite", std::process::id())));
    copy_out(live, &copy.0)?;
    let mut file = File::open(&copy.0)?;
    // Unlinked before it is sent: a kill mid-send leaves nothing behind.
    drop(copy);
    io::copy(&mut file, out)?;
    out.flush()?;
    Ok(())
}

/// Takes away what a killed export left beside `live`, unless one is running.
pub fn clear(live: &Path) -> Result<(), Unsent> {
    let dir = beside(live);
    let _alone = alone(dir)?;
    Ok(sweep(dir, live)?)
}

fn beside(live: &Path) -> &Path {
    match live.parent() {
        Some(dir) if !dir.as_os_str().is_empty() => dir,
        _ => Path::new("."),
    }
}

struct Copy(PathBuf);

impl Drop for Copy {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

/// One export at a time, by a lock on the directory itself: the kernel lets go
/// of it however the process ends, and it leaves no file.
fn alone(dir: &Path) -> Result<File, Unsent> {
    let held = File::open(dir)?;
    match held.try_lock() {
        Ok(()) => Ok(held),
        Err(TryLockError::WouldBlock) => Err(Unsent::Busy),
        Err(TryLockError::Error(fault)) => Err(fault.into()),
    }
}

/// Takes away what an export killed while copying left. Only under [`alone`].
fn sweep(dir: &Path, live: &Path) -> io::Result<()> {
    let live = live.file_name().and_then(|name| name.to_str());
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let name = entry.file_name();
        let copy = name.to_str().and_then(copy_of);
        if copy.is_some() && copy != live {
            fs::remove_file(entry.path())?;
        }
    }
    Ok(())
}

/// The copy that `name` is, or is a journal of: `export-<pid>.sqlite`.
fn copy_of(name: &str) -> Option<&str> {
    let copy = ["-journal", "-wal", "-shm"]
        .iter()
        .find_map(|journal| name.strip_suffix(journal))
        .unwrap_or(name);
    let pid = copy.strip_prefix(PREFIX)?.strip_suffix(".sqlite")?;
    (!pid.is_empty() && pid.bytes().all(|digit| digit.is_ascii_digit())).then_some(copy)
}

#[cfg(unix)]
fn free_on(dir: &Path) -> io::Result<u64> {
    let at = rustix::fs::statvfs(dir)?;
    Ok(at.f_bavail.saturating_mul(at.f_frsize))
}

#[cfg(not(unix))]
fn free_on(_: &Path) -> io::Result<u64> {
    Err(io::ErrorKind::Unsupported.into())
}

#[cfg(all(test, unix))]
mod tests {
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::time::Duration;

    use super::*;
    use crate::vault::{Change, Shelf, Sqlite};

    struct Place(PathBuf);

    impl Place {
        fn new(named: &str) -> Self {
            let dir = std::env::temp_dir()
                .join(format!("rareicon-export-{named}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&dir);
            fs::create_dir_all(&dir).expect("the temp dir is writable");
            Self(dir)
        }

        fn save(&self) -> PathBuf {
            self.0.join("world.sqlite")
        }

        fn open(&self) -> Sqlite {
            Sqlite::open(&self.save(), "live", Duration::ZERO).expect("the save opens")
        }

        fn copies(&self) -> Vec<String> {
            fs::read_dir(&self.0)
                .expect("the dir reads")
                .map(|entry| entry.expect("it reads").file_name())
                .map(|name| name.to_string_lossy().into_owned())
                .filter(|name| name.starts_with(PREFIX))
                .collect()
        }

        /// What was sent, opened as another world's save.
        fn restored(&self, sent: &[u8]) -> Sqlite {
            let at = self.0.join("restored.sqlite");
            fs::write(&at, sent).expect("the dir is writable");
            Sqlite::open(&at, "second", Duration::ZERO).expect("the copy is held by nobody")
        }
    }

    impl Drop for Place {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    struct Hangup;

    impl Write for Hangup {
        fn write(&mut self, _: &[u8]) -> io::Result<usize> {
            Err(io::ErrorKind::BrokenPipe.into())
        }
        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    fn put(key: String, body: u8) -> Change {
        ("player".into(), key, Some((1, vec![body])))
    }

    #[test]
    fn a_held_save_is_sent_whole_and_stays_held() {
        let place = Place::new("held");
        let live = place.open();
        live.write(vec![put("ash".into(), 7)]);
        assert_eq!(live.read("player").len(), 1);

        let mut sent = Vec::new();
        send(&place.save(), &mut sent).expect("a held save is sent");
        assert!(place.copies().is_empty());
        assert_eq!(place.restored(&sent).read("player")[0].body, vec![7]);
        assert!(Sqlite::open(&place.save(), "second", Duration::ZERO).is_err());
        live.write(vec![put("bryn".into(), 8)]);
        assert_eq!(live.read("player").len(), 2);
        assert!(!live.lost());
    }

    #[test]
    fn a_world_goes_on_writing_while_it_is_sent() {
        let place = Place::new("busy-world");
        let live = place.open();
        live.write((0..2000).map(|at| put(format!("old-{at}"), 1)).collect());
        assert_eq!(live.read("player").len(), 2000);

        let sending = AtomicBool::new(true);
        let wrote = std::thread::scope(|scope| {
            let writer = scope.spawn(|| {
                let mut wrote = 0;
                while sending.load(Ordering::Acquire) || wrote == 0 {
                    // Two rows a batch, which a copy must hold both of or neither.
                    live.write(vec![
                        put(format!("a-{wrote}"), 2),
                        put(format!("b-{wrote}"), 2),
                    ]);
                    live.read("clock");
                    wrote += 1;
                }
                wrote
            });
            for _ in 0..10 {
                let mut sent = Vec::new();
                send(&place.save(), &mut sent).expect("a busy save is sent");
                let copy = place.restored(&sent);
                let rows = copy.read("player");
                let of = |prefix| {
                    rows.iter()
                        .filter(|row| row.key.starts_with(prefix))
                        .count()
                };
                assert_eq!(of("old-"), 2000);
                assert_eq!(of("a-"), of("b-"));
            }
            sending.store(false, Ordering::Release);
            writer.join().expect("the writer ends")
        });
        assert_eq!(live.read("player").len(), 2000 + 2 * wrote);
        assert!(!live.lost());
    }

    #[test]
    fn a_save_nobody_has_open_is_sent_and_not_changed() {
        let place = Place::new("closed");
        let live = place.open();
        live.write(vec![put("ash".into(), 7)]);
        live.close();
        let before = fs::read(place.save()).expect("it reads");

        let mut sent = Vec::new();
        send(&place.save(), &mut sent).expect("a closed save is sent");
        assert_eq!(fs::read(place.save()).expect("it reads"), before);
        assert_eq!(place.restored(&sent).read("player").len(), 1);
    }

    #[test]
    fn no_room_writes_nothing() {
        let place = Place::new("full");
        let _live = place.open();
        let mut sent = Vec::new();
        let size = size(&place.save()).expect("it reads");
        assert!(size > 0);
        match send_with(&place.save(), &mut sent, |_| Ok(size + SPARE - 1)) {
            Err(Unsent::NoRoom { need, .. }) => assert_eq!(need, size + SPARE),
            other => panic!("{other:?}"),
        }
        assert!(sent.is_empty());
        assert!(place.copies().is_empty());
        send_with(&place.save(), &mut sent, |_| Ok(size + SPARE)).expect("there is just room");
    }

    #[test]
    fn a_reader_that_hangs_up_leaves_no_copy() {
        let place = Place::new("hangup");
        let _live = place.open();
        assert!(matches!(
            send(&place.save(), &mut Hangup),
            Err(Unsent::Io(_))
        ));
        assert!(place.copies().is_empty());
    }

    #[test]
    fn what_a_killed_export_left_is_swept_by_the_next() {
        let place = Place::new("killed");
        let _live = place.open();
        for left in ["export-1.sqlite", "export-1.sqlite-journal"] {
            fs::write(place.0.join(left), b"half").expect("the dir is writable");
        }
        send(&place.save(), &mut Vec::new()).expect("it is sent");
        assert!(place.copies().is_empty());
        assert!(place.save().exists());
    }

    #[test]
    fn a_start_clears_only_what_an_export_left() {
        let place = Place::new("start");
        let live = place.0.join("export-7.sqlite");
        let kept = [
            "export-7.sqlite",
            "export-7.sqlite-wal",
            "export-.sqlite",
            "export-1.sqlite.bak",
            "export-old.sqlite",
        ];
        let left = ["export-1.sqlite", "export-1.sqlite-journal"];
        for name in kept.iter().chain(&left) {
            fs::write(place.0.join(name), b"half").expect("the dir is writable");
        }

        let running = alone(&place.0).expect("nobody has it");
        assert!(matches!(clear(&live), Err(Unsent::Busy)));
        assert_eq!(place.copies().len(), kept.len() + left.len());
        drop(running);

        clear(&live).expect("it is cleared");
        let mut copies = place.copies();
        copies.sort();
        let mut kept = kept.to_vec();
        kept.sort_unstable();
        assert_eq!(copies, kept);
    }

    #[test]
    fn a_second_export_at_once_is_refused_and_touches_nothing() {
        let place = Place::new("two");
        let _live = place.open();
        let first = alone(&place.0).expect("nobody has it");
        fs::write(place.0.join("export-1.sqlite"), b"half").expect("the dir is writable");
        assert!(matches!(
            send(&place.save(), &mut Vec::new()),
            Err(Unsent::Busy)
        ));
        assert_eq!(place.copies().len(), 1);
        drop(first);
        send(&place.save(), &mut Vec::new()).expect("it is free again");
    }

    #[test]
    fn a_save_that_is_not_there_is_not_made() {
        let place = Place::new("none");
        assert!(send(&place.save(), &mut Vec::new()).is_err());
        assert!(!place.save().exists());
    }
}
