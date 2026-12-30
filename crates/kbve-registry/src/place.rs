//! What the other tables owe the furniture rows. A piece two tiles long, a
//! bed, is written in a building's row once, at its first tile, and its
//! second is laid here from the item's `place.tail`, so whatever walks a
//! plan sees a whole bed and draws it a tile at a time. And an action's
//! facility is held to a furniture row, so a station that is misspelt fails
//! the bake rather than leaving the action doable nowhere.

use std::collections::HashMap;

use kbve_proto::kbve::item::v1::ItemRegistry;
use kbve_proto::kbve::map::v1::{LayoutFurnish, MapRegistry};
use kbve_proto::kbve::profession::v1::ProfessionRegistry;

use crate::Fault;
use crate::site::{flight, stands_in};

/// A tile out from the wall each turn backs onto: north, east, south, west.
const AWAY: [(i32, i32); 4] = [(0, -1), (-1, 0), (0, 1), (1, 0)];

/// Lays every two-tile piece's second tile in each building's furnishing,
/// refusing one that would land off the floor, on a stair or on another
/// piece.
pub fn lay_tails(items: &ItemRegistry, map: &mut MapRegistry) -> Result<(), Fault> {
    let tails: HashMap<&str, (&str, (i32, i32))> = items
        .items
        .iter()
        .filter_map(|item| item.place.as_ref())
        .flat_map(|place| {
            place
                .turned
                .iter()
                .zip(&place.tail)
                .zip(AWAY)
                .map(|((first, tail), away)| (first.as_str(), (tail.as_str(), away)))
        })
        .collect();
    for def in &mut map.object_defs {
        let name = def.r#ref.clone();
        let Some(layout) = def.layout.as_mut() else {
            continue;
        };
        let laid: Vec<LayoutFurnish> = layout
            .furnish
            .iter()
            .filter_map(|first| {
                let (tail, (dx, dy)) = tails.get(first.piece.as_str())?;
                Some(LayoutFurnish {
                    storey: first.storey,
                    piece: (*tail).to_string(),
                    x: first.x + dx,
                    y: first.y + dy,
                })
            })
            .collect();
        for tail in laid {
            let at = (tail.storey, tail.x, tail.y);
            let why = if !layout
                .rooms
                .iter()
                .any(|room| stands_in(room, at.0, at.1, at.2))
            {
                Some("stands on a tile no floor has")
            } else if layout.furnish.iter().any(|f| (f.storey, f.x, f.y) == at) {
                Some("stands on a tile another piece has")
            } else if layout
                .stairs
                .iter()
                .any(|stair| stair.from == at.0 && flight(stair).contains(&(at.1, at.2)))
            {
                Some("stands on a stair")
            } else {
                None
            };
            if let Some(why) = why {
                return Err(Fault::Malformed(
                    name,
                    format!(
                        "building_layout.furnish {} at ({}, {}) on storey {}",
                        tail.piece, at.1, at.2, at.0
                    ),
                    why.to_string(),
                ));
            }
            layout.furnish.push(tail);
        }
    }
    Ok(())
}

/// Refuses an action done at a facility no furniture row is: a misspelt
/// station would leave the action doable nowhere, with nothing to say why.
pub fn check_facilities(
    items: &ItemRegistry,
    professions: &ProfessionRegistry,
) -> Result<(), Fault> {
    let placed = |name: &str| {
        items
            .items
            .iter()
            .any(|item| item.r#ref == name && item.place.is_some())
    };
    for action in professions
        .professions
        .iter()
        .flat_map(|profession| &profession.actions)
    {
        if let Some(name) = action.facility_refs.iter().find(|name| !placed(name)) {
            return Err(Fault::Malformed(
                action.r#ref.clone(),
                "facility_refs".to_string(),
                format!("names {name}, which no furniture row is"),
            ));
        }
    }
    Ok(())
}
