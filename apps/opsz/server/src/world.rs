use bevy::prelude::*;
use simgrid::proto::{self, PlayerSlot, ServerEvent, Tile};
use simgrid::{KindRegistry, NpcDb, Outbound, SimConfig, SimSet, StairLink, Stairs, WalkableMap};

use crate::{bots, duel, horde, noise};

pub const ZOMBIE: &str = "zombie";
pub const SKELETON: &str = "skeleton";
pub const BOT: &str = "bot";
pub const WILD_BOT: &str = "wild-bot";
/// How far a blow is allowed to have gone. The game's own is `STRIKES` in `crowd.gd`, and the
/// rest is for what the two do not agree on, by the time a blow gets here, about where anyone is.
const REACH: f32 = 2.2;

pub fn registry() -> KindRegistry {
    let mut reg = KindRegistry::new();
    for npc in [ZOMBIE, BOT, WILD_BOT, SKELETON] {
        reg.register_npc(npc);
    }
    reg
}

pub fn config() -> SimConfig {
    SimConfig {
        player_attack: 7,
        melee_reach: Some(REACH),
        spawn: start(),
        ..SimConfig::default()
    }
}

pub fn map() -> WalkableMap {
    let blocked = (0..opsz_town::WIDTH * opsz_town::HEIGHT)
        .map(|i| opsz_town::blocked(i % opsz_town::WIDTH, i / opsz_town::WIDTH))
        .collect();
    let mut map = WalkableMap::from_blocked(opsz_town::WIDTH, opsz_town::HEIGHT, blocked);
    for floor in [-1, 1] {
        for y in 0..opsz_town::HEIGHT {
            for x in 0..opsz_town::WIDTH {
                if opsz_town::blocked_floor(floor, x, y) {
                    map.block_tile_z(floor, Tile::new(x, y));
                }
            }
        }
    }
    map
}

pub fn npcs() -> NpcDb {
    NpcDb::from_registry(kbve_registry::NPCDB).expect("the npc registry decodes")
}

pub fn start() -> Tile {
    Tile::new(opsz_town::START.0, opsz_town::START.1)
}

pub fn sees(a: Tile, b: Tile) -> bool {
    opsz_town::sees((a.x, a.y), (b.x, b.y))
}

/// A tile to stand on, drawn from `roll`.
pub fn somewhere(roll: u64) -> Option<Tile> {
    let i = (roll % (opsz_town::WIDTH * opsz_town::HEIGHT) as u64) as i32;
    let tile = Tile::new(i % opsz_town::WIDTH, i / opsz_town::WIDTH);
    (!opsz_town::blocked(tile.x, tile.y)).then_some(tile)
}

pub fn tell<T: serde::Serialize>(out: &Outbound, kind: u16, to: PlayerSlot, what: &T) {
    match proto::encode_inner(what) {
        Ok(payload) => {
            let _ = out.tx.send(ServerEvent::Ephemeral { kind, to, payload });
        }
        Err(e) => tracing::error!(kind, "not sent: {e}"),
    }
}

pub fn notice(out: &Outbound, to: PlayerSlot, ok: bool, text: impl Into<String>) {
    let text = text.into();
    tell(
        out,
        proto::EPHEMERAL_PET_NOTICE,
        to,
        &proto::PetNotice { ok, text },
    );
}

pub fn plugin(app: &mut App, zombies: usize) {
    let stairs = opsz_town::STAIRS
        .iter()
        .map(|stair| StairLink {
            z: stair.floor,
            tile: Tile::new(stair.tile.0, stair.tile.1),
            dest_z: stair.dest_floor,
            dest_tile: Tile::new(stair.dest_tile.0, stair.dest_tile.1),
            lock: None,
        })
        .collect();
    app.insert_resource(Stairs::Explicit(stairs))
        .insert_resource(npcs())
        .insert_resource(horde::Wanted(zombies))
        .init_resource::<noise::Noises>()
        .init_resource::<duel::Duels>()
        .init_resource::<duel::Won>()
        .add_systems(
            Update,
            (horde::fill, bots::fill, bots::outfit, bots::muster)
                .chain()
                .in_set(SimSet::Spawn),
        )
        .add_systems(
            Update,
            (
                duel::begin,
                duel::turns,
                duel::keep,
                duel::watch,
                bots::repair,
                simgrid::flush_roster_syncs,
                noise::listen,
            )
                .chain()
                .after(SimSet::Input)
                .before(SimSet::Ai),
        )
        .add_systems(
            Update,
            (bots::fight, horde::hunt, noise::hush)
                .chain()
                .in_set(SimSet::Ai),
        );
}

#[cfg(test)]
mod tests {
    use simgrid::float_move::FloatBody;
    use simgrid::{FloatMove, Floor, GridPos};

    use super::*;

    #[test]
    fn stair_trips_change_floors_and_need_a_step_off_to_return() {
        for (tile, next) in [((37, 5), 1), ((31, 7), -1)] {
            let mut town = crate::tests::town(0);
            let player = town.player(tile.0, tile.1);
            town.run(1);
            assert_eq!(town.app.world().get::<Floor>(player).unwrap().0, next);
            town.run(1);
            assert_eq!(town.app.world().get::<Floor>(player).unwrap().0, next);
            let beside = Tile::new(tile.0 - 1, tile.1);
            town.app
                .world_mut()
                .get_mut::<GridPos>(player)
                .unwrap()
                .tile = beside;
            town.app
                .world_mut()
                .get_mut::<FloatMove>(player)
                .unwrap()
                .body = FloatBody::at(beside.x as f32, beside.y as f32);
            town.run(1);
            town.app
                .world_mut()
                .get_mut::<GridPos>(player)
                .unwrap()
                .tile = Tile::new(tile.0, tile.1);
            town.app
                .world_mut()
                .get_mut::<FloatMove>(player)
                .unwrap()
                .body = FloatBody::at(tile.0 as f32, tile.1 as f32);
            town.run(1);
            assert_eq!(town.app.world().get::<Floor>(player).unwrap().0, 0);
        }
    }
}
