//! What `rareicon-bench`'s scenarios put in the world, spawned through the
//! same code the server's own systems spawn them with, and how much of it a
//! client in the middle of it would be sent.

use bevy::ecs::component::ComponentId;
use bevy::ecs::system::RunSystemOnce;
use bevy::prelude::*;
use lightyear::prelude::*;
use mmorpg_net::dim2::{Beast, Creature, March, Soldier};
use rareicon_world::chunk::world_to_tile;
use rareicon_world::villagers::{Spot, villagers};

use crate::conduct::Conduct;
use crate::sight::{Parish, Standing};
use crate::squads::Squad;
use rareicon_world::squad::SCOUTS;

/// The spots of a square `n` bodies stand on round `at`, a body's width
/// apart, so a crowd is not one pile.
fn round(at: Vec2, n: usize, apart: f32) -> impl Iterator<Item = Vec2> {
    let side = (n as f32).sqrt().ceil().max(1.0) as usize;
    let half = (side as f32 - 1.0) * apart / 2.0;
    (0..n).map(move |nth| {
        at + Vec2::new((nth % side) as f32 * apart, (nth / side) as f32 * apart) - Vec2::splat(half)
    })
}

/// The nearest ground to `at` that a line of three squads facing east goes
/// through as a column, open `out` either way along the march: a choke for a
/// clash to meet in.
pub fn pass_near(at: Vec2, out: f32) -> Option<Vec2> {
    use rareicon_world::array::{Shape, lining, walks_as};
    let tile = rareicon_world::TILE_SIZE as f32;
    let way = Vec2::X;
    let mut near: Vec<Vec2> = (-200..200)
        .flat_map(|x| (-200..200).map(move |y| at + Vec2::new(x as f32, y as f32) * tile))
        .collect();
    near.sort_by(|a, b| a.distance_squared(at).total_cmp(&b.distance_squared(at)));
    near.into_iter().find(|gap| {
        rareicon_world::height::walkable(world_to_tile(*gap))
            && walks_as(Shape::Line, *gap, *gap + way * lining().across, way, 3) == Shape::Column
            && !rareicon_world::route::blocked(
                *gap - way * out,
                *gap + way * out,
                &rareicon_world::route::Unknown,
            )
    })
}

/// `n` scouts and `n` slimes on one square round `at`, every other spot a
/// scout, so each has a slime beside it; the scouts in squads of
/// [`SCOUTS`], as a town's are, each on watch at its own spot alone.
pub fn battle(world: &mut World, at: Vec2, n: usize) {
    let rows = rareicon_world::squad::squads();
    let ran = world.run_system_once(
        move |mut commands: Commands,
              mut parish: ResMut<Parish>,
              mut allocator: ResMut<RoomAllocator>| {
            let mut led = None;
            let mut scouts = 0;
            for (nth, spot) in round(at, n * 2, 12.0).enumerate() {
                if nth % 2 == 1 {
                    crate::beasts::put_out(
                        &mut commands,
                        &mut parish,
                        &mut allocator,
                        world_to_tile(spot),
                        Creature::Slime,
                        nth as u32,
                    );
                    continue;
                }
                if scouts % SCOUTS == 0 {
                    led = Some(
                        commands
                            .spawn(Squad {
                                town: rows[0].town,
                                nth: (scouts / SCOUTS) as u8,
                            })
                            .id(),
                    );
                }
                let mut scout = rows[scouts % rows.len()].clone();
                scout.post.at = spot;
                scout.beat = std::sync::Arc::from([spot]);
                scout.walks = (0, 1);
                if let Some(led) = led {
                    crate::squads::stand_watch(
                        &mut commands,
                        &mut parish,
                        &mut allocator,
                        scout,
                        led,
                    );
                }
                scouts += 1;
            }
        },
    );
    if let Err(why) = ran {
        eprintln!("bench_world: {why}");
    }
}

/// World pixels between two squads of a [`clash`]'s block, by default.
/// `war::in_line` puts them in one line 64 apart, which at a hundred squads is
/// 6400 pixels of a field 960 across. Two tiles is also as near as two goals
/// come to sharing a route field (`route::NEAR_ENOUGH`), so a march at this
/// pitch asks for fewer of them than one at 64.
pub const SQUAD_PITCH: f32 = 32.0;

fn squads_of(soldiers: usize) -> usize {
    soldiers.div_ceil(SCOUTS)
}

