//! The cage of the lift, which is one for all who are in the dungeon. Pages
//! show it, and take those who are in it from floor to floor.

use bevy_ecs::prelude::*;

use crate::dungeon::{APART, Kind, Mark, Place, SPAN};
use crate::zone::TICK_HZ;

/// The middle of its shaft on the first floor, as `middle` in src/lift.ts has
/// it for the dungeon all share, and how many floors it stops at.
pub const MIDDLE: [f32; 2] = [19.2, 105.6];
pub const FLOORS: i32 = 4;
/// Half its width, and how far from the shaft's north side the doors are clear.
const HALF: f32 = 2.4;
const SILL: f32 = 0.35;
/// The doorway from the shaft's middle, half its width, and how deep it is.
const DOOR: [f32; 2] = [-1.2, -2.5];
const JAMBS: [f32; 2] = [1.2, 0.45];
/// How near the lever that calls it one must be, metres.
const NEAR: f32 = 10.0;

const fn ticks(seconds: f32) -> u64 {
    (seconds * TICK_HZ as f32) as u64
}
/// How long it is in coming, its doors in shutting, a ride at least and at
/// most, and how long it stands open before it goes to who else called: at
/// least, and at most while someone is in it. Their page opens it to them.
const COMES: u64 = ticks(3.0);
const SHUTS: u64 = ticks(1.3);
const RIDES: [u64; 2] = [ticks(9.0), ticks(20.0)];
const STANDS: [u64; 2] = [ticks(4.0), ticks(30.0)];

/// How long after its lever was pulled it goes whoever is between its doors.
const HOLDS: u64 = ticks(10.0);
/// How often it may be sent elsewhere while someone waits for it.
const PASSES: u8 = 2;

const NAMED: &str = "cage";
const CALL: &str = ",lift call";
const LEVER: &str = ",lift to ";

/// What it does, in the order of `STEPS` in src/online/cage.ts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    Shut,
    Comes,
    Open,
    Shuts,
    /// Someone stands between its doors.
    Held,
    Goes,
}

#[derive(Resource, Clone, Debug, PartialEq, Eq)]
pub struct Cage {
    step: Step,
    floor: i32,
    to: i32,
    since: u64,
    calls: Vec<i32>,
    pulled: u64,
    passed: u8,
    changed: bool,
}

impl Default for Cage {
    fn default() -> Self {
        Self {
            step: Step::Shut,
            floor: FLOORS - 1,
            to: FLOORS - 1,
            since: 0,
            calls: Vec::new(),
            pulled: 0,
            passed: 0,
            changed: false,
        }
    }
}

/// Which floor one at `foot` is on, and where that is from the shaft's middle.
fn from(foot: [f32; 3]) -> (i32, [f32; 2]) {
    let level = SPAN * APART;
    let floor = ((foot[0] - MIDDLE[0]) / level).round();
    (
        floor as i32,
        [foot[0] - MIDDLE[0] - floor * level, foot[2] - MIDDLE[1]],
    )
}

fn aboard([x, z]: [f32; 2]) -> bool {
    x.abs() < HALF && z < HALF && z > SILL - HALF
}

fn between([x, z]: [f32; 2]) -> bool {
    (x - DOOR[0]).abs() < JAMBS[0] && (z - DOOR[1]).abs() < JAMBS[1]
}

/// Where one at `foot` is for whoever is on the floor of `eye`, as `beside` in
/// src/online/cage.ts: those in the cage ride along, whichever floor each
/// page has them on.
pub fn beside(foot: [f32; 3], eye: [f32; 3]) -> [f32; 3] {
    let (floor, at) = from(foot);
    if !(0..FLOORS).contains(&floor) || !aboard(at) {
        return foot;
    }
    let floors = (from(eye).0 - floor) as f32;
    [foot[0] + floors * SPAN * APART, foot[1], foot[2]]
}

/// Whether a mark is of the cage or its levers, which are kept here.
pub fn is(mark: &Mark) -> bool {
    mark.id == NAMED || mark.id.ends_with(CALL) || mark.id.contains(LEVER)
}

impl Cage {
    fn begin(&mut self, step: Step, tick: u64) {
        (self.step, self.since, self.changed) = (step, tick, true);
    }

    fn come(&mut self, to: i32, tick: u64) {
        self.to = to;
        self.passed = 0;
        self.calls.retain(|&c| c != to);
        self.begin(Step::Comes, tick);
    }

    fn shut(&mut self, within: impl Fn(i32) -> bool, tick: u64) {
        let goes = within(self.floor);
        self.begin(if goes { Step::Goes } else { Step::Open }, tick);
    }

