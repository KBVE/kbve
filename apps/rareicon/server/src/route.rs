//! Which way a body with no keys walks, and when it has stopped getting
//! anywhere.

use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use bevy::tasks::block_on;
use bevy_tasker::SpawnedTask;
use lightyear::input::native::prelude::ActionState;
use mmorpg_net::PlayerId;
use mmorpg_net::TICK_HZ;
use mmorpg_net::dim2::{Companion, Driven, FEET, PlayerInput, Storey};
use rareicon_world::WorldTime;
use rareicon_world::view::View;

use crate::companions::kin;
use rareicon_world::chunk::{ChunkCoord, TILE_SIZE, world_to_tile};
use rareicon_world::estate::Town;
use rareicon_world::height::Patch;
use rareicon_world::nav::Course;
use rareicon_world::route::{Field, ROUTE_CAP, Unknown, Walker, blocked, budget};
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, RwLock, RwLockReadGuard, RwLockWriteGuard};

/// Fields kept, the least lately used let go first. A war's squads each walk
/// to their own places at once, and at 32 a field still being walked was let
/// go, its walker turned onto the straight line into a wall and back. Each is
/// at most [`ROUTE_CAP`] tiles round its goal.
const KEPT: usize = 128;

/// Spreads started per tick, across every walker on the server: up to
/// fourteen milliseconds each, on the compute pool, so this only keeps a
/// crowd from queueing more than it gets through. A walker still waiting
/// walks the straight line.
const SPREADS_PER_TICK: u32 = 4;

/// Tiles a goal may have moved and still be headed for by the field spread for
/// where it was. A follower's place moves with its owner a tile at a time, and
/// a spread for every one of those is a spread every few ticks for nothing:
/// the way up a cliff to a place is the way up it to the place beside.
const NEAR_ENOUGH: i32 = 2;

/// Courses kept, for goals past a field's reach.
const COURSES_KEPT: usize = 64;

/// Courses started per tick, for [`SPREADS_PER_TICK`]'s reason.
const COURSES_PER_TICK: u32 = 2;

/// Regions one course may look at: well past a province, and short of the
/// whole world for a goal no way reaches.
const COURSE_REGIONS: usize = 512;

/// A field kept, and when it was last walked by.
struct Kept {
    tile: IVec2,
    walker: Walker,
    spent: u32,
    used: AtomicU64,
    field: Mutex<Field>,
}

impl Kept {
    #[cfg(test)]
    fn field(&mut self) -> &mut Field {
        self.field.get_mut().unwrap_or_else(PoisonError::into_inner)
    }
}

/// A course being worked out on the pool.
type Charting = (IVec2, Walker, ChunkCoord, SpawnedTask<Option<Course>>);

/// A course by its goal tile and walker, and the chunk of whoever asked.
type Charted = (IVec2, Walker, Option<Course>, ChunkCoord);

/// A field being spread on the pool, and the budget it was asked on.
type Spreading = (IVec2, Walker, u32, SpawnedTask<Option<Field>>);

/// Fields and courses by the goal tile they lead to and who they are for.
/// Asked from every walker at once: `navigate` steps its bodies in parallel.
#[derive(Resource, Default)]
pub struct Routes {
    fields: RwLock<Vec<Kept>>,
    /// Courses by the goal tile they lead to and who they are for, oldest
    /// first, with the chunk of whoever asked; `None` for a goal no course
    /// was found to, which stands only for starts in that chunk.
    courses: RwLock<Vec<Charted>>,
    charting: Mutex<Vec<Charting>>,
    courses_left: AtomicU32,
    /// `None` for a spread that went without a province another worker was
    /// laying out, and is spread again when next asked.
    working: Mutex<Vec<Spreading>>,
    spreads_left: AtomicU32,
    /// Towns whose streets are being worked out on the pool.
    mapping: Mutex<Vec<(Town, SpawnedTask<()>)>>,
    /// Counts every use of a field, for which was least lately used.
    uses: AtomicU64,
    /// Off the tick, in a running server. Not in a test's app, which ticks
    /// far faster than a worker finishes and would walk the straight line for
    /// ticks the field had long since answered.
    on_workers: bool,
}

fn read<T>(lock: &RwLock<T>) -> RwLockReadGuard<'_, T> {
    lock.read().unwrap_or_else(PoisonError::into_inner)
}

fn write<T>(lock: &RwLock<T>) -> RwLockWriteGuard<'_, T> {
    lock.write().unwrap_or_else(PoisonError::into_inner)
}

fn lock<T>(lock: &Mutex<T>) -> MutexGuard<'_, T> {
    lock.lock().unwrap_or_else(PoisonError::into_inner)
}

/// One of a tick's allowance, if any is left.
fn spend(left: &AtomicU32) -> bool {
    left.try_update(Ordering::Relaxed, Ordering::Relaxed, |left| {
        left.checked_sub(1)
    })
    .is_ok()
}

impl Routes {
    /// Which way to go from `at` to reach `goal`, as a unit vector: the
    /// straight line unless something is in the way or the last stride came
    /// up short, then the route's once one is worked out.
    #[cfg(test)]
    pub fn heading(&self, at: Vec2, goal: Vec2, headway: &mut Headway) -> Vec2 {
        self.heading_on(at, Storey::GROUND, goal, headway)
    }

