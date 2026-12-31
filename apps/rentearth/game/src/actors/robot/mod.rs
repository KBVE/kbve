//! The old robots crewing the starship (`bake/robot.sh`), each at its own
//! [`Post`]: it rests a while, then rolls along its own stretch of the ship's
//! ways on its two wheels, balanced over them, pulling aside for whoever
//! comes by. One goes out with the player when they leave the ship; now and
//! then, landed, another rolls down the ramp to look over the ship from
//! the deck. Each is back aboard before the ship goes. Its head turns to the
//! player near it; left alone, it looks about. Its face brightens near the
//! player and dozes off when nobody comes; each is kept in a [`Finish`] of
//! its own.

mod drive;
mod escort;
mod kind;
mod look;

use bevy::gltf::GltfMaterialName;
use bevy::prelude::*;
use bevy::world_serialization::{WorldAssetRoot, WorldInstanceReady};

use crate::actors::crew::{OUTSIDE, WAYS};
use crate::actors::figure::Selected;
use crate::actors::people::nav::Nav;
use crate::actors::people::{Ally, Npc, Player};
use crate::craft::launch::{Launch, Rig};
use crate::craft::seat::Sitting;
use crate::craft::state::ShipState;
use crate::places::solid::{STEP, Solids};
use crate::world::terrain::height;
use drive::{Balance, WHEEL};
use escort::{Escorting, Reach};
pub use kind::Kind;
pub use look::{Finish, Mood};
use look::{Looked, keep, parts, show};

const MODEL: &str = "robots/old_robot/old_robot.glb";
/// Metres a second a robot comes down to the ground it has rolled off over.
const FALLS: f32 = 6.0;
/// How quickly it gets up to its pace or stops, a second; how fast it turns,
/// radians a second; its wheels' radius.
const SPEEDS: f32 = 1.2;
const TURNS: f32 = 2.2;
const REACHED: f32 = 0.15;
/// Within this of the player its head follows them, as far round as `REACH`
/// either way; within `HELD` of another robot ahead it waits.
const NOTICES: f32 = 5.0;
const REACH: f32 = 1.9;
const HELD: f32 = 1.3;
const HEAD_TURNS: f32 = 3.0;
/// Someone within `YIELDS` of it, it pulls `ASIDE` metres off its road, its
/// body `BODY` clear of the walls, and goes back once nobody has been within
/// `CLEAR` for `CLEARS` seconds.
const YIELDS: f32 = 2.4;
const ASIDE: f32 = 0.9;
const BODY: f32 = 0.35;
const CLEAR: f32 = 3.0;
const CLEARS: f32 = 1.2;
/// Ashore, it waits aside at most `WAITS` seconds for a crowd to clear, then
/// presses on through for `PRESSES`.
const WAITS: f32 = 5.0;
const PRESSES: f32 = 4.0;
/// Seconds between glances about when nobody is near.
const GLANCES: (f32, f32) = (2.0, 5.0);
/// Within this of the player it is glad of them; stood this long with
/// nobody about, it dozes.
const GLAD: f32 = 2.5;
const DOZES: f32 = 5.0;
/// Seconds between blinks, and a blink.
const BLINKS: (f32, f32) = (2.5, 6.0);
const BLINK: f32 = 0.14;
/// Seconds landed before the first looks over the ship, and between one
/// back and the next going; how many things it looks at, seconds it looks
/// at each, its pace on a leg against its own; metres a leg bends out at
/// most; seconds getting no nearer the next point of its way before it
/// gives it up and turns back; how much faster it goes back when called.
const FIRST_TRIP: (f32, f32) = (60.0, 150.0);
const TRIPS: (f32, f32) = (150.0, 300.0);
const SIGHTS: (f32, f32) = (3.0, 5.99);
const INSPECTS: (f32, f32) = (3.0, 9.0);
const STROLLS: (f32, f32) = (0.7, 1.15);
const BENDS: (f32, f32) = (1.2, 3.5);
const GIVES_UP: f32 = 20.0;
const HURRIED: f32 = 1.7;
/// Metres off the ship's footprint within which the player off it has the
/// escort come out; past `STRAYS` from it, it goes home; seconds between
/// its plans; metres a second under which the player is stood.
const COMES: f32 = 25.0;
const STRAYS: f32 = 150.0;
const REPLANS: f32 = 0.6;
const STOOD: f32 = 0.3;
/// Seconds with no way to the player known before it gives them up.
const LOST: f32 = 6.0;
/// Metres a second the escort goes at most, catching up: past a walk, short
/// of a run.
const KEEPS_UP: f32 = 2.6;

/// Where one of the ship's robots keeps: how it gets about, its finish; the
/// stretch it rolls along, points on the links of `crew::WAYS` (from, to,
/// how far between); its pace, metres a second; and how long it rests, at
/// least and at most.
pub struct Post {
    pub kind: Kind,
    pub escorts: bool,
    pub finish: Finish,
    pub stretch: &'static [(usize, usize, f32)],
    pub pace: f32,
    pub rests: (f32, f32),
}

/// The hold from the ramp's head to short of the stairs' foot; the passenger
/// deck from well past the hold to short of its seats; the upper deck clear
/// of the stairs' head and the cockpit. No two stretches come near.
pub const POSTS: [Post; 3] = [
    Post {
        kind: Kind::TwoWheel,
        escorts: true,
        finish: Finish::Worn,
        stretch: &[(2, 3, 0.55), (3, 3, 0.0), (3, 6, 0.45)],
        pace: 0.75,
        rests: (6.0, 16.0),
    },
    Post {
        kind: Kind::TwoWheel,
        escorts: false,
        finish: Finish::Hauler,
        stretch: &[(3, 4, 0.6), (4, 4, 0.0), (4, 5, 0.8)],
        pace: 0.9,
        rests: (4.0, 11.0),
    },
    Post {
        kind: Kind::TwoWheel,
        escorts: false,
        finish: Finish::Refurbished,
        stretch: &[
            (7, 8, 0.5),
            (8, 8, 0.0),
            (8, 9, 0.5),
            (9, 9, 0.0),
            (9, 10, 0.5),
        ],
        pace: 0.6,
        rests: (8.0, 20.0),
    },
];

pub struct RobotPlugin;

impl Plugin for RobotPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Ashore>()
            .add_plugins(look::LookPlugin)
            .add_systems(
                Update,
                (put, roll).chain().in_set(crate::base::Phase::Board),
            );
    }
}

/// The way over the deck from where it is to somewhere, or to off the
/// ramp's foot, in the ship's frame; none where it is blocked or past what
/// is known of the ground.
type Deck<'a> = dyn FnMut(Vec3, Option<Vec3>) -> Option<Vec<Vec3>> + 'a;

/// Whether a robot is off its stretch on a trip ashore: the ship waits.
#[derive(Resource, Default)]
pub struct Ashore(pub bool);

/// Where it is on a trip ashore: down the ramp, looking the ship over with
/// so many things to go, out with the player, back to the ramp's foot, up
/// to its stretch.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Trip {
    Home,
    Down,
    Out(u32),
    Escort,
    Back,
    Up,
}

