//! What one of the crowd drawn from the bake is doing, and what it plays for
//! it: getting going and stopping, turning on the spot, breaks and doings
//! while it stands, stepping aside from one coming at it, talking with
//! another face to face, sitting on a bench.
//! Each step is a sequence of the bake taken up where it looks most like the
//! one before (`Baked::joined`), and its feet are kept to the ground it
//! covers. A sequence the bake does not have is gone without.

use std::f32::consts::{PI, TAU};

use bevy::prelude::*;

use super::baked::{Baked, Clip};
use super::{BEFORE_IT, Bench, SAT_BACK, SITS, Seat, Wander};
use crate::actors::figure::yaw_of;

/// Radians off its way past which one turns on the spot before it sets off,
/// and how far off what it wants a turn may leave it.
const TURNS_PAST: f32 = 0.6;
const TURN_SLACK: f32 = 0.55;
/// Seconds a body turns toward its way closing most of the gap.
const STEERS: f32 = 4.0;
/// Seconds between breaks while one stands, at least and at most more.
const BREAKS: (f32, f32) = (4.0, 6.0);
/// Seconds each of two talking has to speak before the other.
const SPEAKS: f32 = 4.5;
/// Seconds of a seated one's sitting still between its talking and nodding.
const SEATED: f32 = 5.0;
/// How far into a sequence one is looked for to join it from another.
const JOINS_WITHIN: f32 = 0.6;
/// Metres a sidestep carries one aside when the bake has no measure of it:
/// the 0.6 m the GASP `avoid_idle_move_0_6m` set is named for.
const SIDESTEP: f32 = 0.6;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Act {
    Walk,
    /// Slowing to its goal: seconds of the stop left to play, and of the
    /// slowing left.
    Stop {
        left: f32,
        braking: f32,
    },
    /// Stood until its rest is over, a break or a doing at `next`.
    Stand {
        next: f32,
    },
    /// Turning on the spot to `to`, then going on to do `then`.
    Turn {
        left: f32,
        to: f32,
        then: Then,
    },
    /// Getting going: seconds into its start, and over which it gains its
    /// stride.
    Start {
        gone: f32,
        ramp: f32,
    },
    /// Talking with another since `since`, speaking first if it `leads`,
    /// turning the last of the way to `face` it.
    Talk {
        with: Entity,
        since: f32,
        leads: bool,
        face: f32,
    },
    SitDown {
        left: f32,
    },
    Sat {
        next: f32,
    },
    SitUp {
        left: f32,
    },
    /// Stepping aside: seconds of it left, and metres a second it is carried.
    Step {
        left: f32,
        by: Vec2,
    },
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Then {
    Start,
    Talk {
        with: Entity,
        since: f32,
        leads: bool,
        face: f32,
    },
    SitDown,
}

/// The seconds the crowd's acts are timed by: the app's own, which do not
/// wrap as the shader's do.
pub(super) fn clock(time: &Time) -> f32 {
    time.elapsed_secs()
}

/// What a drawn one plays and how: the sequence, since when, how fast.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Playing {
    pub(super) clip: Clip,
    pub(super) began: f32,
    pub(super) speed: f32,
}

impl Playing {
    /// Seconds into the sequence at `now`.
    fn at(&self, now: f32) -> f32 {
        (now - self.began).max(0.0) * Baked::paced(self.speed)
    }

    /// Seconds of the sequence still to play at `now`, a loop's never done.
    fn left(&self, now: f32) -> f32 {
        match self.clip.loops {
            true => f32::INFINITY,
            false => (self.clip.length() - self.at(now)) / Baked::paced(self.speed),
        }
    }
}

/// One drawn: what it is doing and playing, and its manner.
#[derive(Clone, Copy, Debug)]
pub(super) struct Doing {
    pub(super) act: Act,
    pub(super) playing: Option<Playing>,
    /// At its ease, which has its own stand, walk, turns and breaks.
    pub(super) relaxed: bool,
    /// Called over to talk: it stays when it gets there.
    pub(super) called: bool,
    /// Has called one over, and waits for them.
    pub(super) calling: bool,
}

impl Doing {
    /// Whom it talks with, or turns toward to.
    pub(super) fn talks_with(&self) -> Option<Entity> {
        match self.act {
            Act::Talk { with, .. }
            | Act::Turn {
                then: Then::Talk { with, .. },
                ..
            } => Some(with),
            _ => None,
        }
    }