    /// [`Routes::heading`] for a walker on `storey`: straight on a stair or a
    /// house's upper floor, which a route laid over the ground knows nothing
    /// of; see `structures::walks_straight`.
    pub fn heading_on(&self, at: Vec2, storey: Storey, goal: Vec2, headway: &mut Headway) -> Vec2 {
        let widens = headway.stall.widens(goal);
        // Along the streets until a stride toward the goal comes up short --
        // a stall, a bench -- and from then on by the tile router.
        let street = match storey == Storey::GROUND {
            true => match self.street(at, goal) {
                Ok(street) => street,
                // A tick or two in a line until the streets come.
                Err(()) if !headway.routed(goal) => return (goal - at).normalize_or_zero(),
                Err(()) => None,
            },
            false => None,
        };
        let goal = match headway.routed(goal) {
            false => street.unwrap_or(goal),
            true => goal,
        };
        // Divided rather than normalised, which is what every walker here did
        // before and lands a pace on exactly the speed it was given.
        let toward_of = |goal: Vec2| {
            let toward = goal - at;
            let away = toward.length();
            match away > 0.0 {
                true => toward / away,
                false => Vec2::ZERO,
            }
        };
        let straight = toward_of(goal);
        // The line is sampled a tile at a time and a stride leads with its
        // feet, so a corner of rock can be missed by the one and not the
        // other. The stride is the one that is right.
        if rareicon_world::structures::walks_straight(at, storey)
            || (!headway.routed(goal) && !headway.blocked(at, goal))
        {
            return straight;
        }
        // Until the field comes, a line through a tower's door would leave
        // the walker at the foot of its stair, with no way out on the far side.
        let meanwhile = match street {
            Some(street) if rareicon_world::route::crosses_tower(at, goal) => toward_of(street),
            _ => straight,
        };
        // Past what a field reaches, by the course a region at a time: the
        // field then only has to find the next of its points.
        let goal = match at.distance(goal) > ROUTE_CAP as f32 {
            true => self.waypoint(at, goal, Walker::Folk).unwrap_or(goal),
            false => goal,
        };
        // A field short of the walker is a route dearer than its cap, however
        // near the goal is in a line: by the course, then, as past the cap. Left
        // to the line, a baker by the oven stood between a street leading west
        // and home lying north-east, a tile apart.
        let tile = world_to_tile(goal);
        let near = (world_to_tile(at) - tile).abs().max_element() <= NEAR_ENOUGH;
        // A field kept for a goal beside this one leads to that one's tile:
        // walked by it over the last tiles, a body went back and forth across
        // the tile between until it gave up.
        let led = self.field(tile, budget(at, goal, &Unknown) * widens, |field| {
            match near && field.reach(goal) != Some(0) && !headway.blocked(at, goal) {
                true => None,
                false => Some(field.ahead(at, FEET)),
            }
        });
        let ahead = match led {
            Some(None) => return straight,
            Some(Some(ahead)) => ahead,
            None => None,
        };
        ahead
            .or_else(|| {
                let via = self.waypoint(at, goal, Walker::Folk)?;
                let wants = budget(at, via, &Unknown) * widens;
                self.field(world_to_tile(via), wants, |field| field.ahead(at, FEET))?
            })
            .unwrap_or(meanwhile)
    }

    /// The next point along a town's streets, `Err` while they are being
    /// worked out.
    fn street(&self, at: Vec2, goal: Vec2) -> Result<Option<Vec2>, ()> {
        if !self.on_workers {
            return Ok(rareicon_world::streets::waypoint(at, goal));
        }
        rareicon_world::streets::waypoint_made(at, goal).map_err(|town| {
            let mut mapping = lock(&self.mapping);
            if !mapping.iter().any(|(had, _)| *had == town) {
                let task = bevy_tasker::spawn(async move {
                    rareicon_world::streets::graph(town);
                });
                mapping.push((town, task));
            }
        })
    }

    /// Whether a walker nobody has found ground under waits for it, rather
    /// than working it out on the tick; `movement` has it worked out.
    pub(crate) fn waits_for_ground(&self, at: Vec2) -> bool {
        self.on_workers && !crate::movement::chunks_round(at).all(rareicon_world::levels_worked)
    }

    /// Where to walk next for `goal` from `at`: the furthest point of the
    /// course to it that can be walked to straight, or the nearest one where
    /// none can. `None` while the course is worked out, or where there is none.
    pub fn waypoint(&self, at: Vec2, goal: Vec2, walker: Walker) -> Option<Vec2> {
        let tile = world_to_tile(goal);
        let from = ChunkCoord::from_world(at);
        let mine = |had: &IVec2, who: &Walker| {
            let off = (*had - tile).abs();
            off.x.max(off.y) <= NEAR_ENOUGH && *who == walker
        };
        {
            let courses = read(&self.courses);
            if let Some((_, _, course, _)) = courses.iter().find(|(had, who, course, asked)| {
                mine(had, who) && (course.is_some() || *asked == from)
            }) {
                let through = &course.as_ref()?.through;
                return through
                    .iter()
                    .rev()
                    .find(|point| !blocked(at, **point, &Unknown))
                    .or_else(|| {
                        through.iter().min_by(|a, b| {
                            a.distance_squared(at).total_cmp(&b.distance_squared(at))
                        })
                    })
                    .copied();
            }
        }
        let mut charting = lock(&self.charting);
        let under_way = charting.iter().any(|(had, who, ..)| mine(had, who));
        if !under_way && spend(&self.courses_left) {
            if self.on_workers {
                let task = bevy_tasker::spawn(async move {
                    rareicon_world::settle::network::building_whole(|| {
                        rareicon_world::nav::course(at, goal, walker, COURSE_REGIONS)
                    })
                    .ok()
                    .flatten()
                });
                charting.push((tile, walker, from, task));
            } else {
                drop(charting);
                let course = rareicon_world::nav::course(at, goal, walker, COURSE_REGIONS);
                self.chart(tile, walker, from, course);
                return self.waypoint(at, goal, walker);
            }
        }
        None
    }

    fn chart(&self, tile: IVec2, walker: Walker, from: ChunkCoord, course: Option<Course>) {
        let mut courses = write(&self.courses);
        let found = course.is_some();
        courses.retain(|(had, who, kept, asked)| {
            (*had, *who) != (tile, walker) || (!found && (kept.is_some() || *asked != from))
        });
        if courses.len() >= COURSES_KEPT {
            courses.remove(0);
        }
        courses.push((tile, walker, course, from));
    }

    /// `then` given a field leading to `tile` spread on at least `wants` for
    /// whoever goes indoors, or `None` while this tick's spreads are spent
    /// and none is kept.
    pub fn field<T>(
        &self,
        tile: IVec2,
        wants: u32,
        then: impl FnOnce(&mut Field) -> T,
    ) -> Option<T> {
        self.field_for(tile, wants, Walker::Folk, then)
    }

    /// [`Routes::field`] for `walker`: a beast's goes round a house rather
    /// than in at its door, and is kept apart from the party's to the same
    /// tile.
    pub fn field_for<T>(
        &self,
        tile: IVec2,
        wants: u32,
        walker: Walker,
        then: impl FnOnce(&mut Field) -> T,
    ) -> Option<T> {
        let mine = |had: &IVec2, who: &Walker| {
            let off = (*had - tile).abs();
            off.x.max(off.y) <= NEAR_ENOUGH && *who == walker
        };
        {
            let fields = read(&self.fields);
            if let Some(kept) = fields
                .iter()
                .find(|kept| mine(&kept.tile, &kept.walker) && kept.spent >= wants)
            {
                return Some(self.walk(kept, then));
            }
        }
        let mut working = lock(&self.working);
        let under_way = working
            .iter()
            .any(|(had, who, spent, _)| mine(had, who) && *spent >= wants);
        if !under_way && spend(&self.spreads_left) {
            if self.on_workers {
                let task = bevy_tasker::spawn(async move {
                    rareicon_world::settle::network::building_whole(|| {
                        Field::spread_for(tile, wants, &Unknown, walker)
                    })
                    .ok()
                });
                working.push((tile, walker, wants, task));
            } else {
                drop(working);
                let field = Field::spread_for(tile, wants, &Unknown, walker);
                self.file(tile, walker, wants, field);
            }
        }
        // One spread on a smaller budget is still the right way home while the
        // fuller one is worked out.
        let fields = read(&self.fields);
        fields
            .iter()
            .filter(|kept| mine(&kept.tile, &kept.walker))
            .max_by_key(|kept| (kept.spent >= wants, kept.used.load(Ordering::Relaxed)))
            .map(|kept| self.walk(kept, then))
    }

