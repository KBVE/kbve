//! Files beside the game, read whole and written whole.

use std::collections::BTreeSet;
use std::fmt::Display;
use std::io::{ErrorKind, Write as _};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};

use bevy::log::warn;
use prost::Message;
use serde::Serialize;
use serde::de::DeserializeOwned;

/// `path` read as a `T`: none when it is missing, and none with a warning
/// when it is there but not a `T`.
pub fn read<T: DeserializeOwned>(path: &Path) -> Option<T> {
    let text = std::fs::read_to_string(path).ok()?;
    serde_json::from_str(&text)
        .map_err(|why| warn!("{} not read: {why}", path.display()))
        .ok()
}

/// `value` written to `path` as pretty JSON.
pub fn write<T: Serialize + ?Sized>(path: &Path, value: &T) -> std::io::Result<()> {
    let text = serde_json::to_string_pretty(value).map_err(std::io::Error::other)? + "\n";
    write_bytes(path, text.as_bytes())
}

/// The files last opened as [`Opened::Stuck`].
static STUCK: Mutex<BTreeSet<PathBuf>> = Mutex::new(BTreeSet::new());

fn stuck() -> MutexGuard<'static, BTreeSet<PathBuf>> {
    STUCK.lock().unwrap_or_else(|held| held.into_inner())
}

/// Whether `path` was opened as [`Opened::Stuck`], so is written by nothing.
pub fn is_stuck(path: &Path) -> bool {
    stuck().contains(path)
}

/// `bytes` written to `path`, through a file beside it so a write cut short
/// leaves the last one whole; refused where `path` [`is_stuck`].
pub fn write_bytes(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    if is_stuck(path) {
        return Err(std::io::Error::other("what it held was not read or copied"));
    }
    // Two writes of one file share the file beside it.
    static WRITING: Mutex<()> = Mutex::new(());
    let _writing = WRITING.lock().unwrap_or_else(|held| held.into_inner());
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let mut new = path.as_os_str().to_owned();
    new.push(".new");
    std::fs::write(&new, bytes)?;
    std::fs::rename(new, path)
}

/// A save as it was found. Only one `Missing` or set `Aside` is started over.
#[derive(Debug, PartialEq)]
pub enum Opened<T> {
    Missing,
    Read(T),
    /// There but unread, with a copy of it beside it.
    Aside,
    /// This file is there, neither read nor copied: never to be written over.
    Stuck(PathBuf),
}

impl<T> Opened<T> {
    pub fn held(self) -> Option<T> {
        match self {
            Self::Read(held) => Some(held),
            Self::Missing | Self::Aside | Self::Stuck(_) => None,
        }
    }
}

/// `path` opened as `decode` has it, and set aside when it cannot be.
pub fn open<T, E: Display>(path: &Path, decode: impl FnOnce(&[u8]) -> Result<T, E>) -> Opened<T> {
    let opened = open_or_aside(path, decode);
    match &opened {
        Opened::Stuck(path) => stuck().insert(path.clone()),
        _ => stuck().remove(path),
    };
    opened
}

/// `path` opened as JSON.
pub fn open_json<T: DeserializeOwned>(path: &Path) -> Opened<T> {
    open(path, |bytes| serde_json::from_slice(bytes))
}

/// `bytes` as the `T` this game wrote: refused where writing it again gives
/// other bytes, as damage that still decodes does. A field taken out of a kept
/// message would refuse every save that holds it: leave it in the proto.
pub fn decode<T: Message + Default>(bytes: &[u8]) -> Result<T, String> {
    let held = T::decode(bytes).map_err(|why| why.to_string())?;
    match held.encode_to_vec() == bytes {
        true => Ok(held),
        false => Err("it holds more than was read of it".into()),
    }
}

fn open_or_aside<T, E: Display>(
    path: &Path,
    decode: impl FnOnce(&[u8]) -> Result<T, E>,
) -> Opened<T> {
    let why = match std::fs::read(path) {
        Ok(bytes) => match decode(&bytes) {
            Ok(held) => return Opened::Read(held),
            Err(why) => why.to_string(),
        },
        Err(why) if why.kind() == ErrorKind::NotFound => return Opened::Missing,
        Err(why) => why.to_string(),
    };
    match aside(path) {
        Ok(to) => {
            warn!(
                "{} not read, kept as {}: {why}",
                path.display(),
                to.display()
            );
            Opened::Aside
        }
        Err(not) => {
            warn!("{} not read: {why}; nor copied: {not}", path.display());
            Opened::Stuck(path.to_path_buf())
        }
    }
}

