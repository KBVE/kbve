//! Towns a faction sells rather than fights for: those whose row names a lot
//! their charter is sold at, what a charter costs -- the town charter row's
//! rate for every house standing in the town -- and where.

use bevy_math::Vec2;

use crate::estate::Town;
use crate::items::{self, item};
use crate::settlement::{RowId, SettlementRow, settlements, standing};
use crate::structures::House;

/// Every town for sale: held by a faction to sell it, with a lot named to
/// sell it at.
pub fn for_sale() -> impl Iterator<Item = Town> {
    settlements()
        .iter()
        .filter(|row| row.held_by.is_some() && row.sold_at.is_some())
        .map(|row| Town::Row(row.id))
}

/// Whether `town` is for sale.
pub fn sold(town: Town) -> bool {
    row(town).is_some_and(|row| row.held_by.is_some() && row.sold_at.is_some())
}

/// What `town`'s charter costs, in copper.
pub fn price(town: Town) -> u32 {
    items::price(item::TOWN_CHARTER) * houses(town)
}

/// What its faction gives back for `town`'s charter sold to it again.
pub fn sale_price(town: Town) -> u32 {
    items::offer(item::TOWN_CHARTER) * houses(town)
}

/// The middle of the tile outside the front door of the house `town`'s
/// charter is sold at, in the world.
pub fn front_step(town: Town) -> Option<Vec2> {
    let row = row(town)?;
    let at = row.sold_at.as_deref()?;
    standing()
        .find(|standing| standing.settlement.id == row.id && standing.lot.id == at)
        .map(|standing| {
            crate::homes::front_step(&House {
                id: standing.house,
                corner: standing.lot.corner,
                plan: standing.plan,
            })
        })
}

/// What `town`'s charter is offered as.
pub fn offered(town: Town) -> String {
    let price = crate::money::said(u64::from(price(town)));
    format!("{}'s charter, {price}", named(town))
}

/// What `town`'s charter is to its holder.
pub fn held(town: Town) -> String {
    let back = crate::money::said(u64::from(sale_price(town)));
    format!("Your {}, sells for {back}", named(town))
}

/// `town`'s name, or "A town" for a place no row names.
pub fn named(town: Town) -> &'static str {
    row(town).map_or("A town", |row| row.name.as_str())
}

fn row(town: Town) -> Option<&'static SettlementRow> {
    let Town::Row(id) = town else {
        return None;
    };
    settlements().iter().find(|row| row.id == id)
}

/// Houses standing in `town`, at least one.
fn houses(town: Town) -> u32 {
    let id: Option<RowId> = row(town).map(|row| row.id);
    let count = standing()
        .filter(|standing| Some(standing.settlement.id) == id)
        .count();
    count.max(1) as u32
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A town its row puts up for sale is sold at a front step outside its
    /// named lot, for more than any house in it and less back than it cost.
    #[test]
    fn a_town_for_sale_is_sold_at_its_named_lot() {
        let towns: Vec<Town> = for_sale().collect();
        assert!(!towns.is_empty(), "no town is for sale");
        for town in towns {
            assert!(sold(town));
            let step = front_step(town).expect("its lot's front step");
            assert!(
                crate::structures::house_at(step).is_none(),
                "the step is out of doors"
            );
            assert!(price(town) > 1000, "{}", price(town));
            assert!((1..price(town)).contains(&sale_price(town)));
        }
        assert!(!sold(Town::Row(RowId::of("rareford"))));
    }
}