    pub(super) fn new(walking: bool, relaxed: bool) -> Self {
        Self {
            act: match walking {
                true => Act::Walk,
                false => Act::Stand { next: 0.0 },
            },
            playing: None,
            relaxed,
            called: false,
            calling: false,
        }
    }
}

/// The pace to play a walk at for its feet to keep to `speed` over the ground.
pub(super) fn stride(clip: &Clip, speed: f32) -> f32 {
    paced_for(clip.speed, speed)
}

fn paced_for(walks: f32, speed: f32) -> f32 {
    match walks > 0.1 {
        true => (speed / walks).clamp(0.5, 2.0),
        false => 1.2,
    }
}

fn wrapped(angle: f32) -> f32 {
    (angle + PI).rem_euclid(TAU) - PI
}

/// A number in [0, 1) from a seed and a salt.
fn mix(seed: u32, salt: u32) -> f32 {
    let z = seed.wrapping_mul(0x9e37_79b1) ^ salt.wrapping_mul(0x85eb_ca6b);
    let z = (z ^ (z >> 15)).wrapping_mul(0x2c1b_3c6d);
    (z ^ (z >> 12)) as f32 / (u32::MAX as f32 + 1.0)
}

/// The sequences the crowd plays, looked up once: a manner's own first,
/// the plain one where it has none.
#[derive(Resource)]
pub(super) struct Kit {
    manners: [Manner; 2],
    doings: Vec<Clip>,
    talk: Option<Clip>,
    nod: Option<Clip>,
    shake: Option<Clip>,
    down: Option<Clip>,
    /// Sat still, talking and nodding.
    seated: [Option<Clip>; 3],
    up: Option<Clip>,
    /// Stepping aside from standing, to its left and to its right.
    sidesteps: [Option<Clip>; 2],
}

struct Manner {
    idle: Option<Clip>,
    walk: Option<Clip>,
    start: Option<Clip>,
    stop: Option<Clip>,
    turns: Vec<Clip>,
    breaks: Vec<Clip>,
}

impl Manner {
    fn of(baked: &Baked, relaxed: bool) -> Self {
        let named = |name: &str| {
            relaxed
                .then(|| baked.clip(&format!("relaxed_{name}")))
                .flatten()
                .or_else(|| baked.clip(name))
        };
        let turns = ["045", "090", "135", "180"]
            .iter()
            .flat_map(|degrees| ["l", "r"].map(|side| format!("turn_{degrees}_{side}")))
            .filter_map(|name| named(&name))
            .filter(|clip| clip.turned.abs() > TURNS_PAST * 0.5)
            .collect();
        let breaks = match relaxed {
            true => (1..=9)
                .filter_map(|n| baked.clip(&format!("relaxed_idle_break_{n}")))
                .collect(),
            false => (1..=4)
                .filter_map(|n| baked.clip(&format!("idle_break_{n}")))
                .collect(),
        };
        Self {
            idle: named("idle"),
            walk: named("walk"),
            start: named("walk_start"),
            stop: named("walk_stop"),
            turns,
            breaks,
        }
    }
}

impl Kit {
    pub(super) fn of(baked: &Baked) -> Self {
        Self {
            manners: [Manner::of(baked, false), Manner::of(baked, true)],
            doings: ["phone", "arms_folded", "look_around", "tired", "drink"]
                .iter()
                .filter_map(|name| baked.clip(name))
                .collect(),
            talk: baked.clip("talk"),
            nod: baked.clip("nod_yes"),
            shake: baked.clip("shake_no"),
            down: baked.clip("chair_down"),
            seated: ["chair_sit", "chair_talk", "chair_nod"].map(|name| {
                let sat = || baked.clip("sit").filter(|_| name == "chair_sit");
                baked.clip(name).or_else(sat)
            }),
            up: baked.clip("chair_up"),
            sidesteps: ["avoid_06_ll", "avoid_06_rr"].map(|name| baked.clip(name)),
        }
    }

    fn manner(&self, relaxed: bool) -> &Manner {
        &self.manners[usize::from(relaxed)]
    }

    /// Whether the bake has what sitting on a bench is played with.
    pub(super) fn sits(&self) -> bool {
        self.seated[0].is_some()
    }

    pub(super) fn talks(&self) -> bool {
        self.talk.is_some()
    }