    fn walk<T>(&self, kept: &Kept, then: impl FnOnce(&mut Field) -> T) -> T {
        let now = self.uses.fetch_add(1, Ordering::Relaxed);
        kept.used.store(now, Ordering::Relaxed);
        then(&mut lock(&kept.field))
    }

    fn file(&self, tile: IVec2, walker: Walker, wants: u32, field: Field) {
        let mut fields = write(&self.fields);
        // Two spreads to one tile land in either order.
        let same = |kept: &Kept| (kept.tile, kept.walker) == (tile, walker);
        if fields.iter().any(|kept| same(kept) && kept.spent > wants) {
            return;
        }
        fields.retain(|kept| !same(kept));
        if fields.len() >= KEPT
            && let Some(least) =
                (0..fields.len()).min_by_key(|&which| fields[which].used.load(Ordering::Relaxed))
        {
            fields.remove(least);
        }
        // What it was asked for rather than what it reached: a field that ran
        // out of ground short of its budget is still the most that budget buys.
        fields.push(Kept {
            tile,
            walker,
            spent: wants,
            used: AtomicU64::new(self.uses.fetch_add(1, Ordering::Relaxed)),
            field: Mutex::new(field),
        });
    }

    /// Files whatever the pool has finished. Polls, never waits.
    fn land(&mut self) {
        self.mapping
            .get_mut()
            .unwrap_or_else(PoisonError::into_inner)
            .retain(|(_, task)| !task.is_finished());
        let mut charting = std::mem::take(
            self.charting
                .get_mut()
                .unwrap_or_else(PoisonError::into_inner),
        );
        let mut at = 0;
        while at < charting.len() {
            if !charting[at].3.is_finished() {
                at += 1;
                continue;
            }
            let (tile, walker, from, task) = charting.swap_remove(at);
            self.chart(tile, walker, from, block_on(task));
        }
        *self
            .charting
            .get_mut()
            .unwrap_or_else(PoisonError::into_inner) = charting;
        let mut working = std::mem::take(
            self.working
                .get_mut()
                .unwrap_or_else(PoisonError::into_inner),
        );
        let mut at = 0;
        while at < working.len() {
            if !working[at].3.is_finished() {
                at += 1;
                continue;
            }
            let (tile, walker, wants, task) = working.swap_remove(at);
            if let Some(field) = block_on(task) {
                self.file(tile, walker, wants, field);
            }
        }
        *self
            .working
            .get_mut()
            .unwrap_or_else(PoisonError::into_inner) = working;
    }

    /// The fields kept, for a test to look into.
    #[cfg(test)]
    fn kept(&mut self) -> &mut Vec<Kept> {
        self.fields
            .get_mut()
            .unwrap_or_else(PoisonError::into_inner)
    }
}

impl Routes {
    /// Every field dropped, for what is built has changed under them.
    pub fn forget(&mut self) {
        self.fields
            .get_mut()
            .unwrap_or_else(PoisonError::into_inner)
            .clear();
        self.courses
            .get_mut()
            .unwrap_or_else(PoisonError::into_inner)
            .clear();
        for (.., task) in self
            .charting
            .get_mut()
            .unwrap_or_else(PoisonError::into_inner)
            .drain(..)
        {
            task.detach();
        }
        // Spread over what was there before, too: left to finish and thrown
        // away when it lands, rather than cancelled half spread.
        for (.., task) in self
            .working
            .get_mut()
            .unwrap_or_else(PoisonError::into_inner)
            .drain(..)
        {
            task.detach();
        }
    }
}

/// Every tick's allowance of spreads, and the ones the pool has finished,
/// before anybody walks.
fn refill(mut routes: ResMut<Routes>) {
    routes.land();
    *routes.spreads_left.get_mut() = SPREADS_PER_TICK;
    *routes.courses_left.get_mut() = COURSES_PER_TICK;
}

/// Ticks between looks at which chunks the walkers are in.
const LAYS_EVERY: u32 = 16;

/// Chunks worked out on workers at once.
const LAYING_AT_ONCE: usize = 32;

/// Chunks out from a walker's own that are laid: a line to a goal across a
/// village runs two chunks.
const LAID_ROUND: i32 = 2;

/// What the ground under the walkers is being laid from.
#[derive(Default)]
struct Laying {
    tick: u32,
    wanted: bevy::platform::collections::HashSet<ChunkCoord>,
    /// Each a chunk, or the province it went without.
    building: Vec<(ChunkCoord, SpawnedTask<Result<Patch, IVec2>>)>,
    /// Worked out while the client was laying, for the next tick.
    unlaid: Vec<Arc<Patch>>,
}

/// The chunks every awake walker is in, and those round them, laid for
/// every line asked of the ground: see [`rareicon_world::laid`]. Worked out
/// on workers and laid when done; a chunk somebody else laid -- a host's
/// client -- is not worked out again.
fn lay_ground(
    routes: Res<Routes>,
    mut laying: Local<Laying>,
    walkers: Query<
        &mmorpg_net::dim2::Position,
        (
            With<crate::navigate::Navigating>,
            Without<crate::dormant::Dormant>,
        ),
    >,
) {
    if !routes.on_workers {
        return;
    }
    let laying = &mut *laying;
    let mut done = std::mem::take(&mut laying.unlaid);
    let mut at = 0;
    while at < laying.building.len() {
        if !laying.building[at].1.is_finished() {
            at += 1;
            continue;
        }
        let (_, task) = laying.building.swap_remove(at);
        // A chunk worked out while another worker laid out a province's roads
        // is roadless there and never laid: asked again on the next look.
        if let Ok(patch) = block_on(task) {
            done.push(Arc::new(patch));
        }
    }
    laying.unlaid = rareicon_world::laid::lay(done);
    laying.tick = laying.tick.wrapping_add(1);
    if !laying.tick.is_multiple_of(LAYS_EVERY) {
        return;
    }
    laying.wanted.clear();
    for at in &walkers {
        let chunk = ChunkCoord::from_world(at.0);
        for y in -LAID_ROUND..=LAID_ROUND {
            for x in -LAID_ROUND..=LAID_ROUND {
                laying.wanted.insert(ChunkCoord(chunk.0 + IVec2::new(x, y)));
            }
        }
    }
    for chunk in &laying.wanted {
        if laying.building.len() >= LAYING_AT_ONCE {
            break;
        }
        if rareicon_world::laid::get(*chunk).is_some()
            || laying.building.iter().any(|(had, _)| had == chunk)
        {
            continue;
        }
        let chunk = *chunk;
        let task = bevy_tasker::spawn(async move {
            rareicon_world::settle::network::building_whole(|| Patch::of(chunk))
        });
        laying.building.push((chunk, task));
    }
}

