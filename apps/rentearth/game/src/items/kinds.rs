//! What each kind of item is: its name, the cells it takes in a bag, where
//! it is worn, how much wear it takes. Read once from `docs/itemdb` (baked
//! as `kbve_registry::ITEMDB`) and from the game's own rows for the gear
//! baked here (`assets/gear/items.json`, written as itemdb rows are, with the
//! outfit each is worn as).
//!
//! An [`Item`] is one thing a figure has: which kind, how many, how worn and
//! how far upgraded. Repairing takes wear off; an upgrade raises its tier.

use std::collections::HashMap;

use bevy::prelude::*;
use bevy_inventory::grid::Footprint;
use kbve_proto::kbve::common::v1::EquipSlot;
use serde::{Deserialize, Serialize};

use crate::actors::model::Firearm;
use crate::items::gear::Slot;

pub struct KindsPlugin;

impl Plugin for KindsPlugin {
    fn build(&self, app: &mut App) {
        app.insert_resource(ItemDefs::read());
    }
}

/// How rare a kind is: the colour it is drawn in.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Rarity {
    #[default]
    Common,
    Uncommon,
    Rare,
    Epic,
    Legendary,
}

impl Rarity {
    fn named(name: &str) -> Self {
        match name.to_ascii_lowercase().as_str() {
            "uncommon" => Rarity::Uncommon,
            "rare" => Rarity::Rare,
            "epic" => Rarity::Epic,
            "legendary" => Rarity::Legendary,
            _ => Rarity::Common,
        }
    }

    /// itemdb's `Rarity`: unspecified, common, uncommon, rare, epic,
    /// legendary.
    fn numbered(n: i32) -> Self {
        match n {
            2 => Rarity::Uncommon,
            3 => Rarity::Rare,
            4 => Rarity::Epic,
            5 | 6 => Rarity::Legendary,
            _ => Rarity::Common,
        }
    }

    pub fn colour(self) -> Color {
        match self {
            Rarity::Common => Color::srgb(0.55, 0.57, 0.6),
            Rarity::Uncommon => Color::srgb(0.35, 0.72, 0.38),
            Rarity::Rare => Color::srgb(0.32, 0.55, 0.95),
            Rarity::Epic => Color::srgb(0.7, 0.4, 0.92),
            Rarity::Legendary => Color::srgb(0.95, 0.62, 0.2),
        }
    }
}

/// A kind of item.
#[derive(Clone, Debug)]
pub struct ItemDef {
    pub key: String,
    pub name: String,
    pub description: String,
    pub footprint: Footprint,
    /// Where it is worn or held, if it is.
    pub slot: Option<Slot>,
    /// The outfit whose piece for its slot draws it, if one is baked.
    pub outfit: Option<String>,
    /// Of a weapon: how it is held.
    pub firearm: Firearm,
    /// Wear it takes before it is ruined, if it wears.
    pub life: Option<u32>,
    /// How many go in one cell's stack.
    pub max_stack: u32,
    pub rarity: Rarity,
    /// The cells it holds across and down, if it is a grid container.
    pub holds: Option<(u16, u16)>,
    /// What it may hold when first found: each kind, up to how many, and its
    /// chance.
    pub found_with: Vec<(String, u32, f32)>,
}

/// Every kind of item, by its ref.
#[derive(Resource, Default)]
pub struct ItemDefs(pub HashMap<String, ItemDef>);

/// A row of `assets/gear/items.json`.
#[derive(Deserialize)]
struct Row {
    #[serde(rename = "ref")]
    key: String,
    name: String,
    #[serde(default)]
    description: String,
    #[serde(default)]
    grid: Option<[u16; 2]>,
    #[serde(default)]
    slot: Option<String>,
    #[serde(default)]
    outfit: Option<String>,
    #[serde(default)]
    firearm: Option<String>,
    #[serde(default)]
    life: Option<u32>,
    #[serde(default)]
    max_stack: Option<u32>,
    #[serde(default)]
    rarity: Option<String>,
}

#[derive(Deserialize)]
struct Rows {
    items: Vec<Row>,
}

