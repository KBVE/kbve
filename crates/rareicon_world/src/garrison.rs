//! Who a building quarters, by its row's `population_spawn`: the npcdb row
//! it raises, how many it holds and how many days each takes to raise. A
//! building quartering soldiers stands its town's watch, a fifth of them out
//! on it at once, so a town is watched as strongly as its barracks, keep and
//! castle hold men for.

use bevy_math::Vec2;
use kbve_proto::kbve::npc::v1::NpcRegistry;
use once_cell::race::OnceBox;
use prost::Message;

use crate::settlement::{RowId, SettlementRow, registry, settlements};
use crate::sheet::NpcId;
use crate::squad::SCOUTS;

/// One building row's quarters.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Garrison {
    /// The building row.
    pub building: RowId,
    /// The npcdb row it raises.
    pub npc: NpcId,
    /// How many it holds: its row's `storage_cap`.
    pub holds: u16,
    /// Days each takes to raise: its row's `cadence_turns`, a turn a day.
    pub days: u16,
    /// Whether they stand a town's watch: the row raised is a soldier by
    /// its `calling`.
    pub watch: bool,
}

/// Of those a building quarters, one in this many is out on the watch.
pub const ON_DUTY: u16 = 5;

/// How long a fallen scout's replacement takes to muster for each day its
/// garrison takes to raise one, in world-clock seconds: a barracks raising a
/// man in three days musters his replacement in four and a half minutes, so
/// a post stands empty for a while but never a whole day.
pub const MUSTER_A_DAY: f64 = 90.0;

/// Every building row's quarters, in row order.
pub fn garrisons() -> &'static [Garrison] {
    static ALL: OnceBox<Vec<Garrison>> = OnceBox::new();
    ALL.get_or_init(|| {
        let npcs =
            NpcRegistry::decode(kbve_registry::NPCDB).expect("the baked creature registry decodes");
        let soldier = |npc: NpcId| {
            npcs.npcs.iter().any(|row| {
                NpcId::of(&row.r#ref) == npc && row.calling.as_deref() == Some("soldier")
            })
        };
        Box::new(
            registry()
                .object_defs
                .iter()
                .filter_map(|def| {
                    def.layout.as_ref()?;
                    let spawn = def.population_spawn.as_ref()?;
                    let npc = NpcId::of(&spawn.spawn_entity_ref);
                    Some(Garrison {
                        building: RowId::of(&def.r#ref),
                        npc,
                        holds: u16::try_from(spawn.storage_cap).ok()?,
                        days: u16::try_from(spawn.cadence_turns.max(1)).ok()?,
                        watch: soldier(npc),
                    })
                })
                .collect(),
        )
    })
}

/// What building row `building` quarters, if anything.
pub fn of(building: RowId) -> Option<&'static Garrison> {
    garrisons()
        .iter()
        .find(|garrison| garrison.building == building)
}

/// The squads the watch of a place built of `buildings` keeps out: a fifth of
/// the soldiers its garrisons hold, five to a squad.
pub fn watch_of(buildings: impl IntoIterator<Item = RowId>) -> usize {
    let on = buildings
        .into_iter()
        .filter_map(of)
        .filter(|garrison| garrison.watch)
        .map(|garrison| usize::from(garrison.holds / ON_DUTY))
        .sum::<usize>();
    on / SCOUTS
}

/// The squads `settlement` keeps out, by its garrisons.
pub fn watch_in(settlement: &SettlementRow) -> usize {
    watch_of(settlement.lots.iter().map(|lot| lot.building))
}

/// How long the replacement for a scout fallen at `post` takes to muster, in
/// world-clock seconds: the nearest walled settlement's soonest garrison,
/// [`MUSTER_A_DAY`] for each day it takes to raise a man, or a day's
/// muster where no garrison is near.
pub fn replaced_after(post: Vec2) -> f64 {
    let tile = post / crate::chunk::TILE_SIZE as f32;
    let days = settlements()
        .iter()
        .filter_map(|settlement| {
            let soonest = settlement
                .lots
                .iter()
                .filter_map(|lot| of(lot.building))
                .filter(|garrison| garrison.watch)
                .map(|garrison| garrison.days)
                .min()?;
            let middle = settlement.origin.as_vec2() + settlement.extent.as_vec2() / 2.0;
            Some((middle.distance_squared(tile), soonest))
        })
        .min_by(|a, b| a.0.total_cmp(&b.0))
        .map_or(1, |(_, days)| days);
    MUSTER_A_DAY * f64::from(days)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A barracks and a keep quarter soldiers, who stand the watch a fifth
    /// at a time: two squads and three. A house quarters nobody.
    #[test]
    fn a_barracks_and_a_keep_hold_the_watch() {
        let watch = |slug: &str| watch_of([RowId::of(slug)]);
        assert_eq!(watch("barracks"), 2);
        assert_eq!(watch("keep"), 3);
        assert_eq!(watch("cottage"), 0);
        assert!(garrisons().iter().all(|garrison| garrison.holds > 0));
    }

    /// Every garrison raises a row the creature registry has.
    #[test]
    fn every_garrison_raises_a_known_row() {
        let npcs =
            NpcRegistry::decode(kbve_registry::NPCDB).expect("the baked creature registry decodes");
        for garrison in garrisons()
            .iter()
            .filter(|garrison| garrison.building != RowId::of("dock"))
        {
            assert!(
                npcs.npcs
                    .iter()
                    .any(|row| NpcId::of(&row.r#ref) == garrison.npc),
                "{garrison:?} raises no row"
            );
        }
    }

    /// A scout fallen in Rareford is replaced at its keep's pace, the
    /// quicker of its garrisons: two days' raising, three minutes' muster.
    #[test]
    fn a_fallen_scout_is_replaced_at_its_garrisons_pace() {
        let rareford = settlements()
            .iter()
            .find(|row| row.id == RowId::of("rareford"))
            .expect("Rareford");
        let middle = (rareford.origin.as_vec2() + rareford.extent.as_vec2() / 2.0)
            * crate::chunk::TILE_SIZE as f32;
        assert_eq!(replaced_after(middle), MUSTER_A_DAY * 2.0);
    }
}
