//! What gathering pays, by item key: ProfessionDB's outputs keyed once, and
//! everything it does not price.
//!
//! Here so the server can be the one that pays.
#![allow(
    clippy::disallowed_types,
    reason = "read by systems on the frame, never from a worker, so nothing races the frame for one"
)]

use std::collections::HashMap;
use std::sync::LazyLock;

use bevy_math::{IVec2, Vec2};
use kbve_proto::kbve::profession::v1::ProfessionRegistry;
use kbve_registry::{ItemKey, item};
use prost::Message;

use crate::noise::{field, hash, unit};
use crate::props::stage_of;

/// An item, by its key, and how many.
pub type Item = (ItemKey, u16);

/// How much wood a tree is, by its age.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Bulk {
    /// Branches only.
    Sapling,
    /// Some of everything.
    Young,
    /// The whole of it.
    Old,
}

/// Under this maturity a tree is a sapling.
pub const SAPLING: f32 = 0.28;
/// From this maturity a tree is old.
pub const GROWN: f32 = 0.68;

/// How much wood the tree drawn as `drawing` is.
pub fn bulk(drawing: u32) -> Bulk {
    match stage_of(drawing).maturity() {
        age if age < SAPLING => Bulk::Sapling,
        age if age < GROWN => Bulk::Young,
        _ => Bulk::Old,
    }
}

/// The mapdb ref of the resource node a tree drawn as `drawing` is, which is
/// how ProfessionDB says what felling it is.
pub fn tree_node(drawing: u32) -> &'static str {
    match (
        bulk(drawing),
        crate::props::upright(crate::props::shape_of(drawing)),
    ) {
        (Bulk::Sapling, _) => "sapling",
        (_, false) => "oak-tree",
        (_, true) => "elm-tree",
    }
}

/// A sapling gives no logs on purpose, so tree age is worth reading before
/// swinging.
pub const fn wood(bulk: Bulk) -> [Item; 3] {
    match bulk {
        Bulk::Sapling => [(item::LOG, 0), (item::BARK, 0), (item::BRANCHES, 2)],
        Bulk::Young => [(item::LOG, 2), (item::BARK, 1), (item::BRANCHES, 3)],
        Bulk::Old => [(item::LOG, 5), (item::BARK, 3), (item::BRANCHES, 4)],
    }
}

/// Scaled off the creature's hp rather than a second size table that would
/// drift. A hummingbird gives no meat but always a feather.
pub fn fowl(hp: i32) -> [Item; 2] {
    let bulk = hp.max(0) as u16;
    [
        (item::MEAT, bulk.saturating_sub(2).div_ceil(2)),
        (item::FEATHER, bulk.div_ceil(2)),
    ]
}

/// Divisor on a turtle's hp: a quarter of it is meat.
pub const MEAT_SHARE: u16 = 4;

/// Never nothing: a fight that pays nothing teaches the player to walk past.
/// The one creature the world grows with a skin worth taking.
pub fn shell(hp: i32) -> [Item; 2] {
    let bulk = hp.max(0) as u16;
    [(item::MEAT, (bulk / MEAT_SHARE).max(1)), (item::HIDE, 1)]
}

/// Compost from every turned run.
pub const COMPOST_PER_RUN: u16 = 1;
/// The most grubs one run gives.
pub const MOST_GRUBS: u16 = 3;

/// Rolled off the position rather than a generator, so both ends agree and a
/// player cannot re-roll one hole.
pub fn grave(at: Vec2) -> [Item; 2] {
    let roll = hash(at.floor().as_ivec2() + IVec2::new(4409, 1187));
    // Four holes in five have grubs. The count uses the rest of the roll so
    // the two questions stay independent.
    let grubs = match roll.is_multiple_of(5) {
        true => 0,
        false => 1 + (roll / 5) % MOST_GRUBS as u32,
    };
    [
        (item::COMPOST, COMPOST_PER_RUN),
        (item::GRUBS, grubs as u16),
    ]
}

/// Every flower, in the order the game draws them.
pub const FLOWERS: [ItemKey; 5] = [
    item::DAISY,
    item::BUTTERCUP,
    item::FIELD_POPPY,
    item::CORNFLOWER,
    item::RED_CLOVER,
];

/// How many of a flower picking one gives.
pub const PICKED: u16 = 1;

/// What picking the apple tree in `cell` gives: three to five apples, the
/// same each season.
pub fn apples(cell: IVec2) -> [Item; 1] {
    let roll = hash(cell + IVec2::new(-3301, 8123));
    [(item::APPLE, 3 + (roll % 3) as u16)]
}