#[derive(Component, Debug)]
pub struct Robot {
    seed: u32,
    turns: u32,
    kind: Kind,
    escorts: bool,
    escorting: bool,
    replan: f32,
    waiting: bool,
    lost: f32,
    stroll: f32,
    inspecting: bool,
    place: Vec3,
    stretch: Vec<Vec3>,
    on: Vec<(usize, usize)>,
    at: usize,
    way: Vec<Vec3>,
    pace: f32,
    rest_for: (f32, f32),
    rests: f32,
    aside: Option<Vec3>,
    clear: f32,
    waited: f32,
    presses: f32,
    speed: f32,
    yaw: f32,
    wheels: Vec2,
    balance: Balance,
    trip: Trip,
    sights: Vec<Vec3>,
    walked: Vec<Vec3>,
    leg: f32,
    best: f32,
    hurry: bool,
    look: f32,
    glance: (f32, f32),
    joints: Option<Joints>,
    pub finish: Finish,
    face: Option<Handle<Looked>>,
    shown: (Mood, bool),
    still: f32,
    blink: f32,
}

/// A joint, its rest rotation and the axis it turns about in its own frame.
#[derive(Debug, Clone, Copy)]
struct Joint {
    of: Entity,
    rest: Quat,
    axis: Vec3,
}

#[derive(Debug, Clone, Copy)]
struct Joints {
    left: Joint,
    right: Joint,
    head: Joint,
}

/// A share nought to one, the same for the same seed and count.
fn unit(seed: u32, n: u32) -> f32 {
    let mut h = seed.wrapping_mul(0x9E37_79B9) ^ n.wrapping_mul(0x85EB_CA6B);
    h ^= h >> 15;
    h = h.wrapping_mul(0x2C1B_3C6D);
    h ^= h >> 12;
    (h & 0xFFFF) as f32 / 65_535.0
}

fn between((lo, hi): (f32, f32), share: f32) -> f32 {
    lo + (hi - lo) * share
}

/// The angle from `from` round to `to`, shortest way.
fn gap(from: f32, to: f32) -> f32 {
    (to - from + std::f32::consts::PI).rem_euclid(std::f32::consts::TAU) - std::f32::consts::PI
}

/// The heading that looks from `from` to `to`.
fn heading(from: Vec3, to: Vec3) -> f32 {
    let d = (to - from).xz();
    (-d.x).atan2(-d.y)
}

impl Post {
    fn points(&self) -> Vec<Vec3> {
        self.stretch
            .iter()
            .map(|&(a, b, t)| WAYS[a].lerp(WAYS[b], t))
            .collect()
    }
}

impl Robot {
    fn new(post: &Post, seed: u32) -> Self {
        let stretch = post.points();
        let yaw = heading(stretch[0], stretch[1]);
        Self {
            seed,
            turns: 0,
            kind: post.kind,
            escorts: post.escorts,
            escorting: false,
            replan: 0.0,
            waiting: false,
            lost: 0.0,
            stroll: 1.0,
            inspecting: false,
            place: stretch[0],
            stretch,
            on: post.stretch.iter().map(|&(a, b, _)| (a, b)).collect(),
            at: 0,
            way: Vec::new(),
            pace: post.pace,
            rest_for: post.rests,
            rests: between(post.rests, unit(seed, 0)),
            aside: None,
            clear: 0.0,
            waited: 0.0,
            presses: 0.0,
            speed: 0.0,
            yaw,
            wheels: Vec2::ZERO,
            balance: Balance::default(),
            trip: Trip::Home,
            sights: Vec::new(),
            walked: Vec::new(),
            leg: 0.0,
            best: f32::MAX,
            hurry: false,
            look: 0.0,
            glance: (0.0, 0.0),
            joints: None,
            finish: post.finish,
            face: None,
            shown: (Mood::Idle, true),
            still: 0.0,
            blink: between(BLINKS, unit(seed, 1)),
        }
    }

    /// Off to another point of its stretch, along it.
    fn set_off(&mut self) {
        self.turns += 1;
        let others = self.stretch.len() - 1;
        let pick = ((unit(self.seed, self.turns) * others as f32) as usize).min(others - 1);
        let to = if pick >= self.at { pick + 1 } else { pick };
        self.way = match to > self.at {
            true => self.stretch[self.at + 1..=to].to_vec(),
            false => self.stretch[to..self.at].iter().rev().copied().collect(),
        };
        self.at = to;
    }

    /// One step over the floor toward `to`, turned toward it first, slowing
    /// to turn, and to stop on it if it `stops` there; stood if `held`.
    /// Where it then is, and whether it was there.
    fn toward(&mut self, here: Vec3, to: Vec3, stops: bool, held: bool, dt: f32) -> (Vec3, bool) {
        let flat = (to - here).xz();
        let off = flat.length();
        if off <= REACHED {
            if stops {
                self.speed = (self.speed - SPEEDS * dt).max(0.0);
            }
            return (here, true);
        }
        let turn = gap(self.yaw, heading(here, to)).clamp(-TURNS * dt, TURNS * dt);
        self.yaw += turn;
        let aim = gap(self.yaw, heading(here, to)).cos().max(0.0).powi(2);
        let pace = self.pace
            * match self.hurry {
                true => HURRIED,
                false => self.stroll,
            };
        let brake = match stops {
            true => (off * 1.5).max(0.2),
            false => pace,
        };
        let pace = match held {
            true => 0.0,
            false => pace.min(brake) * aim,
        };
        self.speed += (pace - self.speed).clamp(-SPEEDS * dt, SPEEDS * dt);
        let went = (self.speed * dt).min(off);
        let forward = Vec2::new(-self.yaw.sin(), -self.yaw.cos());
        let xz = here.xz() + forward * went;
        let y = here.y + (to.y - here.y) * (went / off).min(1.0);
        let (left, right) = drive::wheels(went, turn);
        self.wheels += Vec2::new(left, right) / WHEEL;
        (Vec3::new(xz.x, y, xz.y), false)
    }

    /// One step along its way, stood if `held`; rests at the end of it.
    fn step(&mut self, here: Vec3, held: bool, dt: f32) -> Vec3 {
        let Some(&to) = self.way.first() else {
            self.speed = (self.speed - SPEEDS * dt).max(0.0);
            return here;
        };
        let (went, there) = self.toward(here, to, self.way.len() == 1, held, dt);
        if there {
            self.way.remove(0);
            self.leg = 0.0;
            self.best = f32::MAX;
            if self.trip == Trip::Down {
                self.walked.push(to);
            }
            if self.way.is_empty() {
                self.turns += 1;
                self.inspecting = matches!(self.trip, Trip::Out(_));
                let rests = match self.trip {
                    Trip::Home => self.rest_for,
                    Trip::Out(_) => INSPECTS,
                    _ => (0.2, 0.4),
                };
                self.rests = between(rests, unit(self.seed, self.turns));
            }
        }
        went
    }

    /// The ship's ways from its stretch's point down to off the ramp, by the
    /// end of its link that is the shorter way there, or none if it cannot
    /// get there.
    fn down(&self) -> Option<Vec<Vec3>> {
        let (a, b) = self.on[self.at];
        let from = self.stretch[self.at];
        [a, b]
            .into_iter()
            .filter_map(|end| self.kind.route(end, OUTSIDE))
            .map(|route| {
                let way: Vec<Vec3> = route.into_iter().map(|n| WAYS[n]).collect();
                let long = way.windows(2).map(|w| w[0].distance(w[1])).sum::<f32>()
                    + from.distance(way[0]);
                (way, long)
            })
            .min_by(|x, y| x.1.total_cmp(&y.1))
            .map(|(way, _)| way)
    }

    fn ashore(&self) -> bool {
        self.trip != Trip::Home
    }

    /// Off down the ramp to look over `sights`, or out with the player if
    /// it `escorting`, if it can get there.
    fn go_ashore(&mut self, sights: Vec<Vec3>, escorting: bool) -> bool {
        let Some(way) = self.down() else {
            return false;
        };
        self.way = way;
        self.sights = sights;
        self.escorting = escorting;
        self.walked.clear();
        self.trip = Trip::Down;
        true
    }