/// Ticks inside half a tile with a velocity before a walker is taken to be
/// stuck: [`rareicon_world::steer::GIVES_UP_SECS`] of this end's fixed ticks.
#[cfg(test)]
pub const STALLS_AFTER: u32 = TICK_HZ as u32;

/// One of this end's ticks, in seconds: what a walker counts as stalled for.
const TICK_SECS: f32 = 1.0 / TICK_HZ as f32;

/// Where a walker stopped getting anywhere, what it was after if it gave that
/// up, and whether the route rather than the straight line was walking it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Halt {
    pub at: Vec2,
    pub goal: Option<Vec2>,
    pub routed: bool,
}

/// Where a walker last got to, and how long it has been trying to leave it.
/// Off the body, as a goal that moves would restart any count of "not
/// nearer".
#[derive(Component, Debug)]
pub struct Headway {
    /// Where it last got to and what it gave up on, by the rule the client's
    /// walkers keep too.
    stall: rareicon_world::steer::Stall,
    routed_to: Option<Vec2>,
    /// The last time it stopped getting anywhere, until [`crate::stuck`] has
    /// taken it.
    halted: Option<Halt>,
    /// How the party's owner is looking at the ground, so a gate's rock is
    /// walked round where their screen draws it; see [`look`]. Anybody else's
    /// is where every client draws it, or a goblin is held by rock nobody
    /// sees and walks through the rock they do.
    seen: View,
    /// Whom it walks after, if anybody; see [`Headway::after`].
    after: Option<Entity>,
    /// Whether the straight line to a goal was blocked, from which tile, under
    /// which estate, and for how many more ticks the answer is taken as is.
    line: Option<(Line, u8, bool)>,
}

/// What [`Headway::line`] was asked about.
type Line = (IVec2, Vec2, rareicon_world::estate::Stamp);

/// Ticks a walker on one tile takes its last answer about the straight line:
/// asked every tick, it was most of what every walker in the world cost.
const LINE_KEPT: u8 = 8;

impl Default for Headway {
    fn default() -> Self {
        Self {
            stall: rareicon_world::steer::Stall::default(),
            routed_to: None,
            halted: None,
            seen: rareicon_world::view::DRAWN,
            after: None,
            line: None,
        }
    }
}

impl Headway {
    /// [`blocked`] from `at` to `goal`, as last answered while the walker has
    /// stood on the tile it stands on, for that goal under that estate, for
    /// up to [`LINE_KEPT`] ticks.
    fn blocked(&mut self, at: Vec2, goal: Vec2) -> bool {
        let asked = (world_to_tile(at), goal, rareicon_world::estate::stamp());
        if let Some((was, left, answer)) = &mut self.line
            && *was == asked
            && *left > 0
        {
            *left -= 1;
            return *answer;
        }
        let answer = blocked(at, goal, &Unknown);
        self.line = Some((asked, LINE_KEPT, answer));
        answer
    }

    /// Counts a tick of trying to walk from `at`, and says whether the walker
    /// has stopped getting anywhere.
    pub fn stuck(&mut self, at: Vec2) -> bool {
        let was = self.stall.is_stuck();
        let stuck = self.stall.stuck(at, TICK_SECS);
        // Once a stall, not once a tick: a walker that drops its job goes on
        // being asked with the count already past.
        if stuck && !was {
            self.halted = Some(Halt {
                at: self.stall.since(),
                goal: None,
                routed: self.routed_to.is_some(),
            });
        }
        stuck
    }

    /// Whether a walker just stuck on its way to `goal` tries the route once
    /// more on a larger budget. Only where the way is blocked: one held by a
    /// crowd on open ground has no longer way to find.
    pub fn retries(&mut self, at: Vec2, storey: Storey, goal: Vec2) -> bool {
        let retries = !rareicon_world::structures::walks_straight(at, storey)
            && self.blocked(at, goal)
            && self.stall.retries(goal);
        if retries {
            self.halted = None;
            self.routed_to = Some(goal);
        }
        retries
    }

    /// Where it last stopped getting anywhere, once.
    pub fn halted(&mut self) -> Option<Halt> {
        self.halted.take()
    }

    /// A walker standing where it meant to is not stuck, however long it stands.
    pub fn rest(&mut self) {
        self.stall.rest();
    }

    /// Starts afresh when what it walks after changes -- a foe taken up, its
    /// beat gone back to -- so a stall run up on the one is not the other's,
    /// and a foe is not spurned for the patrol's wall.
    pub fn after(&mut self, them: Option<Entity>) {
        if self.after != them {
            self.after = them;
            self.sets_off();
        }
    }

    /// Starts afresh for a new order: a goal given up on before it was not
    /// this one.
    pub fn sets_off(&mut self) {
        self.stall.sets_off();
        self.routed_to = None;
    }

    /// Remembered by a body that has nothing else to do instead -- a follower
    /// in the line -- so it stands rather than walking at the same wall again.
    pub fn give_up(&mut self, goal: Vec2, now: WorldTime) {
        if let Some(halt) = &mut self.halted {
            halt.goal = Some(goal);
        }
        self.stall.give_up(goal, now);
    }

    /// The goal it last gave up on, if it still stands given up.
    pub(crate) fn gave_up_on(&self) -> Option<Vec2> {
        self.stall.gave_up_on()
    }

    /// Whether `goal` is the one given up on, or near it. One that has moved a
    /// tile is worth another try, and so is any once a great door has swung
    /// or a lift's mouth turned: a body held at a shut gate walks on when it
    /// opens.
    pub fn given_up(&mut self, goal: Vec2, now: WorldTime) -> bool {
        self.stall.given_up(goal, now)
    }
}

impl Headway {
    /// Takes a [`stride`], and remembers when one comes up short: from then
    /// on the way to this goal is the route's. `rides` is as in
    /// [`stride_seen`].
    pub fn stride(
        &mut self,
        at: Vec2,
        by: Vec2,
        goal: Vec2,
        rides: Option<(WorldTime, Storey)>,
    ) -> (Vec2, Storey) {
        let (to, storey) = stride_seen(at, by, self.seen, rides);
        if to.distance(at) < by.length() / 2.0 {
            self.routed_to = Some(goal);
        }
        (to, storey)
    }

