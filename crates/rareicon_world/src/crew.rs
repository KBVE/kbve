//! Who works the airships: two of the `docs/npcdb` row tagged `crew` aboard
//! every ship, and two on every dock tower's deck, one at each berth. Counted
//! off [`airship::ships`] and [`airship::docks`] rather than placed, so a new
//! route or tower is crewed by being one. Worked out the same on both ends,
//! as the squads are.

use bevy_math::Vec2;
use kbve_proto::kbve::npc::v1::NpcRegistry;
use once_cell::race::OnceBox;
use prost::Message;

use crate::chunk::TILE_SIZE;
use crate::clock::WorldTime;
use crate::items::{self, Garb};
use crate::sheet::NpcId;
use crate::structures::{self, BERTHS, Storey};
use crate::transport::airship::{self, Ship};
use crate::villagers::Spot;

/// Where a ship's hands stand, in [`airship::DECK`]'s frame: aft at the
/// engines and forward at the bow, both on the keel's line and clear of the
/// hatch.
pub const STATIONS: [Vec2; 2] = [
    Vec2::new(-55.0 * airship::SCALE, 18.0 * airship::SCALE),
    Vec2::new(115.0 * airship::SCALE, 18.0 * airship::SCALE),
];

/// Hands a tower keeps: one at each berth.
pub const KEEPERS: usize = BERTHS.len();

/// What a hand works.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Post {
    /// A ship's deck, riding it wherever it flies.
    Ship(Ship),
    /// A dock tower's deck, by its index into [`airship::docks`].
    Tower(usize),
}

/// One goblin of a ship's crew or a tower's.
#[derive(Clone, Debug, PartialEq)]
pub struct Hand {
    /// What it works.
    pub post: Post,
    /// Its place there, from nought: a ship's [`STATIONS`] or a tower's
    /// [`BERTHS`].
    pub nth: u8,
    /// Its row.
    pub npc: NpcId,
    /// Its row's name.
    pub name: &'static str,
}

impl Hand {
    /// Where it stands at `now`. Aboard, its station carried with the ship;
    /// on a tower, beside the foot of its berth's gangway, a tile in from the
    /// edge and a tile aside so the way aboard stays open.
    pub fn goal(&self, now: WorldTime) -> Spot {
        match self.post {
            Post::Ship(ship) => {
                let deck = airship::deck(ship, now);
                let station = STATIONS[usize::from(self.nth)];
                Spot {
                    at: deck.middle + deck.along * station.x + deck.along.perp() * station.y,
                    storey: Storey::ABOARD,
                }
            }
            Post::Tower(dock) => {
                let tower = structures::tower_standing_at(airship::docks()[dock].stands);
                let berth = BERTHS[usize::from(self.nth)];
                let tile = TILE_SIZE as f32;
                Spot {
                    at: tower.gangway_foot(berth) - berth * tile - berth.perp() * tile,
                    storey: Storey::DECK,
                }
            }
        }
    }

    /// What it wears: what its row equips.
    pub fn kit(&self) -> Vec<Garb> {
        items::worn_by(self.npc)
    }

