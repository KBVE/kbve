use bevy::prelude::*;
use simgrid::proto::{self, PlayerSlot, ServerEvent, Tile};
use simgrid::{KindRegistry, NpcDb, Outbound, SimConfig, SimSet, WalkableMap};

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
    WalkableMap::from_blocked(opsz_town::WIDTH, opsz_town::HEIGHT, blocked)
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
    app.insert_resource(npcs())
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
