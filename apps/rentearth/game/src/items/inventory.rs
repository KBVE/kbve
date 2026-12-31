//! What a figure carries and wears: a bag of cells, each item taking a
//! block of them by its kind's footprint (`bevy_inventory::grid`), and an
//! item in each of its gear slots.
//!
//! What is worn is what is drawn: a figure's [`Equipment`] writes its
//! [`Wears`] whenever it changes, each item worn as its outfit's piece for
//! its slot. One already wearing an outfit when it is first seen has that
//! outfit's pieces as its equipment, so a figure dressed by `RENTEARTH_OUTFIT`
//! has the items it is seen in. The player's bag and gear are as they were
//! last kept (`storage::Saved`), when they were.
//!
//! The actions here ([`equip`], [`unequip`], [`stow`]) are what the bag's
//! screen (`inventory_ui`) does, and what a shop, a loot drop or a repair
//! bench will.

use std::collections::BTreeMap;

use bevy::prelude::*;
use bevy_inventory::grid::{Grid, ItemId};

use crate::actors::people::Player;
use crate::items::gear::{Slot, Wears};
use crate::items::kinds::{Item, ItemDefs};

pub struct InventoryPlugin;

impl Plugin for InventoryPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Update, (outfitted, packed, dressed).chain());
    }
}

/// Cells across and down in a bag.
pub const BAG: (u16, u16) = (10, 6);

/// What a figure carries.
#[derive(Component, Clone, Debug)]
pub struct Bag(pub Grid<Item>);

impl Default for Bag {
    fn default() -> Self {
        Self(Grid::new(BAG.0, BAG.1))
    }
}

/// What a figure wears, by slot.
#[derive(Component, Clone, Debug, Default, PartialEq)]
pub struct Equipment(pub BTreeMap<Slot, Item>);

/// What the player sets out with besides what it wears.
const STARTING: &[(&str, u32)] = &[
    ("aeris-drone-kit", 1),
    ("shield-emitter", 1),
    ("shield-emitter-mk2", 1),
    ("micro-cell", 1),
    ("shield-capacitor", 2),
    ("medkit", 3),
    ("bandage", 5),
    ("rations", 2),
    ("egg", 6),
    ("salmon", 2),
    ("raw-shrimp", 3),
    ("meat", 2),
    ("spare-battery", 4),
    ("scrap-metal", 12),
    ("iron-bar", 10),
    ("crystal-bar", 2),
    ("fusion-cell", 1),
    ("pickaxe", 1),
    ("crest-helmet", 1),
    ("grip-gloves", 1),
];

/// A figure first seen wearing an outfit has its pieces as items; the
/// player, what it wore when last kept, unless `RENTEARTH_OUTFIT` dresses it.
fn outfitted(
    mut commands: Commands,
    defs: Res<ItemDefs>,
    saved: Option<Res<crate::items::storage::Saved>>,
    figures: Query<(Entity, &Wears, Has<Player>), Without<Equipment>>,
) {
    let dressed = crate::base::dev::set("RENTEARTH_OUTFIT");
    for (figure, wears, player) in &figures {
        let kept = saved.as_ref().filter(|_| player && !dressed);
        let piece = |slot: Slot| {
            let outfit = wears.0.get(&slot)?;
            Some(Item::new(&defs.piece(outfit, slot)?.key))
        };
        let worn = match kept.and_then(|saved| saved.worn()) {
            // The player starts helmeted, so the visor is up: a kept head
            // piece the game cannot draw gives way to the outfit's.
            Some(Equipment(mut saved)) => {
                let drawn = |item: &Item| defs.get(&item.key).is_some_and(|d| d.outfit.is_some());
                if !saved.get(&Slot::Head).is_some_and(drawn)
                    && let Some(helmet) = piece(Slot::Head)
                {
                    saved.insert(Slot::Head, helmet);
                }
                saved
            }
            None => wears
                .0
                .keys()
                .filter_map(|&slot| Some((slot, piece(slot)?)))
                .collect(),
        };
        commands.entity(figure).insert(Equipment(worn));
    }
}

/// The player's bag as it was kept, or packed with what it sets out with.
fn packed(
    mut commands: Commands,
    defs: Res<ItemDefs>,
    saved: Option<Res<crate::items::storage::Saved>>,
    players: Query<Entity, (With<Player>, Without<Bag>)>,
) {
    for player in &players {
        if let Some(bag) = saved.as_ref().and_then(|saved| saved.bag(&defs)) {
            commands.entity(player).insert(bag);
            continue;
        }
        let mut bag = Bag::default();
        for (key, count) in STARTING {
            if defs.get(key).is_none() {
                warn!("inventory: no item {key}");
                continue;
            }
            // What does not stack goes in one by one.
            let stacks = defs.get(key).is_some_and(|def| def.max_stack > 1);
            let (each, times) = if stacks { (*count, 1) } else { (1, *count) };
            for _ in 0..times {
                if let Err(left) = stow(&mut bag, Item::many(key, each), &defs) {
                    warn!("inventory: no room for {}", left.key);
                }
            }
        }
        commands.entity(player).insert(bag);
    }
}

/// What is worn is drawn: each item worn as its outfit's piece for its slot.
fn dressed(defs: Res<ItemDefs>, mut figures: Query<(&Equipment, &mut Wears), Changed<Equipment>>) {
    for (equipment, mut wears) in &mut figures {
        let drawn = Wears(
            equipment
                .0
                .iter()
                .filter_map(|(slot, item)| Some((*slot, defs.get(&item.key)?.outfit.clone()?)))
                .collect(),
        );
        if *wears != drawn {
            *wears = drawn;
        }
    }
}