    /// The turn on the spot that comes nearest `by` radians to the left, if
    /// one comes near enough to be worth it.
    fn turn_for(&self, relaxed: bool, by: f32) -> Option<Clip> {
        if by.abs() < TURNS_PAST {
            return None;
        }
        self.manner(relaxed)
            .turns
            .iter()
            .map(|clip| (*clip, wrapped(by - clip.turned).abs()))
            .filter(|(_, off)| *off < TURN_SLACK)
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(clip, _)| clip)
    }

    /// Something to do for a while stood, by a seed: a break of its manner,
    /// or for a long stay now and then one of the day's doings.
    fn pastime(&self, relaxed: bool, seed: u32, long: bool) -> Option<Clip> {
        let pick = |from: &[Clip]| {
            let n = (mix(seed, 3) * from.len() as f32) as usize;
            from.get(n).copied()
        };
        let breaks = &self.manner(relaxed).breaks;
        match long && seed.is_multiple_of(3) {
            true => pick(&self.doings).or_else(|| pick(breaks)),
            false => pick(breaks),
        }
    }
}

/// The kit made once the bake is.
pub(super) fn kit(mut commands: Commands, baked: Option<Res<Baked>>, kit: Option<Res<Kit>>) {
    if let (Some(baked), None) = (baked, kit) {
        commands.insert_resource(Kit::of(&baked));
    }
}

impl Doing {
    /// Plays `clip` from `secs` into it at `speed`, from now.
    fn play(&mut self, clip: Clip, secs: f32, speed: f32, now: f32) {
        let speed = Baked::paced(speed);
        self.playing = Some(Playing {
            clip,
            began: now - secs / speed,
            speed,
        });
    }

    /// Plays `clip` taken up where it looks most like what plays now: a loop
    /// anywhere in it, a sequence played once near its start, and one that is
    /// done from its start again.
    fn join(&mut self, baked: &Baked, clip: Clip, speed: f32, now: f32) {
        let secs = match self.playing {
            Some(was) if was.clip != clip => {
                let within = match clip.loops {
                    true => clip.length(),
                    false => JOINS_WITHIN,
                };
                baked.joined(was.clip, was.at(now), clip, within)
            }
            Some(was) if was.left(now) <= 0.0 => 0.0,
            Some(was) => {
                self.playing = Some(Playing { speed, ..was });
                return;
            }
            None => 0.0,
        };
        self.play(clip, secs, speed, now);
    }

    fn done(&self, now: f32) -> bool {
        self.playing.is_none_or(|playing| playing.left(now) <= 0.0)
    }
}

/// Walking or standing as it is, in its manner, as one does that `go` does
/// not move: what it plays then.
pub(super) fn base(
    doing: &mut Doing,
    baked: &Baked,
    kit: &Kit,
    walking: bool,
    now: f32,
) -> Option<Playing> {
    let manner = kit.manner(doing.relaxed);
    let stroll = super::WALK * super::STROLL;
    let (act, clip, speed) = match walking {
        true => {
            let walk = manner.walk?;
            (Act::Walk, walk, stride(&walk, stroll))
        }
        false => (Act::Stand { next: now }, manner.idle?, 1.0),
    };
    if matches!(doing.act, Act::Walk) != walking {
        doing.act = act;
    }
    doing.join(baked, clip, speed, now);
    doing.playing
}

/// What `go` is given of the world to go about in.
pub(super) struct About<'a> {
    pub(super) baked: &'a Baked,
    pub(super) kit: &'a Kit,
    /// Seconds by [`clock`].
    pub(super) now: f32,
    pub(super) dt: f32,
    /// Metres a second it strolls, and runs.
    pub(super) stroll: f32,
    pub(super) run: f32,
    /// Where it is bound out of a clearing, if it is in one.
    pub(super) away: Option<Vec2>,
    /// Its bench, if it is going to one or on it.
    pub(super) bench: Option<Bench>,
}

/// What `go` asks of the crowd's own ways.
pub(super) enum Asks {
    Nothing,
    /// It is where it was going: to rest, and its next goal. `called` over
    /// to talk, it is not to be sent off to a bench.
    Arrived {
        called: bool,
    },
    /// It is off a bench: its next goal.
    Risen,
}

