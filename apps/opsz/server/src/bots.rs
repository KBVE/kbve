//! Bots: the one at a player's side, those on their roster, and the wild ones.

use std::collections::HashSet;

use bevy::prelude::*;
use simgrid::proto;
use simgrid::rng::hash3;
use simgrid::{
    EntityKind, Floor, GridPos, Health, Invulnerable, KindRegistry, MoveSpeed, MoveTarget, NpcDb,
    NpcSpec, Outbound, PendingRosterSyncs, PetBank, PetRoster, PetVitals, PlayerSlotTag,
    SIM_TICK_HZ, SimClock, SimSeed, WalkableMap, mint_pet_from_species, spawn_npc_from_spec,
};

use crate::duel::Duels;
use crate::horde::{Zombie, towards};
use crate::world;

const STARTER: &str = "mechamutt";
const STARTER_LEVEL: u32 = 8;
const WILD: [&str; 1] = ["mechamutt"];
const WILDS: usize = 3;
const WILD_LEVELS: (u32, u32) = (3, 7);
const WILD_TICKS: u32 = SIM_TICK_HZ * 20;
pub const WILD_WANDER: (i32, u32) = (3, SIM_TICK_HZ * 2);
const REPAIR_TICKS: u32 = SIM_TICK_HZ * 2;
const HIT_TICKS: u32 = SIM_TICK_HZ;
/// How far from its player a bot goes for a zombie, and is left behind.
const GUARD: i32 = 4;
const LOST: i32 = 14;
/// Ticks to a tile, and when it has fallen behind: players go aslant, and bots cannot.
const STEP: u8 = 5;
const CATCH_UP: u8 = 2;

/// The bot at a player's side: their active one, while it still runs.
#[derive(Component)]
pub struct Companion {
    pub owner: Entity,
    hits: u32,
}

#[derive(Component)]
pub struct WildBot {
    pub species: String,
    pub level: u32,
}

pub fn fill(
    clock: Res<SimClock>,
    seed: Res<SimSeed>,
    registry: Res<KindRegistry>,
    wild: Query<(), With<WildBot>>,
    mut filled: Local<bool>,
    mut commands: Commands,
) {
    let due = if !*filled {
        *filled = true;
        WILDS
    } else {
        usize::from(clock.tick.is_multiple_of(WILD_TICKS) && wild.iter().len() < WILDS)
    };
    let Some(kind) = registry.kind_of(world::WILD_BOT) else {
        return;
    };
    for i in 0..due as u64 {
        let salt = (clock.tick as u64) << 8 | i;
        let Some(origin) =
            (0..32).find_map(|roll| world::somewhere(hash3(seed.0 ^ 0xB07, salt, roll)))
        else {
            continue;
        };
        let roll = hash3(seed.0, salt, 0x1E7E1);
        let level = WILD_LEVELS.0 + (roll % (WILD_LEVELS.1 - WILD_LEVELS.0 + 1) as u64) as u32;
        let spec = NpcSpec {
            kind,
            origin,
            floor: 0,
            ticks_per_tile: 10,
            max_hp: 20,
            level: level as i32,
            defense: 0,
            wander: Some(WILD_WANDER),
            roam: None,
            aggro: None,
            loot: None,
            respawn_ticks: 0,
            float_steer: false,
            move_profile: None,
        };
        let bot = spawn_npc_from_spec(&mut commands, &spec);
        commands.entity(bot).insert((
            WildBot {
                species: WILD[(roll >> 16) as usize % WILD.len()].into(),
                level,
            },
            Invulnerable,
        ));
    }
}

/// Gives a player who has no bot their first.
pub fn outfit(
    db: Res<NpcDb>,
    mut bank: PetBank,
    mut syncs: ResMut<PendingRosterSyncs>,
    mut players: Query<(&PlayerSlotTag, &mut PetRoster), Added<PlayerSlotTag>>,
) {
    for (slot, mut roster) in &mut players {
        if roster.slots.is_empty()
            && let Some(bot) = db
                .get(STARTER)
                .and_then(|species| mint_pet_from_species(species, STARTER_LEVEL))
        {
            bank.add(&mut roster, bot);
        }
        syncs.0.insert(slot.0);
    }
}

