use std::collections::{BTreeMap, VecDeque};

use bevy_ecs::prelude::*;
use simbody3d::rapier3d::prelude::Vector;
use simbody3d::world::Sweep;
use simbody3d::{CharacterConfig, CharacterHandle, PhysicsWorld, SimbodyConfig};

use crate::cage::{self, Cage};
use crate::creature::{
    self, Bite, Bites, Creature, CreatureState, Health, Mind, Prey, Preys, Quarry, Stance,
};
use crate::dungeon::{self, Block, Mark, Marks, Place};
use crate::foe::{self, Blow, Fate, FoeState, Foes, Named, Stood};
use crate::folk::{self, Folk};
use crate::ground::{CLIMB, HIGH, OFF, THICK, Valley};
use crate::picks::{self, Picks};
use crate::raid::{self, Raids};
use crate::veins::{self, Veins};
use crate::woods::{Woods, apart};

/// Server ticks per second; each tick is `SUBSTEPS` character steps.
pub const TICK_HZ: u32 = 30;
/// Ticks between the snapshots that name every player: from any other, one who
/// is missing is only far off.
pub const TELLS: u64 = TICK_HZ as u64;
pub const SUBSTEPS: u32 = 4;
const DT: f32 = 1.0 / (TICK_HZ * SUBSTEPS) as f32;

/// The game's own feet, in `src/walker.ts`: a run, which a walk is part of
/// by the input's length, take-off speed, and the pull back down, m/s and m/s².
pub const RUN: f32 = crate::rows::WAYFARER_SPEED * 0.82;
pub const LEAP: f32 = 5.0;
/// Take-off speed of one who is shut in, which gets them 2.5 m up, m/s. As `src/walker.ts` has it.
pub const HEAVE: f32 = 8.4;
pub const GRAVITY: f32 = 14.0;
/// How far the ground may fall away in a step with feet still on it, metres.
pub(crate) const STAYS: f32 = 0.35;

/// Fastest a horse carries anyone, m/s, with room for a slow link, and how
/// many metres a player may be ahead of that.
pub const GALLOP: f32 = 16.0;
const LEAD: f32 = 24.0;

pub type PlayerId = u32;

/// Ticks a player is held where it stands waiting for a late input.
pub const STALE_TICKS: u32 = 10;
/// Inputs a player may have waiting; past this the oldest are dropped.
pub const MAX_QUEUE: usize = 10;
/// Waiting inputs past which a tick applies two, working off a burst.
const CATCH_UP: usize = 3;
/// Second steps a player may have saved up, and how many ticks earn one beside
/// those spent waiting: enough for a clock a little fast, not for a faster walk.
const SPARE: u32 = 10;
const EARNS: u32 = 60;

/// What a client asks of its character for one tick. `x`/`z` is the wanted
/// direction, at most 1 long; `yaw` is radians about the vertical from +z
/// toward +x.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Input {
    pub seq: u32,
    pub x: f32,
    pub z: f32,
    pub yaw: f32,
    pub pitch: f32,
    pub jump: bool,
    /// Where the player's horse has them, or their page has in the dungeon,
    /// in place of walking.
    pub ride: Option<Ride>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Ride {
    pub foot: [f32; 3],
}

