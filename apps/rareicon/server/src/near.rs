//! Who is near whom, for every system that asks: a body carries a [`Seek`]
//! saying how far to look for what, and gets a [`Sought`] back with the
//! nearest of each. Asked of nobody, it costs nothing.
//!
//! The frame thread only copies: each tick it takes the bodies and the asks
//! into buffers and hands them to a worker, which lays them into a grid and
//! answers every ask at once. The answers are put on their bodies the next
//! tick, and the buffers go round again, so a tick allocates nothing once
//! they have grown. An ask set this tick is answered two ticks on, which no
//! choice of whom to fight or carry notices.
//!
//! The nearest wins, and two as near the lower entity, so a host and a
//! dedicated server walking the same bodies answer the same.

use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use bevy::tasks::{block_on, poll_once};
use mmorpg_net::Health;
use mmorpg_net::dim2::{Beast, Downed, Position, Soldier, Surfaced};
use rareicon_world::structures::Level;

use crate::band::InBand;

/// World pixels a side of a cell: six tiles, so most asks read nine.
pub const CELL: f32 = 96.0;

/// How far to look, in world pixels, for each thing a body can ask after;
/// nought for not asked. Cleared once gathered, so a system that wants an
/// answer asks every tick, and two that ask the same body both get theirs.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq)]
pub struct Seek {
    /// A creature hostile to the realm, on its feet.
    pub foe: f32,
    /// A body of the asker's own band, on the ground.
    pub downed_mate: f32,
    /// A body a wild creature goes for: anybody of a party, a minion, a
    /// scout or a trooper, on its feet and on the ground rather than aboard a
    /// warship or coming down out of one.
    pub prey: f32,
}

impl Seek {
    /// Asks after a foe within `within`, beside whatever else is asked.
    pub fn foe(&mut self, within: f32) {
        self.foe = self.foe.max(within);
    }

    /// Asks after a band-mate on the ground within `within`.
    pub fn downed_mate(&mut self, within: f32) {
        self.downed_mate = self.downed_mate.max(within);
    }

    /// Asks after prey within `within`.
    pub fn prey(&mut self, within: f32) {
        self.prey = self.prey.max(within);
    }

    fn asks(&self) -> bool {
        self.foe > 0.0 || self.downed_mate > 0.0 || self.prey > 0.0
    }
}

/// The nearest of each thing a body last asked after, and how far it was.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq)]
pub struct Sought {
    pub foe: Option<(Entity, f32)>,
    pub downed_mate: Option<(Entity, f32)>,
    pub prey: Option<(Entity, f32)>,
}

/// Puts `ask` on `who`'s [`Seek`], whether it has one yet or not.
pub fn ask(
    commands: &mut Commands,
    who: Entity,
    seek: Option<Mut<Seek>>,
    ask: impl FnOnce(&mut Seek),
) {
    match seek {
        Some(mut seek) => ask(&mut seek),
        None => {
            let mut fresh = Seek::default();
            ask(&mut fresh);
            commands.entity(who).insert(fresh);
        }
    }
}

/// Answering and asking, at the head of the tick: whatever reads a [`Sought`]
/// runs after it.
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub struct NearSet;

pub struct NearPlugin;

impl Plugin for NearPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Near>()
            .add_systems(FixedUpdate, (answer, gather).chain().in_set(NearSet));
    }
}

/// World pixels within which cover hides nobody: as near as a blow reaches,
/// and a step more.
const AT_ARMS: f32 = rareicon_world::sheet::GUARD_REACH * 2.0;

#[derive(Clone, Copy, Debug)]
struct Body {
    who: Entity,
    at: Vec2,
    level: Option<Level>,
    band: Option<Entity>,
    foe: bool,
    /// The side it is alive for, if it is a soldier.
    side: Option<u8>,
    downed: bool,
    prey: bool,
    /// How far it is noticed from, as a share of the open: less in a wood.
    /// Worked out on the worker as the batch is answered.
    cover: f32,
}

#[derive(Clone, Copy, Debug)]
struct Asked {
    who: Entity,
    at: Vec2,
    level: Option<Level>,
    band: Option<Entity>,
    side: Option<u8>,
    seek: Seek,
}

