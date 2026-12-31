//! The game's `RENTEARTH_*` switches, read once when first asked: shots,
//! benches, demos, start places and toggles. [`FLAGS`] names every one the
//! game reads, so one set with a slip of the keys is warned of.

use std::collections::HashMap;
use std::str::FromStr;
use std::sync::OnceLock;

const PREFIX: &str = "RENTEARTH_";

fn all() -> &'static HashMap<String, String> {
    static ALL: OnceLock<HashMap<String, String>> = OnceLock::new();
    ALL.get_or_init(|| {
        std::env::vars_os()
            .filter_map(|(k, v)| Some((k.into_string().ok()?, v.into_string().ok()?)))
            .filter(|(k, _)| k.starts_with(PREFIX))
            .collect()
    })
}

/// The switch's value, if it is set.
pub fn get(name: &str) -> Option<&'static str> {
    all().get(name).map(String::as_str)
}

pub fn set(name: &str) -> bool {
    get(name).is_some()
}

/// Set to anything but `0`.
pub fn on(name: &str) -> bool {
    get(name).is_some_and(|v| v != "0")
}

pub fn parse<T: FromStr>(name: &str) -> Option<T> {
    get(name)?.trim().parse().ok()
}

/// Comma-separated values; those that do not parse are left out.
pub fn list<T: FromStr>(name: &str) -> Vec<T> {
    get(name)
        .into_iter()
        .flat_map(|v| v.split(','))
        .filter_map(|v| v.trim().parse().ok())
        .collect()
}

/// Whether any switch starting `prefix` is set.
pub fn any(prefix: &str) -> bool {
    all().keys().any(|k| k.starts_with(prefix))
}

/// Every switch the game reads, less the prefix.
pub const FLAGS: &[&str] = &[
    "AIM",
    "AIR",
    "ALLY",
    "ALLY_CARRIAGE",
    "ALLY_OUTFIT",
    "AO",
    "ASSETS",
    "BACKGROUND",
    "BAKED_CROWD",
    "BAKE_CACHE",
    "BEASTS",
    "BENCH",
    "BRAWLERS",
    "BREAK_AFTER",
    "CANVAS",
    "CAPTURES",
    "CARRIAGE",
    "CIRCUIT_LIGHT",
    "CITIZENS",
    "CITY",
    "CITY_BEASTS",
    "CITY_SPOT",
    "CLOUDS",
    "COSTS",
    "COSTS_LOG",
    "CROUCH",
    "CROWD",
    "DIAG",
    "DISTANCE",
    "DRAWN",
    "DRONE_CASED",
    "DRONE_FIT",
    "DRONE_HURT",
    "DRONE_PANEL",
    "DRONE_TARGET",
    "FOES",
    "FORE",
    "GAITS",
    "GATES",
    "GOTO",
    "HIDE",
    "HITCH_MS",
    "HOLD",
    "HORDE",
    "HOVER",
    "INVENTORY",
    "LANDING",
    "LIFT",
    "LOCALE",
    "MAP",
    "MAP_THROUGH",
    "MEDIA",
    "MENU",
    "MODEL_NAME",
    "MUSEUM",
    "MUSEUM_FLOW",
    "MUSEUM_SHOTS",
    "MUSEUM_SHOW",
    "MUSEUM_TRY",
    "OUTFIT",
    "PACK_AT",
    "PITCH",
    "PREVIEW",
    "QUESTS_KEPT",
    "RECORD",
    "SAVE",
    "SCENE_DECALS",
    "SCREEN",
    "SETTINGS",
    "SHADOW_CASCADES",
    "SHADOW_MAP",
    "SHADOW_REACH",
    "SHOT",
    "SHOT_AT",
    "SHOT_COUNT",
    "SHOT_EVERY",
    "SHOT_FROM",
    "SHOT_LOOK",
    "SHOT_SELECT",
    "SIT",
    "SLIDE",
    "SPACE",
    "SPIN",
    "STAMINA",
    "STARSHIP",
    "STARSHIP_AT",
    "STARSHIP_LIGHTS",
    "START",
    "STATION",
    "STILLS",
    "STORY",
    "STORY_ALOUD",
    "STORY_EVERY",
    "STORY_KEPT",
    "STORY_PICKS",
    "STORY_STEPS",
    "TARGET_HOSTILE",
    "THRUST",
    "TRACE",
    "UI_SCALE",
    "UI_STATE",
    "VAT",
    "VIEW",
    "VISOR_ALWAYS",
    "VSYNC",
    "WINDOW",
    "YAW",
];

/// Switches set that the game does not read.
pub fn unknown() -> Vec<&'static str> {
    let mut unknown: Vec<_> = all()
        .keys()
        .filter(|k| !FLAGS.contains(&&k[PREFIX.len()..]))
        .map(String::as_str)
        .collect();
    unknown.sort();
    unknown
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_switch_named_in_the_source_is_in_the_list() {
        let src = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let mut missing = Vec::new();
        let mut stack = vec![src];
        while let Some(dir) = stack.pop() {
            for entry in std::fs::read_dir(dir).unwrap().flatten() {
                let path = entry.path();
                if path.is_dir() {
                    stack.push(path);
                    continue;
                }
                if path.extension().is_none_or(|e| e != "rs") {
                    continue;
                }
                let text = std::fs::read_to_string(&path).unwrap();
                for (at, _) in text.match_indices("\"RENTEARTH_") {
                    let name: String = text[at + 1 + PREFIX.len()..]
                        .chars()
                        .take_while(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || *c == '_')
                        .collect();
                    if !name.is_empty() && !name.ends_with('_') && !FLAGS.contains(&name.as_str()) {
                        missing.push(format!("{}: {name}", path.display()));
                    }
                }
            }
        }
        assert!(missing.is_empty(), "not in dev::FLAGS: {missing:#?}");
    }

    #[test]
    fn the_list_has_no_name_twice() {
        let mut names = FLAGS.to_vec();
        names.sort();
        names.dedup();
        assert_eq!(names.len(), FLAGS.len());
    }
}