/// Two armies of `soldiers` either side of `at`, `apart` between them, under
/// regiments and with no general: leaderless and aggressive, so each squad goes
/// for the nearest of the other's and stands in its line, with nobody marching.
/// What the war's own fighting costs at any size. Squads are numbered from
/// `first`, so a clash can stand beside a muster's own without taking its
/// numbers.
pub fn clash(world: &mut World, at: Vec2, soldiers: usize, apart: f32, pitch: f32, first: u8) {
    let rows = rareicon_world::squad::squads();
    let ran = world.run_system_once(
        move |mut commands: Commands,
              mut parish: ResMut<Parish>,
              mut allocator: ResMut<RoomAllocator>| {
            for side in 0..2_u8 {
                let facing = rareicon_world::array::faces(side);
                let front = at - facing * apart / 2.0;
                for (squad, spot) in round(front, squads_of(soldiers), pitch).enumerate() {
                    let number = first + squad as u8;
                    let raised = crate::war::Raised {
                        side,
                        squad: number,
                        nth: number,
                        anchor: spot,
                        facing,
                    };
                    crate::war::raise_squad(
                        &mut commands,
                        &mut parish,
                        &mut allocator,
                        &rows,
                        raised,
                        &rareicon_world::array::stands(spot, facing),
                        soldiers - squad * SCOUTS,
                    );
                }
            }
        },
    );
    if let Err(why) = ran {
        eprintln!("bench_world: {why}");
    }
    crate::war::under_way(world);
}

/// Each side of a [`clash`] marched `by` pixels away from the other in its
/// shape, as a commander's orders send it: `banners` marches a side, each
/// with its share of the squads, so every banner reads every soldier a tick.
pub fn under_banners(world: &mut World, by: f32, banners: usize) {
    let mut sides: [Vec<(u8, Vec2)>; 2] = Default::default();
    let mut regiments = world.query::<&crate::war::Regiment>();
    for regiment in regiments.iter(world) {
        if let Some(side) = sides.get_mut(usize::from(regiment.side)) {
            side.push((regiment.squad, regiment.anchor));
        }
    }
    for (side, mut squads) in (0..2_u8).zip(sides) {
        squads.sort_by_key(|(squad, _)| *squad);
        let back = -rareicon_world::array::faces(side) * by;
        let each = squads.len().div_ceil(banners.max(1)).max(1);
        for group in squads.chunks(each) {
            let middle = group.iter().map(|(_, at)| *at).sum::<Vec2>() / group.len() as f32;
            let order = March {
                squads: group.iter().map(|(squad, _)| *squad).collect(),
                to: middle + back,
                queued: false,
                shape: rareicon_world::array::Shape::Line,
                facing: None,
                engages: false,
                foe: None,
            };
            crate::war::give(world, side, order);
        }
    }
}

/// Health left among a war's soldiers, how many are at a fight, how far a
/// soldier stands from its place at the most and on the mean, in world pixels,
/// and how many of the first side are left.
pub fn war_shape(world: &mut World) -> (u32, u32, f32, f32, u32) {
    let mut soldiers = world.query_filtered::<(
        &Soldier,
        &mmorpg_net::Health,
        &Conduct,
        &mmorpg_net::dim2::Position,
        &crate::squads::Posted,
    ), (
        With<Soldier>,
        With<crate::squads::MemberOf>,
        Without<crate::session::Fallen>,
    )>();
    let (mut health, mut fighting, mut worst, mut off, mut count) = (0, 0, 0.0_f32, 0.0, 0);
    let mut first = 0;
    for (soldier, body, conduct, at, posted) in soldiers.iter(world) {
        first += u32::from(soldier.side == 0);
        health += u32::from(body.current);
        fighting += u32::from(matches!(conduct.goal, crate::conduct::Goal::Fight(_)));
        let away = at.0.distance(posted.0.post.at);
        worst = worst.max(away);
        off += away;
        count += 1;
    }
    (health, fighting, worst, off / count.max(1) as f32, first)
}

/// Soldiers still up, and creatures alive within `within` of `at`.
/// A war's squads broken and running, by side.
pub fn war_broken(world: &mut World) -> [usize; 2] {
    let mut squads = world.query::<(&crate::war::Regiment, &rareicon_world::heart::Heart)>();
    let mut broken = [0; 2];
    for (regiment, heart) in squads.iter(world) {
        if heart.broken()
            && let Some(side) = broken.get_mut(usize::from(regiment.side))
        {
            *side += 1;
        }
    }
    broken
}

/// A war's soldiers on their feet with their squad unbroken, by side: what
/// decides when a side has lost.
pub fn war_holding(world: &mut World) -> [usize; 2] {
    let mut soldiers = world.query_filtered::<(&Soldier, &crate::band::InBand), (
        With<crate::squads::MemberOf>,
        Without<crate::session::Fallen>,
        Without<mmorpg_net::dim2::Downed>,
    )>();
    let bands: Vec<(u8, Entity)> = soldiers
        .iter(world)
        .map(|(one, band)| (one.side, band.0))
        .collect();
    let mut holding = [0; 2];
    for (side, band) in bands {
        let broken = world
            .get::<rareicon_world::heart::Heart>(band)
            .is_some_and(|heart| heart.broken());
        if !broken && let Some(side) = holding.get_mut(usize::from(side)) {
            *side += 1;
        }
    }
    holding
}