    /// Of the things left to look at, the one it goes to next and the way
    /// there, bent out to one side, if any can be got to: near ones before
    /// far, not always the nearest.
    fn next_sight(&mut self, here: Vec3, outside: &mut Deck) -> Option<Vec<Vec3>> {
        let (seed, turns) = (self.seed, self.turns);
        let mut order: Vec<(usize, f32)> = self
            .sights
            .iter()
            .enumerate()
            .map(|(n, at)| {
                (
                    n,
                    at.xz().distance(here.xz()) + unit(seed, turns * 31 + n as u32) * 12.0,
                )
            })
            .collect();
        order.sort_by(|a, b| a.1.total_cmp(&b.1));
        let (pick, to, direct) = order.into_iter().find_map(|(n, _)| {
            let to = self.sights[n];
            outside(here, Some(to)).map(|way| (n, to, way))
        })?;
        self.sights.swap_remove(pick);
        let across = (to - here).xz();
        let side = Vec2::new(-across.y, across.x).normalize_or_zero()
            * between(BENDS, unit(seed, turns + 3))
            * if unit(seed, turns + 4) < 0.5 {
                -1.0
            } else {
                1.0
            };
        let bend = here.lerp(to, between((0.35, 0.65), unit(seed, turns + 5)))
            + Vec3::new(side.x, 0.0, side.y);
        let bent = (across.length() > 4.0)
            .then(|| {
                let mut way = outside(here, Some(bend))?;
                way.extend(outside(bend, Some(to))?);
                Some(way)
            })
            .flatten();
        self.stroll = between(STROLLS, unit(seed, turns + 6));
        Some(bent.unwrap_or(direct))
    }

    /// Out with the player: a plan each `REPLANS` seconds, by `plan` (from
    /// where it is to where it keeps), of the way to its place by them, or to
    /// where it waits short of what it cannot climb; home when they are too
    /// far or have gone aboard, or are past what is known of the ground.
    fn escort(
        &mut self,
        here: Vec3,
        by: Escorting,
        dt: f32,
        plan: &mut dyn FnMut(Vec3, Vec3) -> Reach,
        outside: &mut Deck,
    ) {
        self.replan -= dt;
        if self.replan > 0.0 {
            return;
        }
        self.replan = REPLANS;
        let reach = match by.far || by.called {
            true => Reach::Lost,
            false => plan(here, by.slot),
        };
        self.lost = match reach {
            Reach::Lost => self.lost + REPLANS,
            _ => 0.0,
        };
        if reach == Reach::Lost && !by.far && !by.called && self.lost < LOST {
            return;
        }
        match reach {
            Reach::Clear(way) => {
                if self.waiting {
                    info!("robot: {:?} rejoins the player", self.finish);
                }
                self.waiting = false;
                let off = here.xz().distance(by.slot.xz());
                self.stroll = (0.8 + off).min(KEEPS_UP) / self.pace;
                self.way = way;
            }
            Reach::Short(way) => {
                if !self.waiting {
                    info!("robot: {:?} waits, it cannot follow", self.finish);
                    self.waiting = true;
                    self.way = way;
                }
            }
            Reach::Lost => {
                info!("robot: {:?} heads back to the ship", self.finish);
                self.hurry = by.called;
                self.waiting = false;
                self.stroll = 1.0;
                match outside(here, None) {
                    Some(way) => {
                        self.way = way;
                        self.trip = Trip::Back;
                    }
                    None => self.turn_back(),
                }
            }
        }
    }

    /// Where it has been out with the player, kept as a way back: a point
    /// each couple of metres, cut back to where it crossed its own track.
    fn crumb(&mut self, here: Vec3) {
        if self
            .walked
            .last()
            .is_some_and(|last| last.xz().distance(here.xz()) < 2.0)
        {
            return;
        }
        if let Some(n) = self
            .walked
            .iter()
            .position(|at| at.xz().distance(here.xz()) < 1.5)
        {
            self.walked.truncate(n);
        }
        self.walked.push(here);
    }

    /// Back the way it came over the deck, to off the ramp's foot.
    fn turn_back(&mut self) {
        info!("robot: {:?} turns back at {:.1}", self.finish, self.place);
        let mut way: Vec<Vec3> = self.walked.drain(..).rev().collect();
        way.push(WAYS[OUTSIDE]);
        self.way = way;
        self.trip = Trip::Back;
    }

    /// Its rest over: what it does next.
    fn go_on(&mut self, here: Vec3, outside: &mut Deck) {
        self.turns += 1;
        self.leg = 0.0;
        self.best = f32::MAX;
        match self.trip {
            Trip::Home => self.set_off(),
            Trip::Down if self.escorting => {
                self.walked.clear();
                self.walked.push(WAYS[OUTSIDE]);
                self.trip = Trip::Escort;
                self.replan = 0.0;
            }
            Trip::Down => {
                self.walked.clear();
                self.trip = Trip::Out(between(SIGHTS, unit(self.seed, self.turns)) as u32);
                self.go_on(here, outside);
            }
            Trip::Escort => self.rests = REPLANS,
            Trip::Out(n) => {
                self.inspecting = false;
                let leg = match n > 0 && !self.hurry {
                    true => self.next_sight(here, outside),
                    false => None,
                };
                match leg {
                    Some(way) => {
                        self.walked.push(here);
                        self.walked
                            .extend(way.iter().take(way.len().saturating_sub(1)));
                        self.way = way;
                        self.trip = Trip::Out(n - 1);
                    }
                    None => {
                        self.stroll = 1.0;
                        match outside(here, None) {
                            Some(way) => {
                                self.way = way;
                                self.trip = Trip::Back;
                            }
                            None => self.turn_back(),
                        }
                    }
                }
            }
            Trip::Back => {
                let mut way = self.down().unwrap_or_default();
                way.reverse();
                way.push(self.stretch[self.at]);
                self.way = way;
                self.trip = Trip::Up;
            }
            Trip::Up => {
                info!("robot: {:?} back aboard", self.finish);
                self.trip = Trip::Home;
                self.hurry = false;
                self.escorting = false;
                self.stroll = 1.0;
                self.rests = between(self.rest_for, unit(self.seed, self.turns));
            }
        }
    }

    /// Put straight back on its stretch, its trip given up.
    fn home(&mut self) {
        self.trip = Trip::Home;
        self.hurry = false;
        self.escorting = false;
        self.waiting = false;
        self.stroll = 1.0;
        self.way.clear();
        self.aside = None;
        self.speed = 0.0;
        self.place = self.stretch[self.at];
    }

    /// Whether, getting no nearer a point of its trip for too long, it gave up: down
    /// the ramp, it goes back up the way it came; on the deck, back the way
    /// it came; on its way home, it is put home.
    fn given_up(&mut self, here: Vec3, dt: f32) -> bool {
        let Some(to) = self
            .way
            .first()
            .filter(|_| self.ashore() && self.trip != Trip::Escort)
        else {
            return false;
        };
        let off = here.xz().distance(to.xz());
        if off < self.best - 0.5 {
            self.best = off;
            self.leg = 0.0;
        }
        self.leg += dt;
        if self.leg <= GIVES_UP {
            return false;
        }
        self.leg = 0.0;
        self.best = f32::MAX;
        match self.trip {
            Trip::Down => {
                let mut way: Vec<Vec3> = self.walked.drain(..).rev().collect();
                way.push(self.stretch[self.at]);
                self.way = way;
                self.trip = Trip::Up;
                self.hurry = true;
            }
            Trip::Out(_) => self.turn_back(),
            _ => {
                warn!(
                    "robot: {:?} stuck at {:.1} on {:?}, put back aboard",
                    self.finish, self.place, self.trip
                );
                self.home();
                return true;
            }
        }
        false
    }