impl Input {
    /// Whether every number in it is one, and none is out of the world.
    pub fn sound(&self) -> bool {
        let ride = self.ride.map_or([0.0; 3], |r| r.foot);
        [self.x, self.z, self.yaw, self.pitch]
            .iter()
            .chain(&ride)
            .all(|v| v.is_finite() && v.abs() < 1e4)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PlayerState {
    pub id: PlayerId,
    pub foot: [f32; 3],
    pub yaw: f32,
    pub pitch: f32,
    /// Vertical speed in m/s while in the air; `None` on the ground.
    pub rise: Option<f32>,
    /// The last input `seq` this state includes.
    pub ack: u32,
    pub riding: bool,
    /// Whether `foot` is in the dungeon.
    pub below: bool,
}

#[derive(Resource)]
struct Physics(PhysicsWorld);

#[derive(Resource)]
pub(crate) struct Land(pub(crate) Valley);

#[derive(Component, Clone, Copy)]
struct Body(CharacterHandle);

/// Vertical speed in the air, m/s; `None` on the ground.
#[derive(Component, Clone, Copy, Default)]
struct Rise(Option<f32>);

/// Metres a rider may still go this instant.
#[derive(Component, Clone, Copy)]
struct Rein(f32);

/// Whoever goes with a player and may be hunted, by their numbers, and whether
/// the player themself is down.
#[derive(Component, Clone, Debug, Default, PartialEq)]
pub struct Company {
    pub down: bool,
    pub allies: Vec<(u32, [f32; 3])>,
}

/// How far off a player may strike a creature, metres: as far as an arrow is
/// any good, and some for a slow link. And the most one blow takes.
const STRIKES: f32 = 70.0;
const HARM: f32 = 40.0;
/// How far off a creature is still told of, metres.
pub const SHOWS: f32 = 110.0;

#[derive(Component, Default)]
struct Intent {
    input: Input,
    queue: VecDeque<Input>,
    /// The newest `seq` accepted, queued or applied.
    newest: u32,
    /// Ticks since an input was last applied.
    idle: u32,
    spare: u32,
    earned: u32,
}

impl Intent {
    /// One whose last input is that of a state the server sent.
    fn told(state: &PlayerState) -> Self {
        Self {
            input: Input {
                seq: state.ack,
                yaw: state.yaw,
                pitch: state.pitch,
                ..Input::default()
            },
            newest: state.ack,
            ..Self::default()
        }
    }

    fn push(&mut self, input: Input) {
        if input.seq <= self.newest || !input.sound() {
            return;
        }
        self.newest = input.seq;
        self.queue.push_back(input);
        while self.queue.len() > MAX_QUEUE {
            self.queue.pop_front();
        }
    }

    /// How many steps this tick takes: none while a late input is awaited, so
    /// the zone never steps on an input the client did not predict with.
    fn strides(&mut self) -> usize {
        self.earned += 1;
        if self.queue.is_empty() || self.earned >= EARNS {
            self.earned = 0;
            self.spare = (self.spare + 1).min(SPARE);
        }
        match self.queue.len() {
            0 => {
                self.idle += 1;
                usize::from(self.idle > STALE_TICKS)
            }
            n if n > CATCH_UP && self.spare > 0 => {
                self.spare -= 1;
                2
            }
            _ => 1,
        }
    }

    /// The input for one step: the next in the queue, or one that stands still.
    fn advance(&mut self) -> Input {
        if let Some(next) = self.queue.pop_front() {
            self.input = next;
            self.idle = 0;
            return next;
        }
        Input {
            x: 0.0,
            z: 0.0,
            jump: false,
            ride: None,
            ..self.input
        }
    }
}

/// The capsule `ground` tells of. It is carried over what feet step onto, so
/// the controller's own steps and snapping are off.
fn config() -> SimbodyConfig {
    SimbodyConfig {
        character: CharacterConfig {
            half_height: HIGH / 2.0 - THICK,
            radius: THICK,
            offset: OFF,
            autostep_max_height: 0.0,
            autostep_min_width: 1.0,
            snap_to_ground: None,
            gravity: GRAVITY,
            walk_speed: RUN,
            run_speed: RUN,
            ..CharacterConfig::default()
        },
        ..SimbodyConfig::default()
    }
}

/// Bodies in the physics are where the capsule is carried, not at the feet.
const CARRIED: Vector = Vector::new(0.0, CLIMB + OFF, 0.0);

fn walk(
    mut physics: ResMut<Physics>,
    land: Res<Land>,
    mut bodies: Query<(&mut Intent, &mut Rise, &mut Body, &mut Rein), Without<Place>>,
) {
    for (mut intent, mut rise, mut body, mut rein) in &mut bodies {
        rein.0 = (rein.0 + GALLOP / TICK_HZ as f32).min(LEAD);
        let mut sweep = physics.0.sweep(&body.0);
        for _ in 0..intent.strides() {
            let input = intent.advance();
            match input.ride {
                Some(ride) => follow(
                    ride, &mut rein, &mut rise, body.0, &mut sweep, &physics.0, &land.0,
                ),
                None => {
                    if input.jump && rise.0.is_none() && shut(&physics.0, &land.0, sweep.foot) {
                        rise.0 = Some(HEAVE);
                    }
                    stride(
                        &input,
                        &mut rise,
                        &mut body.0,
                        &mut sweep,
                        &physics.0,
                        &land.0,
                    );
                }
            }
        }
        let foot = sweep.foot;
        physics.0.land(&body.0, foot);
    }
}

/// Has those in the dungeon where their pages do.
fn delve(mut bodies: Query<(&mut Intent, &mut Place)>) {
    for (mut intent, mut place) in &mut bodies {
        place.tick();
        for _ in 0..intent.strides() {
            if let Some(Ride { foot }) = intent.advance().ride {
                place.go(foot);
            }
        }
    }
}

/// How far over the ground a rider may be in the air, metres.
const LEAPS: f32 = 4.0;

/// Puts a rider where their horse is, if it could have got there.
fn follow(
    ride: Ride,
    rein: &mut Rein,
    rise: &mut Rise,
    ch: CharacterHandle,
    sweep: &mut Sweep,
    physics: &PhysicsWorld,
    land: &Valley,
) {
    let [x, y, z] = ride.foot;
    let far = (x - sweep.foot.x).hypot(z - sweep.foot.z);
    if far > rein.0 || !land.within(x, z) {
        return;
    }
    rein.0 -= far;
    rise.0 = None;
    let ground = land.height(x, z);
    // Higher than a horse leaps one is only where a floor or what they stood on holds them.
    let held = y <= ground + LEAPS
        || land.borne(ride.foot, THICK + OFF)
        || stays(physics, land, ch, sweep.foot - CARRIED, ride.foot.into());
    let high = if held { f32::MAX } else { ground + LEAPS };
    let foot = Vector::new(x, y.clamp(ground, high), z);
    sweep.foot = clear(physics, land, ch, foot) + CARRIED;
}

/// Whether one who stood at `was` is still held up by whatever that was, a step away at `foot`.
fn stays(
    physics: &PhysicsWorld,
    land: &Valley,
    mut ch: CharacterHandle,
    was: Vector,
    foot: Vector,
) -> bool {
    if gap(foot, was) > LEVEL || (foot.y - was.y).abs() > CLIMB {
        return false;
    }
    let (mut rise, mut sweep) = (Rise(None), physics.sweep(&ch));
    sweep.foot = foot + CARRIED;
    stride(
        &Input::default(),
        &mut rise,
        &mut ch,
        &mut sweep,
        physics,
        land,
    );
    rise.0.is_none() && (sweep.foot - CARRIED - foot).length() < 0.05
}
/// How far off that may be, metres.
const LEVEL: f32 = 0.5;

/// How high feet at `foot` would stand: on the ground, or on the highest thing
/// they can step onto.
fn floor(physics: &PhysicsWorld, land: &Valley, foot: Vector) -> f32 {
    let ground = land.height(foot.x, foot.z);
    // As low as the capsule is carried, or it would go over what is not seen.
    let from = foot.y + CARRIED.y;
    physics
        .rest_height(foot.x, foot.z, from, from - ground)
        .map_or(ground, |top| ground.max(top - OFF))
}

/// `foot`, or where nothing holds one up there as far below as there is room:
/// on the nearest floor, on the rims of a gap they do not fit, or on the ground.
fn rests(physics: &PhysicsWorld, land: &Valley, foot: Vector) -> Vector {
    let on = floor(physics, land, foot);
    let at = |y: f32| Vector::new(foot.x, y, foot.z);
    let (mut y, mut fits) = (foot.y, false);
    while y > on {
        if roomy(physics, at(y)) {
            fits = true;
        } else if fits {
            return at(y + LOWERS);
        }
        y -= LOWERS;
    }
    at(foot.y.min(on))
}
/// How far one who comes in is let down at a time, metres.
const LOWERS: f32 = 0.05;

fn stride(
    input: &Input,
    rise: &mut Rise,
    ch: &mut CharacterHandle,
    sweep: &mut Sweep,
    physics: &PhysicsWorld,
    land: &Valley,
) {
    let long = input.x.hypot(input.z).max(1.0);
    let (vx, vz) = (input.x / long * RUN, input.z / long * RUN);
    if input.jump && rise.0.is_none() {
        rise.0 = Some(LEAP);
    }
    let edge = land.reach();
    let mut held = None;
    let (began, fell) = (sweep.foot, rise.0.is_some_and(|v| v <= 0.0));
    for _ in 0..SUBSTEPS {
        let was = sweep.foot - CARRIED;
        let vy = rise.0.map_or(0.0, |v| v - GRAVITY * DT / 2.0);
        let (vx, vz) = land.climb(was, vx, vz);
        let wish = Vector::new(vx, vy, vz);
        // Who got nowhere by this gets nowhere by it again.
        let mut foot = if held == Some((was, wish)) {
            was
        } else {
            moves(physics, sweep, ch, was, wish)
        };
        if (foot - was).length() < SLIGHT / 100.0 {
            (foot, held) = (was, Some((was, wish)));
        }
        foot.x = foot.x.clamp(-edge, edge);
        foot.z = foot.z.clamp(-edge, edge);
        let stops = |y: f32| (y - was.y).abs() < (vy * DT * 0.5).abs();
        let mut slid = false;
        let to = was + Vector::new(0.0, vy * DT, 0.0);
        // In the air, what is under them neither lifts nor holds who goes at it.
        if rise.0.is_some() && foot.y > to.y + SLIGHT / 10.0 {
            let level = Vector::new(foot.x, foot.y.min(was.y.max(to.y)), foot.z);
            foot = slips(physics, was, wish);
            if foot == was && roomy(physics, level) {
                foot = level;
            }
            // Between two walls that it just fits the sweep goes no way at all.
            if stops(foot.y) && roomy(physics, to) {
                foot = to;
            }
            slid = vy < 0.0 && gap(foot, was) >= SLIPS * DT / 2.0;
        } else if stops(foot.y) && roomy(physics, to) {
            foot = to;
        }
        let mut on = floor(physics, land, foot);
        // A ledge with no room over it is a wall, but not to who is under it already.
        let under = |at: Vector, on: f32| on > at.y && !lets(physics, at, on);
        if under(foot, on) {
            if !under(was, floor(physics, land, was)) {
                foot = moves(physics, sweep, ch, was, Vector::new(0.0, vy, 0.0));
                on = floor(physics, land, foot);
            }
            if under(foot, on) {
                on = foot.y;
            }
        }
        let stopped = stops(foot.y) && !slid;
        rise.0 = match rise.0 {
            None if foot.y <= on + STAYS => {
                if lets(physics, foot, on) {
                    foot.y = on;
                } else {
                    let down = Vector::new(0.0, (on - foot.y) / DT, 0.0);
                    foot = moves(physics, sweep, ch, foot, down);
                }
                None
            }
            // On the rims of a gap they do not fit they stand, and may leap.
            None if !roomy(physics, foot - Vector::new(0.0, SLIGHT * 2.0, 0.0))
                && gap(slips(physics, foot, Vector::new(0.0, -DT, 0.0)), foot)
                    < SLIPS * DT / 2.0 =>
            {
                None
            }
            None => Some(0.0),
            Some(_) if foot.y <= on => {
                foot.y = on;
                None
            }
            Some(v) if stopped && vy > 0.0 => Some((v - GRAVITY * DT).min(0.0)),
            Some(_) if stopped => None,
            // Or they would gather speed on an edge until no step moves them.
            Some(_) if slid && stops(foot.y) => Some(0.0),
            Some(v) => Some(v - GRAVITY * DT),
        };
        sweep.foot = foot + CARRIED;
    }
    // Who falls and gets nowhere stands, on whatever edges, and may leap.
    if fell && (sweep.foot - began).length() < RESTS {
        rise.0 = None;
    }
}

/// How far one who falls gets in a stride at the least, metres: from rest it is 8 mm.
const RESTS: f32 = 0.003;
/// How fast one who comes down on an edge slips off it, m/s.
const SLIPS: f32 = 2.0;

/// Where one gets from `at` who goes by `wish`, but not at the nearest thing,
/// and away from it if they fall.
fn slips(physics: &PhysicsWorld, at: Vector, wish: Vector) -> Vector {
    let off = physics
        .off_nearest(at + CARRIED, OFF * 2.0)
        .unwrap_or(Vector::ZERO);
    let level = off.x.hypot(off.z);
    // What is flat under them has no side to slip off to.
    let (x, z) = if level > 0.05 {
        (off.x / level, off.z / level)
    } else {
        (0.0, 0.0)
    };
    let by = if wish.y < 0.0 { SLIPS } else { 0.0 } - (wish.x * x + wish.z * z).min(0.0);
    let along = wish + Vector::new(x * by, 0.0, z * by);
    [along, Vector::new(along.x, 0.0, along.z)]
        .map(|go| at + go * DT)
        .into_iter()
        .find(|&to| roomy(physics, to))
        .unwrap_or(at)
}

/// Where one gets from `at` who goes by `wish`. A sweep between things that
/// just hold them takes a hundred times as long as one in the open, so it is
/// only made where there is something to slide along.
fn moves(
    physics: &PhysicsWorld,
    sweep: &mut Sweep,
    ch: &mut CharacterHandle,
    at: Vector,
    wish: Vector,
) -> Vector {
    let to = at + wish * DT;
    let clear = if wish == Vector::ZERO { 0.0 } else { OFF };
    if physics.roomy(to + CARRIED, clear) {
        return to;
    }
    if wish.x == 0.0 && wish.z == 0.0 && wish.y != 0.0 {
        return [(0.5, OFF), (0.25, OFF), (0.1, OFF), (1.0, NEAR)]
            .map(|(part, clear)| (at + wish * DT * part, clear))
            .into_iter()
            .find(|&(to, clear)| physics.roomy(to + CARRIED, clear))
            .map_or(at, |(to, _)| to);
    }
    sweep.foot = at + CARRIED;
    sweep.step_character_free(ch, wish, DT);
    sweep.foot - CARRIED
}

/// How far feet are moved up or down without a look at whether there is room,
/// and how near things may be for there to be: the sweep keeps `OFF` them, and
/// between two that are nearer it does not get away. Metres.
const SLIGHT: f32 = 1e-3;
const NEAR: f32 = 0.005;

fn roomy(physics: &PhysicsWorld, foot: Vector) -> bool {
    physics.roomy(foot + CARRIED, NEAR)
}

/// Whether one with feet at `foot` has room to stand `on` what is over or under them.
fn lets(physics: &PhysicsWorld, foot: Vector, on: f32) -> bool {
    (on - foot.y).abs() <= SLIGHT || roomy(physics, Vector::new(foot.x, on, foot.z))
}

/// How far one gets who is not shut in, metres.
const BUDGES: f32 = 0.4;
/// How many ways one looks from a place, and how far on each time, metres.
const HEADINGS: usize = 16;
const PACE: f32 = 0.1;

/// Whether no way leads off from where the capsule is `carried`, on foot or
/// from the top of a leap. Asks only where there is room: a sweep between things
/// this near takes a hundred times as long.
fn shut(physics: &PhysicsWorld, land: &Valley, carried: Vector) -> bool {
    // A sweep gets by where there is `OFF` on both sides, but the first pace is by as much askew of a wall they are against.
    let fits = |at: Vector| {
        let spare = if gap(at, carried) < PACE * 1.5 {
            0.0
        } else {
            OFF * 0.75
        };
        physics.roomy(at, spare)
    };
    let foot = carried - CARRIED;
    let on = floor(physics, land, foot);
    let under = on > foot.y && !lets(physics, foot, on);
    let off = |from: Vector| {
        // Where there is no room may be right by where there is, for one in a corner.
        let (mut places, mut been, mut walls) = (vec![from], vec![from], vec![]);
        while let Some(at) = places.pop() {
            for way in 0..HEADINGS {
                let (x, z) = (way as f32 * std::f32::consts::TAU / HEADINGS as f32).sin_cos();
                let mut to = at + Vector::new(x, 0.0, z) * PACE;
                let by = |all: &[Vector], far: f32| all.iter().any(|p| gap(to, *p) < PACE * far);
                if by(&been, 0.7) || by(&walls, 0.3) {
                    continue;
                }
                if !fits(to) {
                    walls.push(to);
                    continue;
                }
                let on = floor(physics, land, to - CARRIED) + CARRIED.y;
                let over = Vector::new(to.x, on.max(to.y), to.z);
                let fits = on <= to.y || on <= to.y + CLIMB && fits(over);
                if !fits && !under {
                    walls.push(to);
                    continue;
                }
                if fits {
                    to = over;
                }
                if gap(to, from) >= BUDGES {
                    return true;
                }
                places.push(to);
                been.push(to);
            }
        }
        false
    };
    if off(carried) {
        return false;
    }
    // As a leap rises, step by step: what stops that stops this.
    let (mut top, mut up) = (carried, LEAP - GRAVITY * DT / 2.0);
    while up > 0.0 {
        let to = top + Vector::new(0.0, up * DT, 0.0);
        if !physics.roomy(to, NEAR) {
            break;
        }
        (top, up) = (to, up - GRAVITY * DT);
    }
    !off(top)
}

/// How far up one who comes in within something is let out onto it, metres: a
/// table, but no floor overhead.
const OUT: [f32; 5] = [0.0, 0.3, 0.6, 0.9, 1.2];

fn out(physics: &PhysicsWorld, foot: Vector) -> Vector {
    OUT.map(|up| foot + Vector::new(0.0, up, 0.0))
        .into_iter()
        .find(|&at| !physics.within(at + CARRIED))
        .unwrap_or(foot)
}

/// Where one who is put at `foot` can stand without being pushed up onto what
/// is beside them: there, or the nearest place about it.
fn clear(physics: &PhysicsWorld, land: &Valley, ch: CharacterHandle, foot: Vector) -> Vector {
    let around = [0.15, 0.4].into_iter().flat_map(|far| {
        (0..8).map(move |i| {
            let way = i as f32 * std::f32::consts::TAU / 8.0;
            Vector::new(way.sin() * far, 0.0, way.cos() * far)
        })
    });
    std::iter::once(Vector::ZERO)
        .chain(around)
        .map(|by| foot + by)
        .find(|&at| {
            let (mut ch, mut sweep) = (ch, physics.sweep(&ch));
            sweep.foot = at + CARRIED;
            let still = Input::default();
            stride(&still, &mut Rise(None), &mut ch, &mut sweep, physics, land);
            sweep.foot.y - CARRIED.y <= at.y + CLIMB + OFF
        })
        .unwrap_or(foot)
}

/// `at`, or a few centimetres off what is against them there; `None` where there is no room for that.
fn settled(physics: &PhysicsWorld, mut at: Vector) -> Option<Vector> {
    for _ in 0..3 {
        if physics.roomy(at + CARRIED, -OFF / 2.0) {
            return Some(at);
        }
        if physics.within(at + CARRIED) {
            return None;
        }
        let off = physics.off_nearest(at + CARRIED, OFF)?;
        at += Vector::new(off.x, 0.0, off.z) * OFF * 1.5;
    }
    None
}

/// Before the first barrow, where one who comes from nowhere stands.
pub const DOOR: [f32; 3] = [13.0, 0.0, 40.0];
/// How far one gets who is not shut in, metres.
const LEAVES: f32 = 1.5;
/// How many ways are tried from one place, for how many steps each at the most, and how many it takes to the top of a leap.
const WAYS: usize = 8;
const TRIES: usize = 30;
const TOP: usize = 9;
/// How near each other two places are one to who looks for a way out, metres, along the ground and in height.
const SAME: [f32; 2] = [0.5, 0.25];
/// How many steps are taken at the most to find whether one is shut in, and as many again for a place near by, as all others wait meanwhile; and how many it takes besides to look for room there.
pub const SEEKS: usize = 800;
pub const ROOM: usize = 17;
/// For how many more steps one counts that is taken against something: it may take a hundred times as long.
const BLOCKED: usize = 10;

fn gap(a: Vector, b: Vector) -> f32 {
    (a.x - b.x).hypot(a.z - b.z)
}

/// How tall one is, metres.
const TALL: f32 = 1.6;

/// Whether a house's floor is so close over feet at `at` that nobody stands there.
fn beneath(physics: &PhysicsWorld, land: &Valley, at: Vector) -> bool {
    let Some(storey) = land.storey(at.x, at.z).filter(|_| land.sunk(at)) else {
        return false;
    };
    let up = Vector::new(
        at.x,
        floor(physics, land, Vector::new(at.x, storey, at.z)),
        at.z,
    );
    !land.sunk(up) && up.y - at.y < TALL
}

/// Whether one is away from `foot` at `at`: not while a house's floor is over them.
fn away(land: &Valley, at: Vector, foot: Vector) -> bool {
    gap(at, foot) > LEAVES && !land.sunk(at)
}

/// One who looks for a way out, and how many steps they have left for it.
struct Seeker<'a> {
    physics: &'a PhysicsWorld,
    land: &'a Valley,
    ch: CharacterHandle,
    left: usize,
}

impl Seeker<'_> {
    /// Takes one step from `at`, or none if none are left.
    fn step(&mut self, at: Vector, rise: &mut Rise, input: Input) -> Option<Vector> {
        self.left = self.left.checked_sub(1)?;
        let (mut ch, mut sweep) = (self.ch, self.physics.sweep(&self.ch));
        sweep.foot = at + CARRIED;
        stride(&input, rise, &mut ch, &mut sweep, self.physics, self.land);
        Some(sweep.foot - CARRIED)
    }

