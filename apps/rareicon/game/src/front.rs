//! How this run plays, chosen once: alone against the server's rules in this
//! process, or in a realm somebody else runs. See
//! `docs/plans/rareicon-start-menu`.
//!
//! Something has usually decided already -- the page, an environment a script
//! set up, a build with only one way to play -- and then the app starts in
//! that way and no menu is raised. Otherwise it starts in [`Way::Choosing`]
//! and `ui::start` asks the player.

use std::sync::OnceLock;

use bevy::ecs::system::ScheduleSystem;
use bevy::prelude::*;

#[derive(States, Default, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Way {
    /// The start menu is up and the network waits on it.
    #[default]
    Choosing,
    /// The server runs in this process: `net::host`.
    Alone,
    /// Through the door to a server elsewhere: `net::connect`.
    Realm,
    /// In a friend's world, over Steam: `net::lobby`. Hosting one is `Alone`
    /// with [`Hosting`].
    Lobby,
    /// No world to play, only its drawings: `museum`.
    Museum,
}

/// The world this process hosts is open to friends on Steam.
#[derive(Resource, Debug)]
pub struct Hosting;

/// The world this process hosts is walked by one body alone, drawn as the
/// eight-way adventurer.
#[derive(Resource, Debug)]
pub struct Adventure;

/// The world this process hosts is a war, played from above: `net::war`.
#[derive(Resource, Debug)]
pub struct WarSim;

/// What the next war is fought under, as War Sim's page sets it up. Kept
/// between wars, as a setting is, rather than forgotten with [`WarSim`].
#[derive(Resource, Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct WarSetup {
    pub sky: rareicon_world::weather::Sky,
    pub hour: WarHour,
}

impl WarSetup {
    /// The forecast, then each weather held.
    pub fn next_sky(sky: rareicon_world::weather::Sky) -> rareicon_world::weather::Sky {
        use rareicon_world::weather::{Sky, Weather};
        let all = Weather::ALL;
        match sky {
            Sky::Forecast => Sky::Held(all[0]),
            Sky::Held(weather) => match all.iter().position(|one| *one == weather) {
                Some(at) if at + 1 < all.len() => Sky::Held(all[at + 1]),
                _ => Sky::Forecast,
            },
        }
    }
}

/// The hour a war is held at, or none and the clock runs.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum WarHour {
    #[default]
    Any,
    Dawn,
    Noon,
    Dusk,
    Midnight,
}

impl WarHour {
    pub fn next(self) -> WarHour {
        match self {
            WarHour::Any => WarHour::Dawn,
            WarHour::Dawn => WarHour::Noon,
            WarHour::Noon => WarHour::Dusk,
            WarHour::Dusk => WarHour::Midnight,
            WarHour::Midnight => WarHour::Any,
        }
    }

    /// As a day's clock reads. Dawn and dusk sit just inside the day, so
    /// neither is taken for night.
    #[cfg(any(feature = "host", test))]
    pub fn clock(self) -> Option<f32> {
        match self {
            WarHour::Any => None,
            WarHour::Dawn => Some(rareicon_world::clock::DAWN_BREAKS + 0.02),
            WarHour::Noon => Some(0.5),
            WarHour::Dusk => Some(rareicon_world::clock::NIGHT_FALLS - 0.04),
            WarHour::Midnight => Some(0.0),
        }
    }
}

/// The world hosted here is being kept: leaving it loses nothing.
#[derive(Resource, Debug)]
pub struct Keeping;

/// A Steam client answered, so a lobby can be opened.
#[derive(Resource, Debug)]
pub struct SteamUp;

/// What this build can be asked for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Offer {
    pub alone: bool,
    /// Steam's lobbies, which also need a Steam client at runtime: [`SteamUp`].
    pub lobby: bool,
    pub realm: bool,
    /// Whether a menu can be raised at all: a browser's page asked already.
    pub menu: bool,
    /// Whether a world played here is kept between runs: `saves`.
    pub saves: bool,
}

