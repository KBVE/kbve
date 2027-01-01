//! How raiders fight, by the rules of src/fray.ts, src/mind.ts and `move` of
//! src/foe.ts. Nothing in the zone runs it yet: a page still moves them.
//! It counts in f64, as a page does, so that both do the same at the same tick.

use bevy_ecs::prelude::*;

use crate::creature::Quarry;

/// Metres, metres a second, and seconds, as src/fray.ts has them by the same names.
const NOTICE: f64 = 9.0;
const HEARS: f64 = 2.0;
const TAKES: f64 = 0.7;
const HUNTS: f64 = 6.0;
const PACE: f64 = 1.9;
const WARY: f64 = 1.0;
const LUNGE: f64 = 1.7;
const GIVES: f64 = 2.4;
const STEPS: f64 = 0.4;
const BEGINS: f64 = 0.25;
const KEEPS: f64 = 0.7;
pub const BLOW: f64 = 1.1;
pub const QUICK: f64 = 1.8;
const REST: f64 = 0.7;
const MORE: f64 = 0.45;
const STANDS: f64 = 2.2;
const CLOSE: f64 = 2.8;
const TURNS: usize = 2;
const ROUND: usize = 3;
const REELS: f64 = 0.35;
const POISE: f64 = 1.4;
const LISTENS: f64 = 14.0;
const LOOKS: f64 = 0.9;
const STAYS: f64 = 2.5;
const LEVEL: f64 = 2.4;
const NEARER: f64 = 0.6;
const GRUDGE: f64 = 5.0;
const GAP: f64 = 1.5;
const TIGHT: f64 = 0.75;
const WAITS: f64 = 1.0;
const DRAWN: f64 = 8.0;
const DRAWS: f64 = 0.45;
/// How far to the side of the way it looks it notices someone, radians.
const ASKANCE: f64 = 1.5;

/// Of a whole blow, as src/swing.ts has them.
pub const COMES: f64 = 0.55;
pub const LANDS: f64 = 0.65;
const CHAIN: f64 = 0.9;

/// `FIST` of src/foe.ts, and how many blows bare hands have in src/swing.ts.
const REACH: f64 = 0.78;
const BLOWS: u32 = 2;

/// How fast a body turns, radians a second, and how quickly it comes to that,
/// to its pace, and to its pace before someone it looks at.
const SPINS: f64 = 7.0;
const EASES: f64 = 9.0;
const GETS: f64 = 9.0;
const SPRY: f64 = 20.0;

/// A place or a way on the ground, x and z.
pub type Point = [f64; 2];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Does {
    Idle,
    Hunt,
    Guard,
    Strike,
    Reel,
}

/// Someone to be fought.
#[derive(Clone, Copy, Debug)]
pub struct Mark {
    pub who: Quarry,
    pub foot: [f64; 3],
    /// Whether raiders would sooner have them than others.
    pub guards: bool,
    /// Whether they fight as raiders do. One more at once goes for who does not,
    /// unless that is a player.
    pub fights: bool,
}

impl Mark {
    fn spot(&self) -> Point {
        [self.foot[0], self.foot[2]]
    }

    fn many(&self) -> usize {
        if self.fights || player(self.who) {
            TURNS
        } else {
            ROUND
        }
    }
}

/// What is known of the land.
pub trait Ground {
    fn sees(&self, from: Point, to: Point) -> bool;
    /// Which way to walk to get there, as a unit vector, or none if one is there
    /// or there is no way.
    fn way(&mut self, raider: u32, from: Point, to: Point) -> Option<Point>;
}

/// A blow at the moment it is straight ahead.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Swing {
    pub by: u32,
    pub at: Quarry,
    /// Which of those in a row it is.
    pub step: u32,
    /// How high it is aimed, 0 to 1.
    pub high: f64,
    /// How far off whom it is meant for is, metres.
    pub far: f64,
}

/// One raider who fights: where they are, and what they mean to do.
#[derive(Component, Clone, Debug)]
pub struct Brawler {
    pub foot: [f64; 3],
    pub yaw: f64,
    pub armed: bool,
    /// Where one who is after nobody goes.
    pub bound: Option<Point>,
    going: Point,
    way: Option<Point>,
    pace: f64,
    watch: Option<Point>,
    /// How much longer what it struck holds it up, seconds.
    stopped: f64,