/// One drawn of the crowd, a step on: where it goes and what it plays.
pub(super) fn go(
    doing: &mut Doing,
    at: &mut Transform,
    wander: &mut Wander,
    seat: &mut Seat,
    about: &About,
    floor: impl Fn(Vec2) -> f32,
) -> Asks {
    let (baked, kit, now, dt) = (about.baked, about.kit, about.now, about.dt);
    let here = at.translation.xz();
    let to = wander.goal - here;
    let off = to.length();
    let relaxed = doing.relaxed;
    let manner = kit.manner(relaxed);
    let (walk, idle) = (manner.walk, manner.idle);
    let pace = walk.map_or(1.2, |walk| stride(&walk, about.stroll));
    let mut moved = 0.0;
    let mut asks = Asks::Nothing;
    let arrival = Asks::Arrived {
        called: doing.called,
    };

    // Sat, or getting up, as its seat has it: whoever had it sat before.
    let sitting = matches!(
        doing.act,
        Act::SitDown { .. } | Act::Sat { .. } | Act::SitUp { .. }
    );
    if !sitting && about.bench.is_some() && (seat.sat > 0.0 || seat.rising > 0.0) {
        doing.act = Act::Sat { next: now };
    }
    if about.away.is_some() {
        if sitting {
            seat.sat = 0.0;
            seat.rising = 0.0;
        }
        doing.act = Act::Walk;
    }

    match doing.act {
        Act::Walk => {
            let fleeing = about.away.is_some();
            let speed = if fleeing { about.run } else { about.stroll };
            if let Some(walk) = walk {
                doing.join(baked, walk, stride(&walk, speed), now);
            }
            let stop = manner.stop.filter(|_| !fleeing);
            match stop {
                Some(stop) if off <= stop.travel().max(0.3) => {
                    doing.act = stopping(doing, baked, stop, off, speed, pace, now);
                }
                None if off < 0.5 => asks = arrival,
                _ => moved = speed,
            }
        }
        Act::Stop { left, braking } => {
            if braking > 0.0 {
                moved = (2.0 * off / braking).min(about.stroll * 1.5);
            }
            let (left, braking) = (left - dt, braking - dt);
            doing.act = Act::Stop { left, braking };
            if left <= 0.0 {
                asks = arrival;
            }
        }
        Act::Stand { next } => {
            if wander.resting > 0.0 {
                wander.resting -= dt;
                let base = idle;
                let busy = doing
                    .playing
                    .is_some_and(|p| !p.clip.loops && p.left(now) > 0.0);
                if now >= next && !busy {
                    let seed = wander.seed ^ (now as u32);
                    let long = wander.resting > 8.0;
                    let pastime = kit
                        .pastime(relaxed, seed, long)
                        .filter(|clip| clip.length() < wander.resting || clip.loops);
                    match (pastime, doing.playing) {
                        (Some(clip), Some(was)) if was.clip.loops && was.clip != clip => {
                            doing.join(baked, clip, 1.0, now)
                        }
                        _ => {
                            if let Some(base) = base {
                                doing.join(baked, base, 1.0, now);
                            }
                        }
                    }
                    doing.act = Act::Stand {
                        next: now + BREAKS.0 + mix(seed, 9) * BREAKS.1,
                    };
                } else if !busy
                    && doing.playing.is_some_and(|p| !p.clip.loops)
                    && let Some(base) = base
                {
                    doing.join(baked, base, 1.0, now);
                }
            } else {
                leave(doing, wander, about, to, pace);
            }
        }
        Act::Turn {
            left,
            to: yaw,
            then,
        } => {
            let left = left - dt;
            doing.act = Act::Turn {
                left,
                to: yaw,
                then,
            };
            if left <= 0.0 {
                wander.yaw = yaw;
                if let Some(base) = idle {
                    doing.join(baked, base, 1.0, now);
                }
                doing.act = match then {
                    Then::Start => start(doing, about, pace, relaxed),
                    Then::Talk {
                        with,
                        since,
                        leads,
                        face,
                    } => Act::Talk {
                        with,
                        since,
                        leads,
                        face,
                    },
                    Then::SitDown => sit_down(doing, wander, seat, about),
                };
            }
        }
        Act::Start { gone, ramp } => {
            let gone = gone + dt;
            moved = about.stroll * (gone / ramp.max(1e-3)).min(1.0);
            doing.act = Act::Start { gone, ramp };
            match manner.stop {
                Some(stop) if off <= stop.travel().max(0.3) => {
                    doing.act = stopping(doing, baked, stop, off, moved, pace, now);
                }
                None if off < 0.5 => asks = arrival,
                _ if doing.done(now) => {
                    doing.act = Act::Walk;
                    if let Some(walk) = walk {
                        doing.join(baked, walk, pace, now);
                    }
                }
                _ => {}
            }
        }
        Act::Talk {
            since, leads, face, ..
        } => {
            wander.resting -= dt;
            wander.yaw += wrapped(face - wander.yaw) * (1.0 - (-STEERS * dt).exp());
            let turn = ((now - since) / SPEAKS) as u32;
            let talk = kit.talk;
            let wanted = match turn.is_multiple_of(2) == leads {
                true => talk,
                false => match doing.playing {
                    Some(p) if Some(p.clip) == talk => match mix(wander.seed, turn) < 0.25 {
                        true => kit.shake,
                        false => kit.nod,
                    },
                    Some(p) if !p.clip.loops && p.left(now) <= 0.0 => idle,
                    Some(p) => Some(p.clip),
                    None => idle,
                },
            };
            if let Some(clip) = wanted.or(idle) {
                doing.join(baked, clip, 1.0, now);
            }
            if wander.resting <= 0.0 {
                doing.act = Act::Stand { next: now };
            }
        }
        Act::SitDown { left } => {
            if let Some(bench) = about.bench {
                glide(at, sat_at(kit, &bench), dt, 3.0);
                wander.yaw = bench.yaw;
            }
            let left = left - dt;
            doing.act = Act::SitDown { left };
            if left <= 0.0 {
                doing.act = Act::Sat { next: now };
            }
        }
        Act::Sat { next } => {
            if let Some(bench) = about.bench {
                glide(at, sat_at(kit, &bench), dt, 3.0);
                wander.yaw = bench.yaw;
            }
            seat.sat -= dt;
            if seat.sat <= 0.0 {
                let up = kit.up;
                if let Some(up) = up {
                    doing.join(baked, up, 1.0, now);
                }
                let left = up.map_or(0.0, |up| up.length());
                seat.rising = left.max(1e-3);
                doing.act = Act::SitUp { left };
            } else if now >= next {
                let seed = wander.seed ^ (now as u32);
                let clip = match mix(seed, 4) {
                    k if k < 0.25 => kit.seated[1],
                    k if k < 0.45 => kit.seated[2],
                    _ => kit.seated[0],
                };
                if let Some(clip) = clip.or(kit.seated[0]) {
                    doing.join(baked, clip, 1.0, now);
                }
                doing.act = Act::Sat {
                    next: now + SEATED + mix(seed, 5) * SEATED,
                };
            }
        }
        Act::Step { left, by } => {
            wander.resting -= dt;
            let xz = here + by * dt.min(left.max(0.0));
            at.translation = Vec3::new(xz.x, floor(xz), xz.y);
            let left = left - dt;
            doing.act = Act::Step { left, by };
            if left <= 0.0 {
                if let Some(base) = idle {
                    doing.join(baked, base, 1.0, now);
                }
                doing.act = Act::Stand {
                    next: now + BREAKS.0 * 0.5,
                };
            }
        }
        Act::SitUp { left } => {
            if let Some(bench) = about.bench {
                let front = bench.at.xz() + bench.ahead() * BEFORE_IT;
                glide(at, front, dt, 2.0);
            }
            let left = left - dt;
            seat.rising = left.max(0.0);
            doing.act = Act::SitUp { left };
            if left <= 0.0 {
                seat.rising = 0.0;
                if let Some(base) = idle {
                    doing.join(baked, base, 1.0, now);
                }
                doing.act = Act::Stand { next: now };
                asks = Asks::Risen;
            }
        }
    }

    if moved > 0.0 && off > 1e-3 {
        let way = to / off;
        let xz = here + way * (moved * dt).min(off);
        let wanted = match about.away {
            Some(_) => yaw_of(way),
            None => wander.yaw + wrapped(yaw_of(way) - wander.yaw) * (1.0 - (-STEERS * dt).exp()),
        };
        wander.yaw = wanted;
        at.translation = Vec3::new(xz.x, floor(xz), xz.y);
    }
    if let Asks::Arrived { .. } = asks {
        arrived(doing, wander, seat, about);
    }
    asks
}