    /// Goes one way until something is in it. Tells `on` of each place on the way, and whether they stand there, until that says it is enough.
    fn goes(
        &mut self,
        mut at: Vector,
        mut rise: Rise,
        way: usize,
        mut on: impl FnMut(Vector, bool) -> bool,
    ) -> Option<bool> {
        let way = way as f32 * std::f32::consts::TAU / WAYS as f32;
        let input = Input {
            x: way.sin(),
            z: way.cos(),
            ..Input::default()
        };
        for _ in 0..TRIES {
            let was = at;
            at = self.step(at, &mut rise, input)?;
            if on(at, rise.0.is_none()) {
                return Some(true);
            }
            if gap(at, was) < RUN / TICK_HZ as f32 / 4.0 {
                self.left = self.left.saturating_sub(BLOCKED);
                break;
            }
        }
        Some(false)
    }

    /// Where one who comes in at `at` comes to stand.
    fn lands(&mut self, mut at: Vector) -> Vector {
        let mut rise = Rise(Some(0.0));
        for _ in 0..TRIES {
            let Some(to) = self.step(at, &mut rise, Input::default()) else {
                break;
            };
            at = to;
            if rise.0.is_none() {
                break;
            }
        }
        at
    }

    /// Whether one who is put at `foot` gets away from there, straight on or by a winding way, and by a leap if `leaps`; `None` if no steps are left to tell.
    fn leaves(&mut self, foot: Vector, leaps: bool) -> Option<bool> {
        let (physics, land) = (self.physics, self.land);
        let mut places = vec![foot];
        let mut next = 0;
        while let Some(&from) = places.get(next) {
            next += 1;
            let (mut top, mut rise) = (from, Rise(None));
            for leap in [false, true].into_iter().take(1 + usize::from(leaps)) {
                for t in 0..if leap { TOP } else { 0 } {
                    let input = Input {
                        jump: t == 0,
                        ..Input::default()
                    };
                    top = self.step(top, &mut rise, input)?;
                }
                for way in 0..WAYS {
                    let mut under = false;
                    let gone = self.goes(top, Rise(rise.0), way, |at, stands| {
                        under = under || beneath(physics, land, at);
                        if under {
                            return false;
                        }
                        let new =
                            |p: &Vector| gap(at, *p) >= SAME[0] || (at.y - p.y).abs() >= SAME[1];
                        if stands && places.iter().all(new) {
                            places.push(at);
                        }
                        away(land, at, foot)
                    });
                    if gone? {
                        return Some(true);
                    }
                }
            }
        }
        Some(false)
    }