    /// A frame of its going about: resting, else on along its way.
    fn drive(&mut self, here: Vec3, held: bool, dt: f32, outside: &mut Deck) -> Vec3 {
        if self.given_up(here, dt) {
            return self.place;
        }
        if self.way.is_empty() {
            self.rests -= match self.hurry {
                true => dt * 10.0,
                false => dt,
            };
            if self.rests <= 0.0 {
                self.go_on(here, outside);
            }
        }
        self.step(here, held, dt)
    }
}

/// The floor at `at` about `level`, world.
fn floor(at: Vec2, level: f32, solids: &Solids) -> f32 {
    let ground = height(at.x, at.y);
    solids
        .top(at, level + 1.2)
        .map_or(ground, |top| top.max(ground))
}

/// What there is to look at about a ship laid out `shape`, in its frame on
/// the deck: its landing legs from outside them, its engines astern, either
/// side of the ramp's foot, and a couple of places off in the open, its
/// own by `seed`.
fn sights_of(middle: Vec2, half: Vec2, feet: &[Vec2], seed: u32) -> Vec<Vec3> {
    let level = WAYS[OUTSIDE].y;
    let on = |at: Vec2| Vec3::new(at.x, level, at.y);
    let mut sights: Vec<Vec3> = feet
        .iter()
        .map(|foot| on(*foot + (*foot - middle).normalize_or_zero() * 1.8))
        .collect();
    let stern = middle.y - half.y - 2.5;
    sights.extend([-0.4, 0.4].map(|x| on(Vec2::new(middle.x + half.x * x, stern))));
    sights.extend([-3.0, 3.0].map(|x| WAYS[OUTSIDE] + Vec3::X * x));
    sights.extend((0..2).map(|n| {
        let angle = unit(seed, 40 + n) * std::f32::consts::TAU;
        let out = Vec2::from_angle(angle);
        let edge = middle + out * (half.abs().max_element() * 0.6);
        on(edge + out * between((6.0, 12.0), unit(seed, 50 + n)))
    }));
    sights
}

/// What the ship has to look at, if it is laid out.
fn sights(seed: u32) -> Vec<Vec3> {
    crate::craft::starship::laid_out().map_or_else(Vec::new, |shape| {
        sights_of(shape.middle, shape.half, &shape.feet, seed)
    })
}

/// A way over the deck, round what stands, from `here` to `to` or off the
/// ramp's foot, in the ship's frame; none if it is blocked.
fn about_deck(
    here: Vec3,
    to: Option<Vec3>,
    nav: &Nav,
    solids: &Solids,
    hull: &GlobalTransform,
) -> Option<Vec<Vec3>> {
    let into = hull.affine().inverse();
    let to = hull.transform_point(to.unwrap_or(WAYS[OUTSIDE]));
    let from = hull.transform_point(here);
    let level = hull.transform_point(WAYS[OUTSIDE]).y;
    if !nav.open(to.xz()) || !crate::actors::people::nav::footing(to.xz(), level, solids) {
        return None;
    }
    let route = nav.route(from.xz(), to.xz())?;
    Some(
        route
            .into_iter()
            .map(|at| into.transform_point3(Vec3::new(at.x, floor(at, level, solids), at.y)))
            .collect(),
    )
}

/// The nav's way from `from` to `to`, world, with the floor felt every
/// `escort::SAMPLE` metres along it: the points and their floors.
fn feel(from: Vec3, to: Vec2, nav: &Nav, solids: &Solids) -> Option<(Vec<Vec2>, Vec<f32>)> {
    let route = nav.route(from.xz(), to)?;
    let mut level = from.y;
    let (mut points, mut floors) = (vec![from.xz()], vec![level]);
    let mut last = from.xz();
    for at in route {
        let n = (last.distance(at) / escort::SAMPLE).ceil().max(1.0) as usize;
        for k in 1..=n {
            let p = last.lerp(at, k as f32 / n as f32);
            level = floor(p, level, solids);
            floors.push(level);
            points.push(p);
        }
        last = at;
    }
    Some((points, floors))
}

/// How far the way from `here` to `to` over the ground can be rolled, in
/// the ship's frame. A step in the nav's way is gone round to either side
/// if it can be, as a ramp's edge; one it cannot get round, as stairs, it
/// waits short of.
fn follow(here: Vec3, to: Vec3, nav: &Nav, solids: &Solids, hull: &GlobalTransform) -> Reach {
    let into = hull.affine().inverse();
    let from = hull.transform_point(here);
    let goal = hull.transform_point(to).xz();
    let thin = |points: &[Vec2], floors: &[f32], end: usize| -> Vec<Vec3> {
        let local =
            |n: usize| into.transform_point3(Vec3::new(points[n].x, floors[n], points[n].y));
        let stride = (2.0 / escort::SAMPLE) as usize;
        let mut way: Vec<Vec3> = (stride..end).step_by(stride).map(local).collect();
        way.push(local(end));
        way
    };
    let Some((points, floors)) = feel(from, goal, nav, solids) else {
        // Off what the nav knows, as when the player is set down far off: it
        // heads their way in the open while nothing stands in it.
        let ahead = from.xz() + (goal - from.xz()).clamp_length_max(6.0);
        let waist = Vec3::Y * 0.6;
        let to = Vec3::new(ahead.x, floor(ahead, from.y, solids), ahead.y);
        return match solids.between(from + waist, to + waist) || (to.y - from.y).abs() > 0.3 {
            true => Reach::Lost,
            false => Reach::Clear(vec![into.transform_point3(to)]),
        };
    };
    let Some(n) = escort::riser(&floors) else {
        return Reach::Clear(thin(&points, &floors, floors.len() - 1));
    };
    let across = (goal - from.xz()).normalize_or_zero();
    let side = Vec2::new(-across.y, across.x);
    let round = [3.0, -3.0, 6.0, -6.0].into_iter().find_map(|out| {
        let via = points[n] + side * out;
        let (mut p, mut f) = feel(from, via, nav, solids)?;
        if escort::riser(&f).is_some() {
            return None;
        }
        let (p2, f2) = feel(Vec3::new(via.x, *f.last()?, via.y), goal, nav, solids)?;
        if escort::riser(&f2).is_some() {
            return None;
        }
        p.extend(p2);
        f.extend(f2);
        Some((p, f))
    });
    match round {
        Some((p, f)) => Reach::Clear(thin(&p, &f, f.len() - 1)),
        None => Reach::Short(thin(&points, &floors, n.saturating_sub(2))),
    }
}

/// Where to pull aside to from `here`, facing `forward`, for someone at
/// `by`: off to the side away from them if the walls leave room, else the
/// other, else where it is.
fn aside(here: Vec3, forward: Vec3, by: Vec3, frame: &GlobalTransform, solids: &Solids) -> Vec3 {
    let side = forward.cross(Vec3::Y).normalize_or_zero();
    let away = match side.dot(by - here) > 0.0 {
        true => -1.0,
        false => 1.0,
    };
    let waist = Vec3::Y * 0.6;
    [away, -away]
        .into_iter()
        .map(|sign| side * sign)
        .find(|out| {
            !solids.between(
                frame.transform_point(here + waist),
                frame.transform_point(here + waist + *out * (ASIDE + BODY)),
            )
        })
        .map_or(here, |out| here + out * ASIDE)
}