    fn routed(&mut self, goal: Vec2) -> bool {
        match self.routed_to {
            Some(was) if was.distance(goal) < TILE_SIZE as f32 => true,
            Some(_) => {
                self.routed_to = None;
                false
            }
            None => false,
        }
    }
}

/// Where a step of `by` from `at` ends for a body the server walks, and on
/// which storey. With `rides`, the clock, it walks by a player's rule;
/// without, it is kept out of every shaft and on the ground.
pub(crate) fn stride_seen(
    at: Vec2,
    by: Vec2,
    view: View,
    rides: Option<(WorldTime, Storey)>,
) -> (Vec2, Storey) {
    let aboard = rides.is_some_and(|(_, storey)| storey == Storey::ABOARD);
    let slid = match aboard {
        // In the air: the ground's rock and mounds are a long way down.
        true => at + by,
        false => {
            let slid = rareicon_world::height::slide(at, by, FEET);
            rareicon_world::gates::clear_of_mounds(slid, FEET, view)
        }
    };
    match rides {
        Some((now, storey)) => rareicon_world::structures::step_on(at, slid, storey, FEET, now),
        None => (
            rareicon_world::structures::clear_of_structures(slid, FEET, None),
            Storey::GROUND,
        ),
    }
}

/// Whose a driven body is, and what it asked for this tick.
type Asking = (
    Option<&'static Companion>,
    Option<&'static PlayerId>,
    &'static ActionState<PlayerInput>,
);

/// Every body of a party is walked by its owner's view, or a companion walks
/// through rock as the owner sees it. Kept while the owner stands still,
/// whose input then says nothing of it.
fn look(
    driven: Query<Asking, With<Driven>>,
    mut party: Query<(Option<&Companion>, Option<&PlayerId>, &mut Headway)>,
) {
    let views: HashMap<u64, View> = driven
        .iter()
        .filter_map(|(companion, id, input)| match input.0 {
            PlayerInput::Move(intent) => kin(companion, id).map(|(owner, _)| (owner, intent.view)),
            PlayerInput::Idle => None,
        })
        .collect();
    for (companion, id, mut headway) in &mut party {
        if let Some((owner, _)) = kin(companion, id)
            && let Some(&view) = views.get(&owner)
            && headway.seen != view
        {
            headway.seen = view;
        }
    }
}

pub struct RoutePlugin;

impl Plugin for RoutePlugin {
    fn build(&self, app: &mut App) {
        app.insert_resource(Routes {
            on_workers: !cfg!(test),
            ..default()
        })
        .add_systems(FixedFirst, (refill, lay_ground))
        .add_systems(FixedUpdate, look.before(crate::companions::heel));
    }
}