    /// Whether one who is put at `foot` just walks away from there, straight on.
    fn strolls(&mut self, foot: Vector) -> bool {
        (0..WAYS).any(|way| {
            let land = self.land;
            self.goes(foot, Rise(None), way, |at, _| away(land, at, foot)) == Some(true)
        })
    }
}

/// Where one comes in who was last at `foot`, and in how many steps that was found: there, or if they are within something or shut in, as it may have been built there since, as near as they are not; or at the `DOOR`.
fn enters(
    physics: &PhysicsWorld,
    land: &Valley,
    ch: CharacterHandle,
    foot: Vector,
) -> (Vector, usize) {
    let mut seeker = Seeker {
        physics,
        land,
        ch,
        left: SEEKS,
    };
    let mut at = clear(physics, land, ch, out(physics, foot));
    if land.sunk(at) {
        // The step up they would take at once.
        let up = floor(physics, land, at).max(at.y);
        if lets(physics, at, up) {
            at.y = up;
        }
    }
    let under = land.sunk(at);
    if physics.roomy(at + CARRIED, 0.0) && !beneath(physics, land, at) {
        // One who only hangs on the rims of a gap may be shut in at its foot.
        let from = if under { seeker.lands(at) } else { at };
        // A leap under a floor only bumps against it.
        let leaves = seeker.leaves(from, !under);
        if leaves == Some(true) || leaves.is_none() && !under {
            return (at, SEEKS - seeker.left);
        }
    }
    seeker.left += SEEKS;
    let storey = land.storey(foot.x, foot.z);
    let foot = match storey {
        Some(floor) if land.sunk(foot) => Vector::new(foot.x, floor, foot.z),
        _ => foot,
    };
    let within = |to: &Vector| land.storey(to.x, to.z) == storey && !land.sunk(*to);
    let near = |rings: std::ops::RangeInclusive<usize>| {
        rings
            .flat_map(|ring| {
                let about = if ring == 0 { 1 } else { 12 };
                (0..about).map(move |i| (ring as f32 * 0.5, i as f32 / 12.0))
            })
            .map(|(far, turn)| {
                let way = turn * std::f32::consts::TAU;
                (foot.x + way.sin() * far, foot.z + way.cos() * far)
            })
            .filter(|&(x, z)| land.within(x, z))
            .map(|(x, z)| Vector::new(x, foot.y.max(land.height(x, z)), z))
            .map(|to| Vector::new(to.x, to.y.max(floor(physics, land, to)), to.z))
            .map(|to| rests(physics, land, to))
            .filter_map(|to| settled(physics, to))
    };
    // Whoever was in a house stays in it if there is any room.
    let near = storey
        .and_then(|_| near(0..=8).filter(within).find(|&to| seeker.strolls(to)))
        .or_else(|| near(1..=16).find(|&to| seeker.strolls(to)));
    let at = near.unwrap_or_else(|| {
        let [x, _, z] = DOOR;
        Vector::new(x, land.height(x, z), z)
    });
    (at, 2 * SEEKS - seeker.left)
}