/// Come to its goal: to a bench, it turns its back to it and sits; else it
/// stands, called over to talk for longer.
fn arrived(doing: &mut Doing, wander: &mut Wander, seat: &mut Seat, about: &About) {
    let (baked, kit, now) = (about.baked, about.kit, about.now);
    if let Some(bench) = about.bench {
        let by = wrapped(bench.yaw - wander.yaw);
        doing.act = match kit.turn_for(doing.relaxed, by) {
            Some(clip) => turn(doing, baked, clip, wander.yaw, Then::SitDown, now),
            None => sit_down(doing, wander, seat, about),
        };
        return;
    }
    wander.resting = match (std::mem::take(&mut doing.called), wander.seed % 4) {
        (true, _) => 10.0 + (wander.seed % 7) as f32,
        (false, 0) => 8.0 + (wander.seed % 9) as f32,
        _ => 1.0 + (wander.seed % 5) as f32,
    };
    if let Some(base) = kit.manner(doing.relaxed).idle {
        doing.join(baked, base, 1.0, now);
    }
    doing.act = Act::Stand {
        next: now + BREAKS.0 * 0.5,
    };
}

/// Off from standing toward its goal: turned on the spot first if it is far
/// round from it.
fn leave(doing: &mut Doing, wander: &mut Wander, about: &About, to: Vec2, pace: f32) {
    let (baked, kit, now) = (about.baked, about.kit, about.now);
    doing.calling = false;
    let by = match to.length() > 1e-3 {
        true => wrapped(yaw_of(to) - wander.yaw),
        false => 0.0,
    };
    doing.act = match kit.turn_for(doing.relaxed, by) {
        Some(clip) => turn(doing, baked, clip, wander.yaw, Then::Start, now),
        None => start(doing, about, pace, doing.relaxed),
    };
}

