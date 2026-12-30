//! A town's treasury: the copper it holds from the start of the world for
//! every house standing in it, which is the one place a town's money is
//! struck. Every till in the town draws its float from it, it takes a levy
//! from each household, pays a day's labour to those with no trade and rent
//! to whoever holds a house's deed, and takes and gives back what its houses
//! are bought and sold for. A charter's money is the faction's that sells it,
//! which starts with none.

use bevy_math::Vec2;

use crate::TILE_SIZE;
use crate::deed::Holding;
use crate::estate::Town;
use crate::items::{self, item};
use crate::settlement::{RowId, standing};

/// Whose money a holding is bought into and sold back out of.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Coffer {
    /// A town's treasury.
    Town(Town),
    /// A faction's own, apart from any town it holds.
    Faction(RowId),
}

/// Copper a town's treasury holds at the start of the world for every house
/// standing in it: the town charter row's `treasury-<n>`.
pub fn per_house() -> u64 {
    rate("treasury-")
}

/// Copper a day a town's treasury takes from each household that has it:
/// the town charter row's `levy-<n>`.
pub fn levy() -> u64 {
    rate("levy-")
}

/// Copper a day a town's treasury pays whoever holds the deed to a house in
/// it: the town charter row's `rent-<n>`.
pub fn rent() -> u64 {
    rate("rent-")
}

/// Copper of rent kept waiting for one holder, at most: the town charter
/// row's `rent-keeps-<n>`, and none without it.
pub fn rent_keeps() -> u64 {
    rate("rent-keeps-")
}

/// The town charter row's `<tag><n>`, or none.
pub(crate) fn rate(tag: &str) -> u64 {
    rate_on(item::TOWN_CHARTER, tag)
}

/// The row of `key`'s `<tag><n>`, or none.
pub(crate) fn rate_on(key: items::ItemKey, tag: &str) -> u64 {
    items::get(key)
        .tags
        .iter()
        .find_map(|held| held.strip_prefix(tag)?.parse().ok())
        .unwrap_or(0)
}

/// What `town`'s treasury holds at the start of the world: nothing for a
/// place a game laid out for itself, which no row counts the houses of.
pub fn seed(town: Town) -> u64 {
    let Town::Row(id) = town else {
        return 0;
    };
    let houses = standing()
        .filter(|standing| standing.settlement.id == id)
        .count() as u64;
    per_house() * houses
}

/// The town the house numbered `house` stands in.
pub fn town_of(house: u16) -> Option<Town> {
    standing()
        .find(|standing| standing.house == house)
        .map(|standing| Town::Row(standing.settlement.id))
}

/// The town whose house stands nearest `at`, in world pixels: a stall out on
/// a square, or a farm's fields past its houses.
pub fn town_near(at: Vec2) -> Option<Town> {
    let tile = TILE_SIZE as f32;
    standing()
        .map(|standing| {
            let middle =
                (standing.lot.corner.as_vec2() + standing.plan.size().as_vec2() / 2.0) * tile;
            (middle.distance_squared(at), standing.settlement.id)
        })
        .min_by(|a, b| a.0.total_cmp(&b.0))
        .map(|(_, id)| Town::Row(id))
}

/// Whose money `holding` is bought into: a house its town's, a charter the
/// faction's whose row sells it.
pub fn coffer_of(holding: Holding) -> Option<Coffer> {
    match holding {
        Holding::House(house) => town_of(house).map(Coffer::Town),
        Holding::Town(town) => crate::faction::held_by_its_row(town).map(Coffer::Faction),
        Holding::Cart(_) => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every town for sale's houses have a treasury of their own, seeded by
    /// the row for each of them, and the charter money goes to its faction.
    #[test]
    fn a_town_is_seeded_by_its_houses_and_its_charter_is_its_factions() {
        assert!(per_house() > 0 && levy() > 0);
        let house = crate::homes::for_sale().next().expect("a house for sale");
        let town = town_of(house.id).expect("its town");
        assert!(seed(town) >= per_house());
        assert_eq!(seed(Town::Region(bevy_math::IVec2::ZERO)), 0);
        assert_eq!(
            coffer_of(Holding::House(house.id)),
            Some(Coffer::Town(town))
        );
        let sold = crate::charters::for_sale().next().expect("a town for sale");
        assert!(matches!(
            coffer_of(Holding::Town(sold)),
            Some(Coffer::Faction(_))
        ));
        assert_eq!(town_near(crate::homes::front_step(&house)), Some(town));
    }
}