    does: Does,
    on: Option<Quarry>,
    grudge: f64,
    hit: Option<Quarry>,
    since: f64,
    noticed: f64,
    hunts: f64,
    rest: f64,
    left: f64,
    blow: f64,
    step: u32,
    high: f64,
    most: u32,
    waits: f64,
    drift: f64,
    drifts: f64,
    heard: Option<(Point, f64)>,
}

/// Whom one is after, as they are this tick.
#[derive(Clone, Copy)]
struct Aim {
    at: Point,
    far: f64,
    sees: bool,
}

/// What one of its mates is to the others.
struct Mate {
    id: u32,
    on: Option<Quarry>,
    at: Point,
}

fn player(who: Quarry) -> bool {
    who.ally.is_none()
}

fn apart([ax, az]: Point, [bx, bz]: Point) -> f64 {
    (ax - bx).hypot(az - bz)
}

fn round(a: f64) -> f64 {
    a.sin().atan2(a.cos())
}

fn unit([x, z]: Point) -> Point {
    let long = x.hypot(z);
    if long > 0.0 {
        [x / long, z / long]
    } else {
        [0.0; 2]
    }
}

fn eased(rate: f64, dt: f64) -> f64 {
    1.0 - (-dt * rate).exp()
}

impl Brawler {
    pub fn new(foot: [f64; 3], yaw: f64) -> Self {
        Self {
            foot,
            yaw,
            armed: true,
            bound: None,
            going: [0.0; 2],
            way: None,
            pace: 0.0,
            watch: None,
            stopped: 0.0,
            does: Does::Idle,
            on: None,
            grudge: 0.0,
            hit: None,
            since: f64::INFINITY,
            noticed: 0.0,
            hunts: 0.0,
            rest: 0.0,
            left: 0.0,
            blow: 0.0,
            step: 0,
            high: 0.0,
            most: 1,
            waits: 0.0,
            drift: 0.0,
            drifts: 0.0,
            heard: None,
        }
    }

    pub fn does(&self) -> Does {
        self.does
    }

    pub fn after(&self) -> Option<Quarry> {
        self.on
    }

    /// How far its blow has got, 0 to 1, and which of those in a row it is.
    pub fn raised(&self) -> Option<(f64, u32)> {
        (self.does == Does::Strike && self.blow < 1.0).then_some((self.blow, self.step))
    }

    /// Has it struck by someone, which it takes in on its next turn.
    pub fn hurt(&mut self, by: Quarry) {
        self.hit = Some(by);
    }

    /// Has its blow turned aside, which puts it off for so many seconds.
    pub fn turned(&mut self, long: f64) {
        (self.does, self.left, self.rest, self.since) = (Does::Reel, long, REST, 0.0);
    }

    /// Has what it struck hold it up for so many seconds.
    pub fn stops(&mut self, long: f64) {
        self.stopped = long;
    }

    /// Has it go and look at a noise within `far` of it, if it is after nobody.
    pub fn hears(&mut self, at: [f64; 3], far: f64) {
        let spot = [at[0], at[2]];
        let near = (self.foot[1] - at[1]).abs() < LEVEL && apart(self.spot(), spot) < far;
        if near && self.hunts <= 0.0 {
            self.heard = Some((spot, LISTENS));
        }
    }

    fn spot(&self) -> Point {
        [self.foot[0], self.foot[2]]
    }

    fn walk(&mut self, way: Option<Point>, pace: f64) {
        (self.way, self.pace) = (way, pace);
    }

    /// Turns on whoever struck it. Returns whether that puts it off what it does.
    fn harmed(&mut self, by: Quarry, marks: &[Mark]) -> bool {
        if marks.iter().any(|m| m.who == by) {
            (self.on, self.grudge) = (Some(by), GRUDGE);
        }
        self.hunts = HUNTS;
        player(by) || self.since > POISE
    }

