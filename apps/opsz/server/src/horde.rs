use std::collections::{HashSet, VecDeque};

use bevy::prelude::*;
use simgrid::proto::{self, Dir, Tile};
use simgrid::rng::hash3;
use simgrid::{
    EntityKind, Floor, GridPos, Health, KindRegistry, MoveTarget, NpcSpec, Outbound, PlayerSlotTag,
    SIM_TICK_HZ, SimClock, SimSeed, WalkableMap, spawn_npc_from_spec,
};

use crate::noise::Noises;
use crate::world;

pub const ZOMBIES: usize = 50;
const SKELETON_IN: usize = 5;
const HP: i32 = 20;
const BITE: i32 = 6;
const BITE_TICKS: u32 = SIM_TICK_HZ;
const SIGHT: i32 = 9;
const TICKS_PER_TILE: u8 = 8;
const REPLAN_TICKS: u32 = 10;
const AMBLE_TICKS: u64 = 80;
const REFILL_TICKS: u32 = SIM_TICK_HZ * 5;
/// None appears nearer to a player, or to where players come in, than this.
const CLEAR: i32 = 10;
const FURTHEST: usize = 160;

#[derive(Resource)]
pub struct Wanted(pub usize);

#[derive(Component, Default)]
pub struct Zombie {
    /// Where it last saw or heard something.
    seeks: Option<Tile>,
    path: VecDeque<Tile>,
    planned: u32,
    bites: u32,
}

/// Fills the town at the start, then brings one in every few seconds.
#[allow(clippy::too_many_arguments)]
pub fn fill(
    wanted: Res<Wanted>,
    clock: Res<SimClock>,
    seed: Res<SimSeed>,
    registry: Res<KindRegistry>,
    zombies: Query<(&GridPos, &EntityKind), With<Zombie>>,
    players: Query<(&GridPos, Option<&Floor>), With<PlayerSlotTag>>,
    mut filled: Local<bool>,
    mut commands: Commands,
) {
    let have = zombies.iter().len();
    let due = if !*filled {
        *filled = true;
        wanted.0
    } else if clock.tick.is_multiple_of(REFILL_TICKS) {
        usize::from(have < wanted.0)
    } else {
        0
    };
    if due == 0 {
        return;
    }
    let [Some(zombie), Some(skeleton)] =
        [world::ZOMBIE, world::SKELETON].map(|name| registry.kind_of(name))
    else {
        return;
    };
    let mut taken: HashSet<Tile> = zombies.iter().map(|(p, _)| p.tile).collect();
    let mut left = due;
    let mut skeletons = zombies.iter().filter(|(_, k)| k.0 == skeleton).count();
    for roll in 0..(due as u64 * 20) {
        if left == 0 {
            break;
        }
        let Some(tile) = world::somewhere(hash3(seed.0, clock.tick as u64, roll)) else {
            continue;
        };
        let near = tile.chebyshev(world::start()) < CLEAR
            || players
                .iter()
                .any(|(p, floor)| floor.is_none_or(|f| f.0 == 0) && p.tile.chebyshev(tile) < CLEAR);
        if near || !taken.insert(tile) {
            continue;
        }
        let bare = (skeletons + 1) * SKELETON_IN <= have + due - left + 1;
        skeletons += usize::from(bare);
        let spec = NpcSpec {
            kind: if bare { skeleton } else { zombie },
            origin: tile,
            floor: 0,
            ticks_per_tile: TICKS_PER_TILE,
            max_hp: HP,
            level: 1,
            defense: 0,
            wander: None,
            roam: None,
            aggro: None,
            loot: None,
            respawn_ticks: 0,
            float_steer: false,
            move_profile: None,
        };
        let zombie = spawn_npc_from_spec(&mut commands, &spec);
        commands.entity(zombie).insert(Zombie::default());
        left -= 1;
    }
}