/// The valley and who is in it, stepped at a fixed tick. Characters never
/// collide with each other, so a zone holding one player moves it exactly as a
/// zone holding many does; that is what lets the client predict.
pub struct Zone {
    world: World,
    schedule: Schedule,
    tick: u64,
    /// How many steps those took who came in since the last tick.
    sought: usize,
}

/// Tells the creatures whom there is to hunt.
fn scent(
    physics: Res<Physics>,
    ids: Res<Ids>,
    mut preys: ResMut<Preys>,
    folk: Res<Folk>,
    land: Res<Land>,
    bodies: Query<(&Body, Option<&Company>)>,
) {
    preys.0.clear();
    // Nothing that hunts goes in after one who is within.
    let out = folk.afoot().filter(|&(_, foot)| !land.0.floored(foot));
    preys.0.extend(out.map(|(id, foot)| Prey {
        who: Quarry::villager(id),
        at: [foot[0], foot[2]],
        y: None,
    }));
    for (&player, &entity) in &ids.0 {
        let Ok((body, company)) = bodies.get(entity) else {
            continue;
        };
        let foot = physics.0.foot_position(&body.0);
        let who = |ally| Quarry { player, ally };
        if !company.is_some_and(|c| c.down) {
            preys.0.push(Prey {
                who: who(None),
                at: [foot.x, foot.z],
                y: Some(foot.y),
            });
        }
        let allies = company.map_or(&[][..], |c| &c.allies);
        preys.0.extend(allies.iter().map(|&(n, [x, y, z])| Prey {
            who: who(Some(n)),
            at: [x, z],
            y: Some(y),
        }));
    }
}

/// The players by their numbers, for systems.
#[derive(Resource, Default)]
struct Ids(BTreeMap<PlayerId, Entity>);

impl Default for Zone {
    fn default() -> Self {
        Self::new(Valley::baked())
    }
}

impl Zone {
    pub fn new(valley: Valley) -> Self {
        let mut physics = PhysicsWorld::new(config());
        physics.add_colliders((0, 0), valley.colliders());
        let mut world = World::new();
        world.insert_resource(Physics(physics));
        world.insert_resource(Land(valley));
        let mut schedule = Schedule::default();
        world.init_resource::<Marks>();
        world.init_resource::<Ids>();
        schedule.add_systems((walk, delve, dungeon::fade));
        Self {
            world,
            schedule,
            tick: 0,
            sought: 0,
        }
    }

    /// The same with its creatures in it, which only the zone itself moves.
    pub fn peopled() -> Self {
        let mut zone = Self::default();
        let woods = Woods::of(&zone.world.resource::<Land>().0);
        zone.world.insert_resource(woods);
        zone.world.init_resource::<Foes>();
        zone.world.init_resource::<Folk>();
        zone.world.init_resource::<Raids>();
        zone.world.init_resource::<Cage>();
        zone.world.init_resource::<Veins>();
        zone.world.init_resource::<Picks>();
        zone.schedule
            .add_systems((foe::release, foe::forget).chain().after(delve));
        zone.world.init_resource::<Preys>();
        zone.world.init_resource::<Bites>();
        creature::settle(&mut zone.world);
        zone.schedule.add_systems(
            (
                scent,
                creature::prowl,
                creature::maul,
                creature::hear,
                creature::renew,
            )
                .chain()
                .after(walk),
        );
        zone
    }

    fn stands(&self, id: PlayerId) -> Option<([f32; 3], bool)> {
        self.state(id).map(|s| (s.foot, s.below))
    }

    /// Where a player's page has the foes it moves. Gives those that were
    /// theirs to move.
    pub fn lead(&mut self, id: PlayerId, told: Vec<(Named, Stood)>) -> Vec<String> {
        let Some((foot, below)) = self.stands(id) else {
            return Vec::new();
        };
        let (folk, foes): (Vec<_>, _) = told.into_iter().partition(|(n, _)| folk::is(&n.id));
        let mut theirs = foe::lead(&mut self.world, (id, foot, below), foes, self.tick);
        if let Some(mut all) = self.world.get_resource_mut::<Folk>() {
            let folk = if below { Vec::new() } else { folk };
            theirs.extend(all.lead((id, foot), folk, self.tick));
        }
        theirs
    }

    /// A player's blow on a foe. Returns whether it could land.
    pub fn hit(&mut self, id: PlayerId, blow: &Blow) -> bool {
        let Some((foot, below)) = self.stands(id) else {
            return false;
        };
        if let Some(wolf) = creature::wolf(&blow.foe) {
            let by = [foot[0], foot[2]];
            let lands = !below && creature::sever(&mut self.world, wolf, by, STRIKES, blow.gone);
            if lands && let Some(mut foes) = self.world.get_resource_mut::<Foes>() {
                foes.changed.push(blow.foe.clone());
            }
            return lands;
        }
        let lands = foe::strike(&mut self.world, foot, below, blow);
        if lands && raid::is(&blow.foe) {
            raid::rouse(&mut self.world, &blow.foe, foot);
        }
        lands
    }

    /// A player takes `(what, how many, how many were gone)` from a dead foe.
    pub fn search(&mut self, id: PlayerId, foe: &str, what: (&str, u32, u32)) -> bool {
        let at = self.stands(id);
        at.is_some_and(|at| foe::search(&mut self.world, at, foe, what))
    }

    /// How many blows a thing in the dungeon has had.
    pub fn blows(&self, id: &str) -> i32 {
        dungeon::value(&self.world, id, dungeon::Kind::Blows)
    }

    /// Has a thing in the dungeon be as another zone had it for `left` more ticks; tells how it is if that is new.
    pub fn recall(&mut self, id: &str, was: (dungeon::Kind, i32), left: u64) -> Option<Mark> {
        dungeon::recall(&mut self.world, id, was, left)
    }

    /// Has at least so many of each thing be gone from a foe, for all.
    pub fn strip(&mut self, foe: &str, gone: BTreeMap<String, u32>) {
        foe::strip(&mut self.world, foe, gone);
    }

    /// Has a foe who is not here have all it was laid out with.
    pub fn fill(&mut self, foe: &str) {
        foe::fill(&mut self.world, foe);
    }