/// The features and target an [`Offer`] follows from. Plain values rather than
/// `cfg!` at the use, so `facts` can ask what a build other than this one
/// offers -- the browser's, or Steam's.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Build {
    pub host: bool,
    pub net: bool,
    pub steam: bool,
    pub wasm: bool,
    /// The in-process server was built with somewhere to keep its world.
    pub saves: bool,
}

impl Build {
    pub const THIS: Build = Build {
        host: cfg!(feature = "host"),
        net: cfg!(feature = "net"),
        steam: cfg!(feature = "steam"),
        wasm: cfg!(target_arch = "wasm32"),
        saves: cfg!(all(feature = "host", not(target_arch = "wasm32"))),
    };
}

impl Offer {
    pub const BUILT: Offer = Offer::of(Build::THIS);

    /// `host` beside `steam` changes nothing cargo would build -- `steam`
    /// turns `host` on -- and is there so a build asked about without the
    /// in-process server is not told it can open a lobby that would need one.
    pub const fn of(build: Build) -> Offer {
        Offer {
            alone: build.host,
            lobby: build.steam && build.host && !build.wasm,
            realm: build.net,
            menu: build.net && !build.wasm,
            saves: build.saves && build.host && !build.wasm,
        }
    }
}

/// `Some` when nothing is left for a menu to ask.
pub fn decided() -> Option<Way> {
    static DECIDED: OnceLock<Option<Way>> = OnceLock::new();
    *DECIDED.get_or_init(|| {
        let play = crate::dev::asked("play");
        decide(
            Offer::BUILT,
            play.as_deref(),
            told(),
            crate::net::fallback(),
        )
    })
}

/// `play` is `RAREICON_PLAY`, or the page's `rareicon:play` tag; `told` is any
/// other run instruction in the environment, which every script sets and a
/// player does not.
pub fn decide(offer: Offer, play: Option<&str>, told: bool, fallback: Way) -> Option<Way> {
    match play.map(str::trim) {
        Some("alone") if offer.alone => return Some(Way::Alone),
        Some("realm") if offer.realm => return Some(Way::Realm),
        Some("museum") => return Some(Way::Museum),
        Some("menu") if offer.menu => return None,
        _ => {}
    }
    if !offer.menu || told {
        Some(fallback)
    } else {
        None
    }
}

/// Who the player is rather than how the run goes: a launcher may hand these
/// to a player who still wants to choose. `dev::playthrough` starts at the menu.
const NOT_TOLD: [&str; 4] = [
    "RAREICON_ACCESS_TOKEN",
    "RAREICON_GUEST_SECRET",
    "RAREICON_PLAY",
    "RAREICON_PLAYTHROUGH",
];

#[cfg(not(target_arch = "wasm32"))]
fn told() -> bool {
    std::env::vars_os().any(|(name, _)| {
        name.to_str()
            .is_some_and(|name| name.starts_with("RAREICON_") && !NOT_TOLD.contains(&name))
    })
}

#[cfg(target_arch = "wasm32")]
fn told() -> bool {
    let _ = NOT_TOLD;
    true
}

/// Runs `systems` as play ends, whichever way it went: everything a session
/// raised is taken down by the plugin that raised it.
pub fn on_leaving<M>(app: &mut App, systems: impl IntoScheduleConfigs<ScheduleSystem, M> + Clone) {
    for way in [Way::Alone, Way::Realm, Way::Lobby, Way::Museum] {
        app.add_systems(OnExit(way), systems.clone());
    }
}

/// Play can be left for the menu without ending the process: natively only a
/// run that raised the menu has one to come back to; a page always has its
/// own, unless its server lives inside this app and cannot be stopped.
#[cfg(not(test))]
pub fn returns_to_menu() -> bool {
    #[cfg(target_arch = "wasm32")]
    {
        #[cfg(feature = "host")]
        return !crate::net::hosted_within();
        #[cfg(not(feature = "host"))]
        false
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        Offer::BUILT.menu && decided().is_none()
    }
}

pub struct FrontPlugin;