pub fn war_left(world: &mut World, at: Vec2, within: f32) -> (usize, usize) {
    let soldiers = world
        .query_filtered::<(), (
            With<Soldier>,
            With<crate::squads::MemberOf>,
            Without<crate::session::Fallen>,
        )>()
        .iter(world)
        .count();
    let foes = world
        .query_filtered::<(&mmorpg_net::dim2::Position, &mmorpg_net::Health), With<Beast>>()
        .iter(world)
        .filter(|(there, health)| !health.is_dead() && there.0.distance(at) <= within)
        .count();
    (soldiers, foes)
}

/// The settlement with the most villagers, and where its people are at the
/// day's start.
pub fn biggest_town() -> Option<(rareicon_world::settlement::RowId, Vec2)> {
    let all = villagers();
    let mut counts: Vec<(rareicon_world::settlement::RowId, usize, Vec2)> = Vec::new();
    for villager in all.iter() {
        match counts
            .iter_mut()
            .find(|(town, ..)| *town == villager.settlement)
        {
            Some((_, count, _)) => *count += 1,
            None => counts.push((villager.settlement, 1, villager.home.at)),
        }
    }
    counts
        .into_iter()
        .max_by_key(|(_, count, _)| *count)
        .map(|(town, _, at)| (town, at))
}

/// `n` residents of `town`: its villagers over and over, each put a little
/// off where their day has them now, so the crowd walks every one of their
/// schedules at once.
pub fn residents(world: &mut World, town: rareicon_world::settlement::RowId, n: usize) {
    let now = world.resource::<crate::hours::Hours>().0;
    let ran = world.run_system_once(
        move |mut commands: Commands,
              mut parish: ResMut<Parish>,
              mut allocator: ResMut<RoomAllocator>| {
            let all = villagers();
            let theirs: Vec<_> = all.iter().filter(|v| v.settlement == town).collect();
            if theirs.is_empty() {
                return;
            }
            for nth in 0..n {
                let villager = theirs[nth % theirs.len()];
                let goal = villager.goal(now);
                let roll = rareicon_world::noise::hash(IVec2::new(nth as i32, 7121));
                let off = Vec2::new((roll % 64) as f32 - 32.0, ((roll >> 8) % 64) as f32 - 32.0);
                let spot = Spot {
                    at: goal.at + off,
                    storey: goal.storey,
                };
                crate::villagers::put_up_at(
                    &mut commands,
                    villager,
                    spot,
                    &mut parish,
                    &mut allocator,
                );
            }
        },
    );
    if let Err(why) = ran {
        eprintln!("bench_world: {why}");
    }
}

/// The generated city nearest `from`, rings of regions out to `reach`: its
/// region and the middle of its square in world pixels. Laid out here, ahead
/// of the run, as a streamer would have it laid before anybody walks in.
pub fn nearest_city(from: Vec2, reach: i32) -> Option<(IVec2, Vec2)> {
    use rareicon_world::settle_gen::Tier;
    let home = rareicon_world::settle::region_of(world_to_tile(from));
    for ring in 0..=reach {
        for y in -ring..=ring {
            for x in -ring..=ring {
                if x.abs().max(y.abs()) != ring {
                    continue;
                }
                let region = home + IVec2::new(x, y);
                let Some(site) = rareicon_world::generated::kept_site(region) else {
                    continue;
                };
                if site.tier != Tier::City {
                    continue;
                }
                rareicon_world::settle::network::building(|| {
                    rareicon_world::generated::place(region)
                })?;
                let middle = (site.centre.as_vec2() + 0.5) * rareicon_world::TILE_SIZE as f32;
                return Some((region, middle));
            }
        }
    }
    None
}

/// How many bodies are asleep, and how many scouts on watch are hurt or down:
/// whether a battle the bench set up was fought at all.
pub fn fought(world: &mut World) -> (usize, usize) {
    let asleep = world
        .query_filtered::<(), With<crate::dormant::Dormant>>()
        .iter(world)
        .count();
    let hurt = world
        .query_filtered::<&mmorpg_net::Health, With<crate::squads::Posted>>()
        .iter(world)
        .filter(|health| health.current < health.max)
        .count();
    (asleep, hurt)
}

/// Batches the near index answered, and the most ticks one was out, since
/// this was last called.
pub fn near_batches(world: &mut World) -> (u64, u32) {
    let mut near = world.resource_mut::<crate::near::Near>();
    (
        std::mem::take(&mut near.answered),
        std::mem::take(&mut near.worst_gap),
    )
}

