//! What the player picked in Options, kept between runs: a small JSON map in
//! the OS config directory natively, the page's own store in a browser.
//!
//! Read in one order everywhere: what the run was asked for
//! ([`crate::dev::asked`]), then what was kept, then the caller's default.

pub fn asked(name: &str) -> Option<String> {
    crate::dev::asked(name).or_else(|| kept(name))
}

/// The window's scale factor, or the screen's own. Out of range is ignored, so
/// one bad kept value cannot open an unusable window on every launch.
#[cfg(not(target_arch = "wasm32"))]
pub fn scale() -> Option<f32> {
    asked("scale").as_deref().and_then(scale_of)
}

#[cfg(not(target_arch = "wasm32"))]
fn scale_of(text: &str) -> Option<f32> {
    text.trim()
        .parse()
        .ok()
        .filter(|scale| (0.5..=3.0).contains(scale))
}

#[cfg(target_arch = "wasm32")]
fn kept(name: &str) -> Option<String> {
    crate::page::stored(&format!("rareicon:{name}"))
}

#[cfg(target_arch = "wasm32")]
pub fn keep(name: &str, value: &str) {
    crate::page::store(&format!("rareicon:{name}"), value);
}

#[cfg(all(not(target_arch = "wasm32"), not(test)))]
fn kept(name: &str) -> Option<String> {
    native::held().get(name).cloned()
}

#[cfg(all(not(target_arch = "wasm32"), not(test)))]
pub fn keep(name: &str, value: &str) {
    native::keep(name, value);
}

/// Per test thread: a suite never touches the player's own file, and one test
/// turning blood off is not every later test's world.
#[cfg(all(not(target_arch = "wasm32"), test))]
mod held {
    use std::cell::RefCell;
    use std::collections::BTreeMap;

    thread_local! {
        pub static HELD: RefCell<BTreeMap<String, String>> = RefCell::default();
    }
}

#[cfg(all(not(target_arch = "wasm32"), test))]
fn kept(name: &str) -> Option<String> {
    held::HELD.with(|held| held.borrow().get(name).cloned())
}

#[cfg(all(not(target_arch = "wasm32"), test))]
pub fn keep(name: &str, value: &str) {
    held::HELD.with(|held| held.borrow_mut().insert(name.to_owned(), value.to_owned()));
}

#[cfg(all(not(target_arch = "wasm32"), not(test)))]
mod native {
    use std::collections::BTreeMap;
    use std::path::PathBuf;
    use std::sync::{LazyLock, Mutex, MutexGuard, PoisonError};

    type Map = BTreeMap<String, String>;

    static HELD: LazyLock<Mutex<Map>> = LazyLock::new(|| Mutex::new(read()));

    /// Held while a write is on disk, so two in flight land in order.
    static WRITING: Mutex<()> = Mutex::new(());

    pub fn held() -> MutexGuard<'static, Map> {
        HELD.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn file() -> Option<PathBuf> {
        Some(dirs::config_dir()?.join("rareicon").join("settings.json"))
    }

    fn read() -> Map {
        let Some(file) = file() else {
            return Map::default();
        };
        let Ok(text) = std::fs::read_to_string(&file) else {
            return Map::default();
        };
        super::disk::parse(&text).unwrap_or_else(|| {
            // Set aside rather than written over with defaults.
            let aside = file.with_extension("json.bad");
            bevy::log::warn!(
                "the options in {} could not be read; kept as {}",
                file.display(),
                aside.display()
            );
            let _ = std::fs::rename(&file, &aside);
            Map::default()
        })
    }

    /// Written off the frame: a pick is a click, and a disk is not.
    pub fn keep(name: &str, value: &str) {
        held().insert(name.to_owned(), value.to_owned());
        // A playthrough flips options the player never asked for.
        if crate::dev::asked("playthrough").is_some() {
            return;
        }
        let Some(file) = file() else {
            return;
        };
        std::thread::spawn(move || {
            let _writing = WRITING.lock().unwrap_or_else(PoisonError::into_inner);
            let Ok(text) = serde_json::to_string_pretty(&*held()) else {
                return;
            };
            let written = super::disk::write(&file, &text);
            if let Err(error) = written {
                bevy::log::warn!("could not keep the options in {}: {error}", file.display());
            }
        });
    }
}

#[cfg(not(target_arch = "wasm32"))]
mod disk {
    use std::collections::BTreeMap;
    use std::path::Path;

    /// The kept options, or none where the text is not a JSON map at all. A
    /// value that is not a string is read as one rather than losing the rest.
    pub fn parse(text: &str) -> Option<BTreeMap<String, String>> {
        let read: BTreeMap<String, serde_json::Value> = serde_json::from_str(text).ok()?;
        Some(
            read.into_iter()
                .filter_map(|(name, value)| match value {
                    serde_json::Value::String(text) => Some((name, text)),
                    serde_json::Value::Null => None,
                    other => Some((name, other.to_string())),
                })
                .collect(),
        )
    }

    /// Written beside `file` and renamed over it, so a kill mid-write leaves
    /// the old file whole rather than an empty one.
    pub fn write(file: &Path, text: &str) -> std::io::Result<()> {
        if let Some(dir) = file.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let part = file.with_extension("json.part");
        std::fs::write(&part, text)?;
        std::fs::rename(&part, file)
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::*;

    #[test]
    fn one_odd_value_does_not_lose_the_rest() {
        let read = disk::parse(r#"{"zoom": 3, "gore": "off", "gone": null}"#).expect("a map");
        assert_eq!(read.get("zoom").map(String::as_str), Some("3"));
        assert_eq!(read.get("gore").map(String::as_str), Some("off"));
        assert!(!read.contains_key("gone"));
        assert!(disk::parse("{ cut off").is_none());
        assert!(disk::parse("").is_none());
    }

    #[test]
    fn a_kept_file_is_written_whole_through_a_part() {
        let dir = std::env::temp_dir().join(format!("rareicon-settings-{}", std::process::id()));
        let file = dir.join("settings.json");
        disk::write(&file, r#"{"a":"1"}"#).expect("written");
        disk::write(&file, r#"{"a":"2"}"#).expect("written over");
        assert_eq!(std::fs::read_to_string(&file).unwrap(), r#"{"a":"2"}"#);
        assert!(!file.with_extension("json.part").exists());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_kept_value_is_read_back() {
        assert_eq!(asked("settings_test"), None);
        keep("settings_test", "4");
        assert_eq!(asked("settings_test").as_deref(), Some("4"));
    }

    #[test]
    fn a_scale_out_of_range_is_ignored() {
        assert_eq!(scale_of("1.5"), Some(1.5));
        assert_eq!(scale_of(" 2 "), Some(2.0));
        assert_eq!(scale_of("0.1"), None);
        assert_eq!(scale_of("40"), None);
        assert_eq!(scale_of("NaN"), None);
        assert_eq!(scale_of("auto"), None);
    }
}