/// Zombies go for who they see, then for what they hear, and else amble about.
/// simgrid's own hostiles neither hear nor mind walls, so these are not those.
#[allow(clippy::type_complexity)]
pub fn hunt(
    clock: Res<SimClock>,
    seed: Res<SimSeed>,
    map: Res<WalkableMap>,
    noises: Res<Noises>,
    out: Res<Outbound>,
    mut zombies: Query<
        (Entity, &mut Zombie, &mut GridPos, &mut MoveTarget),
        Without<PlayerSlotTag>,
    >,
    mut players: Query<(
        Entity,
        &PlayerSlotTag,
        &GridPos,
        Option<&Floor>,
        &mut Health,
    )>,
) {
    let mut taken: HashSet<Tile> = zombies
        .iter()
        .flat_map(|(_, _, pos, step)| [Some(pos.tile), step.target])
        .flatten()
        .collect();
    for (me, mut zombie, mut pos, mut step) in &mut zombies {
        let here = pos.tile;
        let prey = players
            .iter()
            .filter(|(_, _, p, floor, hp)| {
                floor.is_none_or(|f| f.0 == 0)
                    && hp.hp > 0
                    && p.tile.chebyshev(here) <= SIGHT
                    && world::sees(here, p.tile)
            })
            .min_by_key(|(_, _, p, _, _)| p.tile.chebyshev(here))
            .map(|(e, _, p, _, _)| (e, p.tile));

        if let Some((who, at)) = prey {
            zombie.seeks = Some(at);
            if at.chebyshev(here) <= 1 {
                // Who is still on their way faces that way, for the game to know where between tiles they are.
                if step.target.is_none()
                    && let Some(dir) = towards(here, at)
                {
                    pos.facing = dir.facing();
                }
                if clock.tick >= zombie.bites
                    && let Ok((_, slot, _, _, mut hp)) = players.get_mut(who)
                {
                    zombie.bites = clock.tick + BITE_TICKS;
                    hp.hp -= BITE;
                    let bite = proto::CombatEvent {
                        attacker: me.index_u32(),
                        target: who.index_u32(),
                        target_ref: Some("player".into()),
                        dmg: BITE,
                        crit: false,
                        died: hp.hp <= 0,
                    };
                    world::tell(&out, proto::EPHEMERAL_COMBAT, slot.0, &bite);
                }
                continue;
            }
        } else if let Some(at) = noises.heard(here) {
            zombie.seeks = Some(at);
        }

        if step.target.is_some() {
            continue;
        }
        let next = match zombie.seeks {
            Some(goal) if goal == here => {
                zombie.seeks = None;
                zombie.path.clear();
                None
            }
            Some(goal) => {
                if zombie.path.is_empty() || clock.tick >= zombie.planned {
                    zombie.planned = clock.tick + REPLAN_TICKS;
                    zombie.path = map
                        .find_path(here, goal, FURTHEST)
                        .unwrap_or_default()
                        .into();
                    if zombie.path.is_empty() {
                        zombie.seeks = None;
                    }
                }
                zombie.path.front().copied()
            }
            None => amble(seed.0, me, clock.tick, here),
        };
        // One to a tile. Who finds it taken waits, or steps past if that is nearer too.
        let next = next.and_then(|n| {
            if !taken.contains(&n) {
                return Some(n);
            }
            let goal = zombie.seeks?;
            beside(here)
                .into_iter()
                .filter(|t| !taken.contains(t) && map.is_walkable(*t))
                .find(|t| t.manhattan(goal) < here.manhattan(goal))
        });
        if let Some(next) = next.filter(|n| map.is_walkable(*n)) {
            if zombie.path.front() == Some(&next) {
                zombie.path.pop_front();
            } else {
                zombie.path.clear();
            }
            if let Some(dir) = towards(here, next) {
                pos.facing = dir.facing();
            }
            taken.insert(next);
            step.target = Some(next);
            step.progress = 0;
        }
    }
}