/// Puts each player's active bot beside them, and takes away any that broke
/// down or whose player left.
pub fn muster(
    registry: Res<KindRegistry>,
    players: Query<(Entity, &GridPos, Option<&Floor>, &PetRoster), With<PlayerSlotTag>>,
    vitals: Query<&PetVitals>,
    companions: Query<(Entity, &Companion)>,
    mut commands: Commands,
) {
    let Some(kind) = registry.kind_of(world::BOT) else {
        return;
    };
    let runs = |roster: &PetRoster| {
        roster
            .active
            .and_then(|i| roster.slots.get(i))
            .and_then(|bot| vitals.get(*bot).ok())
            .is_some_and(|v| v.hp > 0)
    };
    let mut have = HashSet::new();
    for (e, companion) in &companions {
        match players.get(companion.owner) {
            Ok((_, _, _, roster)) if runs(roster) => {
                have.insert(companion.owner);
            }
            _ => commands.entity(e).despawn(),
        }
    }
    for (player, pos, floor, roster) in &players {
        if !have.contains(&player) && runs(roster) {
            commands.spawn((
                Companion {
                    owner: player,
                    hits: 0,
                },
                EntityKind(kind),
                GridPos::at(pos.tile),
                Floor(floor.map_or(0, |f| f.0)),
                MoveTarget::default(),
                MoveSpeed {
                    ticks_per_tile: STEP,
                },
            ));
        }
    }
}

/// Companions go for a zombie near their player, and else keep up with them.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub fn fight(
    clock: Res<SimClock>,
    registry: Res<KindRegistry>,
    map: Res<WalkableMap>,
    duels: Res<Duels>,
    out: Res<Outbound>,
    players: Query<(&PlayerSlotTag, &GridPos, Option<&Floor>, &PetRoster), Without<Companion>>,
    vitals: Query<&PetVitals>,
    mut companions: Query<
        (
            Entity,
            &mut Companion,
            &mut GridPos,
            &mut Floor,
            &mut MoveTarget,
            &mut MoveSpeed,
        ),
        Without<Zombie>,
    >,
    mut zombies: Query<
        (Entity, &GridPos, &mut Health, &EntityKind),
        (With<Zombie>, Without<Companion>, Without<PlayerSlotTag>),
    >,
    mut commands: Commands,
) {
    for (me, mut companion, mut pos, mut floor, mut step, mut speed) in &mut companions {
        let Ok((slot, owner, owner_floor, roster)) = players.get(companion.owner) else {
            continue;
        };
        let owner_z = owner_floor.map_or(0, |f| f.0);
        if floor.0 != owner_z {
            floor.0 = owner_z;
            pos.tile = owner.tile;
            step.target = None;
            continue;
        }
        if duels.0.contains_key(&slot.0.0) {
            continue;
        }
        let here = pos.tile;
        if here.chebyshev(owner.tile) > LOST {
            pos.tile = owner.tile;
            step.target = None;
            continue;
        }
        speed.ticks_per_tile = if here.manhattan(owner.tile) > 3 {
            CATCH_UP
        } else {
            STEP
        };
        let foe = zombies
            .iter()
            .filter(|(_, z, hp, _)| {
                owner_z == 0
                    && hp.hp > 0
                    && z.tile.chebyshev(owner.tile) <= GUARD
                    && world::sees(owner.tile, z.tile)
            })
            .min_by_key(|(_, z, ..)| z.tile.chebyshev(here))
            .map(|(e, z, ..)| (e, z.tile));
        let goal = match foe {
            Some((foe, at)) if at.chebyshev(here) <= 1 && world::sees(here, at) => {
                if step.target.is_none()
                    && let Some(dir) = towards(here, at)
                {
                    pos.facing = dir.facing();
                }
                if clock.tick >= companion.hits
                    && let Ok((_, _, mut hp, kind)) = zombies.get_mut(foe)
                {
                    companion.hits = clock.tick + HIT_TICKS;
                    let dmg = roster
                        .active
                        .and_then(|i| roster.slots.get(i))
                        .and_then(|bot| vitals.get(*bot).ok())
                        .map_or(1, |v| v.attack.max(1));
                    hp.hp -= dmg;
                    let died = hp.hp <= 0;
                    if died {
                        commands.entity(foe).despawn();
                    }
                    let blow = proto::CombatEvent {
                        attacker: me.index_u32(),
                        target: foe.index_u32(),
                        target_ref: registry.ref_of(kind.0).map(Into::into),
                        dmg,
                        crit: false,
                        died,
                    };
                    world::tell(
                        &out,
                        proto::EPHEMERAL_COMBAT,
                        proto::PLAYER_SLOT_NONE,
                        &blow,
                    );
                }
                continue;
            }
            Some((_, at)) => at,
            None if here.chebyshev(owner.tile) > 1 => owner.tile,
            None => continue,
        };
        if step.target.is_none()
            && let Some(next) = map
                .find_path_z(owner_z, here, goal, 64)
                .and_then(|p| p.first().copied())
        {
            if let Some(dir) = towards(here, next) {
                pos.facing = dir.facing();
            }
            step.target = Some(next);
            step.progress = 0;
        }
    }
}

