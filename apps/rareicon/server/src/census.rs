//! What stands in a world, listed in an order of its own, for the bench and
//! the tests to hold one world against another.

use bevy::prelude::*;
use mmorpg_net::dim2::{Position, Storey};
use rareicon_world::generated::Generated;
use rareicon_world::settlement::Building;

use crate::airdrop::{CarriedBy, Trooper, Warship};

/// A generated place's house: its region, its lot, its corner, its size and
/// its storeys.
pub type Raised = ((i32, i32), u16, (i32, i32), (i32, i32), u8);

/// Every generated place's houses standing, by region.
pub fn houses(world: &mut World) -> Vec<Raised> {
    let mut houses: Vec<Raised> = world
        .query::<(&Generated, &Building)>()
        .iter(world)
        .map(|(place, built)| {
            let (at, size) = (built.corner, built.size);
            (
                (place.region.x, place.region.y),
                built.house,
                (at.x, at.y),
                (size.x, size.y),
                built.storeys,
            )
        })
        .collect();
    houses.sort_unstable();
    houses
}

/// Every warship and every trooper, each with where it is and whose it is.
pub fn airborne(world: &mut World) -> Vec<String> {
    let mut all: Vec<String> = world
        .query::<&Warship>()
        .iter(world)
        .map(|ship| format!("{ship:?}"))
        .collect();
    let mut troopers = world.query::<(&Trooper, &CarriedBy, &Position, &Storey)>();
    for (trooper, carried_by, at, storey) in troopers.iter(world) {
        let town = world.get::<Warship>(carried_by.0).map(|ship| ship.town);
        all.push(format!("{:?} {town:?} {:?} {storey:?}", trooper.0, at.0));
    }
    all.sort_unstable();
    all
}