/// `ticks` of the fixed schedule with the router given its spreads before
/// each, as a server's tick does.
#[cfg(test)]
pub(crate) fn routed_for(app: &mut App, ticks: usize) {
    let step = 1.0 / f32::from(mmorpg_net::TICK_HZ);
    for _ in 0..ticks {
        app.world_mut()
            .resource_mut::<Time<Fixed>>()
            .advance_by(std::time::Duration::from_secs_f32(step));
        app.world_mut().run_schedule(FixedFirst);
        app.world_mut().run_schedule(FixedUpdate);
        app.world_mut().flush();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_field_still_walked_outlives_newer_ones() {
        let mut routes = Routes::default();
        let walked = IVec2::new(0, 0);
        let spread = |tile: IVec2| Field::spread_for(tile, 4, &Unknown, Walker::Folk);
        routes.file(walked, Walker::Folk, 4, spread(walked));
        for n in 1..KEPT as i32 * 2 {
            routes.file(
                IVec2::new(n * 10, 0),
                Walker::Folk,
                4,
                spread(IVec2::new(n * 10, 0)),
            );
            assert!(
                routes.field(walked, 4, |_| ()).is_some(),
                "let go after {n} newer"
            );
        }
        assert!(routes.kept().len() <= KEPT);
    }

    /// Across Long Field from its way in to the smithy's door, a walker is
    /// headed along the lanes, where the straight line would take it over
    /// the field.
    #[test]
    fn a_walker_in_a_village_is_headed_along_its_streets() {
        let tile = TILE_SIZE as f32;
        let at = Vec2::new(-32.5, 4.5) * tile;
        let smithy = Vec2::new(-0.5, 51.5) * tile;
        let next = rareicon_world::streets::waypoint(at, smithy).expect("on the ways");
        let routes = Routes {
            spreads_left: AtomicU32::new(4),
            ..Default::default()
        };
        let heading = routes.heading_on(at, Storey::GROUND, smithy, &mut Headway::default());
        assert!(
            heading.dot((next - at).normalize()) > 0.9,
            "{heading} toward {next}"
        );
        assert!(
            heading.dot((smithy - at).normalize()) < 0.9,
            "{heading} straight at the smithy"
        );
    }

    #[test]
    fn a_walker_takes_to_the_streets_once_a_worker_has_mapped_them() {
        let tile = TILE_SIZE as f32;
        let at = Vec2::new(-32.5, 4.5) * tile;
        let smithy = Vec2::new(-0.5, 51.5) * tile;
        let mut routes = Routes {
            on_workers: true,
            ..Default::default()
        };
        let street = crate::waits::answered("the streets", || {
            routes.land();
            routes.street(at, smithy).ok()
        });
        // Asked after: asking maps the streets on this thread.
        let next = rareicon_world::streets::waypoint(at, smithy).expect("on the ways");
        assert_eq!(street, Some(next));
    }

    #[test]
    fn a_walker_waits_only_for_ground_nobody_has_worked_out() {
        let far = Vec2::new(143_210.0, -171_234.0);
        let served = Routes {
            on_workers: true,
            ..Default::default()
        };
        assert!(served.waits_for_ground(far));
        assert!(!Routes::default().waits_for_ground(far));
        for chunk in crate::movement::chunks_round(far) {
            rareicon_world::work_out_levels(chunk);
        }
        assert!(!served.waits_for_ground(far));
    }

    /// From Rareford's Low Town to the square before its city hall, a walker
    /// is headed along the streets, up the flight its road climbs the cliff
    /// by, through the east gate by day, and gets there.
    #[test]
    fn a_walker_climbs_out_of_low_town_by_its_stairs() {
        let tile = TILE_SIZE as f32;
        let origin = Vec2::new(36.0, 97.0);
        let mut at = (origin + Vec2::new(220.5, 61.5)) * tile;
        let hall = (origin + Vec2::new(100.5, 87.5)) * tile;
        let mut routes = Routes::default();
        let mut headway = Headway::default();
        let noon = WorldTime::from_days(0.5);
        let mut storey = Storey::GROUND;
        let mut climbed = false;
        for _ in 0..6_000 {
            if at.distance(hall) < tile * 2.0 {
                break;
            }
            *routes.spreads_left.get_mut() = SPREADS_PER_TICK;
            let heading = routes.heading_on(at, storey, hall, &mut headway);
            let (to, on) = headway.stride(at, heading * 2.0, hall, Some((noon, storey)));
            storey = on;
            climbed |= rareicon_world::height::flight_at(world_to_tile(to)).is_some();
            at = to;
        }
        assert!(
            at.distance(hall) < tile * 2.0,
            "stopped at {}",
            at / tile - origin
        );
        assert!(climbed, "came up the cliff by no flight");
    }

    /// A companion is walked round the rock where its owner's screen draws it,
    /// and keeps that once the owner stands still and says nothing of it.
    #[test]
    fn a_party_is_walked_by_its_owners_view() {
        use mmorpg_net::dim2::MoveIntent;

        let mut app = App::new();
        app.add_systems(Update, look);
        let owner = app
            .world_mut()
            .spawn((
                PlayerId(7),
                Driven,
                Headway::default(),
                ActionState(PlayerInput::Move(MoveIntent {
                    up: true,
                    view: View::Overhead,
                    ..default()
                })),
            ))
            .id();
        let mate = app
            .world_mut()
            .spawn((
                Companion {
                    owner: PlayerId(7),
                    slot: 0,
                },
                Headway::default(),
            ))
            .id();
        let stranger = app
            .world_mut()
            .spawn((
                Companion {
                    owner: PlayerId(8),
                    slot: 0,
                },
                Headway::default(),
            ))
            .id();

        app.update();
        let seen = |app: &App, who| app.world().get::<Headway>(who).unwrap().seen;
        assert_eq!(seen(&app, mate), View::Overhead);
        assert_eq!(seen(&app, owner), View::Overhead);
        assert_eq!(
            seen(&app, stranger),
            rareicon_world::view::DRAWN,
            "another party took it"
        );

        app.world_mut()
            .get_mut::<ActionState<PlayerInput>>(owner)
            .unwrap()
            .0 = PlayerInput::Idle;
        app.update();
        assert_eq!(seen(&app, mate), View::Overhead, "standing still forgot it");
    }

    /// The foot of the wall `rareicon_world::route`'s own test climbs, and the
    /// lip above it.
    fn below_and_lip() -> (Vec2, Vec2) {
        let wall = Vec2::new(1768.0, 6264.0);
        (
            Vec2::new(wall.x, wall.y - 7.0 * TILE_SIZE as f32),
            Vec2::new(wall.x, wall.y + TILE_SIZE as f32),
        )
    }

    /// Up onto the plateau to a goal further than any one field reaches: by
    /// the course a region at a time, each stretch by its own field.
    #[test]
    fn a_goal_past_a_fields_reach_is_walked_to_by_its_course() {
        let tile = TILE_SIZE as f32;
        let (below, lip) = below_and_lip();
        let goal = (40..120)
            .map(|step| lip + Vec2::new(0.0, step as f32 * tile))
            .find(|goal| {
                goal.distance(below) > ROUTE_CAP as f32 * 1.5
                    && blocked(below, *goal, &Unknown)
                    && rareicon_world::nav::course(below, *goal, Walker::Folk, COURSE_REGIONS)
                        .is_some()
            })
            .expect("no reachable goal up on the plateau past a field's reach");
        let mut routes = Routes::default();
        let mut headway = Headway::default();
        let mut at = below;
        for _ in 0..20_000 {
            if at.distance(goal) < tile * 2.0 {
                break;
            }
            *routes.spreads_left.get_mut() = SPREADS_PER_TICK;
            *routes.courses_left.get_mut() = COURSES_PER_TICK;
            let heading = routes.heading(at, goal, &mut headway);
            at = headway.stride(at, heading * 2.0, goal, None).0;
        }
        assert!(
            at.distance(goal) < tile * 2.0,
            "stopped {} tiles short at {}",
            at.distance(goal) / tile,
            at / tile
        );
        assert!(
            !read(&routes.courses).is_empty(),
            "got there without a course"
        );
    }

    /// One walker finding no course from where it stood says nothing of
    /// another starting elsewhere.
    #[test]
    fn a_goal_with_no_course_from_one_chunk_is_still_charted_from_another() {
        let tile = TILE_SIZE as f32;
        let (below, lip) = below_and_lip();
        let goal = (40..120)
            .map(|step| lip + Vec2::new(0.0, step as f32 * tile))
            .find(|goal| {
                rareicon_world::nav::course(below, *goal, Walker::Folk, COURSE_REGIONS).is_some()
            })
            .expect("no goal on the plateau with a course to it");
        let here = ChunkCoord::from_world(below);
        let asked = |from: ChunkCoord| {
            let routes = Routes::default();
            routes.chart(world_to_tile(goal), Walker::Folk, from, None);
            routes
                .courses_left
                .store(COURSES_PER_TICK, Ordering::Relaxed);
            routes.waypoint(below, goal, Walker::Folk)
        };
        assert!(asked(ChunkCoord(here.0 + IVec2::new(4, 0))).is_some());
        assert!(
            asked(here).is_none(),
            "charted again from where none was found"
        );
    }

    #[test]
    fn open_ground_is_walked_straight_without_a_spread() {
        let mut routes = Routes::default();
        let at = Vec2::ZERO;
        let goal = Vec2::new(0.0, 40.0);
        if blocked(at, goal, &Unknown) {
            return;
        }
        assert_eq!(routes.heading(at, goal, &mut Headway::default()), Vec2::Y);
        assert!(routes.kept().is_empty(), "a straight walk paid for a route");
    }

    #[test]
    fn a_walker_beside_its_goal_is_not_led_to_the_goal_beside_that() {
        use rareicon_world::height::{height, walkable};
        let middle = |tile: IVec2| (tile.as_vec2() + Vec2::splat(0.5)) * TILE_SIZE as f32;
        let goal = (0..400)
            .map(|n| IVec2::new(40 + n * 7, 40))
            .find(|tile| {
                (-2..=4).all(|x| {
                    (-2..=2).all(|y| {
                        let near = *tile + IVec2::new(x, y);
                        walkable(near) && height(near) == height(*tile)
                    })
                }) && rareicon_world::streets::waypoint(middle(*tile + IVec2::X), middle(*tile))
                    .is_none()
            })
            .expect("no open ground");
        let routes = Routes {
            spreads_left: AtomicU32::new(1),
            ..default()
        };
        assert!(
            routes
                .field(goal + IVec2::new(2, 0), 2000, |_| ())
                .is_some()
        );
        let mut headway = Headway {
            routed_to: Some(middle(goal)),
            ..default()
        };
        let heading = routes.heading_on(
            middle(goal + IVec2::X),
            Storey::GROUND,
            middle(goal),
            &mut headway,
        );
        assert!(heading.x < 0.0, "headed {heading} past its goal");
    }

    #[test]
    fn a_walker_below_a_cliff_is_not_sent_into_it() {
        let (below, lip) = below_and_lip();
        let routes = Routes {
            spreads_left: AtomicU32::new(1),
            ..default()
        };
        let heading = routes.heading(below, lip, &mut Headway::default());
        let straight = (lip - below).normalize();
        assert!(heading != Vec2::ZERO);
        assert!(
            heading.dot(straight) < 0.99,
            "the heading is still the straight line into the rock"
        );
    }

    /// A tick with nothing changed leaves what each field looked at alone. Tried a few times:
    /// another test's thread laying a place out is a change.
    #[test]
    fn a_march_is_not_worked_out_again_every_tick() {
        use bevy::ecs::system::RunSystemOnce;
        let (below, lip) = below_and_lip();
        let mut world = World::new();
        world.insert_resource(Routes {
            spreads_left: AtomicU32::new(1),
            ..default()
        });
        let mut headway = Headway::default();
        let mut ask = |world: &mut World| {
            world.run_system_once(refill).unwrap();
            let mut routes = world.resource_mut::<Routes>();
            let heading = routes.heading(below, lip, &mut headway);
            (heading, routes.kept()[0].field().worked_out())
        };
        let (heading, mut worked) = ask(&mut world);
        assert!(worked > 0, "nothing was looked at");
        let kept = (0..20).any(|_| {
            let (again, now) = ask(&mut world);
            assert_eq!(again, heading);
            std::mem::replace(&mut worked, now) == now
        });
        assert!(kept, "every tick worked the way out again");
    }

    /// A goal moved further than [`NEAR_ENOUGH`] is walked to by a field of its own, looked
    /// down afresh, and not by what the last goal's field remembered.
    #[test]
    fn a_goal_that_moved_away_is_looked_for_afresh() {
        let tile = TILE_SIZE as f32;
        let (below, lip) = below_and_lip();
        let moved = (NEAR_ENOUGH + 2..20)
            .map(|step| lip + Vec2::new(0.0, step as f32 * tile))
            .find(|goal| {
                rareicon_world::height::walkable(world_to_tile(*goal))
                    && blocked(below, *goal, &Unknown)
            })
            .expect("no ground up on the plateau");
        let mut routes = Routes {
            spreads_left: AtomicU32::new(2),
            ..default()
        };
        routes.heading(below, lip, &mut Headway::default());
        let worked = routes.kept()[0].field().worked_out();
        let heading = routes.heading(below, moved, &mut Headway::default());
        assert_eq!(routes.kept().len(), 2, "the last goal's field was kept");
        assert_eq!(routes.kept()[0].field().worked_out(), worked);
        let mine = routes.kept()[1].field();
        assert!(mine.worked_out() > 0);
        let mut fresh = mine.clone();
        fresh.look_afresh();
        assert_eq!(Some(heading), fresh.ahead(below, FEET));
    }

    #[test]
    fn a_goal_that_moved_a_tile_keeps_its_field() {
        let (below, lip) = below_and_lip();
        let mut routes = Routes {
            spreads_left: AtomicU32::new(1),
            ..default()
        };
        routes.heading(below, lip, &mut Headway::default());
        let spread = routes.kept().len();
        *routes.spreads_left.get_mut() = 1;
        routes.heading(
            below,
            lip + Vec2::X * TILE_SIZE as f32,
            &mut Headway::default(),
        );
        assert_eq!(
            routes.kept().len(),
            spread,
            "a step of the goal was spread again"
        );
        assert_eq!(*routes.spreads_left.get_mut(), 1);
    }

    #[test]
    fn a_companion_behind_a_house_goes_round_to_its_door() {
        let house = rareicon_world::structures::houses().next().unwrap();
        let middle = |tile: IVec2| (tile.as_vec2() + Vec2::splat(0.5)) * TILE_SIZE as f32;
        let goal = middle(house.corner + IVec2::ONE);
        let mut at = middle(house.corner + IVec2::new(1, house.plan.size().y + 1));
        let mut routes = Routes::default();
        let mut headway = Headway::default();
        for _ in 0..400 {
            *routes.spreads_left.get_mut() = 1;
            let heading = routes.heading(at, goal, &mut headway);
            at = headway.stride(at, heading * 2.0, goal, None).0;
        }
        assert!(
            at.distance(goal) < TILE_SIZE as f32,
            "stood at {at}, short of {goal}"
        );
        // A beast's way to the same tile is its own, and does not go in.
        *routes.spreads_left.get_mut() = 1;
        let inside = routes
            .field_for(
                world_to_tile(goal),
                rareicon_world::route::STEP * 30,
                Walker::Beast,
                |beast| beast.reach(middle(house.corner + IVec2::new(1, -2))),
            )
            .expect("no spread for the beast");
        assert!(inside.is_none());
    }

    #[test]
    fn with_no_spread_left_a_blocked_walker_walks_straight_for_now() {
        let (below, lip) = below_and_lip();
        let routes = Routes::default();
        assert_eq!(
            routes.heading(below, lip, &mut Headway::default()),
            (lip - below).normalize()
        );
    }

    #[test]
    fn pressed_into_a_wall_for_a_second_is_stuck_and_walking_is_not() {
        let mut held = Headway::default();
        let at = Vec2::new(100.0, 0.0);
        let stuck = (0..=STALLS_AFTER).any(|tick| {
            // In and out of the rock, two units a tick, as `come_down_walls` has it.
            held.stuck(at + Vec2::Y * (tick % 2) as f32 * 2.0)
        });
        assert!(stuck, "a body going nowhere was never called stuck");

        let mut walking = Headway::default();
        let stuck = (0..STALLS_AFTER * 3).any(|tick| walking.stuck(Vec2::X * tick as f32 * 2.0));
        assert!(!stuck, "a body walking two units a tick was called stuck");
    }

    #[test]
    fn a_rest_starts_the_count_again() {
        let mut held = Headway::default();
        for _ in 0..STALLS_AFTER - 1 {
            held.stuck(Vec2::ZERO);
        }
        held.rest();
        assert!(!held.stuck(Vec2::ZERO));
    }

    #[test]
    fn a_follower_that_gave_up_tries_again_once_its_place_moves() {
        let mut held = Headway::default();
        let now = WorldTime::default();
        held.give_up(Vec2::ZERO, now);
        assert!(held.given_up(Vec2::new(4.0, 0.0), now));
        assert!(!held.given_up(Vec2::new(TILE_SIZE as f32 * 2.0, 0.0), now));
        assert!(
            !held.given_up(Vec2::ZERO, now),
            "it stayed given up on after trying again"
        );
    }

    /// Given up at a lift's shut mouth, a follower tries again once it opens.
    #[test]
    fn a_follower_that_gave_up_tries_again_once_a_lift_turns() {
        use rareicon_world::structures::{CAR_WAITS, GATE_SWINGS};
        let mut held = Headway::default();
        let shut = WorldTime {
            elapsed: CAR_WAITS - GATE_SWINGS + 0.1,
        };
        held.give_up(Vec2::ZERO, shut);
        assert!(held.given_up(Vec2::ZERO, shut));
        let open = WorldTime {
            elapsed: shut.elapsed + 7.0,
        };
        assert!(!held.given_up(Vec2::ZERO, open));
    }

    #[test]
    fn a_stride_into_a_cliff_stays_out_of_it() {
        let (below, above) = below_and_lip();
        let foot = Vec2::new(below.x, above.y - 2.0 * TILE_SIZE as f32);
        let mut at = below;
        for _ in 0..200 {
            at = stride_seen(at, (above - at).normalize() * 2.0, View::Overhead, None).0;
        }
        assert!(
            rareicon_world::height::fall(at).is_none(),
            "a stride ended inside the rock at {at}"
        );
        assert!(
            at.y <= foot.y + TILE_SIZE as f32,
            "walked up the cliff face"
        );
    }

    #[test]
    fn a_smaller_spread_landing_late_leaves_the_wider_one() {
        let mut routes = Routes::default();
        let goal = IVec2::ZERO;
        for (wants, kept) in [(8, 8), (4, 8), (16, 16)] {
            let field = Field::spread_for(goal, wants, &Unknown, Walker::Folk);
            routes.file(goal, Walker::Folk, wants, field);
            let spent: Vec<u32> = routes.kept().iter().map(|kept| kept.spent).collect();
            assert_eq!(spent, [kept], "after one on {wants} landed");
        }
        let beast = Field::spread_for(goal, 4, &Unknown, Walker::Beast);
        routes.file(goal, Walker::Beast, 4, beast);
        assert_eq!(
            routes.kept().len(),
            2,
            "a beast's was dropped for the party's"
        );
    }

    /// Nothing worked out on the tick that asks, one spread however often it
    /// is asked, and the field filed once the pool has finished it.
    #[test]
    fn a_field_is_spread_on_the_pool_and_landed_later() {
        let (below, lip) = below_and_lip();
        let (goal, wants) = (world_to_tile(lip), budget(below, lip, &Unknown));
        let mut routes = Routes {
            spreads_left: AtomicU32::new(SPREADS_PER_TICK),
            on_workers: true,
            ..default()
        };
        assert!(
            routes.field(goal, wants, |_| ()).is_none(),
            "spread on the tick"
        );
        assert!(routes.field(goal, wants, |_| ()).is_none());
        assert_eq!(
            lock(&routes.working).len(),
            1,
            "the same goal was spread twice"
        );
        // The pool lays the provinces round it first, which nothing else here has.
        crate::waits::answered("the spread", || {
            routes.land();
            lock(&routes.working).is_empty().then_some(())
        });
        let step = routes
            .field(goal, wants, |field| field.step(below))
            .expect("the landed field was not kept");
        assert!(step.is_some(), "no way up from below");
    }

    /// A stalled walker's route is looked for again on a larger budget, on the
    /// pool, and the next stall on the way there is its last.
    #[test]
    fn a_stalled_walker_is_routed_again_on_a_larger_budget() {
        let (below, lip) = below_and_lip();
        let wants = budget(below, lip, &Unknown);
        let mut routes = Routes {
            spreads_left: AtomicU32::new(SPREADS_PER_TICK),
            on_workers: true,
            ..default()
        };
        let asked = |routes: &Routes| -> Vec<u32> {
            let working = lock(&routes.working);
            working.iter().map(|(_, _, wants, _)| *wants).collect()
        };
        let mut headway = Headway {
            routed_to: Some(lip),
            ..default()
        };
        let stalls =
            |headway: &mut Headway| assert!((0..=STALLS_AFTER).any(|_| headway.stuck(below)));

        routes.heading(below, lip, &mut headway);
        assert_eq!(asked(&routes), [wants]);

        stalls(&mut headway);
        assert!(headway.retries(below, Storey::GROUND, lip));
        assert_eq!(headway.halted(), None, "halted before it gave up");
        routes.heading(below, lip, &mut headway);
        let wider = wants * rareicon_world::steer::RETRY_WIDENS;
        assert_eq!(asked(&routes), [wants, wider]);
        assert!(routes.kept().is_empty(), "spread on the tick");

        stalls(&mut headway);
        assert!(!headway.retries(below, Storey::GROUND, lip), "tried twice");
        assert!(headway.halted().is_some(), "gave up unreported");
        routes.forget();
    }

    /// Goblins come through a gate: round rock the screen draws, by a router
    /// that knows it is there.
    #[test]
    fn a_walker_goes_round_a_gate_to_the_far_side() {
        let post = rareicon_world::gates::POSTS[0].stands;
        let goals = [
            post + rareicon_world::gates::ARRIVE,
            post + Vec2::new(0.0, -160.0),
        ];
        for from in [
            Vec2::new(0.0, 200.0),
            Vec2::new(-150.0, 150.0),
            Vec2::new(150.0, 150.0),
            Vec2::new(-200.0, 20.0),
            Vec2::new(200.0, 20.0),
        ] {
            for goal in goals {
                let mut routes = Routes::default();
                let mut headway = Headway::default();
                let mut at = post + from;
                for _ in 0..3_000 {
                    if at.distance(goal) < TILE_SIZE as f32 {
                        break;
                    }
                    *routes.spreads_left.get_mut() = SPREADS_PER_TICK;
                    *routes.courses_left.get_mut() = COURSES_PER_TICK;
                    let heading = routes.heading(at, goal, &mut headway);
                    at = headway.stride(at, heading * 2.0, goal, None).0;
                }
                assert!(
                    at.distance(goal) < TILE_SIZE as f32,
                    "from {from} it stopped at {} short of {goal}",
                    at - post
                );
            }
        }
    }
}