    fn choose(&mut self, dt: f64, marks: &[Mark], ground: &impl Ground) -> Option<Quarry> {
        self.grudge -= dt;
        let held = marks.iter().find(|m| Some(m.who) == self.on);
        if held.is_some() && self.grudge > 0.0 {
            return self.on;
        }
        let at = self.spot();
        let cost = |m: &Mark| {
            let far = apart(at, m.spot());
            let drawn = m.guards && !player(m.who) && far < DRAWN;
            if drawn { far * DRAWS } else { far }
        };
        // Anyone new has to be clearly nearer, or it would turn from one to the other.
        let least = held
            .filter(|m| ground.sees(at, m.spot()))
            .map_or(f64::INFINITY, |m| cost(m) * NEARER);
        let mut others: Vec<(f64, &Mark)> = marks
            .iter()
            .filter(|m| held.is_none_or(|h| h.who != m.who) && apart(at, m.spot()) < NOTICE)
            .map(|m| (cost(m), m))
            .filter(|(much, _)| *much <= least)
            .collect();
        others.sort_by(|a, b| a.0.total_cmp(&b.0));
        others
            .iter()
            .find(|(_, m)| ground.sees(at, m.spot()))
            .map(|(_, m)| m.who)
            .or(held.map(|m| m.who))
    }

    fn aim(&self, mark: &Mark, ground: &impl Ground) -> Aim {
        let (from, at) = (self.spot(), mark.spot());
        let far = apart(from, at);
        let level = (mark.foot[1] - self.foot[1]).abs() < LEVEL;
        Aim {
            at,
            far,
            sees: far < NOTICE && level && ground.sees(from, at),
        }
    }

    fn notice(&mut self, dt: f64, aim: Aim, struck: bool) {
        self.hunts -= dt;
        if struck || (aim.sees && self.hunts > 0.0) {
            self.hunts = HUNTS;
            return;
        }
        let [x, z] = self.spot();
        let off = round((aim.at[0] - x).atan2(aim.at[1] - z) - self.yaw).abs();
        let aware = aim.sees && (aim.far < HEARS || off < ASKANCE);
        self.noticed = if aware { self.noticed + dt } else { 0.0 };
        if self.noticed > TAKES {
            self.hunts = HUNTS;
        }
    }

    /// What it does next: the first rule of src/mind.ts that holds for it.
    fn next(&mut self, dt: f64, aim: Option<Aim>, turn: bool, struck: bool, room: bool) -> Does {
        self.since += dt;
        self.rest -= dt;
        self.left -= dt;
        let prey = aim.filter(|_| self.hunts > 0.0);
        let mut near = false;
        if let Some(aim) = prey {
            near = aim.far < REACH + BEGINS;
            self.waits = if near && !room { self.waits + dt } else { 0.0 };
            near &= room || self.waits > WAITS;
        }
        let ready = self.rest <= 0.0 && self.armed && turn;
        match (self.does, prey) {
            _ if struck => Does::Reel,
            (Does::Reel, _) if self.left > 0.0 => Does::Reel,
            (Does::Strike, _) if self.blow < 1.0 && aim.is_some() && self.armed => Does::Strike,
            (_, None) => Does::Idle,
            (_, Some(aim)) if aim.sees && ready && near => Does::Strike,
            (_, Some(aim)) if aim.sees && !ready && aim.far < CLOSE => Does::Guard,
            _ => Does::Hunt,
        }
    }

    fn enter(&mut self, to: Does, dice: &mut impl FnMut() -> f64) {
        let from = std::mem::replace(&mut self.does, to);
        if to == Does::Reel
            && (from != Does::Reel || self.since > 0.1)
            && !(from == Does::Reel && self.left > 0.0)
        {
            (self.left, self.rest) = (REELS, REST / 2.0);
        }
        if from == Does::Strike && to != from {
            self.rest = self.rest.max(REST / 2.0);
        }
        if to == Does::Strike && from != to {
            (self.blow, self.step, self.high) = (0.0, 0, dice());
            self.most = 1 + (dice() * BLOWS as f64) as u32;
        }
        if to == Does::Reel && from != to {
            self.since = 0.0;
        }
    }

    /// Goes to see what it heard, or on its way.
    fn look(&mut self, id: u32, dt: f64, ground: &mut impl Ground) {
        let at = self.spot();
        let Some((to, mut left)) = self.heard else {
            let way = self.bound.map(|to| {
                let straight = unit([to[0] - at[0], to[1] - at[1]]);
                ground.way(id, at, to).unwrap_or(straight)
            });
            return self.walk(way, PACE);
        };
        left -= dt;
        let there = apart(at, to) < LOOKS;
        if there {
            left = left.min(STAYS);
        }
        self.heard = (left > 0.0).then_some((to, left));
        let way = if there { None } else { ground.way(id, at, to) };
        self.walk(way, PACE);
    }