    /// In how many ticks a foe who is here is as laid out again.
    pub fn rests(&self, foe: &str) -> Option<u64> {
        foe::rests(&self.world, foe)
    }

    /// The blocks of the dungeon anyone is in, each once.
    pub fn blocks(&self) -> Vec<Block> {
        let mut all: Vec<Block> = Vec::new();
        for &entity in self.players().values() {
            if let Some(block) = self.world.get::<Place>(entity).map(Place::block)
                && !all.contains(&block)
            {
                all.push(block);
            }
        }
        all
    }

    /// The foes on their feet that anyone is near, and those of the village who
    /// run from them or fight them.
    pub fn foes(&mut self) -> Vec<FoeState> {
        let eyes: Vec<_> = self
            .snapshot()
            .into_iter()
            .map(|s| (s.foot, s.below))
            .collect();
        let mut all = foe::seen(&mut self.world, &eyes);
        if let Some(folk) = self.world.get_resource::<Folk>() {
            all.extend(folk.roused(&eyes));
        }
        all
    }

    pub fn fates(&self) -> Vec<Fate> {
        foe::fates(&self.world)
    }

    /// The fates that have changed since last asked.
    pub fn fated(&mut self) -> Vec<Fate> {
        foe::news(&mut self.world)
    }

    /// Whom of a player's the creatures may go for beside them.
    pub fn company(&mut self, id: PlayerId, company: Company) {
        if let Some(&entity) = self.players().get(&id) {
            self.world.entity_mut(entity).insert(company);
        }
    }

    /// Every creature anyone in the valley is near, in the order of their
    /// numbers, and after them those of the village who are hurt, wherever.
    pub fn creatures(&mut self) -> Vec<CreatureState> {
        let near: Vec<_> = self
            .snapshot()
            .into_iter()
            .filter(|s| !s.below)
            .map(|s| [s.foot[0], s.foot[2]])
            .collect();
        let mut all: Vec<_> = self
            .world
            .query::<(&Creature, &creature::Kind, &Stance, &Health, &Mind)>()
            .iter(&self.world)
            .filter(|(_, _, s, ..)| {
                let at = [s.foot[0], s.foot[2]];
                near.iter().any(|&p| apart(p, at) < SHOWS)
            })
            .map(|(c, &kind, s, h, m)| CreatureState {
                id: c.0,
                kind,
                foot: s.foot,
                yaw: s.yaw,
                left: h.now / h.most,
                does: m.does,
                begun: m.begun,
                after: m.after,
            })
            .collect();
        all.sort_by_key(|c| c.id);
        if let Some(folk) = self.world.get_resource::<Folk>() {
            all.extend(folk.seen(self.tick));
        }
        all
    }

    /// A blow of a player's on a creature, or of a foe their page moves on one
    /// of the village. Returns whether it took anything.
    pub fn strike(&mut self, id: PlayerId, creature: u32, harm: f32, shakes: bool) -> bool {
        let Some(by) = self.state(id).filter(|s| !s.below) else {
            return false;
        };
        if creature >= folk::FIRST {
            let tick = self.tick;
            return self
                .world
                .get_resource_mut::<Folk>()
                .is_some_and(|mut f| f.strike(creature, by.foot, harm.min(HARM), tick));
        }
        let by = [by.foot[0], by.foot[2]];
        self.world
            .query::<(&Creature, &Stance, &mut Health, &mut Mind)>()
            .iter_mut(&mut self.world)
            .find(|(c, s, ..)| c.0 == creature && apart(by, [s.foot[0], s.foot[2]]) <= STRIKES)
            .is_some_and(|(_, _, mut health, mut mind)| {
                let who = Quarry {
                    player: id,
                    ally: None,
                };
                creature::strike((&mut health, &mut mind), Some(who), harm.min(HARM), shakes)
            })
    }

    /// The bites there have been since last asked.
    pub fn bites(&mut self) -> Vec<Bite> {
        self.world
            .get_resource_mut::<Bites>()
            .map(|mut b| std::mem::take(&mut b.0))
            .unwrap_or_default()
    }

    fn players(&self) -> &BTreeMap<PlayerId, Entity> {
        &self.world.resource::<Ids>().0
    }

    pub fn tick(&self) -> u64 {
        self.tick
    }

    /// How many hours it is since the first midnight.
    pub fn hours(&self) -> f64 {
        folk::hour(self.tick)
    }

    /// Has it be `hour` of the first day, if that is not past.
    pub fn wait(&mut self, hour: f64) {
        self.skip(folk::at(hour));
    }

    /// Has it be `tick`, if that is not past.
    pub fn skip(&mut self, tick: u64) {
        self.tick = self.tick.max(tick);
        if let Some(mut foes) = self.world.get_resource_mut::<Foes>() {
            foes.now = self.tick;
        }
    }

    pub fn len(&self) -> usize {
        self.players().len()
    }

    pub fn is_empty(&self) -> bool {
        self.players().is_empty()
    }

    pub fn within(&self, x: f32, z: f32) -> bool {
        self.world.resource::<Land>().0.within(x, z)
    }

    /// Stands a player at `at`, on the nearest floor under that or on the ground.
    pub fn join(&mut self, id: PlayerId, at: [f32; 3]) {
        self.comes(id, at, None);
    }

    /// The same without a search for a way out: where there is no room they come in at `else_at`.
    pub fn join_unsought(&mut self, id: PlayerId, at: [f32; 3], else_at: [f32; 3]) {
        self.comes(id, at, Some(else_at));
    }

    fn comes(&mut self, id: PlayerId, [x, y, z]: [f32; 3], else_at: Option<[f32; 3]>) {
        if self.players().contains_key(&id) {
            return;
        }
        let ground = self.world.resource::<Land>().0.height(x, z);
        let foot = Vector::new(x, y.clamp(ground, ground + 20.0), z);
        let mut handle = self
            .world
            .resource_mut::<Physics>()
            .0
            .spawn_character(foot + CARRIED);
        let physics = &self.world.resource::<Physics>().0;
        let land = &self.world.resource::<Land>().0;
        let foot = rests(physics, land, foot);
        let (at, steps) = match else_at {
            None => enters(physics, land, handle, foot),
            Some(else_at) => {
                let at = clear(physics, land, handle, out(physics, foot));
                let room = !physics.within(at + CARRIED);
                (if room { at } else { else_at.into() }, 0)
            }
        };
        self.world
            .resource_mut::<Physics>()
            .0
            .place_character(&mut handle, at + CARRIED, false);
        self.sought += steps + ROOM;
        let entity = self
            .world
            .spawn((Body(handle), Rise(Some(0.0)), Rein(LEAD), Intent::default()))
            .id();
        self.world.resource_mut::<Ids>().0.insert(id, entity);
    }

    pub fn leave(&mut self, id: PlayerId) {
        let Some(entity) = self.world.resource_mut::<Ids>().0.remove(&id) else {
            return;
        };
        if let Some(body) = self.world.get::<Body>(entity).copied() {
            self.world
                .resource_mut::<Physics>()
                .0
                .remove_character(&body.0);
        }
        self.world.despawn(entity);
    }

    pub fn input(&mut self, id: PlayerId, input: Input) {
        if let Some(&entity) = self.players().get(&id)
            && let Some(mut intent) = self.world.get_mut::<Intent>(entity)
        {
            intent.push(input);
        }
    }

    /// Has a player in the dungeon, at `foot` there, and not in the valley.
    pub fn delve(&mut self, id: PlayerId, foot: [f32; 3]) {
        if self.players().contains_key(&id) || !foot.iter().all(|v| v.is_finite()) {
            return;
        }
        let entity = self.world.spawn((Place::new(foot), Intent::default())).id();
        self.world.resource_mut::<Ids>().0.insert(id, entity);
    }

