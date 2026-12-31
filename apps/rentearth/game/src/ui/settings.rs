//! What the player has set: kept between runs in `settings.json`
//! (`RENTEARTH_SETTINGS`, or their own configuration), and written out and
//! read back as JSON to carry elsewhere.

use std::path::{Path, PathBuf};

use bevy::prelude::*;

use kbve_i18n::I18n;

use crate::ui::language::keys::menu::{screen, settings as said};

#[derive(Resource, serde::Serialize, serde::Deserialize, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct Settings {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub language: Option<String>,
    pub text_speed: Pace,
    pub auto_speed: Pace,
    pub skip: Skip,
    /// Degrees from the foot of the view to its head.
    pub view: u32,
    pub shadows: Quality,
    /// Whether the screens hold still rather than slide and flicker.
    pub still: bool,
    pub vsync: bool,
    pub fullscreen: bool,
    /// The screen fullscreen fills, by name; none, the one the window is on.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub screen: Option<String>,
    /// Percent of the screen's own size drawn at in fullscreen, the display
    /// scaling it up.
    pub resolution: u32,
    /// Whether the HUD says how long a frame takes and where the player is.
    pub readings: bool,
    /// Lit by Solari where the GPU can trace rays; read as off where not.
    pub ray_tracing: bool,
    pub volume: Volumes,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            language: None,
            text_speed: Pace::default(),
            auto_speed: Pace::default(),
            skip: Skip::default(),
            view: Self::VIEWS[0],
            shadows: Quality::default(),
            still: false,
            vsync: true,
            fullscreen: false,
            screen: None,
            resolution: 100,
            readings: false,
            ray_tracing: false,
            volume: Volumes::default(),
        }
    }
}

/// How loud each part of the sound is, in hundredths.
#[derive(serde::Serialize, serde::Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(default)]
pub struct Volumes {
    pub master: u32,
    pub world: u32,
    pub ship: u32,
    pub effects: u32,
    pub ui: u32,
}

impl Default for Volumes {
    fn default() -> Self {
        Self {
            master: 80,
            world: 100,
            ship: 100,
            effects: 100,
            ui: 100,
        }
    }
}

impl Volumes {
    fn part(&mut self, part: Part) -> &mut u32 {
        match part {
            Part::Master => &mut self.master,
            Part::World => &mut self.world,
            Part::Ship => &mut self.ship,
            Part::Effects => &mut self.effects,
            Part::Ui => &mut self.ui,
        }
    }
}

/// A part of the sound, with a volume of its own.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    Master,
    World,
    Ship,
    Effects,
    Ui,
}

impl Part {
    fn key(self) -> &'static str {
        match self {
            Part::Master => said::volume::MASTER,
            Part::World => said::volume::WORLD,
            Part::Ship => said::volume::SHIP,
            Part::Effects => said::volume::EFFECTS,
            Part::Ui => said::volume::UI,
        }
    }
}

/// A volume a step louder or quieter: round to silence past the loudest,
/// for a click to reach it, but never from silence to the loudest.
fn louder(now: u32, by: isize) -> u32 {
    const STEP: u32 = 10;
    match by < 0 {
        true => now.saturating_sub(STEP),
        false if now >= 100 => 0,
        false => (now + STEP).min(100),
    }
}

#[derive(serde::Serialize, serde::Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Quality {
    Low,
    Medium,
    #[default]
    High,
}

impl Quality {
    pub const ALL: [Quality; 3] = [Quality::Low, Quality::Medium, Quality::High];

    pub fn key(self) -> &'static str {
        match self {
            Quality::Low => said::LOW,
            Quality::Medium => said::MEDIUM,
            Quality::High => said::HIGH,
        }
    }
}

#[derive(serde::Serialize, serde::Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Pace {
    Slow,
    #[default]
    Normal,
    Fast,
    Instant,
}

impl Pace {
    pub const TEXT: [Pace; 4] = [Pace::Slow, Pace::Normal, Pace::Fast, Pace::Instant];
    pub const AUTO: [Pace; 3] = [Pace::Slow, Pace::Normal, Pace::Fast];