/// Slowing to a stop `off` metres on from `speed`, the stop taken up at the
/// foot the walk is on.
fn stopping(
    doing: &mut Doing,
    baked: &Baked,
    stop: Clip,
    off: f32,
    speed: f32,
    pace: f32,
    now: f32,
) -> Act {
    doing.join(baked, stop, pace, now);
    Act::Stop {
        left: doing.playing.map_or(0.0, |p| p.left(now)),
        braking: 2.0 * off / speed.max(0.5),
    }
}

/// One stood in the way of another coming steps aside, to its left if it
/// stands to the left of the other's way (`left_of`), if the bake has the
/// step and `room` has ground that far over. Whether it does.
pub(super) fn give_way(
    doing: &mut Doing,
    yaw: f32,
    baked: &Baked,
    kit: &Kit,
    left_of: bool,
    now: f32,
    room: impl Fn(Vec2) -> bool,
) -> bool {
    if !matches!(doing.act, Act::Stand { .. }) {
        return false;
    }
    let Some(clip) = kit.sidesteps[usize::from(!left_of)] else {
        return false;
    };
    let side = match left_of {
        true => 1.0,
        false => -1.0,
    };
    let over = left_of_yaw(yaw) * side * carried(&clip);
    if !room(over) {
        return false;
    }
    let was = doing.playing;
    doing.join(baked, clip, 1.0, now);
    let lasts = doing.playing.map_or(0.0, |p| p.left(now));
    if lasts <= 0.0 {
        doing.playing = was;
        return false;
    }
    doing.act = Act::Step {
        left: lasts,
        by: over / lasts,
    };
    true
}

/// Metres a sidestep is to carry one over the ground: what the bake took out
/// of it, less what its pose already moves the hips.
fn carried(clip: &Clip) -> f32 {
    let taken = match clip.travel() {
        metres if (0.2..1.5).contains(&metres) => metres,
        _ => SIDESTEP,
    };
    (taken - clip.ends.length()).max(0.0)
}

/// The way to one's left, facing `yaw`.
fn left_of_yaw(yaw: f32) -> Vec2 {
    Vec2::new(-yaw.cos(), yaw.sin())
}

/// Turning on the spot by `clip` from `yaw`, to do `then` once round.
fn turn(doing: &mut Doing, baked: &Baked, clip: Clip, yaw: f32, then: Then, now: f32) -> Act {
    doing.join(baked, clip, 1.0, now);
    Act::Turn {
        left: doing.playing.map_or(0.0, |p| p.left(now)),
        to: yaw + clip.turned,
        then,
    }
}