    /// Someone at `foot` pulls one of its levers.
    pub fn pull(&mut self, foot: [f32; 3], id: &str, tick: u64) {
        let (floor, at) = from(foot);
        if !(0..FLOORS).contains(&floor) || at[0].hypot(at[1]) > NEAR {
            return;
        }
        if id.ends_with(CALL) {
            let here = self.floor == floor && matches!(self.step, Step::Open | Step::Held);
            let coming = self.to == floor && matches!(self.step, Step::Comes | Step::Goes);
            if here || coming || self.calls.contains(&floor) {
                return;
            }
            self.calls.push(floor);
            return;
        }
        let to = id.split(LEVER).nth(1).and_then(|n| n.parse().ok());
        let Some(to) = to.filter(|t| (0..FLOORS).contains(t) && *t != floor) else {
            return;
        };
        let waited = self.calls.iter().any(|&c| c != to);
        if waited && self.passed >= PASSES {
            return;
        }
        if self.step == Step::Open && self.floor == floor && aboard(at) {
            self.passed += u8::from(waited);
            self.calls.retain(|&c| c != to);
            self.to = to;
            self.pulled = tick;
            self.begin(Step::Shuts, tick);
        }
    }

    /// One tick, with everyone who is in the dungeon.
    pub fn run(&mut self, tick: u64, feet: &[[f32; 3]]) {
        let all: Vec<_> = feet.iter().map(|&foot| from(foot)).collect();
        let within = |floor| all.iter().any(|&(f, at)| f == floor && aboard(at));
        let stuck = all.iter().any(|&(f, at)| f == self.floor && between(at));
        let gone = tick.saturating_sub(self.since);
        match self.step {
            Step::Shut => {
                if let Some(&next) = self.calls.first() {
                    self.come(next, tick);
                }
            }
            Step::Comes if gone >= COMES => {
                self.floor = self.to;
                self.begin(Step::Open, tick);
            }
            Step::Open
                if gone >= STANDS[1] || gone >= STANDS[0] && !stuck && !within(self.floor) =>
            {
                if let Some(&next) = self.calls.first() {
                    self.come(next, tick);
                }
            }
            Step::Shuts | Step::Held if tick >= self.pulled + HOLDS => self.shut(within, tick),
            Step::Shuts if stuck => self.begin(Step::Held, tick),
            Step::Held if !stuck => self.begin(Step::Shuts, tick),
            Step::Shuts if gone >= SHUTS => self.shut(within, tick),
            Step::Goes => {
                let left = within(self.floor) && gone < RIDES[1];
                if gone >= RIDES[0] && !left {
                    self.floor = self.to;
                    self.begin(Step::Open, tick);
                }
            }
            _ => {}
        }
    }

    pub fn told(&self) -> Mark {
        Mark {
            id: NAMED.into(),
            kind: Kind::Worked,
            value: 1 + self.step as i32 + 8 * self.floor + 64 * self.to,
            at: None,
        }
    }

    /// How it is, if that has changed since last asked.
    pub fn news(&mut self) -> Option<Mark> {
        std::mem::take(&mut self.changed).then(|| self.told())
    }
}

pub(crate) fn step(world: &mut World, tick: u64) {
    let mut all = world.query::<&Place>();
    let feet: Vec<_> = all.iter(world).map(|p| p.foot).collect();
    world.resource_mut::<Cage>().run(tick, &feet);
}

#[cfg(test)]
mod tests {
    use super::*;

    const LEVEL: f32 = SPAN * APART;
    const IN: [f32; 2] = [0.5, 0.5];
    const LANDING: [f32; 2] = [-1.2, -5.0];

    fn at(floor: i32, [x, z]: [f32; 2]) -> [f32; 3] {
        [MIDDLE[0] + floor as f32 * LEVEL + x, 0.0, MIDDLE[1] + z]
    }

    fn run(cage: &mut Cage, tick: &mut u64, seconds: f32, feet: &[[f32; 3]]) {
        for _ in 0..ticks(seconds) {
            *tick += 1;
            cage.run(*tick, feet);
        }
    }

    #[test]
    fn who_is_in_it_is_beside_whoever_is_by_it_on_any_floor() {
        let seen = beside(at(3, IN), at(1, LANDING));
        assert!((seen[0] - at(1, IN)[0]).abs() < 0.01 && seen[2] == at(1, IN)[2]);
        for foot in [at(3, LANDING), at(FLOORS, IN)] {
            assert_eq!(beside(foot, at(1, IN)), foot);
        }
    }