    /// The conversation it answers from, where its row's own is not it: a
    /// tower's keepers talk about the berths, not the engines.
    pub fn graph(&self) -> Option<&'static str> {
        match self.post {
            Post::Ship(_) => None,
            Post::Tower(_) => Some(KEEPER),
        }
    }

    /// What its lines' blanks read as at `now`, off the timetable: a ship's
    /// hand knows its round and where it is bound, a tower's which ship comes
    /// in next. Worked out where it is spoken to, since a conversation's
    /// words are fixed and the timetable is not.
    pub fn words(&self, now: WorldTime) -> Vec<(&'static str, String)> {
        let routes = airship::routes();
        match self.post {
            Post::Ship(ship) => {
                let mut words = vec![("route", routes[usize::from(ship.route)].named.clone())];
                let next = (0..airship::docks().len())
                    .filter(|&dock| airship::calls_at(ship.route, dock))
                    .filter_map(|dock| Some((dock, airship::call(ship, dock, now)?)))
                    .filter(|(_, call)| call.ties.elapsed > now.elapsed)
                    .min_by(|a, b| a.1.ties.elapsed.total_cmp(&b.1.ties.elapsed));
                if let Some((dock, call)) = next {
                    words.push(("bound_for", airship::docks()[dock].named.to_string()));
                    words.push(("due", due(call.ties.elapsed - now.elapsed)));
                }
                words
            }
            Post::Tower(dock) => {
                let mut words = vec![("place", airship::docks()[dock].named.to_string())];
                let next = airship::ships()
                    .filter(|ship| airship::calls_at(ship.route, dock))
                    .filter_map(|ship| Some((ship, airship::call(ship, dock, now)?)))
                    .filter(|(_, call)| call.ties.elapsed > now.elapsed)
                    .min_by(|a, b| a.1.ties.elapsed.total_cmp(&b.1.ties.elapsed));
                if let Some((ship, call)) = next {
                    words.push((
                        "next_route",
                        format!("{}'s ship", routes[usize::from(ship.route)].named),
                    ));
                    words.push(("due", due(call.ties.elapsed - now.elapsed)));
                }
                words
            }
        }
    }
}

/// The graph a tower's keepers answer from.
pub const KEEPER: &str = "dock-keeper";

/// `seconds` of world time off, as a hand would say it after a clause.
fn due(seconds: f64) -> String {
    const HOUR: f64 = crate::clock::DAY_SECONDS / 24.0;
    const SAID: [&str; 11] = [
        "two", "three", "four", "five", "six", "seven", "eight", "nine", "ten", "eleven", "twelve",
    ];
    let hours = seconds / HOUR;
    match hours {
        h if h < 0.25 => "any minute now".to_string(),
        h if h < 1.0 => "within the hour".to_string(),
        h => match SAID.get((h.round() as usize).saturating_sub(2)) {
            Some(n) => format!("in about {n} hours"),
            None => "in over half a day".to_string(),
        },
    }
}

