//! The player's game as kept on their machine: a folder of canonical proto
//! JSON, one file each for the items, the fleet and the world, to be read and
//! edited by hand. `RENTEARTH_SAVE=<folder>` keeps it there and `0` nowhere;
//! otherwise it is `rentearth/save` in the config folder.

use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use bevy::log::warn;
use kbve_proto::json;
use prost::{Message, Name};

use crate::base::kept::{self, Opened};

/// Where the game is kept, if anywhere.
pub fn folder() -> Option<&'static Path> {
    static FOLDER: OnceLock<Option<PathBuf>> = OnceLock::new();
    FOLDER
        .get_or_init(|| match crate::base::dev::get("RENTEARTH_SAVE") {
            Some("0") => None,
            Some(folder) => Some(PathBuf::from(folder)),
            None => dirs::config_dir().map(|dir| dir.join("rentearth/save")),
        })
        .as_deref()
}

/// The file `name` is kept in.
pub fn file(name: &str) -> Option<PathBuf> {
    folder().map(|folder| folder.join(format!("{name}.json")))
}

/// What is kept as `name`: none when there is nothing, and none when it is
/// there but unread, a copy of it set aside first. In the config folder, a game kept
/// before as `<was>.binpb` beside it is read in its stead.
pub fn read<T: Message + Name + Default>(name: &str, was: Option<&str>) -> Option<T> {
    match open(&file(name)?) {
        Opened::Missing => older(was?),
        opened => opened.held(),
    }
}

fn open<T: Message + Name + Default>(file: &Path) -> Opened<T> {
    kept::open(file, |bytes| {
        let text = std::str::from_utf8(bytes).map_err(|why| why.to_string())?;
        json::from_str(text).map_err(|why| why.to_string())
    })
}

fn older<T: Message + Default>(was: &str) -> Option<T> {
    if crate::base::dev::set("RENTEARTH_SAVE") {
        return None;
    }
    let bytes = std::fs::read(dirs::config_dir()?.join(format!("rentearth/{was}.binpb"))).ok()?;
    T::decode(bytes.as_slice())
        .map_err(|why| warn!("save: {was}.binpb unread: {why}"))
        .ok()
}

/// `kept` written as `name`, through a file beside it; not over one that could
/// be neither read nor copied.
pub fn write<T: Message + Name>(name: &str, kept: &T) {
    let Some(file) = file(name).filter(|file| !kept::is_stuck(file)) else {
        return;
    };
    let written = json::to_value(kept)
        .map_err(std::io::Error::other)
        .and_then(|value| kept::write(&file, &value));
    if let Err(why) = written {
        warn!("save: {} not written: {why}", file.display());
    }
}

#[cfg(test)]
mod tests {
    use kbve_proto::kbve::map::v1::{PlaceKept, WorldKept};

    use super::{Opened, kept, open};

    #[test]
    fn a_save_that_cannot_be_read_is_set_aside() {
        let dir = std::env::temp_dir().join(format!("rentearth-save-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("world.json");
        let broken = r#"{"hour": 11, "of_a_later_game": 1}"#;
        std::fs::write(&file, broken).unwrap();
        assert_eq!(open::<WorldKept>(&file), Opened::Aside);
        let aside = file.with_extension("json.unread");
        assert_eq!(std::fs::read_to_string(aside).unwrap(), broken);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_missing_save_starts_fresh() {
        let file = std::env::temp_dir().join("rentearth-save-none/world.json");
        assert_eq!(open::<WorldKept>(&file), Opened::Missing);
        assert!(!kept::is_stuck(&file));
    }

    #[cfg(unix)]
    #[test]
    fn a_save_that_cannot_be_set_aside_is_never_written() {
        let dir = std::env::temp_dir().join(format!("rentearth-unsaved-{}", std::process::id()));
        let file = kept::unsettable(&dir);
        for bytes in [&b"{"[..], b"\xff"] {
            std::fs::write(&file, bytes).unwrap();
            assert_eq!(open::<WorldKept>(&file), Opened::Stuck(file.clone()));
            assert!(kept::write(&file, "new").is_err());
            assert_eq!(std::fs::read(&file).unwrap(), bytes);
        }
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_world_reads_back_as_written_and_a_hand_edit_is_read() {
        let kept = WorldKept {
            hour: Some(11.0),
            weather: kbve_proto::kbve::media::v1::Weather::Rain as i32,
            place: Some(PlaceKept {
                over: "ochre".into(),
                up: 25_000.0,
                way: None,
            }),
            ..Default::default()
        };
        let text = kbve_proto::json::to_value(&kept).unwrap().to_string();
        assert_eq!(
            kbve_proto::json::from_str::<WorldKept>(&text).unwrap(),
            kept
        );
        let edited = r#"{"weather": "WEATHER_STORM", "place": {"over": "home", "up": 30000}}"#;
        let read: WorldKept = kbve_proto::json::from_str(edited).unwrap();
        assert_eq!(read.hour, None);
        assert_eq!(read.place.map(|p| p.up), Some(30_000.0));
    }
}