/// Tiles per cell of the species field, its stretch, and per-tile stray. The
/// stretch counters the field clustering at its middle, which would starve the
/// outer bands.
const SPECIES_SCALE: f32 = 70.0;
const SPECIES_SPREAD: f32 = 3.0;
const SPECIES_STRAY: f32 = 0.10;
const SPECIES_OFFSET: Vec2 = Vec2::new(82.4, -918.6);

/// Which of [`FLOWERS`] grows on `tile`, where one grows at all.
pub fn flower_species_at(tile: IVec2) -> usize {
    let drift = field(tile.as_vec2() / SPECIES_SCALE + SPECIES_OFFSET);
    let stray = (unit(hash(tile)) - 0.5) * SPECIES_STRAY;
    let spread = (drift - 0.5) * SPECIES_SPREAD + 0.5 + stray;
    let band = spread.clamp(0.0, 1.0) * FLOWERS.len() as f32;
    // `clamp` can land exactly on the top, one past the last kind.
    (band as usize).min(FLOWERS.len() - 1)
}

/// What picking the flower on `tile` gives.
pub fn flower(tile: IVec2) -> [Item; 1] {
    [(FLOWERS[flower_species_at(tile)], PICKED)]
}

/// One output of a ProfessionDB action.
struct Output {
    key: ItemKey,
    count: u16,
    chance: Option<f32>,
}