/// Everything a worker needs and gives back, reused from tick to tick.
#[derive(Default)]
struct Batch {
    bodies: Vec<Body>,
    asked: Vec<Asked>,
    /// Each cell's bodies, by [`kind_of`].
    grid: HashMap<(IVec2, u16), Vec<u32>>,
    /// Every kind in the grid this batch.
    kinds: Vec<u16>,
    found: Vec<(Entity, Sought)>,
}

#[derive(Resource, Default)]
pub struct Near {
    spare: Option<Batch>,
    flying: Option<bevy_tasker::SpawnedTask<Batch>>,
    /// Waits on the worker rather than coming back next tick: for a test,
    /// which has no frames to wait across.
    pub waits: bool,
    /// Batches taken back from the worker.
    pub(crate) answered: u64,
    /// The most ticks one batch was out with the worker: one is no wait.
    pub(crate) worst_gap: u32,
    out: u32,
}

fn cell_of(at: Vec2) -> IVec2 {
    (at / CELL).floor().as_ivec2()
}

/// A soldier is kept apart by its side, and every other body together, so a
/// soldier asking after a foe passes over its own army: in a war the nearest
/// bodies to anybody are their own.
fn kind_of(body: &Body) -> u16 {
    match (body.foe, body.side) {
        (false, Some(side)) => 1 + u16::from(side),
        _ => 0,
    }
}

impl Batch {
    fn answer(mut self) -> Batch {
        // A cell nobody stood in last time is let go: kept, the grid grew by
        // every cell anybody had ever walked through, and clearing it grew
        // slower all session.
        self.grid.retain(|_, cell| {
            let stood_in = !cell.is_empty();
            cell.clear();
            stood_in
        });
        for body in &mut self.bodies {
            body.cover = rareicon_world::rule::cover_share(body.at);
        }
        self.kinds.clear();
        for (n, body) in self.bodies.iter().enumerate() {
            let kind = kind_of(body);
            if !self.kinds.contains(&kind) {
                self.kinds.push(kind);
            }
            self.grid
                .entry((cell_of(body.at), kind))
                .or_default()
                .push(n as u32);
        }
        self.found.clear();
        for ask in &self.asked {
            let mut sought = Sought::default();
            if ask.seek.foe > 0.0 {
                let ours = ask.side.map(|side| 1 + u16::from(side));
                sought.foe = self.nearest(ask, ask.seek.foe, true, ours, |body| {
                    body.foe || ask.side.zip(body.side).is_some_and(|(us, them)| us != them)
                });
            }
            if ask.seek.downed_mate > 0.0 && ask.band.is_some() {
                sought.downed_mate = self.nearest(ask, ask.seek.downed_mate, false, None, |body| {
                    body.downed && body.band == ask.band
                });
            }
            if ask.seek.prey > 0.0 {
                sought.prey = self.nearest(ask, ask.seek.prey, true, None, |body| body.prey);
            }
            self.found.push((ask.who, sought));
        }
        self
    }

    fn nearest(
        &self,
        ask: &Asked,
        within: f32,
        covered: bool,
        passed_over: Option<u16>,
        wanted: impl Fn(&Body) -> bool,
    ) -> Option<(Entity, f32)> {
        let low = cell_of(ask.at - Vec2::splat(within));
        let high = cell_of(ask.at + Vec2::splat(within));
        let middle = cell_of(ask.at);
        let rings = (middle - low).max(high - middle).max_element();
        let mut best: Option<(Entity, f32)> = None;
        // Out from the asker's own cell a ring at a time, done once a ring
        // starts further off than the best: in a melee the whole field was in
        // reach and every body was asked about by every other.
        for ring in 0..=rings {
            if best.is_some_and(|(_, apart)| (ring - 1) as f32 * CELL > apart) {
                break;
            }
            let cells = ring_of(middle, ring, low, high).flat_map(|at| {
                self.kinds
                    .iter()
                    .filter(|kind| Some(**kind) != passed_over)
                    .filter_map(move |kind| self.grid.get(&(at, *kind)))
            });
            for cell in cells {
                for body in cell.iter().map(|n| &self.bodies[*n as usize]) {
                    if body.who == ask.who || !wanted(body) {
                        continue;
                    }
                    let apart = body.at.distance(ask.at);
                    // Cover hides a body from afar, never from arm's length:
                    // cut below it, a foe in the trees beside a body was not
                    // there to be struck.
                    let reach = match covered {
                        true => (within * body.cover).max(within.min(AT_ARMS)),
                        false => within,
                    };
                    if apart > reach {
                        continue;
                    }
                    let nearer = best.is_none_or(|(was, was_apart)| {
                        apart < was_apart
                            || (apart == was_apart && body.who.to_bits() < was.to_bits())
                    });
                    if !nearer {
                        continue;
                    }
                    if let (Some(mine), Some(theirs)) = (ask.level, body.level)
                        && !mine.fights(&theirs)
                    {
                        continue;
                    }
                    best = Some((body.who, apart));
                }
            }
        }
        best
    }
}