    pub fn times(self) -> f32 {
        match self {
            Pace::Slow => 0.6,
            Pace::Normal => 1.0,
            Pace::Fast => 1.8,
            Pace::Instant => f32::INFINITY,
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            Pace::Slow => said::pace::SLOW,
            Pace::Normal => said::pace::NORMAL,
            Pace::Fast => said::pace::FAST,
            Pace::Instant => said::pace::INSTANT,
        }
    }
}

/// What holding Ctrl in a scene passes over.
#[derive(serde::Serialize, serde::Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Skip {
    #[default]
    Seen,
    All,
}

impl Skip {
    pub const ALL: [Skip; 2] = [Skip::Seen, Skip::All];

    pub fn key(self) -> &'static str {
        match self {
            Skip::Seen => said::SKIP_SEEN,
            Skip::All => said::SKIP_ALL,
        }
    }
}

/// The one `by` on from `now` in `all`, round again past either end.
fn turned<T: PartialEq + Copy>(all: &[T], now: T, by: isize) -> T {
    let at = all.iter().position(|it| *it == now).unwrap_or(0) as isize;
    all[(at + by).rem_euclid(all.len() as isize) as usize]
}

/// A thing to set, as a menu lists it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Choice {
    Language,
    TextSpeed,
    AutoSpeed,
    Skip,
    View,
    Shadows,
    Still,
    Vsync,
    Fullscreen,
    Screen,
    Resolution,
    Readings,
    RayTracing,
    Volume(Part),
}

impl Choice {
    pub const STORY: [Choice; 4] = [
        Choice::Language,
        Choice::TextSpeed,
        Choice::AutoSpeed,
        Choice::Skip,
    ];
    pub const DISPLAY: [Choice; 9] = [
        Choice::View,
        Choice::Shadows,
        Choice::Still,
        Choice::Vsync,
        Choice::Fullscreen,
        Choice::Screen,
        Choice::Resolution,
        Choice::Readings,
        Choice::RayTracing,
    ];
    pub const SOUND: [Choice; 5] = [
        Choice::Volume(Part::Master),
        Choice::Volume(Part::World),
        Choice::Volume(Part::Ship),
        Choice::Volume(Part::Effects),
        Choice::Volume(Part::Ui),
    ];

