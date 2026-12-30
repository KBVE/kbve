//! Houses a town keeps standing empty for a player to buy, and what each
//! costs: the title deed's rate for every tile of its floor, and a farm's
//! fields for what they bring in.

use bevy_math::Vec2;

use crate::TILE_SIZE;
use crate::items::{self, item};
use crate::structures::House;

/// How far from a house's front step it is bought, in world pixels.
pub const BOUGHT_WITHIN: f32 = 2.5 * TILE_SIZE as f32;

/// The house numbered `id`.
pub fn house(id: u16) -> Option<House> {
    crate::structures::houses().find(|house| house.id == id)
}

/// The middle of the tile outside `house`'s front door, in the world: where
/// it is offered for sale from.
pub fn front_step(house: &House) -> Vec2 {
    let step = house
        .plan
        .entrance()
        .map_or(house.plan.door(), |door| door.tile + door.side.out());
    ((house.corner + step).as_vec2() + Vec2::splat(0.5)) * TILE_SIZE as f32
}

/// What `house` is called and what it costs, as a buyer is told it.
pub fn offered(house: &House) -> String {
    let price = crate::money::said(u64::from(price(house)));
    match crate::farming::farms(house) {
        true => format!("{} and its fields for sale, {price}", named(house)),
        false => format!("{} for sale, {price}", named(house)),
    }
}

/// What `house` is called and what it sells back for, as its holder is told
/// it.
pub fn held(house: &House) -> String {
    let back = crate::money::said(u64::from(sale_price(house)));
    format!("Your {}, sells for {back}", named(house).to_lowercase())
}

fn named(house: &House) -> &'static str {
    crate::settlement::standing()
        .find(|standing| standing.house == house.id)
        .map_or("House", |standing| standing.building.name.as_str())
}

/// What `house` costs, in copper: the title deed's rate for every tile of
/// floor on every storey, and a farm's fields what they bring in.
pub fn price(house: &House) -> u32 {
    items::price(item::TITLE_DEED) * floor(house) + land(house, items::price)
}

/// What the town gives back for `house` sold to it again: the title deed's
/// rate for a tile sold, for every tile, and a farm's fields at what their
/// harvest sells for.
pub fn sale_price(house: &House) -> u32 {
    items::offer(item::TITLE_DEED) * floor(house) + land(house, items::offer)
}

/// Harvests a farm's fields are priced at.
pub const HARVESTS_PAID_FOR: u32 = 3;

/// What `house`'s fields are worth, a farm's: [`HARVESTS_PAID_FOR`] of
/// what a tile of the crops its farmer grows yields, at `rate`, for every
/// tile. Nought for a house that is no farm.
fn land(house: &House, rate: fn(items::ItemKey) -> u32) -> u32 {
    let crops = crate::farming::crops_of(house);
    if crops.is_empty() {
        return 0;
    }
    let tiles: u32 = crate::farming::fields_of(house)
        .iter()
        .map(|field| field.tiles().count() as u32)
        .sum();
    let a_tile: u32 = crops
        .iter()
        .map(|crop| u32::from(crop.per_tile) * rate(crop.yields))
        .sum::<u32>()
        / crops.len() as u32;
    tiles * a_tile * HARVESTS_PAID_FOR
}

/// Tiles of floor on every storey, at least one.
fn floor(house: &House) -> u32 {
    let floor: i32 = house
        .plan
        .rooms
        .iter()
        .map(|room| room.size.x * room.size.y)
        .sum();
    floor.max(1) as u32
}

/// Every house standing empty for sale.
pub fn for_sale() -> impl Iterator<Item = House> {
    crate::structures::houses().filter(House::for_sale)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A farm is priced for its fields as well as its floor, at what their
    /// harvests sell for; a house that is no farm, for its floor alone.
    #[test]
    fn a_farm_is_priced_for_what_its_fields_bring_in() {
        let lot = |id: &str| {
            let standing = crate::settlement::standing()
                .find(|standing| {
                    standing.settlement.slug == "long-field-village" && standing.lot.id == id
                })
                .expect("a Long Field lot");
            house(standing.house).expect("a standing house")
        };
        let (farm, inn) = (lot("farmhouse"), lot("inn"));
        let floored = |house: &House| items::price(item::TITLE_DEED) * floor(house);
        assert_eq!(price(&inn), floored(&inn));
        let crops = crate::farming::crops_of(&farm);
        assert!(crops.iter().any(|crop| crop.plant == item::WHEAT));
        let a_tile = crops
            .iter()
            .map(|crop| u32::from(crop.per_tile) * items::price(crop.yields))
            .sum::<u32>()
            / crops.len() as u32;
        let field: u32 = crate::farming::fields_of(&farm)
            .iter()
            .map(|field| field.tiles().count() as u32)
            .sum();
        assert!(field > 0);
        assert_eq!(
            price(&farm) - floored(&farm),
            field * a_tile * HARVESTS_PAID_FOR
        );
        assert!(sale_price(&farm) < price(&farm));
        assert!(offered(&farm).contains("and its fields"));
        if farm.for_sale() {
            let people = crate::villagers::villagers();
            let farmer = people
                .iter()
                .find(|villager| villager.works_in == Some(farm.id))
                .expect("a farm for sale keeps its farmer");
            assert_ne!(farmer.lives_in, farm.id, "its farmer sleeps in it");
        }
    }

    /// The rows keep some houses for sale, at a price a few fights' takings
    /// buy: a home empty of villagers, or a trade's house that keeps its
    /// worker, lodged elsewhere, and nobody sleeping in it.
    #[test]
    fn a_house_for_sale_is_an_empty_home_at_a_fair_price() {
        let sale: Vec<House> = for_sale().collect();
        assert!(!sale.is_empty(), "no house is for sale");
        let people = crate::villagers::villagers();
        for house in &sale {
            let standing = crate::settlement::standing()
                .find(|standing| standing.house == house.id)
                .expect("its lot");
            assert!(!house.sleeps_a_household());
            assert!(
                people.iter().all(|villager| villager.lives_in != house.id),
                "somebody lives in house {}",
                house.id
            );
            assert!(
                people
                    .iter()
                    .filter(|villager| villager.works_in == Some(house.id))
                    .all(|villager| villager.station.is_some()),
                "somebody in {} with no work there",
                standing.building.slug
            );
            assert!(
                (1_000..=500_000).contains(&price(house)),
                "{}",
                price(house)
            );
            assert!((1..price(house)).contains(&sale_price(house)));
            let step = front_step(house);
            assert!(
                crate::structures::house_at(step).is_none_or(|there| there.id != house.id),
                "house {}'s front step is inside it",
                house.id
            );
        }
    }
}