fn beside(t: Tile) -> [Tile; 4] {
    [(0, -1), (0, 1), (-1, 0), (1, 0)].map(|(x, y)| Tile::new(t.x + x, t.y + y))
}

fn amble(seed: u64, me: Entity, tick: u32, here: Tile) -> Option<Tile> {
    let roll = hash3(seed, me.to_bits(), tick as u64);
    roll.is_multiple_of(AMBLE_TICKS)
        .then(|| beside(here)[(roll / AMBLE_TICKS % 4) as usize])
}

pub fn towards(from: Tile, to: Tile) -> Option<Dir> {
    let (dx, dy) = (to.x - from.x, to.y - from.y);
    if dx == 0 && dy == 0 {
        return None;
    }
    Some(if dx.abs() >= dy.abs() {
        if dx > 0 { Dir::Right } else { Dir::Left }
    } else if dy > 0 {
        Dir::Down
    } else {
        Dir::Up
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::{Town, town};

    fn zombie(town: &mut Town, x: i32, y: i32) -> Entity {
        town.app
            .world_mut()
            .spawn((
                Zombie::default(),
                GridPos::at(Tile::new(x, y)),
                MoveTarget::default(),
                simgrid::MoveSpeed { ticks_per_tile: 1 },
                simgrid::EntityKind(1),
                Health { hp: HP, max_hp: HP },
            ))
            .id()
    }

    #[test]
    fn the_town_fills_clear_of_the_start_one_to_a_tile() {
        let mut town = town(ZOMBIES);
        town.run(1);
        let mut q = town
            .app
            .world_mut()
            .query_filtered::<&GridPos, With<Zombie>>();
        let at: Vec<Tile> = q.iter(town.app.world()).map(|p| p.tile).collect();
        assert_eq!(at.len(), ZOMBIES);
        assert!(at.iter().all(|t| t.chebyshev(world::start()) >= CLEAR));
        assert_eq!(at.iter().collect::<HashSet<_>>().len(), ZOMBIES);
    }

    #[test]
    fn one_in_five_is_a_skeleton_however_many_fall() {
        let mut town = town(ZOMBIES);
        town.run(1);
        let skeleton = world::registry().kind_of(world::SKELETON).unwrap();
        for _ in 0..3 {
            let world = town.app.world_mut();
            let all: Vec<(Entity, u16)> = world
                .query_filtered::<(Entity, &EntityKind), With<Zombie>>()
                .iter(world)
                .map(|(e, k)| (e, k.0))
                .collect();
            assert_eq!(all.len(), ZOMBIES);
            let bare = all.iter().filter(|(_, k)| *k == skeleton).count();
            assert_eq!(bare, ZOMBIES / SKELETON_IN);
            let fallen = all.iter().find(|(_, k)| *k != skeleton).unwrap().0;
            world.despawn(fallen);
            town.run(REFILL_TICKS + 1);
        }
    }

    #[test]
    fn one_who_sees_a_player_comes_and_bites() {
        let mut town = town(0);
        let player = town.player(20, 15);
        zombie(&mut town, 26, 15);
        town.run(60);
        assert!(town.hp(player) < 100);
    }

    #[test]
    fn walls_keep_a_quiet_player_safe_and_noise_gives_them_away() {
        let mut town = town(0);
        let player = town.player(8, 5);
        let z = zombie(&mut town, 8, 12);
        let stand = town.app.world().get::<GridPos>(z).unwrap().tile;
        town.run(5);
        assert_eq!(town.hp(player), 100);
        assert!(town.app.world().get::<Zombie>(z).unwrap().seeks.is_none());
        let at = Tile::new(8, 5);
        assert!(!world::sees(stand, at));
        town.app.world_mut().resource_mut::<Noises>().make(at, 14);
        town.run(80);
        assert!(town.hp(player) < 100, "it came round by the door");
    }
}