/// Getting going: its start if the bake has one, over which it gains its
/// stride as the start covers the ground it covered.
fn start(doing: &mut Doing, about: &About, pace: f32, relaxed: bool) -> Act {
    let Some(start) = about.kit.manner(relaxed).start else {
        return Act::Walk;
    };
    doing.play(start, 0.0, pace, about.now);
    let lasts = start.length() / Baked::paced(pace);
    let ramp = 2.0 * (lasts - start.travel() / about.stroll);
    Act::Start {
        gone: 0.0,
        ramp: ramp.clamp(0.2, lasts),
    }
}

/// Sitting down for a while, which its seat keeps as a figure's does.
fn sit_down(doing: &mut Doing, wander: &Wander, seat: &mut Seat, about: &About) -> Act {
    seat.sat = SITS + (wander.seed % 13) as f32;
    let Some(down) = about.kit.down else {
        return Act::Sat { next: about.now };
    };
    doing.play(down, 0.0, 1.0, about.now);
    Act::SitDown {
        left: down.length(),
    }
}

/// Where its feet are when its hips are over the bench's seat.
fn sat_at(kit: &Kit, bench: &Bench) -> Vec2 {
    let hips = bench.at.xz() - bench.ahead() * SAT_BACK;
    let ends = kit.down.map_or(Vec2::ZERO, |down| down.ends);
    let ends = match ends.length() < 0.6 {
        true => ends,
        false => Vec2::ZERO,
    };
    let turned = Quat::from_rotation_y(bench.yaw + crate::actors::model::FACING)
        * Vec3::new(ends.x, 0.0, ends.y);
    hips - turned.xz()
}

fn glide(at: &mut Transform, to: Vec2, dt: f32, rate: f32) {
    let xz = at.translation.xz().lerp(to, 1.0 - (-rate * dt).exp());
    at.translation.x = xz.x;
    at.translation.z = xz.y;
}