/// Put aboard once the ship is rigged and its model is in the assets.
fn put(
    mut commands: Commands,
    assets: Res<AssetServer>,
    rig: Option<Res<Rig>>,
    robots: Query<(), With<Robot>>,
    mut missing: Local<bool>,
) {
    let Some(rig) = rig else {
        return;
    };
    if *missing || !robots.is_empty() {
        return;
    }
    let file = crate::assets_dir().join(MODEL);
    if !std::fs::metadata(file).is_ok_and(|file| file.len() > 1024) {
        *missing = true;
        return;
    }
    let seed = (rig.hull.to_bits() % 100_003) as u32;
    for (n, post) in POSTS.iter().enumerate() {
        let robot = Robot::new(post, seed + n as u32 * 7919);
        let at = Transform::from_translation(robot.stretch[0])
            .with_rotation(Quat::from_rotation_y(robot.yaw));
        info!("robot: {:?} aboard at {:.2}", robot.finish, at.translation);
        let robot = commands
            .spawn((
                Name::new("old robot"),
                robot,
                at,
                Visibility::default(),
                ChildOf(rig.hull),
            ))
            .id();
        commands
            .spawn((
                WorldAssetRoot(assets.load(GltfAssetLabel::Scene(0).from_asset(MODEL))),
                Transform::default(),
                ChildOf(robot),
            ))
            .observe(rigged);
    }
}

/// Its wheels' and head's joints found once its model is in, each with the
/// axis it turns about: the axle across it, and up; its materials made its
/// own for its finish and face.
#[allow(clippy::too_many_arguments)]
fn rigged(
    ready: On<WorldInstanceReady>,
    mut commands: Commands,
    meshes: Query<(&GltfMaterialName, &MeshMaterial3d<StandardMaterial>)>,
    standard: Res<Assets<StandardMaterial>>,
    mut looked: ResMut<Assets<Looked>>,
    children: Query<&Children>,
    parents: Query<&ChildOf>,
    names: Query<&Name>,
    poses: Query<&Transform>,
    placed: Query<&GlobalTransform>,
    mut robots: Query<&mut Robot>,
) {
    let Some((of, mut robot)) = parents
        .get(ready.entity)
        .ok()
        .and_then(|of| Some((of.parent(), robots.get_mut(of.parent()).ok()?)))
    else {
        return;
    };
    let joint = |name: &str, across: Vec3| {
        let of = children
            .iter_descendants(ready.entity)
            .find(|e| names.get(*e).is_ok_and(|n| n.as_str() == name))?;
        let rest = poses.get(of).ok()?.rotation;
        let mut turned = rest;
        let mut up = parents.get(of).ok()?.parent();
        while up != ready.entity {
            turned = poses.get(up).map_or(Quat::IDENTITY, |t| t.rotation) * turned;
            up = parents.get(up).ok()?.parent();
        }
        Some(Joint {
            of,
            rest,
            axis: turned.inverse() * across,
        })
    };
    let (Some(left), Some(right), Some(head)) = (
        joint("WheelLeft", Vec3::X),
        joint("WheelRight", Vec3::X),
        joint("Head", Vec3::Y),
    ) else {
        warn!("robot: no WheelLeft, WheelRight or Head joint in {MODEL}");
        return;
    };
    robot.joints = Some(Joints { left, right, head });
    robot.face = keep(
        &mut commands,
        robot.finish,
        parts(children.iter_descendants(ready.entity), &meshes),
        &standard,
        &mut looked,
    );
    if let Ok(at) = placed.get(of) {
        info!("robot: rigged, at {:.2} in the world", at.translation());
    }
}