/// Every action's outputs by its ref, keyed once so a gathering never looks
/// an item up by name.
static ACTIONS: LazyLock<HashMap<String, Vec<Output>>> = LazyLock::new(|| {
    ProfessionRegistry::decode(kbve_registry::PROFESSIONDB)
        .expect("the baked professiondb decodes")
        .professions
        .into_iter()
        .flat_map(|profession| profession.actions)
        .map(|action| {
            let outputs = action
                .outputs
                .iter()
                .map(|output| Output {
                    key: crate::items::key_of(&output.item_ref).unwrap_or_else(|| {
                        panic!(
                            "{} pays {}, which docs/itemdb has no row for",
                            action.r#ref, output.item_ref
                        )
                    }),
                    count: output.quantity.min(u32::from(u16::MAX)) as u16,
                    chance: output.chance,
                })
                .collect();
            (action.r#ref, outputs)
        })
        .collect()
});

/// Every row's `loot` in `docs/npcdb`, by its row.
static LOOT: LazyLock<HashMap<crate::sheet::NpcId, kbve_proto::kbve::npc::v1::LootTable>> =
    LazyLock::new(|| {
        kbve_proto::kbve::npc::v1::NpcRegistry::decode(kbve_registry::NPCDB)
            .expect("the baked creature registry decodes")
            .npcs
            .into_iter()
            .filter_map(|npc| Some((crate::sheet::NpcId::of(&npc.r#ref), npc.loot?)))
            .collect()
    });

/// What a body of `npc`'s row drops, rolled by [`kbve_registry::loot::roll`],
/// its coin as coins. An entry whose item `docs/itemdb` does not have is passed
/// over. `roll` is asked as [`action`] asks it.
pub fn loot(npc: crate::sheet::NpcId, roll: impl FnMut() -> f32) -> Vec<Item> {
    let Some(table) = LOOT.get(&npc) else {
        return Vec::new();
    };
    let drops = kbve_registry::loot::roll(table, roll);
    let mut dropped: Vec<Item> = drops
        .items
        .into_iter()
        .filter_map(|(item, count)| Some((crate::items::key_of(item)?, count as u16)))
        .collect();
    if drops.gold > 0 {
        dropped.push((item::COIN, drops.gold as u16));
    }
    dropped
}

/// What one go at the ProfessionDB action `action` pays. `roll` is asked once
/// for every output with a chance, in the table's order, as
/// `bevy_items::profession::NodeAction::roll` asks it.
pub fn action(action: &str, mut roll: impl FnMut() -> f32) -> Vec<Item> {
    ACTIONS.get(action).map_or_else(Vec::new, |outputs| {
        outputs
            .iter()
            .filter(|output| output.chance.is_none_or(|chance| roll() < chance))
            .map(|output| (output.key, output.count))
            .collect()
    })
}

/// `paid`, with one more of what it pays first as `roll` falls under
/// `chance`: a vein long since mastered still repays the climb. What came to
/// none stays none, or a sapling would grow a log.
pub fn spare(mut paid: Vec<Item>, chance: f32, mut roll: impl FnMut() -> f32) -> Vec<Item> {
    if roll() < chance
        && let Some((_, count)) = paid.first_mut().filter(|(_, count)| *count > 0)
    {
        *count += 1;
    }
    paid
}

/// What the ProfessionDB action `action` is certain to pay first, for a
/// readout that promises nothing left to chance.
pub fn sure(action: &str) -> Option<Item> {
    ACTIONS
        .get(action)?
        .iter()
        .find(|output| output.chance.is_none())
        .map(|output| (output.key, output.count))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A Mechamutt's scrap and battery are items of their own.
    #[test]
    fn a_mechamutt_drops_scrap_and_a_battery() {
        let dropped = loot(crate::sheet::NpcId::of("mechamutt"), || 0.0);
        for item in [item::SCRAP_METAL, item::SPARE_BATTERY] {
            assert!(
                dropped.iter().any(|(key, _)| *key == item),
                "{item:?} not dropped"
            );
        }
    }

    /// A row's loot pays as its rolls fall: the lowest keeps every entry it
    /// has the item for and the least coin, the highest none and the most.
    /// Rows with a certain or guaranteed drop keep one on any roll.
    #[test]
    fn a_row_drops_by_its_loot() {
        let coins = |dropped: &[Item]| {
            dropped
                .iter()
                .find(|(key, _)| *key == item::COIN)
                .map_or(0, |(_, count)| *count)
        };
        let rows: Vec<_> = LOOT
            .iter()
            .filter(|(_, table)| {
                table.gold_min.is_some_and(|least| least > 0)
                    && table.guaranteed_drops.unwrap_or(0) == 0
                    && table.entries.iter().all(|entry| entry.drop_rate < 1.0)
            })
            .collect();
        assert!(!rows.is_empty(), "a row with coin in its loot");
        for (npc, table) in rows {
            let lowest = loot(*npc, || 0.0);
            assert_eq!(
                i32::from(coins(&lowest)),
                table.gold_min.unwrap(),
                "{npc:?}"
            );
            let highest = loot(*npc, || 0.999);
            assert_eq!(
                highest.len(),
                1,
                "{npc:?}: an entry kept on the highest roll"
            );
            assert_eq!(
                i32::from(coins(&highest)),
                table.gold_max.unwrap(),
                "{npc:?}"
            );
            let kept = table
                .entries
                .iter()
                .filter(|entry| {
                    entry.drop_rate > 0.0 && crate::items::key_of(&entry.item_ref).is_some()
                })
                .count()
                .min(table.max_drops.map_or(usize::MAX, |most| most as usize));
            assert_eq!(lowest.len(), kept + 1, "{npc:?}");
        }
        assert!(loot(crate::sheet::NpcId::of("villager"), || 0.0).is_empty());
    }

    #[test]
    fn a_turned_run_always_pays_something_and_sometimes_pays_well() {
        let spots = 400;
        let runs: Vec<u16> = (0..spots)
            .map(|step| Vec2::new(step as f32 * 3.0, (step % 37) as f32 * 5.0))
            .map(|at| grave(at)[1].1)
            .collect();
        let empty = runs.iter().filter(|grubs| **grubs == 0).count();
        assert!(runs.iter().all(|grubs| *grubs <= MOST_GRUBS));
        assert!(empty > 0, "every run had grubs in it");
        assert!(empty < spots / 2, "{empty} of {spots} runs were bare");
        assert!(runs.iter().any(|grubs| *grubs > 1));
    }

    #[test]
    fn a_master_of_a_vein_finds_a_spare_ore_and_a_beginner_never_does() {
        let paid = || vec![(item::COPPER_ORE, 1), (item::EMERALD, 1)];
        assert_eq!(spare(paid(), 0.0, || 0.0)[0].1, 1);
        assert_eq!(spare(paid(), 0.4, || 0.39)[0].1, 2);
        assert_eq!(spare(paid(), 0.4, || 0.41)[0].1, 1);
        assert_eq!(spare(paid(), 0.4, || 0.0)[1].1, 1, "the gem doubled");
        assert!(spare(Vec::new(), 0.99, || 0.0).is_empty());
    }

    #[test]
    fn a_boulder_pays_a_stone_by_its_key() {
        assert_eq!(action("gather-stone", || 1.0), [(item::STONE, 1)]);
        assert_eq!(sure("gather-stone"), Some((item::STONE, 1)));
        assert!(action("no-such-action", || 0.0).is_empty());
    }

    #[test]
    fn a_shell_gives_a_hide_to_tan() {
        assert!(shell(8).contains(&(item::HIDE, 1)));
    }

    /// A flower sometimes turns up something to eat or brew under it.
    #[test]
    fn a_flower_can_turn_up_a_find() {
        assert_eq!(
            action("gather-daisy", || 0.0),
            [(item::DAISY, 1), (item::BERRY, 1)]
        );
        assert_eq!(action("gather-daisy", || 1.0), [(item::DAISY, 1)]);
    }

    #[test]
    fn a_tree_is_worth_more_wood_the_older_it_is() {
        let worth = |bulk| wood(bulk).iter().map(|(_, count)| count).sum::<u16>();
        assert!(worth(Bulk::Sapling) < worth(Bulk::Young));
        assert!(worth(Bulk::Young) < worth(Bulk::Old));
    }
}