/// Puts an item in a bag: onto stacks of its kind first, the rest wherever
/// it first fits. What has no room is handed back.
pub fn stow(bag: &mut Bag, item: Item, defs: &ItemDefs) -> Result<(), Item> {
    stow_in(&mut bag.0, item, defs)
}

/// [`stow`] into any grid of cells: a bag's, or a store's.
pub fn stow_in(grid: &mut Grid<Item>, mut item: Item, defs: &ItemDefs) -> Result<(), Item> {
    let def = defs.get(&item.key);
    let stacks: Vec<ItemId> = grid.iter().map(|(id, _)| id).collect();
    for id in stacks {
        let Some(stack) = grid.get_mut(id) else {
            continue;
        };
        let moved = stack.room_for(&item, def);
        if moved > 0 {
            stack.count += moved;
            item.count -= moved;
            if item.count == 0 {
                return Ok(());
            }
        }
    }
    let footprint = defs.footprint(&item);
    grid.insert(item, footprint)
        .map(|_| ())
        .map_err(|(_, item)| item)
}

/// Why an item could not be put on or taken off.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refused {
    /// It is not worn there, or not worn at all.
    NotThere,
    /// The bag has no room for what comes off.
    NoRoom,
}

/// Puts on an item from the bag, in its slot; what was worn there goes into
/// the bag, where the new one came from if nowhere else.
pub fn equip(
    bag: &mut Bag,
    equipment: &mut Equipment,
    id: ItemId,
    defs: &ItemDefs,
) -> Result<Slot, Refused> {
    let slot = bag
        .0
        .get(id)
        .and_then(|p| defs.get(&p.item.key)?.slot)
        .ok_or(Refused::NotThere)?;
    let (item, footprint) = bag.0.take(id).ok_or(Refused::NotThere)?;
    if let Some(off) = equipment.0.remove(&slot)
        && let Err(off) = stow(bag, off, defs)
    {
        // No room for what comes off: all as it was.
        equipment.0.insert(slot, off);
        bag.0
            .insert(item, footprint)
            .expect("the cells it came from are free");
        return Err(Refused::NoRoom);
    }
    equipment.0.insert(slot, item);
    Ok(slot)
}

/// Takes off what is worn in a slot, into the bag.
pub fn unequip(
    bag: &mut Bag,
    equipment: &mut Equipment,
    slot: Slot,
    defs: &ItemDefs,
) -> Result<(), Refused> {
    let item = equipment.0.remove(&slot).ok_or(Refused::NotThere)?;
    stow(bag, item, defs).map_err(|item| {
        equipment.0.insert(slot, item);
        Refused::NoRoom
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_worn_piece_swaps_with_the_one_in_the_bag() {
        let defs = ItemDefs::read();
        let mut bag = Bag::default();
        let mut equipment = Equipment::default();
        equipment.0.insert(Slot::Head, Item::new("soldier-helmet"));
        stow(&mut bag, Item::new("crest-helmet"), &defs).unwrap();
        let crest = bag.0.find(|i| i.key == "crest-helmet").unwrap();
        assert_eq!(
            equip(&mut bag, &mut equipment, crest, &defs),
            Ok(Slot::Head)
        );
        assert_eq!(equipment.0[&Slot::Head].key, "crest-helmet");
        assert!(bag.0.find(|i| i.key == "soldier-helmet").is_some());
        assert!(bag.0.sound());
    }

    #[test]
    fn nothing_comes_off_into_a_full_bag() {
        let defs = ItemDefs::read();
        let mut bag = Bag(Grid::new(1, 1));
        stow(&mut bag, Item::new("bandage"), &defs).unwrap();
        let mut equipment = Equipment::default();
        equipment.0.insert(Slot::Feet, Item::new("soldier-boots"));
        assert_eq!(
            unequip(&mut bag, &mut equipment, Slot::Feet, &defs),
            Err(Refused::NoRoom)
        );
        assert!(equipment.0.contains_key(&Slot::Feet));
    }

    #[test]
    fn what_is_worn_is_what_is_drawn() {
        let defs = ItemDefs::read();
        let mut app = App::new();
        app.insert_resource(defs)
            .add_systems(Update, (outfitted, dressed).chain());
        let figure = app.world_mut().spawn(Wears::outfit("soldier_v1")).id();
        app.update();
        let equipment = app.world().get::<Equipment>(figure).unwrap();
        assert_eq!(equipment.0.len(), Slot::ALL.len());
        app.world_mut()
            .get_mut::<Equipment>(figure)
            .unwrap()
            .0
            .remove(&Slot::Head);
        app.update();
        let wears = app.world().get::<Wears>(figure).unwrap();
        assert!(!wears.0.contains_key(&Slot::Head));
        assert_eq!(wears.0.len(), Slot::ALL.len() - 1);
    }

    #[test]
    fn the_starting_kit_fits_the_bag() {
        let defs = ItemDefs::read();
        let mut bag = Bag::default();
        for (key, count) in STARTING {
            assert!(defs.get(key).is_some(), "{key} is in the itemdb");
            stow(&mut bag, Item::many(key, *count), &defs).unwrap();
        }
    }
}