/// itemdb's equipment slot as the gear slot it is worn in.
fn slot_of(slot: i32) -> Option<Slot> {
    match EquipSlot::try_from(slot).ok()? {
        EquipSlot::Head => Some(Slot::Head),
        EquipSlot::Chest => Some(Slot::Torso),
        EquipSlot::Back => Some(Slot::Back),
        EquipSlot::Hands => Some(Slot::Hands),
        EquipSlot::Legs => Some(Slot::Legs),
        EquipSlot::Feet => Some(Slot::Feet),
        EquipSlot::MainHand | EquipSlot::TwoHand => Some(Slot::Weapon),
        _ => None,
    }
}

impl ItemDefs {
    /// itemdb's rows, then the game's own over them.
    pub fn read() -> Self {
        let mut defs = HashMap::new();
        for item in &crate::base::rows::items().items {
            let footprint = item.grid.as_ref().map_or(Footprint::cell(), |g| {
                let f = Footprint::new(
                    g.width.unwrap_or(1).clamp(1, 16) as u16,
                    g.height.unwrap_or(1).clamp(1, 16) as u16,
                );
                match g.no_rotate {
                    Some(true) => f.fixed(),
                    _ => f,
                }
            });
            let stacks = item.stackable.unwrap_or(false);
            defs.insert(
                item.r#ref.clone(),
                ItemDef {
                    key: item.r#ref.clone(),
                    name: item.name.clone(),
                    description: item.description.clone().unwrap_or_default(),
                    footprint,
                    slot: item.equipment.as_ref().and_then(|e| slot_of(e.slot)),
                    outfit: None,
                    firearm: Firearm::default(),
                    life: item
                        .wear
                        .as_ref()
                        .and_then(|w| w.life)
                        .map(|l| l.max(1) as u32),
                    max_stack: match stacks {
                        true => item.max_stack.unwrap_or(20).max(1) as u32,
                        false => 1,
                    },
                    rarity: Rarity::numbered(item.rarity),
                    holds: (item.container.as_ref())
                        .and_then(|c| c.storage_grid.as_ref())
                        .map(|g| {
                            let side = |n: Option<i32>| n.unwrap_or(1).clamp(1, 16) as u16;
                            (side(g.width), side(g.height))
                        }),
                    found_with: (item.container.iter())
                        .flat_map(|c| &c.found_with)
                        .map(|a| {
                            (
                                a.item_ref.clone(),
                                a.quantity.max(1),
                                a.chance.unwrap_or(1.0),
                            )
                        })
                        .collect(),
                },
            );
        }
        let path = crate::assets_dir().join("gear/items.json");
        match crate::base::kept::read::<Rows>(&path) {
            Some(rows) => {
                for row in rows.items {
                    let [w, h] = row.grid.unwrap_or([1, 1]);
                    defs.insert(
                        row.key.clone(),
                        ItemDef {
                            key: row.key,
                            name: row.name,
                            description: row.description,
                            footprint: Footprint::new(w, h),
                            slot: row.slot.as_deref().and_then(Slot::named),
                            outfit: row.outfit,
                            firearm: (row.firearm.as_deref())
                                .and_then(Firearm::named)
                                .unwrap_or_default(),
                            life: row.life,
                            max_stack: row.max_stack.unwrap_or(1).max(1),
                            rarity: Rarity::named(row.rarity.as_deref().unwrap_or("common")),
                            holds: None,
                            found_with: Vec::new(),
                        },
                    );
                }
            }
            None => warn!("items: {} not read", path.display()),
        }
        info!("items: {} kinds", defs.len());
        Self(defs)
    }

    pub fn get(&self, key: &str) -> Option<&ItemDef> {
        self.0.get(key)
    }

    /// The kind worn as an outfit's piece for a slot.
    pub fn piece(&self, outfit: &str, slot: Slot) -> Option<&ItemDef> {
        self.0
            .values()
            .find(|d| d.slot == Some(slot) && d.outfit.as_deref() == Some(outfit))
    }

    /// A kind's footprint; one cell for a kind not known.
    pub fn footprint(&self, item: &Item) -> Footprint {
        self.get(&item.key)
            .map_or(Footprint::cell(), |d| d.footprint)
    }
}

/// One thing a figure has.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Item {
    /// Its kind's ref.
    pub key: String,
    /// How many, in one stack.
    pub count: u32,
    /// Wear it has taken, out of its kind's life.
    pub wear: u32,
    /// How many times it has been upgraded.
    pub tier: u8,
    /// The npcdb ref of whose it is, kept through trade.
    #[serde(default)]
    pub of: Option<String>,
}