/// The cells `ring` cells out from `middle`, Chebyshev, inside `low..=high`.
fn ring_of(middle: IVec2, ring: i32, low: IVec2, high: IVec2) -> impl Iterator<Item = IVec2> {
    let rows = (middle.y - ring).max(low.y)..=(middle.y + ring).min(high.y);
    rows.flat_map(move |y| {
        let edge = (y - middle.y).abs() == ring;
        let step = if edge { 1 } else { 2 * ring as usize };
        (middle.x - ring..=middle.x + ring)
            .step_by(step)
            .filter(move |x| (low.x..=high.x).contains(x))
            .map(move |x| IVec2::new(x, y))
    })
}

/// What a body that could be an answer puts in the snapshot.
type Snapshot = (
    Entity,
    &'static Position,
    Option<&'static Level>,
    Option<&'static InBand>,
    Option<&'static Beast>,
    (Has<Downed>, Has<Surfaced>, Option<&'static Soldier>),
    Option<&'static Health>,
);

/// Only what some ask can be answered with: a creature, a soldier, or a body
/// on the ground. The rest of the world is never copied.
type Answerable = Or<(With<Beast>, With<Soldier>, With<Downed>)>;

/// What a wild creature goes for, as `beasts`' own quarry is: on its feet --
/// a body on the ground is in [`Answerable`] already -- and not in a
/// warship's hold or coming down out of one. Not asleep, either: a creature
/// is only stocked where somebody is, and a sleeper is only where nobody is,
/// so every sleeping scout in the world was copied every tick for nothing.
type Prey = (
    Or<(
        With<mmorpg_net::PlayerId>,
        With<mmorpg_net::dim2::Companion>,
        With<mmorpg_net::dim2::Minion>,
        With<crate::squads::Posted>,
        With<crate::airdrop::Trooper>,
    )>,
    Without<Beast>,
    Without<Downed>,
    Without<rareicon_world::airdrop::Embarked>,
    Without<rareicon_world::airdrop::Descent>,
    Without<crate::dormant::Dormant>,
);

/// What an asker puts in.
type Asker = (
    Entity,
    &'static mut Seek,
    &'static Position,
    Option<&'static Level>,
    Option<&'static InBand>,
    Option<&'static Soldier>,
);

pub(crate) fn answer(
    mut commands: Commands,
    mut near: ResMut<Near>,
    mut sought: Query<Option<&mut Sought>>,
) {
    let waits = near.waits;
    let Some(task) = near.flying.as_mut() else {
        return;
    };
    let done = match waits {
        true => Some(block_on(task)),
        false => block_on(poll_once(task)),
    };
    near.out += 1;
    let Some(batch) = done else {
        return;
    };
    near.flying = None;
    near.answered += 1;
    near.worst_gap = near.worst_gap.max(near.out);
    near.out = 0;
    for (who, found) in &batch.found {
        match sought.get_mut(*who) {
            Ok(Some(mut was)) => {
                was.set_if_neq(*found);
            }
            Ok(None) => {
                commands.entity(*who).insert(*found);
            }
            Err(_) => {}
        }
    }
    near.spare = Some(batch);
}

pub(crate) fn gather(
    mut near: ResMut<Near>,
    bodies: Query<Snapshot, Answerable>,
    prey: Query<Snapshot, Prey>,
    mut askers: Query<Asker>,
) {
    if near.flying.is_some() {
        return;
    }
    let mut batch = near.spare.take().unwrap_or_default();
    batch.asked.clear();
    for (who, mut seek, at, level, band, soldier) in &mut askers {
        if !seek.asks() {
            continue;
        }
        batch.asked.push(Asked {
            who,
            at: at.0,
            level: level.copied(),
            band: band.map(|band| band.0),
            side: soldier.map(|soldier| soldier.side),
            seek: *seek,
        });
        *seek = Seek::default();
    }
    if batch.asked.is_empty() {
        near.spare = Some(batch);
        return;
    }
    batch.bodies.clear();
    batch.bodies.extend(bodies.iter().map(
        |(who, at, level, band, beast, (downed, surfaced, soldier), health)| {
            let up = health.is_none_or(|health| !health.is_dead());
            Body {
                who,
                at: at.0,
                level: level.copied(),
                band: band.map(|band| band.0),
                // A foe nothing can strike -- a worm under the ground --
                // is no answer: one further off but up would never be
                // found past it.
                foe: up
                    && beast.is_some_and(|beast| {
                        beast.npc.is_realms_enemy()
                            && mmorpg_net::dim2::open_to_blows(beast.npc, surfaced)
                    }),
                side: soldier.filter(|_| up).map(|soldier| soldier.side),
                downed: up && downed,
                prey: false,
                cover: 1.0,
            }
        },
    ));
    // Copied only on a tick something asked after prey: a party, the squads
    // and the troopers are most of the bodies in the world.
    if batch.asked.iter().any(|ask| ask.seek.prey > 0.0) {
        batch.bodies.extend(
            prey.iter()
                .map(|(who, at, level, band, _, _, health)| Body {
                    who,
                    at: at.0,
                    level: level.copied(),
                    band: band.map(|band| band.0),
                    foe: false,
                    side: None,
                    downed: false,
                    prey: health.is_none_or(|health| !health.is_dead()),
                    cover: 1.0,
                }),
        );
    }
    near.flying = Some(bevy_tasker::spawn_quick(async move { batch.answer() }));
}

#[cfg(test)]
mod tests {
    use super::*;
    use rareicon_world::sheet::NpcId;

    /// Who wins by the rule, whatever order it is asked in: of those wanted,
    /// in reach and on the asker's level, the nearest, then the lowest entity.
    fn winner(ask: &Asked, bodies: &[Body], within: f32) -> Option<(Entity, f32)> {
        bodies
            .iter()
            .filter(|body| body.who != ask.who && body.foe)
            .map(|body| (body, body.at.distance(ask.at)))
            .filter(|(_, apart)| *apart <= within)
            .filter(|(body, _)| match (ask.level, body.level) {
                (Some(mine), Some(theirs)) => mine.fights(&theirs),
                _ => true,
            })
            .map(|(body, apart)| (body.who, apart))
            .min_by(|a, b| a.1.total_cmp(&b.1).then(a.0.to_bits().cmp(&b.0.to_bits())))
    }

    /// Bodies on a lattice, so many stand exactly as far off as each other,
    /// and on levels that part them from one asker and not the next: the
    /// nearest of all is often one the asker cannot fight.
    #[test]
    fn who_is_nearest_does_not_hang_on_when_level_is_asked() {
        let mut world = World::new();
        let mut roll = 7_u32;
        let mut next = move |below: u32| {
            roll = roll.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (roll >> 16) % below
        };
        let mut batch = Batch::default();
        for _ in 0..600 {
            let at = Vec2::new(next(40) as f32, next(40) as f32) * 16.0;
            let height = [0.0, 0.5, 3.0, 8.0][next(4) as usize];
            let level = Level {
                at,
                storey: rareicon_world::structures::Storey::GROUND,
                height,
            };
            batch.bodies.push(Body {
                who: world.spawn_empty().id(),
                at,
                level: (next(8) > 0).then_some(level),
                band: None,
                foe: true,
                side: None,
                downed: false,
                prey: false,
                cover: 1.0,
            });
        }
        let within = 96.0;
        let seek = Seek {
            foe: within,
            ..Seek::default()
        };
        batch.asked = batch
            .bodies
            .iter()
            .map(|body| Asked {
                who: body.who,
                at: body.at,
                level: body.level,
                band: None,
                side: None,
                seek,
            })
            .collect();
        let (bodies, asked) = (batch.bodies.clone(), batch.asked.clone());
        let batch = batch.answer();
        let mut passed_over = 0;
        for (ask, (who, sought)) in asked.iter().zip(&batch.found) {
            assert_eq!(*who, ask.who);
            assert_eq!(sought.foe, winner(ask, &bodies, within));
            let closest = bodies
                .iter()
                .filter(|body| body.who != ask.who)
                .map(|body| body.at.distance(ask.at))
                .fold(f32::INFINITY, f32::min);
            passed_over += usize::from(sought.foe.is_none_or(|(_, apart)| apart > closest));
        }
        assert!(passed_over > 50, "levels parted only {passed_over} askers");
    }

    /// Every cell of the square is asked once, ring by ring, however the
    /// square is cut off by the reach.
    #[test]
    fn the_rings_cover_the_square_once() {
        let middle = IVec2::new(3, -2);
        for (low, high) in [
            (middle - IVec2::splat(5), middle + IVec2::splat(5)),
            (middle - IVec2::new(1, 4), middle + IVec2::new(5, 0)),
            (middle, middle),
        ] {
            let rings = (middle - low).max(high - middle).max_element();
            let mut asked: Vec<IVec2> = (0..=rings)
                .flat_map(|ring| ring_of(middle, ring, low, high))
                .collect();
            asked.sort_by_key(|at| (at.y, at.x));
            let square: Vec<IVec2> = (low.y..=high.y)
                .flat_map(|y| (low.x..=high.x).map(move |x| IVec2::new(x, y)))
                .collect();
            assert_eq!(asked, square);
        }
    }

    /// Two armies within a war's chase of each other, and a slime among them,
    /// every body asking the whole field: passing over its own side and
    /// stopping a ring early still gives the one the rule gives.
    #[test]
    fn a_crowded_field_is_answered_as_the_rule_says() {
        let mut world = World::new();
        let mut roll = 11_u32;
        let mut next = move |below: u32| {
            roll = roll.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (roll >> 16) % below
        };
        let mut batch = Batch::default();
        for side in 0..2_u8 {
            for _ in 0..250 {
                let at = Vec2::new(side as f32 * 420.0, 0.0)
                    + Vec2::new(next(160) as f32, next(160) as f32);
                batch.bodies.push(Body {
                    who: world.spawn_empty().id(),
                    at,
                    level: None,
                    band: None,
                    foe: false,
                    side: Some(side),
                    downed: false,
                    prey: false,
                    cover: 1.0,
                });
            }
        }
        batch.bodies.push(Body {
            who: world.spawn_empty().id(),
            at: Vec2::new(300.0, 80.0),
            level: None,
            band: None,
            foe: true,
            side: None,
            downed: false,
            prey: false,
            cover: 1.0,
        });
        let within = 480.0;
        let seek = Seek {
            foe: within,
            ..Seek::default()
        };
        batch.asked = batch
            .bodies
            .iter()
            .map(|body| Asked {
                who: body.who,
                at: body.at,
                level: None,
                band: None,
                side: body.side,
                seek,
            })
            .collect();
        let (bodies, asked) = (batch.bodies.clone(), batch.asked.clone());
        let batch = batch.answer();
        for (ask, (_, sought)) in asked.iter().zip(&batch.found) {
            let theirs: Vec<Body> = bodies
                .iter()
                .map(|body| Body {
                    foe: body.foe || ask.side.zip(body.side).is_some_and(|(us, them)| us != them),
                    ..*body
                })
                .collect();
            assert_eq!(sought.foe, winner(ask, &theirs, within));
        }
    }

    /// One body walked across a hundred cells leaves the grid holding the one
    /// it is in, not every one it passed through.
    #[test]
    fn the_grid_forgets_where_nobody_stands() {
        let mut batch = Batch::default();
        for step in 0..100 {
            batch.bodies.clear();
            batch.bodies.push(Body {
                who: Entity::PLACEHOLDER,
                at: Vec2::new(step as f32 * CELL, 0.0),
                level: None,
                band: None,
                foe: true,
                side: None,
                downed: false,
                prey: false,
                cover: 1.0,
            });
            batch = batch.answer();
        }
        assert!(batch.grid.len() <= 2, "{} cells kept", batch.grid.len());
    }

    #[test]
    fn cover_hides_a_foe_from_afar_and_never_from_arm_s_length() {
        let reach = rareicon_world::sheet::GUARD_REACH;
        let ask = Asked {
            who: Entity::PLACEHOLDER,
            at: Vec2::ZERO,
            level: None,
            band: None,
            side: None,
            seek: Seek::default(),
        };
        let found = |at: Vec2, within: f32, cover: f32| {
            let mut batch = Batch::default();
            batch.bodies.push(Body {
                who: Entity::from_raw_u32(7).unwrap(),
                at,
                level: None,
                band: None,
                foe: true,
                side: None,
                downed: false,
                prey: false,
                cover,
            });
            batch.grid.entry((cell_of(at), 0)).or_default().push(0);
            batch.kinds.push(0);
            batch
                .nearest(&ask, within, true, None, |body| body.foe)
                .is_some()
        };
        assert!(found(Vec2::new(200.0, 0.0), 256.0, 1.0));
        assert!(
            !found(Vec2::new(200.0, 0.0), 256.0, 0.5),
            "the trees hid nothing"
        );
        assert!(
            found(Vec2::new(reach - 1.0, 0.0), reach, 0.5),
            "a foe in the trees at arm's length was not there to strike"
        );
    }

    fn field() -> App {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, NearPlugin));
        app.world_mut().resource_mut::<Near>().waits = true;
        app
    }

    fn tick(app: &mut App) {
        app.world_mut()
            .resource_mut::<Time<Fixed>>()
            .advance_by(std::time::Duration::from_secs_f32(1.0 / 30.0));
        app.world_mut().run_schedule(FixedUpdate);
        app.world_mut().flush();
    }

    fn foe(app: &mut App, at: Vec2) -> Entity {
        app.world_mut()
            .spawn((
                Beast {
                    npc: NpcId::of("demonic-slime"),
                    born: IVec2::ZERO,
                    brood: 0,
                },
                Position(at),
                Health::full(10),
            ))
            .id()
    }

    fn asking(app: &mut App, at: Vec2, seek: Seek) -> Entity {
        app.world_mut().spawn((Position(at), seek)).id()
    }

    #[test]
    fn the_nearest_foe_within_reach_is_found_and_none_beyond() {
        let mut app = field();
        let near = foe(&mut app, Vec2::new(50.0, 0.0));
        foe(&mut app, Vec2::new(90.0, 0.0));
        foe(&mut app, Vec2::new(500.0, 0.0));
        let scout = asking(
            &mut app,
            Vec2::ZERO,
            Seek {
                foe: 100.0,
                ..default()
            },
        );
        let far = asking(
            &mut app,
            Vec2::new(-1000.0, 0.0),
            Seek {
                foe: 100.0,
                ..default()
            },
        );
        tick(&mut app);
        tick(&mut app);
        let sought = |who| *app.world().get::<Sought>(who).unwrap();
        assert_eq!(sought(scout).foe.map(|(who, _)| who), Some(near));
        assert_eq!(sought(far).foe, None);
    }

    /// The watch goes for whatever strikes first, of any faction: a worm is
    /// wildlife, and was passed over while it bit. Under the ground it is no
    /// answer, as nothing can strike it there.
    #[test]
    fn a_surfaced_worm_is_a_foe_and_a_buried_one_is_not() {
        let mut app = field();
        let worm = |app: &mut App, at: Vec2| {
            app.world_mut()
                .spawn((
                    Beast {
                        npc: NpcId::of("garden-worm"),
                        born: IVec2::ZERO,
                        brood: 0,
                    },
                    Position(at),
                    Health::full(10),
                ))
                .id()
        };
        let buried = worm(&mut app, Vec2::new(20.0, 0.0));
        let up = worm(&mut app, Vec2::new(60.0, 0.0));
        app.world_mut().entity_mut(up).insert(Surfaced);
        let scout = asking(
            &mut app,
            Vec2::ZERO,
            Seek {
                foe: 100.0,
                ..default()
            },
        );
        tick(&mut app);
        tick(&mut app);
        let found = app
            .world()
            .get::<Sought>(scout)
            .unwrap()
            .foe
            .map(|(who, _)| who);
        assert_eq!(found, Some(up), "buried {buried:?}");
    }

    #[test]
    fn a_downed_mate_is_found_only_in_the_asker_s_band() {
        let mut app = field();
        let (ours, theirs) = (
            app.world_mut().spawn_empty().id(),
            app.world_mut().spawn_empty().id(),
        );
        let stranger = app
            .world_mut()
            .spawn((
                Position(Vec2::new(5.0, 0.0)),
                InBand(theirs),
                Downed::at(rareicon_world::WorldTime::default()),
            ))
            .id();
        let mate = app
            .world_mut()
            .spawn((
                Position(Vec2::new(30.0, 0.0)),
                InBand(ours),
                Downed::at(rareicon_world::WorldTime::default()),
            ))
            .id();
        let scout = app
            .world_mut()
            .spawn((
                Position(Vec2::ZERO),
                InBand(ours),
                Seek {
                    downed_mate: 64.0,
                    ..default()
                },
            ))
            .id();
        tick(&mut app);
        tick(&mut app);
        let found = app
            .world()
            .get::<Sought>(scout)
            .unwrap()
            .downed_mate
            .map(|(who, _)| who);
        assert_eq!(found, Some(mate));
        assert_ne!(found, Some(stranger));
    }

    #[test]
    fn each_batch_taken_back_is_counted_with_its_ticks_out() {
        let mut app = field();
        foe(&mut app, Vec2::new(10.0, 0.0));
        let scout = asking(&mut app, Vec2::ZERO, Seek::default());
        for _ in 0..4 {
            app.world_mut().get_mut::<Seek>(scout).unwrap().foe(50.0);
            tick(&mut app);
        }
        let near = app.world().resource::<Near>();
        assert_eq!((near.answered, near.worst_gap), (3, 1));
    }

    #[test]
    fn an_ask_is_answered_once_and_must_be_asked_again() {
        let mut app = field();
        foe(&mut app, Vec2::new(10.0, 0.0));
        let scout = asking(
            &mut app,
            Vec2::ZERO,
            Seek {
                foe: 50.0,
                ..default()
            },
        );
        tick(&mut app);
        assert_eq!(
            *app.world().get::<Seek>(scout).unwrap(),
            Seek::default(),
            "not cleared"
        );
    }

    #[test]
    fn a_foe_under_the_ground_is_passed_over_for_one_up() {
        let mut app = field();
        let worm = app
            .world_mut()
            .spawn((
                Beast {
                    npc: NpcId::of("garden-worm"),
                    born: IVec2::ZERO,
                    brood: 0,
                },
                Position(Vec2::new(5.0, 0.0)),
                Health::full(10),
            ))
            .id();
        let up = foe(&mut app, Vec2::new(40.0, 0.0));
        let scout = asking(
            &mut app,
            Vec2::ZERO,
            Seek {
                foe: 100.0,
                ..default()
            },
        );
        tick(&mut app);
        tick(&mut app);
        let found = app
            .world()
            .get::<Sought>(scout)
            .unwrap()
            .foe
            .map(|(who, _)| who);
        assert_ne!(found, Some(worm), "a burrowed worm was answered");
        assert_eq!(found, Some(up));
    }

    #[test]
    fn prey_is_a_body_on_its_feet_and_never_a_creature() {
        let mut app = field();
        foe(&mut app, Vec2::new(5.0, 0.0));
        app.world_mut().spawn((
            mmorpg_net::PlayerId(1),
            Position(Vec2::new(10.0, 0.0)),
            Downed::at(rareicon_world::WorldTime::default()),
        ));
        let standing = app
            .world_mut()
            .spawn((mmorpg_net::PlayerId(2), Position(Vec2::new(40.0, 0.0))))
            .id();
        let slime = asking(
            &mut app,
            Vec2::ZERO,
            Seek {
                prey: 100.0,
                ..default()
            },
        );
        tick(&mut app);
        tick(&mut app);
        let found = app
            .world()
            .get::<Sought>(slime)
            .unwrap()
            .prey
            .map(|(who, _)| who);
        assert_eq!(
            found,
            Some(standing),
            "a creature or a body on the ground was prey"
        );
    }

    #[test]
    fn a_soldier_s_foe_is_the_other_side_and_never_its_own() {
        let mut app = field();
        let soldier = |app: &mut App, side, at| {
            app.world_mut()
                .spawn((Soldier { side, squad: 0 }, Position(at), Health::full(10)))
                .id()
        };
        soldier(&mut app, 0, Vec2::new(10.0, 0.0));
        let enemy = soldier(&mut app, 1, Vec2::new(40.0, 0.0));
        let asking = asking(
            &mut app,
            Vec2::ZERO,
            Seek {
                foe: 100.0,
                ..default()
            },
        );
        app.world_mut()
            .entity_mut(asking)
            .insert(Soldier { side: 0, squad: 1 });
        tick(&mut app);
        tick(&mut app);
        assert_eq!(
            app.world()
                .get::<Sought>(asking)
                .unwrap()
                .foe
                .map(|(who, _)| who),
            Some(enemy)
        );
    }

    /// A tile in a wood and one in the open, on ground laid for the asking.
    fn a_wood_and_the_open() -> (Vec2, Vec2) {
        use rareicon_world::chunk::{CHUNK_TILES, ChunkCoord, TILE_SIZE};
        let centre = |tile: IVec2| (tile.as_vec2() + 0.5) * TILE_SIZE as f32;
        (0..64)
            .find_map(|n| {
                let at = ChunkCoord(IVec2::new(n % 8 - 4, n / 8 - 4) * 2);
                let patch = std::sync::Arc::new(rareicon_world::height::Patch::of(at));
                let span = CHUNK_TILES as i32;
                let tiles =
                    (0..span * span).map(|n| at.origin_tile() + IVec2::new(n % span, n / span));
                let wood = tiles
                    .clone()
                    .find(|tile| patch.wooded(*tile) == Some(true))?;
                let open = tiles
                    .clone()
                    .find(|tile| patch.wooded(*tile) == Some(false))?;
                let mut left = vec![patch];
                while !left.is_empty() {
                    left = rareicon_world::laid::lay(left);
                }
                Some((centre(wood), centre(open)))
            })
            .expect("no chunk near the origin has a wood and open ground both")
    }

    /// Cover is read off where each body stands as the batch is answered, for
    /// a soldier asking after the other side as for a creature after prey.
    #[test]
    fn a_wood_hides_a_foe_from_a_creature_as_from_a_soldier() {
        let (wood, open) = a_wood_and_the_open();
        let cover = rareicon_world::rule::cover_share(wood);
        assert!(cover < 1.0);
        assert_eq!(rareicon_world::rule::cover_share(open), 1.0);
        let within = 256.0;
        let apart = within * (1.0 + cover) / 2.0;
        assert!(apart > AT_ARMS);
        let soldier_finds = |there: Vec2| {
            let mut app = field();
            let foe = app
                .world_mut()
                .spawn((
                    Soldier { side: 1, squad: 0 },
                    Position(there),
                    Health::full(10),
                ))
                .id();
            let asker = asking(
                &mut app,
                there - Vec2::X * apart,
                Seek {
                    foe: within,
                    ..default()
                },
            );
            app.world_mut()
                .entity_mut(asker)
                .insert(Soldier { side: 0, squad: 0 });
            tick(&mut app);
            tick(&mut app);
            app.world()
                .get::<Sought>(asker)
                .unwrap()
                .foe
                .map(|(who, _)| who)
                == Some(foe)
        };
        let creature_finds = |there: Vec2| {
            let mut app = field();
            let prey = app
                .world_mut()
                .spawn((mmorpg_net::PlayerId(1), Position(there)))
                .id();
            let slime = asking(
                &mut app,
                there - Vec2::X * apart,
                Seek {
                    prey: within,
                    ..default()
                },
            );
            tick(&mut app);
            tick(&mut app);
            app.world()
                .get::<Sought>(slime)
                .unwrap()
                .prey
                .map(|(who, _)| who)
                == Some(prey)
        };
        assert!(soldier_finds(open), "a soldier missed a foe in the open");
        assert!(!soldier_finds(wood), "a soldier saw through the trees");
        assert!(creature_finds(open), "a creature missed prey in the open");
        assert!(!creature_finds(wood), "a creature saw through the trees");
    }

    #[test]
    fn two_as_near_go_to_the_lower_entity() {
        let mut app = field();
        let one = foe(&mut app, Vec2::new(20.0, 0.0));
        let two = foe(&mut app, Vec2::new(-20.0, 0.0));
        let scout = asking(
            &mut app,
            Vec2::ZERO,
            Seek {
                foe: 50.0,
                ..default()
            },
        );
        tick(&mut app);
        tick(&mut app);
        let lower = if one.to_bits() < two.to_bits() {
            one
        } else {
            two
        };
        assert_eq!(
            app.world()
                .get::<Sought>(scout)
                .unwrap()
                .foe
                .map(|(who, _)| who),
            Some(lower)
        );
    }
}