/// The row crews are raised from: the first tagged `crew`.
fn row() -> &'static Option<(NpcId, String)> {
    static ROW: OnceBox<Option<(NpcId, String)>> = OnceBox::new();
    ROW.get_or_init(|| {
        Box::new(
            NpcRegistry::decode(kbve_registry::NPCDB)
                .expect("the baked creature registry decodes")
                .npcs
                .iter()
                .find(|npc| crate::sheet::ours(npc) && npc.tags.iter().any(|tag| tag == "crew"))
                .map(|npc| (NpcId::of(&npc.r#ref), npc.name.clone())),
        )
    })
}

/// The row crews are raised from, and its name.
pub fn raised_from() -> Option<(NpcId, &'static str)> {
    row().as_ref().map(|(npc, name)| (*npc, name.as_str()))
}

/// Every hand: each ship's in [`airship::ships`] order, then each tower's in
/// [`airship::docks`] order.
pub fn hands() -> Vec<Hand> {
    let Some((npc, name)) = row().as_ref() else {
        return Vec::new();
    };
    let hand = |post, nth: usize| Hand {
        post,
        nth: nth as u8,
        npc: *npc,
        name,
    };
    let aboard = airship::ships()
        .flat_map(|ship| (0..STATIONS.len()).map(move |nth| hand(Post::Ship(ship), nth)));
    let towers = (0..airship::docks().len())
        .flat_map(|dock| (0..KEEPERS).map(move |nth| hand(Post::Tower(dock), nth)));
    aboard.chain(towers).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::items::Slot;

    #[test]
    fn a_crew_is_goblin_engineers_in_goggles() {
        let npc = NpcId::of("goblin-engineer");
        assert_eq!(row().as_ref().map(|(id, _)| *id), Some(npc));
        assert_eq!(npc.kin(), Some("goblin"));
        let kit = items::worn_by(npc);
        assert_eq!(
            kit.len(),
            npc.equipped().len(),
            "an engineer wears something its row does not equip, or is missing an item"
        );
        assert!(
            kit.iter().any(|garb| garb.slot == Slot::Eyes),
            "an engineer without its goggles"
        );
    }

    #[test]
    fn every_ship_and_tower_keeps_two() {
        let all = hands();
        for ship in airship::ships() {
            let crew = all.iter().filter(|hand| hand.post == Post::Ship(ship));
            assert_eq!(crew.count(), 2, "{ship:?} is not crewed by two");
        }
        for dock in 0..airship::docks().len() {
            let keepers = all.iter().filter(|hand| hand.post == Post::Tower(dock));
            assert_eq!(keepers.count(), 2, "dock {dock} is not kept by two");
        }
    }

    #[test]
    fn a_ships_hands_stand_on_its_planks_wherever_it_flies() {
        let (low, high) = airship::HATCH;
        for station in STATIONS {
            assert!(
                airship::DECK_SHAPE.holds(station),
                "{station} is off the deck"
            );
            let in_hatch = station.cmpge(low).all() && station.cmple(high).all();
            assert!(!in_hatch, "{station} is down the hatch");
        }
        let hand = hands()
            .into_iter()
            .find(|hand| matches!(hand.post, Post::Ship(_)))
            .expect("some ship flies");
        let Post::Ship(ship) = hand.post else {
            unreachable!()
        };
        for days in [0.0, 0.1, 0.37, 1.5] {
            let now = WorldTime::from_days(days);
            let goal = hand.goal(now);
            assert_eq!(goal.storey, Storey::ABOARD);
            assert!(
                airship::deck(ship, now).holds(goal.at),
                "fell off at {days}"
            );
        }
    }

    #[test]
    fn a_towers_hands_stand_on_its_deck_and_out_of_the_way() {
        let now = WorldTime::from_days(0.5);
        for hand in hands()
            .iter()
            .filter(|hand| matches!(hand.post, Post::Tower(_)))
        {
            let goal = hand.goal(now);
            let stood = structures::step_on(goal.at, goal.at, Storey::DECK, 4.0, now);
            assert_eq!(stood, (goal.at, Storey::DECK), "{hand:?} has no footing");
        }
    }

    #[test]
    fn a_hand_says_where_its_ship_goes_and_a_keeper_what_comes_in() {
        let now = WorldTime::from_days(0.3);
        let all = hands();
        let aboard = all
            .iter()
            .find(|hand| matches!(hand.post, Post::Ship(_)))
            .expect("some ship flies");
        let keeper = all
            .iter()
            .find(|hand| matches!(hand.post, Post::Tower(_)))
            .expect("some tower stands");
        let said = |hand: &Hand| -> Vec<&'static str> {
            hand.words(now)
                .into_iter()
                .map(|(blank, _)| blank)
                .collect()
        };
        assert_eq!(said(aboard), ["route", "bound_for", "due"]);
        assert_eq!(said(keeper), ["place", "next_route", "due"]);
        assert_eq!(aboard.graph(), None);
        assert_eq!(keeper.graph(), Some(KEEPER));
    }

    #[test]
    fn a_wait_is_said_in_words() {
        let hour = crate::clock::DAY_SECONDS / 24.0;
        assert_eq!(due(hour * 0.1), "any minute now");
        assert_eq!(due(hour * 0.5), "within the hour");
        assert_eq!(due(hour * 1.2), "in about two hours");
        assert_eq!(due(hour * 4.6), "in about five hours");
        assert_eq!(due(hour * 30.0), "in over half a day");
    }

    #[test]
    fn the_hands_are_the_same_every_time() {
        assert_eq!(hands(), hands());
    }
}