/// Bots mend themselves slowly, but not in a duel.
pub fn repair(
    clock: Res<SimClock>,
    duels: Res<Duels>,
    players: Query<(&PlayerSlotTag, &PetRoster)>,
    mut vitals: Query<&mut PetVitals>,
    mut syncs: ResMut<PendingRosterSyncs>,
) {
    if !clock.tick.is_multiple_of(REPAIR_TICKS) {
        return;
    }
    for (slot, roster) in &players {
        if duels.0.contains_key(&slot.0.0) {
            continue;
        }
        for bot in &roster.slots {
            if let Ok(mut v) = vitals.get_mut(*bot)
                && v.hp < v.max_hp
            {
                v.hp = (v.hp + 1 + v.max_hp / 30).min(v.max_hp);
                syncs.0.insert(slot.0);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::town;
    use simgrid::proto::Tile;

    #[test]
    fn a_player_gets_a_bot_and_it_fights_beside_them() {
        let mut town = town(0);
        town.player(20, 15);
        town.run(3);
        let world = town.app.world_mut();
        assert_eq!(world.query::<&Companion>().iter(world).count(), 1);
        let z = world
            .spawn((
                Zombie::default(),
                GridPos::at(Tile::new(23, 15)),
                EntityKind(1),
                MoveTarget::default(),
                MoveSpeed { ticks_per_tile: 8 },
                Health { hp: 3, max_hp: 20 },
            ))
            .id();
        town.run(60);
        assert!(town.app.world().get_entity(z).is_err(), "it is destroyed");
    }

    #[test]
    fn a_bot_keeps_up_with_one_who_runs() {
        let mut town = town(0);
        let player = town.player(4, 14);
        town.run(3);
        for seq in 1..=100 {
            town.send(proto::Input::Move {
                seq,
                mx: 127,
                my: 0,
                run: true,
                tick: seq,
            });
            town.run(1);
        }
        let at = town.app.world().get::<GridPos>(player).unwrap().tile;
        let world = town.app.world_mut();
        let mut bots = world.query_filtered::<&GridPos, With<Companion>>();
        let bot = bots.single(world).unwrap().tile;
        assert!(at.x > 30 && bot.chebyshev(at) <= 5, "{at:?} {bot:?}");
    }

    #[test]
    fn a_bot_goes_when_its_player_does() {
        let mut town = town(0);
        let player = town.player(20, 15);
        town.run(3);
        town.app.world_mut().entity_mut(player).despawn();
        town.run(2);
        let world = town.app.world_mut();
        assert_eq!(world.query::<&Companion>().iter(world).count(), 0);
    }

    #[test]
    fn every_bot_named_here_can_be_owned() {
        let db = world::npcs();
        for species in WILD.iter().chain([&STARTER]) {
            let pet = db.get(species).and_then(|d| d.pet.as_ref());
            assert!(pet.is_some_and(|p| p.capture_rate > 0), "{species}");
        }
    }
}
