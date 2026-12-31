//! An item picked up from a grid or slot, carried across, and put down or back.

use crate::craft::drone::{self, Fitting};
use crate::items::gear::Slot;
use crate::items::inventory::{Bag, Equipment, stow, stow_in};
use crate::items::kinds::{Item, ItemDefs};
use bevy_inventory::grid::{Dropped, Grid};
use kbve_proto::kbve::vehicle::v1::{Fitted, fitted::At};

use super::*;

/// Whether the drone's case is in the bag, and its fitting with it.
pub(super) fn cased(bag: &Bag) -> bool {
    bag.0
        .iter()
        .any(|(_, placed)| placed.item.key == drone::ITEM)
}

/// A click on the drone's fitting: the part in hand put on there, or with
/// an empty hand the part there taken off; what is in the hand after.
pub(super) fn refit(
    hand: Option<HeldItem>,
    spot: At,
    fitting: &mut Fitting,
    said: &mut Said,
    defs: &ItemDefs,
) -> Option<HeldItem> {
    let done = match hand {
        Some(hand) if hand.item.count > 1 => return Some(hand),
        Some(hand) => {
            let part = Fitted {
                item: hand.item.key.clone(),
                turned: hand.turned && matches!(spot, At::Cell(_)),
                at: Some(spot),
                wear: 0.0,
            };
            match fitting.fit(part) {
                Ok(()) => Ok(None),
                Err(why) => Err((why, Some(hand))),
            }
        }
        None => match fitting.holds(&spot).map(|part| fitting.take(part)) {
            Some(Ok(key)) => {
                let item = Item::new(&key);
                Ok(Some(HeldItem {
                    footprint: defs.footprint(&item),
                    item,
                    turned: false,
                    from: From::Bag(0, 0, false),
                }))
            }
            Some(Err(why)) => Err((why, None)),
            None => Ok(None),
        },
    };
    match done {
        Ok(hand) => {
            said.why = None;
            hand
        }
        Err((why, hand)) => {
            said.why = Some(why.to_string());
            hand
        }
    }
}

pub(super) fn pick_up(
    cell: Option<Vec2>,
    slot: Option<Slot>,
    bag: &mut Bag,
    equipment: &mut Equipment,
    defs: &ItemDefs,
) -> Option<HeldItem> {
    if let Some(cell) = cell {
        return lift(cell, &mut bag.0, From::Bag);
    }
    let slot = slot?;
    let item = equipment.0.remove(&slot)?;
    Some(HeldItem {
        footprint: defs.footprint(&item),
        item,
        turned: false,
        from: From::Slot(slot),
    })
}

/// What lies on `cell` of a grid taken into the hand.
pub(super) fn lift(
    cell: Vec2,
    grid: &mut Grid<Item>,
    from: fn(u16, u16, bool) -> From,
) -> Option<HeldItem> {
    let id = grid.at(cell.x as u16, cell.y as u16)?;
    let placed = grid.get(id)?;
    let (x, y, turned) = (placed.x, placed.y, placed.turned);
    let (item, footprint) = grid.take(id)?;
    Some(HeldItem {
        item,
        footprint,
        turned,
        from: from(x, y, turned),
    })
}

/// What lies on `cell` of one grid moved into another, as much of it as
/// fits; the rest stays where it was.
pub(super) fn across(from: &mut Grid<Item>, cell: Vec2, to: &mut Grid<Item>, defs: &ItemDefs) {
    let Some(id) = from.at(cell.x as u16, cell.y as u16) else {
        return;
    };
    let Some(placed) = from.get(id) else {
        return;
    };
    let (x, y, turned) = (placed.x, placed.y, placed.turned);
    let Some((item, footprint)) = from.take(id) else {
        return;
    };
    if let Err(left) = stow_in(to, item, defs) {
        from.place(left, footprint, x, y, turned)
            .expect("the cells it came from are free");
    }
}

/// The held item put down where the pointer is; what is in the hand after.
pub(super) fn put_down(
    hand: HeldItem,
    cell: Option<Vec2>,
    slot: Option<Slot>,
    bag: &mut Bag,
    equipment: &mut Equipment,
    defs: &ItemDefs,
) -> Option<HeldItem> {
    if let Some(slot) = slot {
        if defs.get(&hand.item.key).and_then(|d| d.slot) != Some(slot) {
            return Some(hand);
        }
        let off = equipment.0.insert(slot, hand.item);
        return off.map(|item| HeldItem {
            footprint: defs.footprint(&item),
            item,
            turned: false,
            from: From::Slot(slot),
        });
    }
    lay(hand, cell?, &mut bag.0, defs, From::Bag)
}

/// The held item put down on `cell` of a grid; what is in the hand after.
pub(super) fn lay(
    mut hand: HeldItem,
    cell: Vec2,
    grid: &mut Grid<Item>,
    defs: &ItemDefs,
    from: fn(u16, u16, bool) -> From,
) -> Option<HeldItem> {
    // Onto a stack of its kind: as many as it takes.
    if let Some(id) = grid.at(cell.x as u16, cell.y as u16)
        && let Some(stack) = grid.get_mut(id)
    {
        let moved = stack.room_for(&hand.item, defs.get(&hand.item.key));
        if moved > 0 {
            stack.count += moved;
            hand.item.count -= moved;
            return (hand.item.count > 0).then_some(hand);
        }
    }
    let within = (grid.width(), grid.height());
    let (x, y) = drop_cell(cell, hand.footprint.size(hand.turned), within);
    match grid.drop_at(hand.item, hand.footprint, x, y, hand.turned) {
        Ok(Dropped::Placed(_)) => None,
        Ok(Dropped::Swapped(_, item, footprint)) => Some(HeldItem {
            item,
            footprint,
            turned: false,
            from: from(x, y, false),
        }),
        Err((_, item)) => Some(HeldItem { item, ..hand }),
    }
}

/// The held item back where it came from, or anywhere it fits.
pub(super) fn put_back(
    hand: HeldItem,
    bag: &mut Bag,
    equipment: &mut Equipment,
    stash: Option<&mut Grid<Item>>,
    defs: &ItemDefs,
) -> Result<(), HeldItem> {
    let item = match hand.from {
        From::Slot(slot) if !equipment.0.contains_key(&slot) => {
            equipment.0.insert(slot, hand.item);
            return Ok(());
        }
        From::Bag(x, y, turned) => match bag.0.place(hand.item, hand.footprint, x, y, turned) {
            Ok(_) => return Ok(()),
            Err((_, item)) => item,
        },
        From::Stash(x, y, turned) => match stash {
            Some(grid) => match grid.place(hand.item, hand.footprint, x, y, turned) {
                Ok(_) => return Ok(()),
                Err((_, item)) => item,
            },
            None => hand.item,
        },
        From::Slot(_) => hand.item,
    };
    stow(bag, item, defs).map_err(|item| HeldItem { item, ..hand })
}