/// Two stood near one another made to talk, facing each other, for as long
/// as the longer of them would have stood.
pub(super) fn pair(
    baked: &Baked,
    kit: &Kit,
    now: f32,
    two: [(Entity, Vec2, &mut Doing, &mut Wander); 2],
) {
    let stays = two[0].3.resting.max(two[1].3.resting) + 4.0;
    let ends = [(two[0].0, two[0].1), (two[1].0, two[1].1)];
    for (nth, (_, from, doing, wander)) in two.into_iter().enumerate() {
        let (with, to) = ends[1 - nth];
        let leads = nth == 0;
        wander.resting = stays;
        doing.calling = false;
        let face = yaw_of(to - from);
        let by = wrapped(face - wander.yaw);
        doing.act = match kit.turn_for(doing.relaxed, by) {
            Some(clip) => {
                let then = Then::Talk {
                    with,
                    since: now,
                    leads,
                    face,
                };
                turn(doing, baked, clip, wander.yaw, then, now)
            }
            None => Act::Talk {
                with,
                since: now,
                leads,
                face,
            },
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn angles_wrap_the_short_way_round() {
        assert!((wrapped(3.0 * PI / 2.0) + PI / 2.0).abs() < 1e-5);
        assert!((wrapped(-0.25) + 0.25).abs() < 1e-6);
    }

    fn once(length: f32) -> Clip {
        Clip::sample(length, false)
    }

    #[test]
    fn a_sequence_begun_before_the_hour_goes_on_past_it() {
        let mut time = Time::<()>::default();
        time.advance_to(std::time::Duration::from_secs(3599));
        let mut doing = Doing::new(false, false);
        doing.play(once(2.0), 0.0, 1.0, clock(&time));
        let next = clock(&time) + 2.0;
        time.advance_by(std::time::Duration::from_secs(3));
        assert!(doing.done(clock(&time)), "frozen across the wrap");
        assert!(clock(&time) >= next, "its next is past");
    }

    #[test]
    fn one_turning_to_talk_is_talking() {
        let [one, other] = [1, 2].map(|n| Entity::from_raw_u32(n).unwrap());
        let mut doing = Doing::new(false, false);
        assert_eq!(doing.talks_with(), None);
        doing.act = Act::Turn {
            left: 1.0,
            to: 0.0,
            then: Then::Talk {
                with: one,
                since: 0.0,
                leads: true,
                face: 0.0,
            },
        };
        assert_eq!(doing.talks_with(), Some(one));
        doing.act = Act::Talk {
            with: other,
            since: 0.0,
            leads: true,
            face: 0.0,
        };
        assert_eq!(doing.talks_with(), Some(other));
        doing.act = Act::Turn {
            left: 1.0,
            to: 0.0,
            then: Then::Start,
        };
        assert_eq!(doing.talks_with(), None);
    }

    #[test]
    fn a_sequence_done_is_played_again_when_asked_for() {
        let baked = Baked::bare();
        let mut doing = Doing::new(false, false);
        doing.join(&baked, once(2.0), 1.0, 10.0);
        doing.join(&baked, once(2.0), 1.0, 11.0);
        assert_eq!(doing.playing.unwrap().began, 10.0, "under way, it goes on");
        doing.join(&baked, once(2.0), 1.0, 12.5);
        assert_eq!(doing.playing.unwrap().began, 12.5);
        assert!(!doing.done(12.5));
    }

    #[test]
    fn the_left_is_a_quarter_turn_round_from_ahead() {
        for yaw in [0.0, 0.7, -2.0, PI] {
            let ahead = Vec2::new(-f32::sin(yaw), -f32::cos(yaw));
            let left = left_of_yaw(yaw);
            assert!((yaw_of(left) - wrapped(yaw + PI / 2.0)).abs() < 1e-4);
            assert!(ahead.dot(left).abs() < 1e-5);
            assert!((yaw_of(ahead) - wrapped(yaw)).abs() < 1e-4);
        }
    }

    #[test]
    fn a_sidestep_carries_what_the_bake_took_out() {
        let mut step = once(1.0);
        assert!((carried(&step) - SIDESTEP).abs() < 1e-6, "unmeasured");
        step.speed = 0.8;
        assert!((carried(&step) - 0.8).abs() < 1e-6);
        step.ends = Vec2::new(0.3, 0.0);
        assert!((carried(&step) - 0.5).abs() < 1e-6, "less the hips' own");
    }

    #[test]
    fn only_one_stood_gives_way() {
        let baked = Baked::bare();
        let mut kit = Kit::of(&baked);
        let mut doing = Doing::new(true, false);
        assert!(
            !give_way(&mut doing, 0.0, &baked, &kit, true, 0.0, |_| true),
            "walking"
        );
        doing = Doing::new(false, false);
        assert!(
            !give_way(&mut doing, 0.0, &baked, &kit, true, 0.0, |_| true),
            "no step baked"
        );
        kit.sidesteps = [Some(once(1.2)), Some(once(1.2))];
        assert!(give_way(&mut doing, 0.0, &baked, &kit, true, 0.0, |_| true));
        let Act::Step { left, by } = doing.act else {
            panic!("{:?}", doing.act);
        };
        assert!((left - 1.2).abs() < 1e-4);
        assert!(
            (by * left - Vec2::new(-SIDESTEP, 0.0)).length() < 1e-4,
            "to its left"
        );
        doing = Doing::new(false, false);
        assert!(give_way(&mut doing, 0.0, &baked, &kit, false, 0.0, |_| {
            true
        }));
        let Act::Step { by, .. } = doing.act else {
            panic!("{:?}", doing.act);
        };
        assert!(by.x > 0.0, "to its right");
    }

    #[test]
    fn no_one_steps_aside_off_the_ground() {
        let baked = Baked::bare();
        let mut kit = Kit::of(&baked);
        kit.sidesteps = [Some(once(1.2)), Some(once(1.2))];
        let mut doing = Doing::new(false, false);
        let room = |over: Vec2| over.x > 0.0;
        assert!(
            !give_way(&mut doing, 0.0, &baked, &kit, true, 0.0, room),
            "the street ends to its left"
        );
        assert!(matches!(doing.act, Act::Stand { .. }), "{:?}", doing.act);
        assert!(give_way(&mut doing, 0.0, &baked, &kit, false, 0.0, room));
    }

    #[test]
    fn a_stride_keeps_the_feet_to_the_ground() {
        assert!((paced_for(1.69, 1.69) - 1.0).abs() < 1e-6);
        assert!((paced_for(2.04, 1.69) - 0.828).abs() < 1e-3);
        assert_eq!(paced_for(0.0, 1.69), 1.2, "unmeasured, as it was");
        assert_eq!(paced_for(0.4, 5.0), 2.0);
    }
}
