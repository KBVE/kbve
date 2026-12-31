//! What the website says about the game, worked out from what the game is.
//!
//! The site carried its own copy of these numbers -- how many seats a lobby
//! has, which builds play which modes -- and the copy drifted from the build
//! that shipped. Every value here is read from the code or the tables the game
//! runs on, and the test below fails when the site's `facts.json` is not equal
//! to it, so a change to the game that the site would misstate cannot land
//! quietly.

// Nothing at runtime asks for the facts; the test that writes them out does.
#![cfg_attr(not(test), allow(dead_code))]

use kbve_proto::kbve::calling::v1::CallingRegistry;
use kbve_proto::kbve::rareicon::v1::{
    ContentRef, FactionBanner, GameFacts, LobbyFacts, PlayMode, RelicFact, SteamApp, WarSimFacts,
};
use prost::Message;

use crate::front::{Build, Offer, Way, decide};
use crate::i18n::keys::front;
use crate::ui::start::room::{FEWEST_SEATS, MOST_SEATS};
use crate::ui::start::{Choice, Page, listed};

/// The demo, free to anyone, and the app a Steam build starts under.
pub const STEAM_DEMO: u32 = 3791950;

/// RareIcon itself, which the beta keys grant.
pub const STEAM_FULL: u32 = 2238370;

/// The depots both apps upload, one per `game-dist-*` task; see
/// `steam/README.md`. There is no Intel Mac build.
const STEAM_PLATFORMS: [&str; 3] = ["windows", "linux", "macos-arm64"];

/// `wasm.sh` builds `web,net` and leaves the defaults on, which is `host`.
const BROWSER: Build = Build {
    host: true,
    net: true,
    steam: false,
    wasm: true,
    saves: false,
};

/// `steam/dist.sh` builds `pack,steam`, and `steam` turns `host` and `net` on.
const STEAM: Build = Build {
    host: true,
    net: true,
    steam: true,
    wasm: false,
    saves: true,
};

/// The Modes page, in its order: the name each is asked for by, the way it
/// opens on, and the words the menu draws it with.
const MODES: [(&str, Choice, Way, &str, &str); 5] = [
    (
        "alone",
        Choice::Alone,
        Way::Alone,
        front::ALONE,
        front::ALONE_NOTE,
    ),
    (
        "realm",
        Choice::Realm,
        Way::Realm,
        front::REALM,
        front::REALM_NOTE,
    ),
    (
        "lobby",
        Choice::Lobby,
        Way::Lobby,
        front::LOBBY,
        front::LOBBY_NOTE,
    ),
    ("war", Choice::War, Way::Alone, front::WAR, front::WAR_NOTE),
    (
        "museum",
        Choice::Museum,
        Way::Museum,
        front::MUSEUM,
        front::MUSEUM_NOTE,
    ),
];