/// How many bodies live in a generated place now.
pub fn residents_living(world: &mut World) -> usize {
    world
        .query_filtered::<(), With<crate::villagers::LivesIn>>()
        .iter(world)
        .count()
}

/// What a client standing at `at` would be sent this tick: the bodies in the
/// nine sight cells round it, and the replicated components on them that
/// changed since `since`, sized by their layout and a few bytes of header
/// each; a body new to it counted whole. An estimate of the wire, not the
/// wire: lightyear packs and compresses what it sends.
#[derive(Debug, Default, Clone, Copy)]
pub struct Sent {
    pub bodies: usize,
    pub changed: usize,
    pub bytes: usize,
    /// [`Self::bytes`] as sent: a change to a body off the viewer's screen is
    /// sent on a share of ticks (`sight::priority_of`), and a held one sends
    /// only its latest value; a body new to them is sent whole at once.
    pub weighted: f32,
}

/// Bytes of header a changed component is taken to cost: its entity and its
/// kind.
const HEADER: usize = 4;

pub fn sent_to(world: &mut World, at: Vec2, since: bevy::ecs::change_detection::Tick) -> Sent {
    let middle = crate::sight::cell_of(at);
    let replicated: Vec<(ComponentId, usize)> = {
        let registry = world.resource::<lightyear::prelude::ComponentRegistry>();
        let components = world.components();
        registry
            .component_id_to_kind
            .keys()
            .filter_map(|id| Some((*id, components.get_info(*id)?.layout().size())))
            .collect()
    };
    // A body walking by its gait sends the gait, not where it is each tick.
    let position = world.component_id::<mmorpg_net::dim2::Position>();
    let now = world.read_change_tick();
    let mut sent = Sent::default();
    let mut seen = world.query_filtered::<(Entity, &Standing), With<Replicate>>();
    let inside: Vec<Entity> = seen
        .iter(world)
        .filter(|(_, standing)| (standing.0 - middle).abs().max_element() <= 1)
        .map(|(body, _)| body)
        .collect();
    for body in inside {
        let Ok(entity) = world.get_entity(body) else {
            continue;
        };
        sent.bodies += 1;
        let priority = entity
            .get::<mmorpg_net::dim2::Position>()
            .map_or(1.0, |there| crate::sight::priority_of(at, there.0));
        let gaited = entity.contains::<mmorpg_net::dim2::Gait>();
        let mut changed = 0;
        let mut new = false;
        for (id, size) in &replicated {
            if gaited && Some(*id) == position {
                continue;
            }
            let Some(ticks) = entity.get_change_ticks_by_id(*id) else {
                continue;
            };
            if ticks.is_changed(since, now) {
                sent.changed += 1;
                changed += size + HEADER;
                new |= ticks.is_added(since, now);
            }
        }
        sent.bytes += changed;
        sent.weighted += match new {
            true => changed as f32,
            false => changed as f32 * priority,
        };
    }
    sent
}

/// Each of `bodies` holding the swing key at the nearest creature, its wind
/// topped up so the swing is held all run.
pub fn swing_at_beasts(world: &mut World, bodies: &[Entity]) {
    use lightyear::input::native::prelude::ActionState;
    use mmorpg_net::dim2::{MoveIntent, PlayerInput, Position, SLASH_SLOT, open_to_players};

    let beasts: Vec<(Vec2, mmorpg_net::TargetId)> = world
        .query::<(&Position, &Beast)>()
        .iter(world)
        .filter_map(|(at, beast)| Some((at.0, open_to_players(None, None, Some(beast))?)))
        .collect();
    for body in bodies {
        let Ok(mut entity) = world.get_entity_mut(*body) else {
            continue;
        };
        let Some(at) = entity.get::<Position>().map(|at| at.0) else {
            continue;
        };
        let target = beasts
            .iter()
            .min_by(|a, b| {
                a.0.distance_squared(at)
                    .total_cmp(&b.0.distance_squared(at))
            })
            .map(|(_, named)| *named);
        if let Some(mut energy) = entity.get_mut::<mmorpg_net::Energy>() {
            energy.current = energy.max;
        }
        if let Some(mut input) = entity.get_mut::<ActionState<PlayerInput>>() {
            input.0 = PlayerInput::Move(MoveIntent {
                strike: Some(mmorpg_net::Strike {
                    slot: SLASH_SLOT,
                    target,
                    armed: false,
                    toward: [0, 0],
                }),
                ..default()
            });
        }
    }
}

/// Whether anything of `kind` stands within `within` world pixels of `at`:
/// the battle is still on while it does.
pub fn beasts_near(world: &mut World, at: Vec2, within: f32) -> usize {
    let mut beasts = world.query_filtered::<&mmorpg_net::dim2::Position, With<Beast>>();
    beasts
        .iter(world)
        .filter(|position| position.0.distance(at) <= within)
        .count()
}