    #[test]
    fn it_comes_when_called_and_takes_all_who_are_in_it() {
        let (mut cage, mut tick) = (Cage::default(), 0);
        cage.pull(at(0, LANDING), "0,1,lift call", tick);
        run(&mut cage, &mut tick, 1.0, &[at(0, LANDING)]);
        assert_eq!((cage.step, cage.to), (Step::Comes, 0));
        run(&mut cage, &mut tick, 3.0, &[at(0, LANDING)]);
        assert_eq!((cage.step, cage.floor), (Step::Open, 0));
        cage.pull(at(0, LANDING), "0,1,lift to 2", tick);
        assert_eq!(cage.step, Step::Open);
        cage.pull(at(0, IN), "0,1,lift to 2", tick);
        run(&mut cage, &mut tick, 1.0, &[at(0, IN), at(0, DOOR)]);
        assert_eq!(cage.step, Step::Held);
        run(&mut cage, &mut tick, 1.5, &[at(0, IN), at(0, [1.0, 1.0])]);
        assert_eq!(cage.step, Step::Goes);
        run(&mut cage, &mut tick, 9.5, &[at(2, IN), at(0, IN)]);
        assert_eq!(cage.step, Step::Goes);
        run(&mut cage, &mut tick, 0.2, &[at(2, IN), at(2, IN)]);
        assert_eq!((cage.step, cage.floor), (Step::Open, 2));
    }

    #[test]
    fn it_goes_to_who_else_called_once_nobody_is_in_it() {
        let (mut cage, mut tick) = (Cage::default(), 0);
        cage.pull(at(0, LANDING), "0,1,lift call", tick);
        run(&mut cage, &mut tick, 3.5, &[]);
        cage.pull(at(3, LANDING), "0,1,lift call", tick);
        run(&mut cage, &mut tick, 10.0, &[at(0, IN)]);
        assert_eq!((cage.step, cage.floor), (Step::Open, 0));
        run(&mut cage, &mut tick, 3.5, &[at(0, LANDING)]);
        assert_eq!((cage.step, cage.floor), (Step::Open, 3));
        cage.pull(at(1, LANDING), "0,1,lift call", tick);
        run(&mut cage, &mut tick, 34.0, &[at(3, IN)]);
        assert_eq!((cage.step, cage.floor), (Step::Open, 1));
    }

    #[test]
    fn nobody_waits_for_ever_for_one_who_is_stuck_in_it() {
        let (mut cage, mut tick) = (Cage::default(), 0);
        cage.pull(at(3, LANDING), "0,1,lift call", tick);
        run(&mut cage, &mut tick, 3.5, &[]);
        cage.pull(at(3, IN), "0,1,lift to 0", tick);
        run(&mut cage, &mut tick, 25.0, &[at(3, IN)]);
        assert_eq!((cage.step, cage.floor), (Step::Open, 0));
    }

    #[test]
    fn nobody_keeps_it_by_standing_between_its_doors_or_by_riding_on_and_on() {
        let (mut cage, mut tick) = (Cage::default(), 0);
        cage.pull(at(0, LANDING), "0,1,lift call", tick);
        run(&mut cage, &mut tick, 3.5, &[]);
        cage.pull(at(0, IN), "0,1,lift to 1", tick);
        run(&mut cage, &mut tick, 9.5, &[at(0, IN), at(0, DOOR)]);
        assert_eq!(cage.step, Step::Held);
        run(&mut cage, &mut tick, 1.0, &[at(0, IN), at(0, DOOR)]);
        assert_eq!(cage.step, Step::Goes);

        cage.pull(at(3, LANDING), "0,1,lift call", tick);
        run(&mut cage, &mut tick, 10.0, &[at(1, IN)]);
        for (from, to) in [(1, 0), (0, 1)] {
            cage.pull(at(from, IN), &format!("0,1,lift to {to}"), tick);
            run(&mut cage, &mut tick, 1.5, &[at(from, IN)]);
            run(&mut cage, &mut tick, 9.5, &[at(to, IN)]);
            assert_eq!((cage.step, cage.floor), (Step::Open, to));
        }
        cage.pull(at(1, IN), "0,1,lift to 0", tick);
        assert_eq!(cage.step, Step::Open);
        run(&mut cage, &mut tick, 34.0, &[at(1, IN)]);
        assert_eq!((cage.step, cage.floor), (Step::Open, 3));
    }

    #[test]
    fn levers_are_out_of_reach_from_afar_and_its_doors_open_again_when_all_leave() {
        let (mut cage, mut tick) = (Cage::default(), 0);
        cage.pull(at(0, [0.0, 40.0]), "0,1,lift call", tick);
        run(&mut cage, &mut tick, 4.0, &[]);
        assert_eq!(cage, Cage::default());
        cage.pull(at(1, LANDING), "0,1,lift call", tick);
        run(&mut cage, &mut tick, 3.5, &[]);
        cage.pull(at(1, IN), "0,1,lift to 0", tick);
        run(&mut cage, &mut tick, 2.0, &[at(1, LANDING)]);
        assert_eq!((cage.step, cage.floor), (Step::Open, 1));
    }
}