/// Rests, then rolls along its stretch, pulling aside for whoever comes and
/// waiting for another robot in its road, now and then going ashore; its
/// wheels turn with the ground each covers, its body leans over them, and
/// its head turns to the player or about.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn roll(
    time: Res<Time>,
    launch: Res<Launch>,
    rig: Option<Res<Rig>>,
    nav: Res<Nav>,
    mut ashore: ResMut<Ashore>,
    (states, chairs): (Query<&ShipState>, Query<&ChildOf>),
    player: Query<(&GlobalTransform, Option<&Sitting>), With<Player>>,
    (walkers, picked): (
        Query<(&GlobalTransform, Has<Ally>), (With<Npc>, Without<Robot>)>,
        Query<&GlobalTransform, (With<Selected>, Without<Robot>)>,
    ),
    hulls: Query<&GlobalTransform, Without<Robot>>,
    mut robots: Query<(Entity, &mut Robot, &mut Transform)>,
    mut joints: Query<&mut Transform, Without<Robot>>,
    mut looked: ResMut<Assets<Looked>>,
    solids: Solids,
    mut seen: Local<(Vec<(Vec3, bool)>, Vec<(Entity, Vec3, bool)>)>,
    mut kept: Local<(Option<f32>, (Vec3, Vec2, f32))>,
) {
    let Some(rig) = rig else {
        return;
    };
    let Ok(hull) = hulls.get(rig.hull) else {
        return;
    };
    let (next_trip, going) = &mut *kept;
    let dt = time.delta_secs();
    let t = time.elapsed_secs();
    let into = hull.affine().inverse();
    let (near, called) = player.single().ok().map_or((None, false), |(p, sitting)| {
        let sat = sitting
            .and_then(|s| chairs.get(s.chair).ok())
            .is_some_and(|c| c.parent() == rig.hull);
        let at = into.transform_point3(p.translation());
        let boarding = at.y > 1.4
            && crate::craft::starship::laid_out().is_some_and(|shape| {
                let off = (at.xz() - shape.middle).abs();
                off.x <= shape.half.x && off.y <= shape.half.y
            });
        (Some(at), sat || boarding)
    });
    let landed = !launch.moving() && launch.t == 0.0;
    let ramp = landed && states.get(rig.root).ok().is_none_or(|s| s.ramps_out(true));
    let out = robots.iter().any(|(_, r, _)| r.ashore() && !r.escorting);
    let escort_at = robots
        .iter()
        .find(|(_, r, _)| r.escorting)
        .map(|(_, r, _)| r.place);
    let (people, others) = &mut *seen;
    people.clear();
    people.extend(near.map(|p| (p, true)));
    people.extend(
        walkers
            .iter()
            .map(|(a, ally)| (into.transform_point3(a.translation()), ally))
            .filter(|(a, _)| {
                a.xz().length_squared() < 3600.0
                    || escort_at.is_some_and(|e| e.distance_squared(*a) < 100.0)
            }),
    );
    others.clear();
    others.extend(robots.iter().map(|(e, r, _)| (e, r.place, r.ashore())));

    let (last, facing, stood) = going;
    let escorting = near.map(|player| {
        let moved = (player - *last).xz();
        *last = player;
        let speed = match dt > 0.0 {
            true => moved.length() / dt,
            false => 0.0,
        };
        if speed > STOOD {
            *facing = moved.normalize_or_zero();
            *stood = 0.0;
        } else {
            *stood += dt;
        }
        let companion = people
            .iter()
            .find(|(p, ally)| *ally && *p != player)
            .map(|(p, _)| p.xz());
        let at = escort::slot(player.xz(), *facing, companion, *stood > 0.8);
        let far = escort_at.is_some_and(|e| e.xz().distance(player.xz()) > STRAYS);
        Escorting {
            slot: Vec3::new(at.x, player.y, at.y),
            far,
            called,
        }
    });
    let off_ship = near.is_some_and(|p| {
        !called
            && crate::craft::starship::laid_out().is_some_and(|shape| {
                let off = ((p.xz() - shape.middle).abs() - shape.half).max(Vec2::ZERO);
                off.length() < COMES
            })
    });
    if ramp
        && off_ship
        && escort_at.is_none()
        && let Some((_, mut robot, _)) = robots
            .iter_mut()
            .find(|(_, r, _)| r.escorts && !r.ashore() && r.aside.is_none())
        && robot.go_ashore(Vec::new(), true)
    {
        info!("robot: {:?} comes out with the player", robot.finish);
    }
    let attending = picked
        .iter()
        .map(|p| into.transform_point3(p.translation()))
        .find(|p| near.is_some_and(|n| n.distance(*p) < 12.0));

    match (ramp, out, *next_trip) {
        (false, _, _) => *next_trip = None,
        (true, true, _) => {}
        (true, false, None) => *next_trip = Some(t + between(FIRST_TRIP, unit(t.to_bits(), 1))),
        (true, false, Some(at)) if t >= at && !called => {
            let goes = robots
                .iter_mut()
                .filter(|(_, r, _)| {
                    !r.escorts && r.way.is_empty() && r.aside.is_none() && r.down().is_some()
                })
                .map(|(_, r, _)| r)
                .min_by_key(|r| unit(r.seed, t.to_bits()).to_bits());
            if let Some(mut robot) = goes {
                let seen = sights(robot.seed ^ t.to_bits());
                if robot.go_ashore(seen, false) {
                    info!("robot: {:?} rolls ashore", robot.finish);
                }
            }
            *next_trip = Some(t + between(TRIPS, unit(t.to_bits(), 2)));
        }
        _ => {}
    }

    let mut still_ashore = false;
    for (me, mut robot, mut at) in &mut robots {
        if robot.ashore() && !landed {
            warn!("robot: {:?} put back aboard as the ship goes", robot.finish);
            robot.home();
        }
        if robot.ashore() && (called || !ramp) {
            robot.hurry = true;
        }
        let here = robot.place;
        let to_player = near.map(|p| p - here);
        let forward = Vec3::new(-robot.yaw.sin(), 0.0, -robot.yaw.cos());
        let home = !robot.ashore();
        let passing = others
            .iter()
            .filter(|&&(e, _, ashore)| home && ashore && e != me)
            .map(|&(_, at, _)| at);
        let with_player = robot.trip == Trip::Escort;
        let by = people
            .iter()
            .filter(|(_, crew)| !(with_player && *crew))
            .map(|(p, _)| *p)
            .chain(passing)
            .filter(|p| (*p - here).y.abs() < 1.5)
            .min_by(|a, b| {
                a.distance_squared(here)
                    .total_cmp(&b.distance_squared(here))
            });
        let off = by.map_or(f32::MAX, |p| (p - here).xz().length());
        robot.presses = (robot.presses - dt).max(0.0);
        match robot.aside {
            None if off < YIELDS && landed && robot.presses == 0.0 => {
                let spot = aside(here, forward, by.unwrap_or(here), hull, &solids);
                robot.aside = Some(spot);
                robot.clear = 0.0;
                robot.waited = 0.0;
            }
            Some(_) => {
                robot.clear = match off > CLEAR {
                    true => robot.clear + dt,
                    false => 0.0,
                };
                robot.waited += dt;
                if robot.clear > CLEARS {
                    robot.aside = None;
                } else if !home && robot.waited > WAITS {
                    robot.aside = None;
                    robot.presses = PRESSES;
                }
            }
            None => {}
        }
        let held = home
            && others.iter().any(|&(e, at, _)| {
                let d = at - here;
                e != me && d.xz().length() < HELD && d.normalize_or_zero().dot(forward) > 0.3
            });
        if robot.trip == Trip::Escort
            && robot.aside.is_none()
            && let Some(by) = escorting
        {
            robot.crumb(here);
            robot.escort(
                here,
                by,
                dt,
                &mut |here, to| follow(here, to, &nav, &solids, hull),
                &mut |here, to| about_deck(here, to, &nav, &solids, hull),
            );
        }
        let aside_now = robot.aside;
        let mut went = match aside_now {
            Some(_) if robot.given_up(here, dt) => robot.place,
            Some(spot) => robot.toward(here, spot, true, false, dt).0,
            None => robot.drive(here, held, dt, &mut |here, to| {
                about_deck(here, to, &nav, &solids, hull)
            }),
        };
        let outdoors = matches!(robot.trip, Trip::Out(_) | Trip::Escort | Trip::Back);
        if landed && (went != here || outdoors) {
            let world = hull.transform_point(went);
            let top = match outdoors {
                true => Some(floor(world.xz(), world.y, &solids)),
                false => solids.top(world.xz(), world.y + STEP),
            };
            // Up a step at most, and down to whatever is under it: off a
            // ramp's edge onto lower ground it held its height and hung there.
            let fits = |top: &f32| *top - world.y <= STEP && (outdoors || world.y - *top <= STEP);
            if let Some(top) = top.filter(fits) {
                let drop = (top - world.y).max(-FALLS * dt);
                went.y += drop;
            }
        }
        let ran = (went - here).xz().length();
        let rise = (ran > 1e-4).then_some((went.y - here.y) / ran);
        let (speed, phase) = (robot.speed, unit(robot.seed, 3) * std::f32::consts::TAU);
        robot
            .balance
            .settle(speed, rise, speed < 0.02, t, phase, dt);
        robot.place = went;
        still_ashore |= robot.ashore();
        let passer_by = match robot.ashore() && robot.speed < 0.05 {
            true => people
                .iter()
                .filter(|(_, crew)| !crew)
                .map(|(p, _)| *p - went)
                .filter(|d| d.xz().length() < 9.0)
                .min_by(|a, b| a.length_squared().total_cmp(&b.length_squared())),
            false => None,
        };
        let toward = |d: Vec3| gap(robot.yaw, (-d.x).atan2(-d.z)).clamp(-REACH, REACH);
        let wanted = match (attending.filter(|_| robot.escorting), to_player, passer_by) {
            (Some(p), _, _) => toward(p - went),
            (_, Some(d), _) if d.length() < NOTICES && d.y.abs() < 1.5 => toward(d),
            (_, _, Some(d)) => toward(d),
            _ if robot.speed > 0.05 => 0.0,
            _ => {
                if t >= robot.glance.0 {
                    robot.turns += 1;
                    let (seed, n) = (robot.seed, robot.turns);
                    let (every, wide) = match robot.inspecting {
                        true => ((0.6, 1.8), 1.0),
                        false => (GLANCES, 0.6),
                    };
                    robot.glance = (
                        t + between(every, unit(seed, n)),
                        (unit(seed, n + 7919) * 2.0 - 1.0) * REACH * wide,
                    );
                }
                robot.glance.1
            }
        };
        let look = robot.look + (wanted - robot.look) * (1.0 - (-HEAD_TURNS * dt).exp());
        if (look - robot.look).abs() > 1e-4 {
            robot.look = look;
        }
        robot.still = match robot.way.is_empty() && robot.speed == 0.0 {
            true => robot.still + dt,
            false => 0.0,
        };
        robot.blink -= dt;
        if robot.blink < -BLINK {
            robot.turns += 1;
            let (seed, n) = (robot.seed, robot.turns);
            robot.blink = between(BLINKS, unit(seed, n));
        }
        let mood = match to_player.filter(|d| d.y.abs() < 1.5).map(|d| d.length()) {
            Some(d) if d < GLAD => Mood::Happy,
            Some(d) if d < NOTICES => Mood::Alert,
            _ if passer_by.is_some() => Mood::Alert,
            _ if robot.inspecting => match unit(robot.seed, robot.turns / 3) {
                u if u < 0.4 => Mood::Alert,
                u if u < 0.7 => Mood::Happy,
                _ => Mood::Idle,
            },
            _ if robot.still > DOZES => Mood::Sleepy,
            _ => Mood::Idle,
        };
        let shown = (mood, robot.blink > 0.0 || mood == Mood::Sleepy);
        if shown != robot.shown
            && let Some(face) = &robot.face
        {
            show(&mut looked, face, shown.0, shown.1);
            robot.shown = shown;
        }
        let turned = Quat::from_rotation_y(robot.yaw) * Quat::from_rotation_x(robot.balance.pitch);
        let axle = Vec3::Y * WHEEL;
        at.set_if_neq(
            Transform::from_translation(robot.place + axle - turned * axle).with_rotation(turned),
        );
        let Some(Joints { left, right, head }) = robot.joints else {
            continue;
        };
        for (joint, angle) in [
            (left, robot.wheels.x),
            (right, robot.wheels.y),
            (head, robot.look),
        ] {
            if let Ok(mut pose) = joints.get_mut(joint.of) {
                let rotation = joint.rest * Quat::from_axis_angle(joint.axis, angle);
                if pose.rotation != rotation {
                    pose.rotation = rotation;
                }
            }
        }
    }
    if ashore.0 != still_ashore {
        ashore.0 = still_ashore;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// It rolls only along its own stretch, wherever it sets off for.
    #[test]
    fn each_keeps_to_its_stretch() {
        for (n, post) in POSTS.iter().enumerate() {
            let mut robot = Robot::new(post, 17 + n as u32);
            for _ in 0..40 {
                robot.set_off();
                assert!(!robot.way.is_empty());
                for point in &robot.way {
                    assert!(robot.stretch.contains(point), "{n}: {point}");
                }
                assert_eq!(robot.way.last(), Some(&robot.stretch[robot.at]));
            }
        }
    }

    /// No two robots' stretches come within reach of each other, and none
    /// stands at the stairs' foot or head or on the cockpit's way.
    #[test]
    fn the_stretches_keep_apart_and_off_the_stairs() {
        let line = |post: &Post| {
            let points = post.points();
            points
                .windows(2)
                .flat_map(|pair| (0..=20).map(move |k| pair[0].lerp(pair[1], k as f32 / 20.0)))
                .collect::<Vec<_>>()
        };
        for (a, one) in POSTS.iter().enumerate() {
            for other in &POSTS[a + 1..] {
                for p in line(one) {
                    for q in line(other) {
                        assert!(p.distance(q) > 2.5, "{p} {q}");
                    }
                }
            }
            for p in line(one) {
                for kept in [6, 7, 11, 12] {
                    assert!(p.distance(WAYS[kept]) > 1.0, "{p} by way {kept}");
                }
            }
        }
    }

    /// Each goes at its own pace and rests its own while, and none blinks
    /// with another.
    #[test]
    fn no_two_keep_time() {
        let robots: Vec<Robot> = POSTS
            .iter()
            .enumerate()
            .map(|(n, post)| Robot::new(post, 40 + n as u32 * 7919))
            .collect();
        for (a, one) in robots.iter().enumerate() {
            assert!((0.6..=0.9).contains(&one.pace));
            for other in &robots[a + 1..] {
                assert_ne!(one.pace, other.pace);
                assert!((one.blink - other.blink).abs() > 0.05);
                assert!((one.rests - other.rests).abs() > 0.05);
            }
        }
    }

    /// Set off, it gets to where it was going and stops there, its wheels
    /// turned by as far as it rolled.
    #[test]
    fn it_rolls_there_and_stops() {
        for post in &POSTS {
            let mut robot = Robot::new(post, 3);
            let mut here = robot.stretch[robot.at];
            robot.set_off();
            let goal = robot.stretch[robot.at];
            let mut rolled = 0.0;
            for _ in 0..60 * 120 {
                let next = robot.step(here, false, 1.0 / 60.0);
                rolled += (next - here).xz().length();
                here = next;
                if robot.way.is_empty() && robot.speed == 0.0 {
                    break;
                }
            }
            assert!(robot.way.is_empty(), "stuck at {here}");
            assert!((here - goal).xz().length() <= REACHED + 0.01);
            let rolled_by = (robot.wheels.x + robot.wheels.y) * 0.5 * WHEEL;
            assert!((rolled_by - rolled).abs() < 1e-3, "{rolled_by} {rolled}");
        }
    }

    /// Held up, it stops where it is.
    #[test]
    fn held_it_stops() {
        let mut robot = Robot::new(&POSTS[0], 5);
        let mut here = robot.stretch[robot.at];
        robot.set_off();
        for _ in 0..120 {
            here = robot.step(here, false, 1.0 / 60.0);
        }
        for _ in 0..120 {
            here = robot.step(here, true, 1.0 / 60.0);
        }
        assert_eq!(robot.speed, 0.0);
    }

    const MIDDLE: Vec2 = Vec2::new(5.0, 0.0);
    const HALF: Vec2 = Vec2::new(6.0, 24.0);
    const FEET: [Vec2; 4] = [
        Vec2::new(0.0, -15.0),
        Vec2::new(10.0, -15.0),
        Vec2::new(0.0, 15.0),
        Vec2::new(10.0, 15.0),
    ];

    fn test_sights(seed: u32) -> Vec<Vec3> {
        sights_of(MIDDLE, HALF, &FEET, seed)
    }

    fn straight(_: Vec3, to: Option<Vec3>) -> Option<Vec<Vec3>> {
        Some(vec![to.unwrap_or(WAYS[OUTSIDE])])
    }

    /// Drives it until it is home or `secs` are up, `hurry` after `called`
    /// seconds; where it went, and the seconds it took.
    fn drive_with(
        robot: &mut Robot,
        deck: &mut Deck,
        called: f32,
        secs: f32,
    ) -> (Vec<Vec3>, Option<f32>) {
        let dt = 1.0 / 30.0;
        let mut here = robot.stretch[robot.at];
        let mut went = Vec::new();
        for k in 0..(secs / dt) as usize {
            let t = k as f32 * dt;
            if t >= called && robot.ashore() {
                robot.hurry = true;
            }
            here = robot.drive(here, false, dt, deck);
            went.push(here);
            if !robot.ashore() {
                return (went, Some(t));
            }
        }
        (went, None)
    }

    /// Ashore, it goes from one thing about the ship to another, not in any
    /// set order, on bent ways at paces of its own, stopping at each to look
    /// it over, and comes home; the upper deck's robot, cut off by the
    /// stairs, never goes.
    #[test]
    fn it_looks_the_ship_over() {
        let mut orders = Vec::new();
        for seed in [3, 11, 29] {
            let sights = test_sights(seed);
            let mut robot = Robot::new(&POSTS[1], seed);
            assert!(robot.go_ashore(sights.clone(), false));
            let mut paces = Vec::new();
            let mut deck = |here: Vec3, to: Option<Vec3>| straight(here, to);
            let dt = 1.0 / 30.0;
            let mut here = robot.stretch[robot.at];
            let mut went = Vec::new();
            let mut stops = 0.0;
            for _ in 0..(900.0 / dt) as usize {
                here = robot.drive(here, false, dt, &mut deck);
                went.push(here);
                if robot.inspecting {
                    stops += dt;
                }
                if !paces.contains(&robot.stroll) {
                    paces.push(robot.stroll);
                }
                if !robot.ashore() {
                    break;
                }
            }
            assert!(!robot.ashore(), "{seed}: never home, {:?}", robot.trip);
            let seen: Vec<usize> = sights
                .iter()
                .enumerate()
                .filter(|(_, s)| went.iter().any(|p| p.xz().distance(s.xz()) < 0.3))
                .map(|(n, _)| n)
                .collect();
            assert!(seen.len() >= 3, "{seed}: looked at {seen:?}");
            assert!(stops > 3.0 * 3.0, "{seed}: stopped {stops}s");
            assert!(paces.len() >= 3, "{seed}: paces {paces:?}");
            let bent = went
                .windows(3)
                .filter(|w| {
                    let (a, b) = ((w[1] - w[0]).xz(), (w[2] - w[1]).xz());
                    a.length() > 1e-3 && b.length() > 1e-3 && a.angle_to(b).abs() > 0.02
                })
                .count();
            assert!(bent > 30, "{seed}: straight lines only");
            orders.push(seen);
        }
        assert!(
            orders.windows(2).any(|w| w[0] != w[1]),
            "always the same round"
        );
        let mut robot = Robot::new(&POSTS[2], 3);
        assert!(!robot.go_ashore(test_sights(3), false));
    }

    /// What the nav cannot get it to it never sets out for, and it is home
    /// all the same.
    #[test]
    fn it_keeps_to_what_it_can_reach() {
        let sights = test_sights(5);
        let far: Vec<Vec3> = sights.iter().copied().filter(|s| s.z > 0.0).collect();
        let mut robot = Robot::new(&POSTS[1], 5);
        assert!(robot.go_ashore(sights, false));
        let mut deck = |here: Vec3, to: Option<Vec3>| match to {
            Some(to) if to.z > 0.0 || here.z > 0.0 => None,
            to => straight(here, to),
        };
        let (went, back) = drive_with(&mut robot, &mut deck, f32::MAX, 900.0);
        assert!(back.is_some(), "never home, {:?}", robot.trip);
        for s in far {
            assert!(
                went.iter().all(|p| p.xz().distance(s.xz()) > 1.0),
                "went to {s}"
            );
        }
    }

    /// Called back mid-wander, it is up the ramp and on its stretch again
    /// well inside the time the launch waits.
    #[test]
    fn it_is_back_aboard_before_launch() {
        for (n, post) in POSTS.iter().enumerate().take(2) {
            let mut robot = Robot::new(post, 11 + n as u32);
            assert!(robot.go_ashore(test_sights(11), false));
            let mut deck = |here: Vec3, to: Option<Vec3>| straight(here, to);
            let (_, back) = drive_with(&mut robot, &mut deck, 70.0, 300.0);
            let took = back.expect("never back aboard") - 70.0;
            assert!(took < 90.0, "{n}: {took}s");
            assert!(robot.way.is_empty() && !robot.ashore());
        }
    }

    /// The player as the escort is told of them, walking from `from` at
    /// `speed` along x, with a stair's foot at `stairs` past which it
    /// cannot follow; a frame of the escort's going, and where it is.
    fn escorted(
        robot: &mut Robot,
        here: Vec3,
        player: Vec3,
        called: bool,
        far: bool,
        stairs: f32,
    ) -> Vec3 {
        let dt = 1.0 / 30.0;
        let at = escort::slot(player.xz(), Vec2::X, None, false);
        let by = Escorting {
            slot: Vec3::new(at.x, player.y, at.y),
            far,
            called,
        };
        if robot.trip == Trip::Escort {
            robot.escort(
                here,
                by,
                dt,
                &mut |_, to| match to.x > stairs {
                    true => Reach::Short(vec![Vec3::new(stairs - 0.5, to.y, to.z)]),
                    false => Reach::Clear(vec![to]),
                },
                &mut |here, to| straight(here, to),
            );
        }
        robot.drive(here, false, dt, &mut |here, to| straight(here, to))
    }

    fn out_with_the_player() -> (Robot, Vec3) {
        let mut robot = Robot::new(&POSTS[0], 21);
        assert!(robot.go_ashore(Vec::new(), true));
        let mut here = robot.stretch[robot.at];
        for _ in 0..30 * 60 {
            here = escorted(
                &mut robot,
                here,
                WAYS[OUTSIDE] + Vec3::Z * -6.0,
                false,
                false,
                f32::MAX,
            );
            if robot.trip == Trip::Escort {
                return (robot, here);
            }
        }
        panic!("never out: {:?}", robot.trip);
    }

    /// Out with the player as they walk off across the deck, it keeps to its
    /// place behind and beside them.
    #[test]
    fn the_escort_keeps_its_slot() {
        let (mut robot, mut here) = out_with_the_player();
        let start = WAYS[OUTSIDE] + Vec3::Z * -6.0;
        let mut off = Vec::new();
        for k in 0..30 * 60 {
            let player = start + Vec3::X * (k as f32 / 30.0 * 2.04);
            here = escorted(&mut robot, here, player, false, false, f32::MAX);
            let slot = escort::slot(player.xz(), Vec2::X, None, false);
            off.push(here.xz().distance(slot));
        }
        assert!(robot.trip == Trip::Escort);
        let late = &off[off.len() - 300..];
        assert!(
            late.iter().all(|d| *d < 2.5),
            "fell behind: {:?}",
            late.last()
        );
    }

    /// The player gone up stairs it cannot climb, it waits at their foot;
    /// back down within reach, they have it with them again.
    #[test]
    fn the_escort_waits_at_the_stairs_and_rejoins() {
        let (mut robot, mut here) = out_with_the_player();
        let start = WAYS[OUTSIDE] + Vec3::Z * -6.0;
        let stairs = start.x + 8.0;
        let mut player = start;
        for k in 0..30 * 40 {
            player = start + Vec3::X * (k as f32 / 30.0).min(16.0);
            here = escorted(&mut robot, here, player, false, false, stairs);
        }
        assert!(robot.waiting, "not waiting");
        assert!((here.x - (stairs - 0.5)).abs() < 0.5, "waits at {here}");
        for k in 0..30 * 40 {
            player = start + Vec3::X * (16.0 - k as f32 / 30.0).max(2.0);
            here = escorted(&mut robot, here, player, false, false, stairs);
        }
        assert!(!robot.waiting, "still waiting");
        let slot = escort::slot(player.xz(), Vec2::X, None, false);
        assert!(here.xz().distance(slot) < 1.5, "at {here}, slot {slot}");
    }

    /// The player too far off, it goes home to the ship.
    #[test]
    fn the_escort_goes_home_when_the_player_is_far() {
        let (mut robot, mut here) = out_with_the_player();
        let player = WAYS[OUTSIDE] + Vec3::X * 200.0;
        for _ in 0..30 * 180 {
            here = escorted(&mut robot, here, player, false, true, f32::MAX);
            if !robot.ashore() {
                break;
            }
        }
        assert!(!robot.ashore(), "still out: {:?} at {here}", robot.trip);
        assert!((here - robot.stretch[robot.at]).xz().length() <= REACHED + 0.01);
    }

    /// The player boarding, it is aboard on its stretch with time to spare
    /// before the launch.
    #[test]
    fn the_escort_boards_with_the_player() {
        let (mut robot, mut here) = out_with_the_player();
        let start = WAYS[OUTSIDE] + Vec3::Z * -6.0;
        for k in 0..30 * 20 {
            here = escorted(
                &mut robot,
                here,
                start + Vec3::X * (k as f32 / 30.0 * 0.8),
                false,
                false,
                f32::MAX,
            );
        }
        let mut took = None;
        for k in 0..30 * 120 {
            here = escorted(&mut robot, here, WAYS[3], true, false, f32::MAX);
            if !robot.ashore() {
                took = Some(k as f32 / 30.0);
                break;
            }
        }
        let took = took.expect("never aboard");
        assert!(took < 60.0, "{took}s");
        assert!((here - robot.stretch[robot.at]).xz().length() <= REACHED + 0.01);
    }
}