    /// Steps in until the blow can reach, with its eyes on them until the arm
    /// comes down: then it can be stepped round. Returns whether it lands.
    fn strike(&mut self, dt: f64, on: Quarry, aim: Aim, dice: &mut impl FnMut() -> f64) -> bool {
        let was = self.blow;
        let slow = if self.stopped > 0.0 { 0.1 } else { 1.0 };
        let quick = if self.step > 0 && was < COMES {
            QUICK
        } else {
            1.0
        };
        self.blow += dt * slow / BLOW * quick;
        let chains = was < CHAIN && self.blow >= CHAIN && self.step + 1 < self.most;
        if chains && aim.sees && aim.far < REACH + KEEPS {
            (self.blow, self.step, self.high) = (0.0, self.step + 1, dice());
        }
        if self.blow >= 1.0 {
            self.rest = REST + MORE * self.step as f64;
        }
        if self.blow >= LANDS {
            self.walk(None, 0.0);
            return was < LANDS;
        }
        let off = aim.far - REACH;
        let until = if player(on) { STEPS } else { LANDS };
        let at = self.spot();
        let way = (self.blow < until && off.abs() > 0.05).then(|| {
            let [x, z] = unit([aim.at[0] - at[0], aim.at[1] - at[1]]);
            [x * off.signum(), z * off.signum()]
        });
        let most = if off < 0.0 { GIVES } else { LUNGE };
        self.walk(way, most.min(off.abs() * 12.0));
        self.watch = Some(if self.blow < COMES {
            aim.at
        } else {
            [at[0] + self.yaw.sin(), at[1] + self.yaw.cos()]
        });
        false
    }

    /// Where to stand, `far` from whom it is after: on its own side of them, and
    /// away from its mates.
    fn place(&self, id: u32, aim: Aim, mates: &[Mate], far: f64, turn: f64) -> Point {
        let at = self.spot();
        let (x, z) = (at[0] - aim.at[0], at[1] - aim.at[1]);
        let (s, c) = turn.sin_cos();
        let start = [aim.at[0] + x * c + z * s, aim.at[1] + z * c - x * s];
        let mut from = start;
        for m in mates.iter().filter(|m| m.id != id && m.on == self.on) {
            let near = apart(m.at, start);
            if near >= GAP {
                continue;
            }
            let much = GAP - near;
            if near < 1e-3 {
                // Two in one place go opposite ways.
                from[0] += if id % 2 == 1 { much } else { -much };
            } else {
                from[0] += (start[0] - m.at[0]) / near * much;
                from[1] += (start[1] - m.at[1]) / near * much;
            }
        }
        let mut out = [from[0] - aim.at[0], from[1] - aim.at[1]];
        if out[0] * out[0] + out[1] * out[1] < 1e-6 {
            out = [0.0, 1.0];
        }
        let [x, z] = unit(out);
        [aim.at[0] + x * far, aim.at[1] + z * far]
    }

    /// Stands off facing them, and drifts round them one way or the other.
    fn guard(
        &mut self,
        (id, dt): (u32, f64),
        aim: Aim,
        mates: &[Mate],
        ground: &mut impl Ground,
        dice: &mut impl FnMut() -> f64,
    ) {
        self.drifts -= dt;
        if self.drifts <= 0.0 {
            self.drift = (dice() * 3.0).floor() - 1.0;
            self.drifts = 0.8 + dice() * 1.6;
        }
        let at = self.spot();
        let to = self.place(id, aim, mates, STANDS, self.drift * 0.5);
        let far = apart(at, to);
        let way = if far > 0.15 {
            ground.way(id, at, to)
        } else {
            None
        };
        self.walk(way, WARY.min((far - 0.1) * 2.5));
        self.watch = Some(aim.at);
    }