impl Item {
    pub fn new(key: &str) -> Self {
        Self {
            key: key.to_owned(),
            count: 1,
            wear: 0,
            tier: 0,
            of: None,
        }
    }

    pub fn many(key: &str, count: u32) -> Self {
        Self {
            count: count.max(1),
            ..Self::new(key)
        }
    }

    /// How sound it is, one new and nought ruined; one for a kind that does
    /// not wear.
    pub fn condition(&self, def: Option<&ItemDef>) -> f32 {
        match def.and_then(|d| d.life) {
            Some(life) => 1.0 - (self.wear.min(life) as f32 / life as f32),
            None => 1.0,
        }
    }

    /// Takes `amount` of wear off it.
    pub fn repair(&mut self, amount: u32) {
        self.wear = self.wear.saturating_sub(amount);
    }

    /// Whether `other` would go onto this stack, and how many of it would.
    pub fn room_for(&self, other: &Item, def: Option<&ItemDef>) -> u32 {
        let most = def.map_or(1, |d| d.max_stack);
        if other.key != self.key
            || most <= 1
            || self.wear != 0
            || other.wear != 0
            || other.of != self.of
        {
            return 0;
        }
        most.saturating_sub(self.count).min(other.count)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_itemdb_and_the_games_own_rows_are_read() {
        let defs = ItemDefs::read();
        let helmet = defs.get("crest-helmet").expect("an itemdb row");
        assert_eq!(helmet.slot, Some(Slot::Head));
        assert_eq!((helmet.footprint.width, helmet.footprint.height), (2, 2));
        let piece = defs
            .piece("soldier_v1", Slot::Weapon)
            .expect("the game's row");
        assert_eq!(piece.key, "soldier-sniper");
        assert_eq!(piece.firearm, Firearm::Rifle);
        let sidearm = defs.get("soldier-sidearm").expect("the game's row");
        assert_eq!(sidearm.firearm, Firearm::Pistol);
        assert_eq!(sidearm.slot, Some(Slot::Weapon));
        let manifest = crate::items::gear::manifest_path(
            "rentearth-technician",
            sidearm
                .outfit
                .as_deref()
                .expect("drawn as an outfit's piece"),
        );
        assert!(manifest.is_file(), "{}", manifest.display());
        for slot in Slot::ALL {
            assert!(defs.piece("soldier_v1", slot).is_some(), "{slot:?}");
        }
    }

    #[test]
    fn wear_and_repair() {
        let def = ItemDef {
            key: "x".into(),
            name: "X".into(),
            description: String::new(),
            footprint: Footprint::cell(),
            slot: None,
            outfit: None,
            firearm: Firearm::default(),
            life: Some(200),
            max_stack: 1,
            rarity: Rarity::Common,
            holds: None,
            found_with: Vec::new(),
        };
        let mut item = Item::new("x");
        item.wear = 50;
        assert_eq!(item.condition(Some(&def)), 0.75);
        item.repair(80);
        assert_eq!(item.wear, 0);
    }

    #[test]
    fn like_stacks_with_like_up_to_its_most() {
        let def = ItemDef {
            key: "medkit".into(),
            name: "Medkit".into(),
            description: String::new(),
            footprint: Footprint::cell(),
            slot: None,
            outfit: None,
            firearm: Firearm::default(),
            life: None,
            max_stack: 5,
            rarity: Rarity::Common,
            holds: None,
            found_with: Vec::new(),
        };
        let stack = Item::many("medkit", 4);
        assert_eq!(stack.room_for(&Item::many("medkit", 3), Some(&def)), 1);
        assert_eq!(stack.room_for(&Item::new("bandage"), Some(&def)), 0);
        let mine = Item {
            of: Some("npc-a".into()),
            ..Item::new("medkit")
        };
        let theirs = Item {
            of: Some("npc-b".into()),
            ..Item::new("medkit")
        };
        assert_eq!(mine.room_for(&theirs, Some(&def)), 0);
        assert_eq!(mine.room_for(&mine.clone(), Some(&def)), 1);
        assert_eq!(stack.room_for(&mine, Some(&def)), 0);
    }
}