    /// Marks a thing in the dungeon, or a vein of ore in the valley, for a player
    /// who is by it, and returns how it then is; `None` where there is nothing to
    /// tell.
    pub fn mark(&mut self, id: PlayerId, mark: Mark) -> Option<Mark> {
        // Pages up to 0.1.50 tell of these once they are had.
        if picks::named(&mark.id) || veins::named(&mark.id) {
            return self.claim(id, &mark.id).flatten();
        }
        let place = self
            .world
            .get::<Place>(*self.players().get(&id)?)
            .copied()?;
        if cage::is(&mark) {
            let tick = self.tick;
            let mut cage = self.world.get_resource_mut::<Cage>()?;
            cage.pull(place.foot, &mark.id, tick);
            return None;
        }
        dungeon::mark(&mut self.world, &place, mark, self.tick)
    }

    /// Has a player have what is named, if it is by them and nobody has had it:
    /// what grows wild, a vein, a dead wolf to skin, or what a thing in the
    /// dungeon holds. Of all who ask, one has it. Returns what all are to be
    /// told of it, or `None` if it is not theirs.
    pub fn claim(&mut self, id: PlayerId, name: &str) -> Option<Option<Mark>> {
        let (foot, below) = self.stands(id)?;
        if below {
            let place = self
                .world
                .get::<Place>(*self.players().get(&id)?)
                .copied()?;
            return dungeon::empty(&mut self.world, &place, name, self.tick).map(Some);
        }
        if picks::named(name) {
            let mut picks = self.world.get_resource_mut::<Picks>()?;
            return picks.pick(id, foot, name, self.tick).map(Some);
        }
        if veins::named(name) {
            let mut veins = self.world.get_resource_mut::<Veins>()?;
            return veins.work(foot, name, self.tick).map(Some);
        }
        let wolf = creature::wolf(name)?;
        creature::skin(&mut self.world, wolf, [foot[0], foot[2]]).then_some(None)
    }

    /// All that is not as it was laid out in the dungeon, the veins of ore that
    /// are worked out, and what has been picked.
    pub fn marks(&mut self) -> Vec<Mark> {
        let cage = self.world.get_resource::<Cage>().map(Cage::told);
        let veins = self.world.get_resource::<Veins>();
        let veins: Vec<_> = veins.iter().flat_map(|v| v.all(self.tick)).collect();
        let picks = self.world.get_resource::<Picks>();
        let picks: Vec<_> = picks.iter().flat_map(|p| p.all(self.tick)).collect();
        self.world
            .query::<&Mark>()
            .iter(&self.world)
            .cloned()
            .chain(cage)
            .chain(veins)
            .chain(picks)
            .collect()
    }

    /// What has gone back to how it was laid out since last asked, and how the
    /// cage is if it does something else.
    pub fn faded(&mut self) -> Vec<Mark> {
        let cage = self.world.get_resource_mut::<Cage>();
        let news = cage.and_then(|mut c| c.news());
        let mut all = std::mem::take(&mut self.world.resource_mut::<Marks>().faded);
        all.extend(news);
        all
    }

    /// Puts a character in a state the server sent, before replaying the
    /// inputs it had not seen.
    pub fn reset(&mut self, state: &PlayerState) {
        let Some(&entity) = self.players().get(&state.id) else {
            return;
        };
        if let Some(mut place) = self.world.get_mut::<Place>(entity) {
            *place = Place::new(state.foot);
            self.world.entity_mut(entity).insert(Intent::told(state));
            return;
        }
        let Some(Body(mut handle)) = self.world.get::<Body>(entity).copied() else {
            return;
        };
        let [x, y, z] = state.foot;
        self.world.resource_mut::<Physics>().0.place_character(
            &mut handle,
            Vector::new(x, y, z) + CARRIED,
            state.rise.is_none(),
        );
        self.world.entity_mut(entity).insert((
            Body(handle),
            Rise(state.rise),
            Rein(LEAD),
            Intent::told(state),
        ));
    }

    /// How many steps those took who came in since the last tick: past `SEEKS` whoever comes next is to wait for the next one.
    pub fn sought(&self) -> usize {
        self.sought
    }

    pub fn step(&mut self) {
        self.sought = 0;
        self.schedule.run(&mut self.world);
        self.world.clear_trackers();
        self.tick += 1;
        if let Some(mut folk) = self.world.get_resource_mut::<Folk>() {
            folk.mend(self.tick);
        }
        if self.world.contains_resource::<Cage>() {
            cage::step(&mut self.world, self.tick);
        }
        if self.world.contains_resource::<Raids>() {
            raid::step(&mut self.world, self.tick);
        }
    }

    pub fn state(&self, id: PlayerId) -> Option<PlayerState> {
        self.state_of(id, *self.players().get(&id)?)
    }

    /// Every character, in id order.
    pub fn snapshot(&self) -> Vec<PlayerState> {
        self.players()
            .iter()
            .filter_map(|(&id, &e)| self.state_of(id, e))
            .collect()
    }

    fn state_of(&self, id: PlayerId, entity: Entity) -> Option<PlayerState> {
        let e = self.world.get_entity(entity).ok()?;
        let intent = e.get::<Intent>()?;
        if let Some(place) = e.get::<Place>() {
            return Some(PlayerState {
                id,
                foot: place.foot,
                yaw: intent.input.yaw,
                pitch: intent.input.pitch,
                rise: None,
                ack: intent.input.seq,
                riding: false,
                below: true,
            });
        }
        let (body, rise) = (e.get::<Body>()?, e.get::<Rise>()?);
        let f = self.world.resource::<Physics>().0.foot_position(&body.0) - CARRIED;
        Some(PlayerState {
            id,
            foot: [f.x, f.y, f.z],
            yaw: intent.input.yaw,
            pitch: intent.input.pitch,
            rise: rise.0,
            ack: intent.input.seq,
            riding: intent.input.ride.is_some(),
            below: false,
        })
    }
}

#[cfg(test)]
mod held;
#[cfg(test)]
mod slides;

#[cfg(test)]
mod tests {
    use super::*;
    use simbody3d::rapier3d::prelude::ColliderBuilder;

    fn enters_at(physics: &mut PhysicsWorld, land: &Valley, x: f32, z: f32) -> (Vector, usize) {
        let foot = Vector::new(x, land.height(x, z), z);
        let ch = physics.spawn_character(foot + CARRIED);
        let found = enters(physics, land, ch, foot);
        physics.remove_character(&ch);
        found
    }

    #[test]
    fn whoever_comes_in_among_furniture_costs_few_casts() {
        let land = Valley::baked();
        let mut physics = PhysicsWorld::new(config());
        physics.add_colliders((0, 0), land.colliders());
        for [x, z] in [
            [-1.512, 66.455],
            [-1.682, 66.745],
            [-32.508, 13.456],
            [-10.412, -0.731],
            [-4.814, -0.435],
        ] {
            let before = physics.casts();
            enters_at(&mut physics, &land, x, z);
            let casts = physics.casts() - before;
            assert!(casts < 12_000, "{casts} casts at {x}, {z}");
        }
    }