impl Plugin for FrontPlugin {
    fn build(&self, app: &mut App) {
        app.insert_state(decided().unwrap_or(Way::Choosing))
            .add_systems(OnEnter(Way::Alone), || info!("playing alone"))
            .add_systems(OnEnter(Way::Realm), || info!("playing in a realm"))
            .add_systems(OnEnter(Way::Lobby), || info!("playing in a friend's world"));
        on_leaving(app, forget);
    }
}

/// What the menu chose goes with the session, so the next choice is its own.
fn forget(mut commands: Commands) {
    info!("back to the menu");
    commands.remove_resource::<Hosting>();
    commands.remove_resource::<WarSim>();
    commands.remove_resource::<Adventure>();
}

#[cfg(test)]
mod tests {
    use super::*;

    const DESKTOP: Offer = Offer {
        alone: true,
        lobby: true,
        realm: true,
        menu: true,
        saves: true,
    };

    #[test]
    fn a_war_s_sky_and_hour_go_round_every_choice_and_back() {
        use rareicon_world::weather::{Sky, Weather};
        let mut sky = Sky::Forecast;
        let mut skies = Vec::new();
        for _ in 0..=Weather::ALL.len() {
            skies.push(sky);
            sky = WarSetup::next_sky(sky);
        }
        assert_eq!(sky, Sky::Forecast);
        for weather in Weather::ALL {
            assert!(skies.contains(&Sky::Held(weather)));
        }

        let mut hour = WarHour::Any;
        for _ in 0..5 {
            if let Some(clock) = hour.clock() {
                let night = rareicon_world::clock::is_night(clock);
                assert_eq!(night, hour == WarHour::Midnight, "{hour:?}");
            }
            hour = hour.next();
        }
        assert_eq!(hour, WarHour::Any);
    }

    #[test]
    fn a_player_with_nothing_set_is_asked() {
        assert_eq!(decide(DESKTOP, None, false, Way::Alone), None);
    }

    #[test]
    fn any_run_instruction_skips_the_menu_the_way_it_always_went() {
        assert_eq!(decide(DESKTOP, None, true, Way::Alone), Some(Way::Alone));
        assert_eq!(decide(DESKTOP, None, true, Way::Realm), Some(Way::Realm));
    }

    #[test]
    fn play_names_the_way_or_asks_for_the_menu() {
        assert_eq!(
            decide(DESKTOP, Some("realm"), true, Way::Alone),
            Some(Way::Realm)
        );
        assert_eq!(
            decide(DESKTOP, Some("alone"), false, Way::Realm),
            Some(Way::Alone)
        );
        assert_eq!(decide(DESKTOP, Some("menu"), true, Way::Alone), None);
    }

    #[test]
    fn a_way_the_build_lacks_is_not_taken() {
        let hostless = Offer {
            alone: false,
            ..DESKTOP
        };
        assert_eq!(decide(hostless, Some("alone"), false, Way::Realm), None);
        assert_eq!(
            decide(hostless, Some("alone"), true, Way::Realm),
            Some(Way::Realm)
        );
    }

    #[test]
    fn a_page_or_an_offline_build_never_raises_a_menu() {
        let page = Offer {
            menu: false,
            ..DESKTOP
        };
        assert_eq!(decide(page, None, false, Way::Realm), Some(Way::Realm));
        assert_eq!(
            decide(page, Some("menu"), false, Way::Alone),
            Some(Way::Alone)
        );
    }

    #[test]
    fn a_page_that_asked_for_the_museum_gets_it_whatever_it_is_built_with() {
        let page = Offer {
            alone: true,
            lobby: false,
            realm: true,
            menu: false,
            saves: false,
        };
        assert_eq!(
            decide(page, Some("museum"), true, Way::Realm),
            Some(Way::Museum)
        );
        let offline = Offer {
            alone: false,
            realm: false,
            ..page
        };
        assert_eq!(
            decide(offline, Some("museum"), true, Way::Alone),
            Some(Way::Museum)
        );
    }
}