    pub fn key(self) -> &'static str {
        match self {
            Choice::Language => said::LANGUAGE,
            Choice::TextSpeed => said::TEXT_SPEED,
            Choice::AutoSpeed => said::AUTO_SPEED,
            Choice::Skip => said::SKIP,
            Choice::View => said::VIEW,
            Choice::Shadows => said::SHADOWS,
            Choice::Still => said::STILL,
            Choice::Vsync => said::VSYNC,
            Choice::Fullscreen => said::FULLSCREEN,
            Choice::Screen => said::SCREEN,
            Choice::Resolution => said::RESOLUTION,
            Choice::Readings => said::READINGS,
            Choice::RayTracing => said::RAY_TRACING,
            Choice::Volume(part) => part.key(),
        }
    }

    /// What it is set to, as a menu says it, `spoken` being the language.
    pub fn value(self, set: &Settings, spoken: &str, words: &I18n) -> String {
        let on = |on: bool| match on {
            true => screen::ON,
            false => screen::OFF,
        };
        let key = match self {
            Choice::Language => {
                let offered = super::language::offered().iter();
                return (offered.clone().find(|(code, _)| code == spoken))
                    .map_or_else(|| spoken.to_owned(), |(_, name)| name.clone());
            }
            Choice::View => return words.fmt(said::DEGREES, &[("n", &set.view)]),
            Choice::Screen => match &set.screen {
                Some(name) => return crate::ui::options::label(name, words),
                None => said::SCREEN_HERE,
            },
            Choice::Resolution => return words.fmt(said::PERCENT, &[("n", &set.resolution)]),
            Choice::Volume(part) => {
                let mut volume = set.volume;
                return words.fmt(said::PERCENT, &[("n", &*volume.part(part))]);
            }
            Choice::TextSpeed => set.text_speed.key(),
            Choice::AutoSpeed => set.auto_speed.key(),
            Choice::Skip => set.skip.key(),
            Choice::Shadows => set.shadows.key(),
            Choice::Still => on(set.still),
            Choice::Vsync => on(set.vsync),
            Choice::Fullscreen => on(set.fullscreen),
            Choice::Readings => on(set.readings),
            Choice::RayTracing if !self.offered() => said::NEEDS_RAY_TRACING,
            Choice::RayTracing => on(set.ray_tracing),
        };
        words.get(key).to_owned()
    }

    /// Whether this machine can have it: greyed out and left as it is where not.
    pub fn offered(self) -> bool {
        self != Choice::RayTracing || crate::world::solari::offered()
    }

    /// Turned to its next, or the one before.
    pub fn turn(self, set: &mut Settings, spoken: &str, by: isize) {
        match self {
            Choice::Language => {
                let codes: Vec<&str> = (super::language::offered().iter())
                    .map(|(code, _)| code.as_str())
                    .collect();
                set.language = Some(turned(&codes, spoken, by).to_owned());
            }
            Choice::TextSpeed => set.text_speed = turned(&Pace::TEXT, set.text_speed, by),
            Choice::AutoSpeed => set.auto_speed = turned(&Pace::AUTO, set.auto_speed, by),
            Choice::Skip => set.skip = turned(&Skip::ALL, set.skip, by),
            Choice::View => set.view = turned(&Settings::VIEWS, set.view, by),
            Choice::Shadows => set.shadows = turned(&Quality::ALL, set.shadows, by),
            Choice::Still => set.still = !set.still,
            Choice::Vsync => set.vsync = !set.vsync,
            Choice::Fullscreen => set.fullscreen = !set.fullscreen,
            Choice::Screen => {
                let mut all: Vec<Option<String>> = vec![None];
                all.extend(crate::ui::options::screens().into_iter().map(Some));
                let at = all.iter().position(|it| *it == set.screen).unwrap_or(0) as isize;
                set.screen = all[(at + by).rem_euclid(all.len() as isize) as usize].clone();
            }
            Choice::Resolution => {
                set.resolution = turned(&Settings::RESOLUTIONS, set.resolution, by)
            }
            Choice::Readings => set.readings = !set.readings,
            Choice::RayTracing if !self.offered() => {}
            Choice::RayTracing => set.ray_tracing = !set.ray_tracing,
            Choice::Volume(part) => {
                let volume = set.volume.part(part);
                *volume = louder(*volume, by);
            }
        }
    }
}

impl Settings {
    /// Fields of view to pick from; the first is the camera's own.
    pub const VIEWS: [u32; 6] = [30, 35, 40, 45, 50, 55];
    pub const RESOLUTIONS: [u32; 3] = [100, 75, 50];

    pub fn read(file: &Path) -> Result<Self, String> {
        let text = std::fs::read_to_string(file).map_err(|why| why.to_string())?;
        serde_json::from_str(&text).map_err(|why| why.to_string())
    }

    pub fn write(&self, file: &Path) -> std::io::Result<()> {
        crate::base::kept::write(file, self)
    }
}

/// Where the player's settings are kept.
#[derive(Resource, Clone)]
pub struct Kept(pub Option<PathBuf>);

impl Kept {
    pub fn found() -> Self {
        let file = crate::base::dev::get("RENTEARTH_SETTINGS").map(PathBuf::from);
        Self(file.or_else(|| Some(dirs::config_dir()?.join("rentearth/settings.json"))))
    }

    /// What was kept, or the defaults where nothing readable was, with what
    /// was there set aside.
    pub fn read(&self) -> Settings {
        let file = self.0.as_deref();
        file.and_then(|file| crate::base::kept::open_json(file).held())
            .unwrap_or_default()
    }

    pub fn keep(&self, settings: &Settings) {
        let Some(file) = &self.0 else {
            return;
        };
        if let Err(why) = settings.write(file) {
            warn!("settings: {} not written: {why}", file.display());
        }
    }
}