    /// Takes its step and turns, on open ground: where it may not go is for
    /// whoever calls this to put right.
    fn moves(&mut self, dt: f64) {
        let much = eased(if self.watch.is_some() { SPRY } else { GETS }, dt);
        let [x, z] = self.way.unwrap_or_default();
        self.going[0] += (x * self.pace - self.going[0]) * much;
        self.going[1] += (z * self.pace - self.going[1]) * much;
        let [gx, gz] = self.going;
        if self.way.is_none() && gx * gx + gz * gz < 1e-3 {
            self.going = [0.0; 2];
        }
        self.foot[0] += self.going[0] * dt;
        self.foot[2] += self.going[1] * dt;
        let at = self.spot();
        let to = self.watch.map(|[x, z]| [x - at[0], z - at[1]]);
        if let Some([x, z]) = to.or(self.way) {
            let off = round(x.atan2(z) - self.yaw);
            let most = (SPINS * dt).min(off.abs() * eased(EASES, dt));
            self.yaw = round(self.yaw + most.copysign(off));
        }
        self.stopped -= dt;
        (self.way, self.watch) = (None, None);
    }
}

/// Whose turn it is to strike: those at it already, then the nearest.
fn turns(all: &[(u32, &mut Brawler)], aims: &[Option<Aim>], marks: &[Mark]) -> Vec<bool> {
    let mut turn = vec![false; all.len()];
    for mark in marks {
        let mut by: Vec<(f64, usize)> = all
            .iter()
            .enumerate()
            .filter(|(_, (_, b))| b.on == Some(mark.who))
            .filter(|(_, (_, b))| b.hunts > 0.0 && b.rest <= 0.0 && b.armed)
            .filter_map(|(i, (_, b))| {
                let far = aims[i]?.far;
                Some((if b.does == Does::Strike { -1.0 } else { far }, i))
            })
            .collect();
        by.sort_by(|a, b| a.0.total_cmp(&b.0));
        for &(_, i) in by.iter().take(mark.many()) {
            turn[i] = true;
        }
    }
    turn
}

/// One tick of all who fight together, each by a number of its own; the dead are
/// left out of both. What they mean to do is settled before any of them moves.
pub fn fight(
    dt: f64,
    all: &mut [(u32, &mut Brawler)],
    marks: &[Mark],
    ground: &mut impl Ground,
    dice: &mut impl FnMut() -> f64,
) -> Vec<Swing> {
    let mut struck = vec![false; all.len()];
    let mut aims = vec![None; all.len()];
    for (i, (_, b)) in all.iter_mut().enumerate() {
        if let Some(by) = b.hit.take() {
            struck[i] = b.harmed(by, marks);
        }
        let had = b.on;
        b.on = b.choose(dt, marks, ground);
        let mark = marks.iter().find(|m| Some(m.who) == b.on);
        aims[i] = mark.map(|m| b.aim(m, ground));
        if let Some(aim) = aims[i] {
            b.notice(dt, aim, struck[i]);
        } else if had.is_some() {
            (b.noticed, b.hunts) = (0.0, 0.0);
        }
    }
    let turn = turns(all, &aims, marks);
    let mates: Vec<Mate> = all
        .iter()
        .map(|(id, b)| Mate {
            id: *id,
            on: b.on,
            at: b.spot(),
        })
        .collect();
    let mut swings = Vec::new();
    for (i, (id, b)) in all.iter_mut().enumerate() {
        let (id, at) = (*id, b.spot());
        let mut near = mates.iter().filter(|m| m.id != id && m.on == b.on);
        let room = near.all(|m| apart(m.at, at) > TIGHT);
        let to = b.next(dt, aims[i], turn[i], struck[i], room);
        b.enter(to, dice);
        let (Some(on), Some(aim)) = (b.on, aims[i]) else {
            b.look(id, dt, ground);
            continue;
        };
        match to {
            Does::Idle | Does::Reel => b.look(id, dt, ground),
            Does::Guard => b.guard((id, dt), aim, &mates, ground, dice),
            Does::Hunt => {
                let to = if aim.sees {
                    b.place(id, aim, &mates, REACH, 0.0)
                } else {
                    aim.at
                };
                b.walk(ground.way(id, at, to), PACE);
                if aim.sees && aim.far < STANDS {
                    b.watch = Some(aim.at);
                }
            }
            Does::Strike => {
                if b.strike(dt, on, aim, dice) {
                    swings.push(Swing {
                        by: id,
                        at: on,
                        step: b.step,
                        high: b.high,
                        far: aim.far,
                    });
                }
            }
        }
    }
    swings
}

/// Has all of them take the step they meant to.
pub fn stride(dt: f64, all: &mut [(u32, &mut Brawler)]) {
    for (_, b) in all {
        b.moves(dt);
    }
}