/// A file that could not be read, copied to `<its name>.unread` before it is
/// written over, or to `.unread.2` and on past copies of anything else: where to.
pub fn aside(path: &Path) -> std::io::Result<PathBuf> {
    let bytes = std::fs::read(path)?;
    let mut nth = 1;
    loop {
        let mut to = path.as_os_str().to_owned();
        to.push(".unread");
        if nth > 1 {
            to.push(format!(".{nth}"));
        }
        let to = PathBuf::from(to);
        match std::fs::File::create_new(&to) {
            Ok(mut file) => {
                let copied = file.write_all(&bytes).and_then(|()| file.sync_all());
                drop(file);
                if let Err(why) = copied {
                    let _ = std::fs::remove_file(&to);
                    return Err(why);
                }
                return Ok(to);
            }
            Err(why) if why.kind() == ErrorKind::AlreadyExists => {
                if std::fs::read(&to).is_ok_and(|was| was == bytes) {
                    return Ok(to);
                }
                nth += 1;
            }
            Err(why) => return Err(why),
        }
    }
}

/// A file in a new `dir` whose name leaves room for the `.new` of a write and
/// not for `.unread`, so it cannot be set aside, whoever runs the test.
#[cfg(all(test, unix))]
pub fn unsettable(dir: &Path) -> PathBuf {
    let _ = std::fs::remove_dir_all(dir);
    std::fs::create_dir_all(dir).unwrap();
    dir.join("s".repeat(250))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_written_reads_back_and_what_is_missing_or_wrong_does_not() {
        let dir = std::env::temp_dir().join(format!("rentearth-kept-{}", std::process::id()));
        let file = dir.join("deep/kept.json");
        write(&file, &vec![1, 2, 3]).unwrap();
        assert_eq!(read::<Vec<i32>>(&file), Some(vec![1, 2, 3]));
        assert!(!file.with_extension("json.new").exists());
        assert_eq!(read::<String>(&file), None);
        assert_eq!(read::<Vec<i32>>(&dir.join("none.json")), None);
        let aside = aside(&file).unwrap();
        write(&file, "new").unwrap();
        assert_eq!(read::<Vec<i32>>(&aside), Some(vec![1, 2, 3]));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn each_file_unread_has_a_copy_of_its_own() {
        let dir = std::env::temp_dir().join(format!("rentearth-aside-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let (json, binpb) = (dir.join("story.json"), dir.join("story.binpb"));
        std::fs::write(&json, "json").unwrap();
        std::fs::write(&binpb, "first").unwrap();
        assert_eq!(aside(&json).unwrap(), dir.join("story.json.unread"));
        let first = dir.join("story.binpb.unread");
        assert_eq!(aside(&binpb).unwrap(), first);
        assert_eq!(aside(&binpb).unwrap(), first, "the same bytes once");
        std::fs::write(&binpb, "second").unwrap();
        let second = dir.join("story.binpb.unread.2");
        assert_eq!(aside(&binpb).unwrap(), second);
        std::fs::write(&binpb, "third").unwrap();
        assert_eq!(aside(&binpb).unwrap(), dir.join("story.binpb.unread.3"));
        assert_eq!(std::fs::read(first).unwrap(), b"first");
        assert_eq!(std::fs::read(second).unwrap(), b"second");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_file_missing_is_told_from_one_unread() {
        let dir = std::env::temp_dir().join(format!("rentearth-open-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("kept.binpb");
        let text = |bytes: &[u8]| String::from_utf8(bytes.to_vec());
        assert_eq!(open(&file, text), Opened::Missing);
        std::fs::write(&file, "kept").unwrap();
        assert_eq!(open(&file, text), Opened::Read("kept".into()));
        std::fs::write(&file, [0xff]).unwrap();
        assert_eq!(open(&file, text), Opened::Aside);
        assert_eq!(open(&dir, text), Opened::Stuck(dir.clone()), "a folder");
        assert!(is_stuck(&dir) && !is_stuck(&file));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn a_file_stuck_is_written_by_nothing_until_it_opens() {
        let dir = std::env::temp_dir().join(format!("rentearth-stuck-{}", std::process::id()));
        let file = unsettable(&dir);
        std::fs::write(&file, "{").unwrap();
        assert_eq!(open_json::<i32>(&file), Opened::Stuck(file.clone()));
        assert!(write(&file, &1).is_err());
        assert_eq!(std::fs::read(&file).unwrap(), b"{");
        std::fs::write(&file, "2").unwrap();
        assert_eq!(open_json::<i32>(&file), Opened::Read(2));
        write(&file, &1).unwrap();
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn writes_of_one_file_at_once_leave_one_of_them_whole() {
        let dir = std::env::temp_dir().join(format!("rentearth-at-once-{}", std::process::id()));
        let file = dir.join("kept.json");
        std::thread::scope(|scope| {
            for n in 0..8usize {
                let file = &file;
                scope.spawn(move || {
                    for _ in 0..20 {
                        write(file, &vec![n; 2_000 * (n + 1)]).unwrap();
                    }
                });
            }
        });
        let kept = read::<Vec<usize>>(&file).expect("the file is whole");
        assert_eq!(kept.len(), 2_000 * (kept[0] + 1));
        assert!(kept.iter().all(|n| *n == kept[0]));
        std::fs::remove_dir_all(dir).unwrap();
    }
}