/// Where an export is written and an import read from: the player's
/// downloads, or home.
pub fn carried() -> Option<PathBuf> {
    let home = dirs::download_dir().or_else(dirs::home_dir)?;
    Some(home.join("rentearth-settings.json"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_written_out_read_back_the_same() {
        let file =
            std::env::temp_dir().join(format!("rentearth-export-{}.json", std::process::id()));
        let set = Settings {
            language: Some("ja".into()),
            text_speed: Pace::Fast,
            auto_speed: Pace::Slow,
            skip: Skip::All,
            view: 45,
            shadows: Quality::Low,
            still: true,
            vsync: false,
            fullscreen: true,
            screen: Some("LG HDR 4K".into()),
            resolution: 50,
            readings: true,
            ray_tracing: true,
            volume: Volumes {
                master: 30,
                ui: 0,
                ..default()
            },
        };
        set.write(&file).unwrap();
        assert_eq!(Settings::read(&file).unwrap(), set);
        let _ = std::fs::remove_file(&file);
    }

    #[test]
    fn settings_unread_are_set_aside_before_they_are_written_over() {
        let dir = std::env::temp_dir().join(format!("rentearth-unset-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let kept = Kept(Some(dir.join("settings.json")));
        assert_eq!(kept.read(), Settings::default());
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 0, "none kept");
        std::fs::write(dir.join("settings.json"), "{").unwrap();
        assert_eq!(kept.read(), Settings::default());
        kept.keep(&Settings::default());
        let copy = std::fs::read(dir.join("settings.json.unread")).unwrap();
        assert_eq!(copy, b"{");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_file_with_only_some_settings_keeps_the_rest_as_they_come() {
        let read: Settings = serde_json::from_str(r#"{"language":"es"}"#).unwrap();
        assert_eq!(read.language.as_deref(), Some("es"));
        assert_eq!(read.text_speed, Pace::Normal);
        assert!(read.vsync && read.view == Settings::VIEWS[0]);
        assert!(serde_json::from_str::<Settings>(r#"{"text_speed":"warp"}"#).is_err());
    }

    #[test]
    fn a_choice_goes_round() {
        assert_eq!(turned(&Pace::AUTO, Pace::Fast, 1), Pace::Slow);
        assert_eq!(turned(&Pace::TEXT, Pace::Fast, 1), Pace::Instant);
        assert_eq!(turned(&Skip::ALL, Skip::Seen, 1), Skip::All);
    }

    #[test]
    fn a_volume_goes_up_and_down_by_itself_and_never_from_silence_to_the_loudest() {
        for choice in Choice::SOUND {
            let mut set = Settings::default();
            choice.turn(&mut set, "en", -1);
            choice.turn(&mut set, "en", -1);
            assert_ne!(set, Settings::default(), "{choice:?}");
            choice.turn(&mut set, "en", 1);
            choice.turn(&mut set, "en", 1);
            assert_eq!(set, Settings::default(), "{choice:?}");
        }
        assert_eq!(louder(0, -1), 0);
        assert_eq!(louder(100, 1), 0);
        assert_eq!(louder(95, 1), 100);
        let read: Settings = serde_json::from_str(r#"{"volume":{"master":10}}"#).unwrap();
        assert_eq!((read.volume.master, read.volume.ship), (10, 100));
    }

    #[test]
    fn every_choice_turns_back_to_where_it_was() {
        let words = super::super::language::words("en");
        *crate::ui::options::SCREENS.lock().unwrap() = vec!["Built-in".into()];
        let offered = [&Choice::STORY[..], &Choice::DISPLAY].concat();
        for choice in offered.into_iter().filter(|c| c.offered()) {
            let mut set = Settings {
                language: Some("en".into()),
                ..default()
            };
            let was = set.clone();
            choice.turn(&mut set, "en", 1);
            assert_ne!(set, was, "{choice:?}");
            let spoken = set.language.clone().unwrap();
            assert_ne!(
                choice.value(&set, &spoken, &words),
                choice.value(&was, "en", &words)
            );
            choice.turn(&mut set, &spoken, -1);
            assert_eq!(set, was, "{choice:?}");
        }
    }

    #[test]
    fn ray_tracing_is_greyed_out_and_left_alone_where_the_gpu_cannot_trace() {
        if Choice::RayTracing.offered() {
            return;
        }
        let words = super::super::language::words("en");
        let mut set = Settings {
            ray_tracing: true,
            ..default()
        };
        Choice::RayTracing.turn(&mut set, "en", 1);
        assert!(set.ray_tracing);
        assert_eq!(
            Choice::RayTracing.value(&set, "en", &words),
            words.get(said::NEEDS_RAY_TRACING)
        );
    }
}