    /// Has one leap for a while, whenever they can and each time another way,
    /// and tells how far they got at the most, how high, and how high they stood.
    fn leaps_about(physics: &mut PhysicsWorld, land: &Valley, foot: Vector) -> [f32; 3] {
        let mut ch = physics.spawn_character(foot + CARRIED);
        let (mut sweep, mut rise) = (physics.sweep(&ch), Rise(None));
        let mut most = [0f32; 3];
        for t in 0..900 {
            let way = (t / 60) as f32 * 2.4;
            let input = Input {
                x: way.sin(),
                z: way.cos(),
                jump: true,
                ..Input::default()
            };
            if rise.0.is_none() && shut(physics, land, sweep.foot) {
                rise.0 = Some(HEAVE);
            }
            stride(&input, &mut rise, &mut ch, &mut sweep, physics, land);
            let at = sweep.foot - CARRIED;
            let stood = if rise.0.is_none() {
                at.y - land.height(at.x, at.z)
            } else {
                0.0
            };
            most = [
                most[0].max(gap(at, foot)),
                most[1].max(at.y - foot.y),
                most[2].max(stood),
            ];
        }
        most
    }

    /// The walls of a gap that just holds one, so high over the green.
    fn pit(high: f32) -> (PhysicsWorld, Valley, Vector) {
        gap_of(high, 0.42)
    }

    /// The same with the middle of each wall so `far` off.
    fn gap_of(high: f32, far: f32) -> (PhysicsWorld, Valley, Vector) {
        let (mut physics, land, [x, z]) = walled(&[]);
        let y = land.height(x, z);
        let sides = [[far, 0.0], [-far, 0.0], [0.0, far], [0.0, -far]];
        let all = sides.map(|[u, v]| {
            ColliderBuilder::cuboid(0.3, high / 2.0 + 1.0, 0.3)
                .translation(Vector::new(x + u, y + high / 2.0 - 1.0, z + v))
                .build()
        });
        physics.add_colliders((1, 0), all.to_vec());
        (physics, land, Vector::new(x, y, z))
    }

    #[test]
    fn one_who_is_shut_in_a_gap_leaps_out_of_it() {
        let (mut physics, land, foot) = pit(2.3);
        let [far, ..] = leaps_about(&mut physics, &land, foot);
        assert!(far > LEAVES, "{far} m");
    }

    #[test]
    fn one_who_is_shut_in_gets_through_neither_a_wall_nor_what_is_overhead() {
        let (mut physics, land, foot) = pit(30.0);
        let [far, high, stood] = leaps_about(&mut physics, &land, foot);
        assert!(
            far < 0.1 && (2.0..2.6).contains(&high) && stood < 0.01,
            "{far} m, {high} m up, stood {stood} m up"
        );
        let lid = ColliderBuilder::cuboid(3.0, 0.1, 3.0)
            .translation(foot + Vector::new(0.0, 2.0, 0.0))
            .build();
        let (mut physics, land, foot) = pit(2.3);
        physics.add_colliders((2, 0), vec![lid]);
        let [far, high, _] = leaps_about(&mut physics, &land, foot);
        assert!(far < 0.1 && high < 1.9, "{far} m, {high} m up");
    }

    #[test]
    fn one_who_stood_over_a_gap_with_no_room_is_not_let_down_into_it() {
        let (physics, land, foot) = gap_of(1.5, 0.38);
        let over = |up: f32| rests(&physics, &land, foot + Vector::new(0.0, up, 0.0)).y - foot.y;
        assert!((0.9..1.6).contains(&over(1.5)), "{} m up", over(1.5));
        assert!((over(4.0) - over(1.5)).abs() < 0.1, "{} m up", over(4.0));
        let (physics, land, _) = walled(&[]);
        assert!(
            (rests(&physics, &land, foot + Vector::new(0.0, 4.0, 0.0)).y - foot.y).abs() < 0.01
        );
    }

    #[test]
    fn nobody_stands_in_the_air_beside_a_wall_or_in_a_corner() {
        let corner = [[1.0, 0.0, 0.5, 2.0], [0.0, 1.0, 2.0, 0.5]];
        for walls in [&corner[..1], &corner] {
            for (u, v) in [(0.0, 0.0), (0.2, 0.2), (0.17, 0.1)] {
                let (mut physics, land, [x, z]) = walled(walls);
                let foot = Vector::new(x + u, land.height(x + u, z + v), z + v);
                let [_, high, stood] = leaps_about(&mut physics, &land, foot);
                assert!(
                    high < 1.5 && stood < 0.01,
                    "{high} m up, stood {stood} m up"
                );
            }
        }
    }

    #[test]
    fn one_who_can_walk_off_leaps_no_higher_for_it() {
        let (physics, land, [x, z]) = walled(&[[0.5, 0.0, 0.1, 3.0]]);
        let foot = Vector::new(x, land.height(x, z), z);
        assert!(!shut(&physics, &land, foot + CARRIED));
    }

    /// A level green, with walls about it too high to leap: each by its middle there and half of how wide and deep.
    fn walled(walls: &[[f32; 4]]) -> (PhysicsWorld, Valley, [f32; 2]) {
        let land = Valley::baked();
        let mut physics = PhysicsWorld::new(config());
        let [x, z] = [-78.0, -668.0];
        let y = land.height(x, z);
        let all = walls.iter().map(|&[u, v, w, d]| {
            ColliderBuilder::cuboid(w, 30.0, d)
                .translation(Vector::new(x + u, y, z + v))
                .build()
        });
        physics.add_colliders((0, 0), all.collect());
        (physics, land, [x, z])
    }

    /// Cells as far apart as `wide`, for further than is looked.
    fn cells(wide: f32) -> Vec<[f32; 4]> {
        (-8..=8)
            .flat_map(|i| {
                let by = (i as f32 + 0.5) * wide;
                [[by, 0.0, 0.05, 9.0], [0.0, by, 9.0, 0.05]]
            })
            .collect()
    }

    #[test]
    fn whoever_finds_no_way_out_comes_in_at_the_door_after_so_many_steps() {
        let (mut physics, land, [x, z]) = walled(&cells(0.5));
        let (at, steps) = enters_at(&mut physics, &land, x, z);
        assert_eq!((at.x, at.z), (DOOR[0], DOOR[2]));
        assert!(steps <= 2 * SEEKS, "{steps} steps");
    }

    #[test]
    fn whoever_may_have_a_way_out_that_takes_too_long_to_find_is_left_where_they_are() {
        let (mut physics, land, [x, z]) = walled(&cells(1.5));
        let (at, steps) = enters_at(&mut physics, &land, x, z);
        assert_eq!((at.x, at.z, steps), (x, z, SEEKS));
    }

    #[test]
    fn nobody_is_moved_from_where_only_a_winding_way_leads_out() {
        // Up, across and down again on the other side of a wall.
        let walls = [
            [-0.25, 0.5, 0.05, 0.8],
            [0.3, 0.3, 0.1, 0.5],
            [0.85, 0.2, 0.05, 1.1],
            [0.3, 1.25, 0.65, 0.05],
            [0.0, -0.25, 0.35, 0.05],
        ];
        let end = [0.6, -0.25, 0.3, 0.05];
        for (walls, open) in [
            (walls.to_vec(), true),
            ([&walls[..], &[end]].concat(), false),
        ] {
            let (mut physics, land, [x, z]) = walled(&walls);
            if open {
                let (at, _) = enters_at(&mut physics, &land, x, z);
                assert_eq!((at.x, at.z), (x, z));
            }
            let foot = Vector::new(x, land.height(x, z), z);
            let mut seeker = Seeker {
                ch: physics.spawn_character(foot + CARRIED),
                physics: &physics,
                land: &land,
                left: 100_000,
            };
            assert!(!seeker.strolls(foot));
            assert_eq!(seeker.leaves(foot, true), Some(open));
        }
    }
}