pub fn facts() -> GameFacts {
    GameFacts {
        tagline_key: front::TAGLINE.to_string(),
        modes: MODES
            .iter()
            .map(|&(name, choice, way, name_key, note_key)| {
                let hostless = Build {
                    host: false,
                    ..STEAM
                };
                PlayMode {
                    r#ref: name.to_string(),
                    name_key: name_key.to_string(),
                    note_key: note_key.to_string(),
                    browser: offers(BROWSER, name, choice, way),
                    steam: offers(STEAM, name, choice, way),
                    needs_host: !offers(hostless, name, choice, way),
                }
            })
            .collect(),
        lobby: Some(LobbyFacts {
            fewest_seats: FEWEST_SEATS,
            most_seats: MOST_SEATS,
        }),
        war_sim: Some(WarSimFacts {
            sides: rareicon_world::array::SIDES.into(),
            squads_per_side: rareicon_world::array::squads().into(),
            bodies_per_squad: rareicon_world::squad::SCOUTS as u32,
            generals_per_side: rareicon_world::array::generals().into(),
        }),
        professions: crate::scenery::spoils::professions()
            .professions()
            .iter()
            .filter(|row| rareicon_world::craft::plied(&row.r#ref))
            .map(|row| ContentRef {
                r#ref: row.r#ref.clone(),
                name: row.name.clone(),
            })
            .collect(),
        callings: CallingRegistry::decode(kbve_registry::CALLINGDB)
            .expect("the baked calling registry decodes")
            .callings
            .into_iter()
            .map(|row| ContentRef {
                r#ref: row.r#ref,
                name: row.name,
            })
            .collect(),
        steam_apps: [(STEAM_FULL, "full", false), (STEAM_DEMO, "demo", true)]
            .into_iter()
            .map(|(app_id, role, free)| SteamApp {
                app_id,
                role: role.to_string(),
                free,
                platforms: STEAM_PLATFORMS.map(str::to_string).to_vec(),
            })
            .collect(),
        realm: Some(realm()),
        relics: relics(),
    }
}

/// Every relic, by the catalog variant it is painted from, so the file reads
/// the same however the relic table is ordered.
fn relics() -> Vec<RelicFact> {
    let mut relics: Vec<RelicFact> = crate::relics::all()
        .iter()
        .map(|shipped| {
            let item = rareicon_world::items::get(shipped.key);
            let (term, variant) = item
                .icon
                .as_deref()
                .and_then(|icon| icon.split_once('/'))
                .unwrap_or_else(|| panic!("{}: a relic's icon is <term>/<variant>", item.r#ref));
            RelicFact {
                name: item.name.clone(),
                item_ref: item.r#ref.clone(),
                term_ref: term.to_string(),
                variant_ref: variant.to_string(),
                found_key: shipped.relic.found_key.clone(),
            }
        })
        .collect();
    relics.sort_by(|a, b| (&a.term_ref, &a.variant_ref).cmp(&(&b.term_ref, &b.variant_ref)));
    relics
}

/// A build with a menu offers what its Modes page lets be pressed; one
/// without -- the browser, whose page chose already -- what it can be asked
/// for by name.
fn offers(build: Build, name: &str, choice: Choice, way: Way) -> bool {
    let offer = Offer::of(build);
    if offer.menu {
        listed(offer, Page::Modes).contains(&(choice, true))
    } else {
        decide(offer, Some(name), true, Way::Choosing) == Some(way)
    }
}

fn realm() -> FactionBanner {
    let realm = rareicon_world::faction::factions()
        .iter()
        .find(|faction| faction.slug == rareicon_world::sheet::REALM)
        .expect("docs/mapdb has the players' kingdom");
    let hex = |[r, g, b]: [u8; 3]| format!("#{r:02x}{g:02x}{b:02x}");
    FactionBanner {
        r#ref: realm.slug.clone(),
        primary: hex(realm.heraldry.field),
        secondary: hex(realm.heraldry.device),
        tertiary: hex(realm.heraldry.hem),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SITE: &str = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../web/astro/src/data/facts.json"
    );

    #[test]
    fn the_site_states_what_the_game_ships() {
        let stated = serde_json::to_string_pretty(&facts()).expect("facts serialise") + "\n";
        if std::env::var("RAREICON_FACTS").as_deref() == Ok("write") {
            std::fs::write(SITE, &stated).unwrap_or_else(|e| panic!("{SITE}: {e}"));
            return;
        }
        let on_site = std::fs::read_to_string(SITE).unwrap_or_default();
        assert!(
            on_site == stated,
            "apps/rareicon/web/astro/src/data/facts.json is not what the game ships; \
             run `moon run rareicon:game-facts` (or `RAREICON_FACTS=write cargo test -p \
             rareicon facts`) and commit the file.\n\nthe game states:\n{stated}"
        );
    }

    #[test]
    fn the_browser_has_no_steam_and_steam_has_every_mode() {
        let facts = facts();
        let mode = |name: &str| facts.modes.iter().find(|m| m.r#ref == name).unwrap();
        assert!(!mode("lobby").browser);
        assert!(facts.modes.iter().all(|m| m.steam));
        assert!(mode("alone").needs_host && !mode("realm").needs_host);
    }
}
