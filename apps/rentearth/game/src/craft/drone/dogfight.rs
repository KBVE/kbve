//! How a rogue drone fights, worked out from what it sees and nothing else,
//! so the same fight comes out the same. It flanks with the others at seats
//! round its quarry, and one whose turn it is ([`next_in`]) charges its eye
//! where it can be seen to ([`Act::Wind`]), makes a strafing run past,
//! breaks off to the other side and flanks again. Struck, it jinks away.

use bevy::prelude::*;

/// Metres a second it flies at most, and about its place in the ring.
pub const TOP: f32 = 64.0;
const CRUISE: f32 = 16.0;
/// Of those, in its run and breaking off, over the quarry's own way.
const RUN: f32 = 46.0;
/// Metres a second squared it can change its way by.
const ACCEL: f32 = 70.0;
/// Where it flanks: metres off the quarry, and over it.
const STAND: f32 = 55.0;
const OVER: f32 = 9.0;
/// Radians round from the quarry's nose each seat stands: both quarters,
/// then both bows, then astern.
const SEATS: [f32; 5] = [2.3, -2.3, 1.1, -1.1, std::f32::consts::PI];
/// Seconds it flanks before its turn can come, its first time longer.
pub const LULL: f32 = 3.5;
pub const WARY: f32 = -1.6;
/// Seconds its eye charges, a run, a break and a jink last at most; a jink
/// when it is badly hurt.
pub const WIND: f32 = 1.0;
const STRAFE: f32 = 3.5;
const BREAK: f32 = 2.2;
const JINK: f32 = 1.1;
const FLEE: f32 = 2.8;
/// Seconds until another jink, and between a jink's turns.
const WINDED: f32 = 4.0;
const WEAVE: f32 = 0.4;
/// Of its health, under which it is badly hurt.
pub const HURT: f32 = 0.35;
/// How far off it may begin a run, how near it passes the quarry's side,
/// and how far past its middle it breaks off.
const BEGINS: f32 = 95.0;
const PASSES: f32 = 7.0;
const BREAKS: f32 = 13.0;
/// A run's shots, seconds between them, and how far off it fires.
pub const SHOTS: u32 = 3;
const SHOT_EVERY: f32 = 0.14;
const FIRES: f32 = 85.0;
/// How far astray its shots go, of how far they go.
const ASTRAY: f32 = 0.05;
/// Metres it keeps over the ground.
const CLEAR: f32 = 5.0;
/// How many make their runs at once.
pub const AT_ONCE: usize = 2;
/// Of how far its quarry is, how much nearer another must be to be turned to.
const NEARER: f32 = 0.6;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Act {
    /// Holding its place in the ring.
    Station,
    /// Off its quarry's flank, waiting its turn.
    Flank,
    /// Its eye charging: the tell.
    Wind,
    Strafe,
    Break,
    /// Jinking out of the line of fire.
    Jink,
}

/// What it goes for: where, how it goes, the way it points and how big it
/// is, in metres from its middle.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Quarry {
    pub at: Vec3,
    pub velocity: Vec3,
    pub ahead: Vec3,
    pub radius: f32,
}

/// What it sees: its quarry, its place in the ring, the ground under it,
/// whether its turn has come, and the push the others near it give.
#[derive(Clone, Copy, Debug)]
pub struct Sees {
    pub quarry: Option<Quarry>,
    pub home: Vec3,
    pub floor: f32,
    pub turn: bool,
    pub crowd: Vec3,
}

#[derive(Clone, Debug)]
pub struct Mind {
    pub at: Vec3,
    pub velocity: Vec3,
    pub act: Act,
    /// Seconds left of the act, or flanking, waited.
    pub clock: f32,
    seat: usize,
    /// The side it passes on: starboard one, port minus one.
    side: f32,
    shots: u32,
    cool: f32,
    winded: f32,
    /// Shots fired in all, which their straying is worked out from.
    fired: u32,
}

impl Mind {
    pub fn new(at: Vec3, seat: usize) -> Self {
        Self {
            at,
            velocity: Vec3::ZERO,
            act: Act::Station,
            clock: 0.0,
            seat,
            side: if seat.is_multiple_of(2) { 1.0 } else { -1.0 },
            shots: 0,
            cool: 0.0,
            winded: 0.0,
            fired: 0,
        }
    }

    fn begin(&mut self, act: Act, clock: f32) {
        self.act = act;
        self.clock = clock;
    }

    /// Struck, with `share` of its health left: it jinks if it has one in it.
    pub fn struck(&mut self, share: f32) {
        if self.act == Act::Station || self.winded > 0.0 {
            return;
        }
        self.winded = WINDED;
        self.side = -self.side;
        self.begin(Act::Jink, if share < HURT { FLEE } else { JINK });
    }

    /// How far its eye is charged, nought to one.
    pub fn charged(&self) -> f32 {
        match self.act {
            Act::Wind => (1.0 - self.clock / WIND).clamp(0.0, 1.0),
            Act::Strafe => self.shots as f32 / SHOTS as f32,
            _ => 0.0,
        }
    }

    /// Flies `dt` seconds; where it shoots at, if it does.
    pub fn think(&mut self, sees: &Sees, bolt: f32, dt: f32) -> Option<Vec3> {
        self.winded -= dt;
        self.cool -= dt;
        let Some(quarry) = sees.quarry else {
            self.begin(Act::Station, 0.0);
            let wants = ((sees.home - self.at) * 1.2).clamp_length_max(CRUISE);
            self.fly(wants, sees, dt);
            return None;
        };
        self.turn_to(&quarry, sees.turn, dt);
        let wants = self.wants(&quarry);
        self.fly(wants, sees, dt);
        self.shoot(&quarry, bolt)
    }

    fn turn_to(&mut self, quarry: &Quarry, turn: bool, dt: f32) {
        let off = quarry.at - self.at;
        match self.act {
            Act::Station => self.begin(Act::Flank, WARY),
            Act::Flank => {
                self.clock += dt;
                if turn && off.length() < BEGINS {
                    self.begin(Act::Wind, WIND);
                }
                return;
            }
            _ => self.clock -= dt,
        }
        let out = self.clock <= 0.0;
        match self.act {
            Act::Wind if out => {
                self.begin(Act::Strafe, STRAFE);
                self.shots = SHOTS;
                self.cool = 0.0;
            }
            Act::Strafe if out || off.length() < quarry.radius + BREAKS => {
                self.side = -self.side;
                self.begin(Act::Break, BREAK);
            }
            Act::Break | Act::Jink if out => self.begin(Act::Flank, 0.0),
            _ => {}
        }
    }

    /// How it would go if it could at once.
    fn wants(&self, quarry: &Quarry) -> Vec3 {
        let off = quarry.at - self.at;
        let toward = off.normalize_or(Vec3::NEG_Z);
        let across = toward.cross(Vec3::Y).normalize_or(Vec3::X);
        let with = quarry.velocity;
        match self.act {
            Act::Station => Vec3::ZERO,
            Act::Flank => {
                let turn = Quat::from_rotation_y(SEATS[self.seat % SEATS.len()]);
                let over = OVER + (self.seat % 3) as f32 * 4.0;
                let seat =
                    quarry.at + turn * quarry.ahead * (STAND + quarry.radius) + Vec3::Y * over;
                with + ((seat - self.at) * 1.4).clamp_length_max(RUN)
            }
            Act::Wind => with + Vec3::Y * 2.0,
            Act::Strafe => {
                let past =
                    quarry.at + across * self.side * (quarry.radius + PASSES) + Vec3::Y * 2.0;
                with + (past - self.at).normalize_or(toward) * RUN
            }
            Act::Break => {
                let away = across * self.side * 0.9 - toward * 0.7 + Vec3::Y * 0.7;
                with * 0.8 + away.normalize() * RUN
            }
            Act::Jink => {
                let flip = match (self.clock / WEAVE) as i32 % 2 {
                    0 => self.side,
                    _ => -self.side,
                };
                let away = across * flip + Vec3::Y * 0.35 - toward * 0.5;
                with * 0.8 + away.normalize() * RUN
            }
        }
    }

    fn fly(&mut self, wants: Vec3, sees: &Sees, dt: f32) {
        let mut wants = wants.clamp_length_max(TOP) + sees.crowd;
        let low = sees.floor + CLEAR;
        if self.at.y + self.velocity.y.min(0.0) * 0.6 < low {
            wants.y = wants.y.max(12.0);
        }
        self.velocity += (wants - self.velocity).clamp_length_max(ACCEL * dt);
        self.at += self.velocity * dt;
        if self.at.y < sees.floor + 1.0 {
            self.at.y = sees.floor + 1.0;
            self.velocity.y = self.velocity.y.max(0.0);
        }
    }

    fn shoot(&mut self, quarry: &Quarry, bolt: f32) -> Option<Vec3> {
        let far = self.at.distance(quarry.at);
        let fires = self.act == Act::Strafe && self.shots > 0 && self.cool <= 0.0 && far <= FIRES;
        if !fires {
            return None;
        }
        self.shots -= 1;
        self.cool = SHOT_EVERY;
        self.fired += 1;
        let seed = self.seat as u32 + 1;
        let stray = Vec3::new(
            super::mix(seed, self.fired * 3) - 0.5,
            super::mix(seed, self.fired * 3 + 1) - 0.5,
            super::mix(seed, self.fired * 3 + 2) - 0.5,
        );
        let aim = lead(self.at, quarry.at, quarry.velocity, bolt).unwrap_or(quarry.at);
        Some(aim + stray * 2.0 * ASTRAY * far)
    }
}

/// Whose turn it is to make a run: the one that has waited longest of those
/// waiting (`who`, its act and its clock), if fewer than [`AT_ONCE`] are at
/// it; the lower of two that have waited alike.
pub fn next_in<K: Ord + Copy>(minds: impl Iterator<Item = (K, Act, f32)>) -> Option<K> {
    let mut busy = 0;
    let mut best: Option<(K, f32)> = None;
    for (who, act, waited) in minds {
        match act {
            Act::Wind | Act::Strafe => busy += 1,
            Act::Flank if waited >= LULL => {
                let sooner = best.is_none_or(|(had, longest)| {
                    waited > longest || (waited == longest && who < had)
                });
                if sooner {
                    best = Some((who, waited));
                }
            }
            _ => {}
        }
    }
    best.filter(|_| busy < AT_ONCE).map(|(who, _)| who)
}

/// Which of `seen` (who, and where) it goes for: the one it has while that
/// is within `leash` of `home`, unless another is a good deal nearer it;
/// else the nearest within `senses` of it.
pub fn choose<K: Ord + Copy>(
    at: Vec3,
    home: Vec3,
    had: Option<K>,
    seen: impl Iterator<Item = (K, Vec3)>,
    (senses, leash): (f32, f32),
) -> Option<K> {
    let mut best: Option<(K, f32)> = None;
    let mut kept: Option<(K, f32)> = None;
    for (who, place) in seen {
        let far = at.distance(place);
        if place.distance(home) > leash {
            continue;
        }
        if had == Some(who) {
            kept = Some((who, far));
        }
        let nearer = best.is_none_or(|(had, least)| far < least || (far == least && who < had));
        if far <= senses && nearer {
            best = Some((who, far));
        }
    }
    match (kept, best) {
        (Some((had, far)), Some((other, near))) if near >= far * NEARER || had == other => {
            Some(had)
        }
        (Some((had, _)), None) => Some(had),
        (_, best) => best.map(|(who, _)| who),
    }
}

/// Where a shot going `speed` from `from` meets what is at `at` and going
/// at `velocity`; none if it never would.
pub fn lead(from: Vec3, at: Vec3, velocity: Vec3, speed: f32) -> Option<Vec3> {
    let off = at - from;
    let a = velocity.length_squared() - speed * speed;
    let b = off.dot(velocity);
    let c = off.length_squared();
    let t = if a.abs() < 1e-3 {
        (b < 0.0).then_some(-c / (2.0 * b))?
    } else {
        let under = b * b - a * c;
        (under >= 0.0).then_some(())?;
        let root = under.sqrt();
        let (one, two) = ((-b - root) / a, (-b + root) / a);
        match (one > 0.0, two > 0.0) {
            (true, true) => one.min(two),
            (true, false) => one,
            (false, true) => two,
            (false, false) => return None,
        }
    };
    Some(at + velocity * t)
}

#[cfg(test)]
mod tests {
    use super::*;

    const DT: f32 = 1.0 / 60.0;
    const BOLT: f32 = 130.0;

    fn quarry(at: Vec3, velocity: Vec3) -> Quarry {
        Quarry {
            at,
            velocity,
            ahead: velocity.with_y(0.0).normalize_or(Vec3::NEG_Z),
            radius: 5.0,
        }
    }

    fn sees(quarry: Option<Quarry>, turn: bool) -> Sees {
        Sees {
            quarry,
            home: Vec3::new(0.0, 14.0, 0.0),
            floor: 0.0,
            turn,
            crowd: Vec3::ZERO,
        }
    }

    fn ring() -> Vec<Mind> {
        (0..5)
            .map(|n| {
                let a = n as f32 / 5.0 * std::f32::consts::TAU;
                Mind::new(Vec3::new(a.cos() * 30.0, 14.0, a.sin() * 30.0), n)
            })
            .collect()
    }

    /// The ring fighting `seconds` against what `flies` gives, frame by
    /// frame; how many shots went, and the acts each went through.
    fn fought(seconds: f32, flies: impl Fn(f32) -> Quarry) -> (Vec<Mind>, u32, Vec<Vec<Act>>) {
        let mut minds = ring();
        let mut acts: Vec<Vec<Act>> = vec![Vec::new(); minds.len()];
        let mut shots = 0;
        for step in 0..(seconds / DT) as usize {
            let quarry = flies(step as f32 * DT);
            let next = next_in(minds.iter().enumerate().map(|(n, m)| (n, m.act, m.clock)));
            for (n, mind) in minds.iter_mut().enumerate() {
                let shot = mind.think(&sees(Some(quarry), next == Some(n)), BOLT, DT);
                shots += u32::from(shot.is_some());
                if acts[n].last() != Some(&mind.act) {
                    acts[n].push(mind.act);
                }
            }
            let busy = minds
                .iter()
                .filter(|m| matches!(m.act, Act::Wind | Act::Strafe))
                .count();
            assert!(busy <= AT_ONCE, "{busy} at once");
        }
        (minds, shots, acts)
    }

    #[test]
    fn every_drone_warns_runs_breaks_off_and_comes_round_again() {
        let (_, shots, acts) = fought(30.0, |t| {
            quarry(Vec3::new(0.0, 30.0, t * -20.0), Vec3::Z * -20.0)
        });
        for acts in &acts {
            let round = [Act::Flank, Act::Wind, Act::Strafe, Act::Break, Act::Flank];
            assert!(acts.windows(5).any(|five| five == round), "{acts:?}");
            for pair in acts.windows(2) {
                assert!(
                    pair[1] != Act::Strafe || pair[0] == Act::Wind,
                    "a run with no warning: {acts:?}"
                );
            }
        }
        assert!(shots > 20, "{shots}");
    }

    #[test]
    fn the_same_fight_comes_out_the_same() {
        let fight = || {
            fought(20.0, |t| {
                quarry(Vec3::new(t * 15.0, 25.0, 0.0), Vec3::X * 15.0)
            })
        };
        let (a, ..) = fight();
        let (b, ..) = fight();
        for (a, b) in a.iter().zip(&b) {
            assert_eq!((a.at, a.velocity, a.act), (b.at, b.velocity, b.act));
        }
    }

    #[test]
    fn flanking_they_stand_on_both_sides_and_astern() {
        let mut minds = ring();
        let quarry = quarry(Vec3::new(0.0, 40.0, 0.0), Vec3::ZERO);
        for _ in 0..600 {
            for mind in &mut minds {
                mind.think(&sees(Some(quarry), false), BOLT, DT);
            }
        }
        assert!(minds.iter().any(|m| m.at.x > 20.0));
        assert!(minds.iter().any(|m| m.at.x < -20.0));
        assert!(minds.iter().any(|m| m.at.z > 40.0));
        for (n, one) in minds.iter().enumerate() {
            for other in &minds[n + 1..] {
                assert!(one.at.distance(other.at) > 15.0);
            }
        }
    }

    #[test]
    fn struck_it_jinks_off_the_line_and_not_twice_running() {
        let quarry = quarry(Vec3::new(0.0, 30.0, 60.0), Vec3::ZERO);
        let mut mind = Mind::new(Vec3::new(0.0, 30.0, 0.0), 0);
        mind.think(&sees(Some(quarry), false), BOLT, DT);
        mind.struck(0.8);
        assert_eq!(mind.act, Act::Jink);
        let mut off: f32 = 0.0;
        for _ in 0..(JINK / DT) as usize {
            mind.think(&sees(Some(quarry), false), BOLT, DT);
            off = off.max(mind.at.x.abs());
        }
        assert!(off > 2.0, "{off}");
        for _ in 0..10 {
            mind.think(&sees(Some(quarry), false), BOLT, DT);
        }
        assert_eq!(mind.act, Act::Flank);
        mind.struck(0.8);
        assert_eq!(mind.act, Act::Flank);
    }

    #[test]
    fn badly_hurt_it_gets_further_away() {
        let ran = |share: f32| {
            let quarry = quarry(Vec3::new(0.0, 60.0, 50.0), Vec3::ZERO);
            let mut mind = Mind::new(Vec3::new(0.0, 60.0, 0.0), 0);
            mind.think(&sees(Some(quarry), false), BOLT, DT);
            mind.struck(share);
            let mut most: f32 = 0.0;
            while mind.act == Act::Jink {
                mind.think(&sees(Some(quarry), false), BOLT, DT);
                most = most.max(mind.at.distance(quarry.at));
            }
            most
        };
        assert!(ran(0.2) > ran(0.8) + 20.0);
    }

    #[test]
    fn it_never_flies_into_the_ground() {
        let mut minds = ring();
        for step in 0..1800 {
            let quarry = quarry(Vec3::new(0.0, 2.0, step as f32 * 0.2), Vec3::Z * 12.0);
            for mind in &mut minds {
                mind.think(&sees(Some(quarry), step % 200 == 0), BOLT, DT);
                assert!(mind.at.y >= 1.0);
            }
        }
    }

    #[test]
    fn its_quarry_gone_it_goes_home() {
        let mut mind = Mind::new(Vec3::new(90.0, 40.0, 0.0), 0);
        for _ in 0..900 {
            mind.think(&sees(None, false), BOLT, DT);
        }
        assert_eq!(mind.act, Act::Station);
        assert!(mind.at.distance(Vec3::new(0.0, 14.0, 0.0)) < 1.0);
    }

    #[test]
    fn turns_go_to_the_longest_waiting_and_two_at_once() {
        let flank = |who, waited| (who, Act::Flank, waited);
        assert_eq!(next_in([flank(1, 4.0), flank(2, 5.0)].into_iter()), Some(2));
        assert_eq!(next_in([flank(2, 5.0), flank(1, 5.0)].into_iter()), Some(1));
        assert_eq!(next_in([flank(1, LULL - 0.1)].into_iter()), None);
        let busy = [(1, Act::Wind, 0.5), (2, Act::Strafe, 1.0), flank(3, 9.0)];
        assert_eq!(next_in(busy.into_iter()), None);
    }

    #[test]
    fn it_keeps_the_quarry_it_has_until_it_is_off_or_another_is_much_nearer() {
        let ranges = (60.0, 200.0);
        let pick = |had, seen: &[(u32, Vec3)]| {
            choose(Vec3::ZERO, Vec3::ZERO, had, seen.iter().copied(), ranges)
        };
        let x = |far: f32| Vec3::X * far;
        assert_eq!(pick(None, &[(1, x(80.0))]), None);
        assert_eq!(pick(None, &[(1, x(50.0)), (2, x(40.0))]), Some(2));
        assert_eq!(pick(Some(1), &[(1, x(50.0)), (2, x(40.0))]), Some(1));
        assert_eq!(pick(Some(1), &[(1, x(50.0)), (2, x(10.0))]), Some(2));
        assert_eq!(pick(Some(1), &[(1, x(150.0))]), Some(1));
        assert_eq!(pick(Some(1), &[(1, x(250.0))]), None);
    }

    #[test]
    fn a_lead_is_where_shot_and_quarry_meet() {
        let (from, at, velocity) = (
            Vec3::ZERO,
            Vec3::new(40.0, 10.0, -70.0),
            Vec3::new(30.0, 0.0, 12.0),
        );
        let meets = lead(from, at, velocity, BOLT).unwrap();
        let t = from.distance(meets) / BOLT;
        assert!(meets.distance(at + velocity * t) < 0.01);
        assert_eq!(lead(from, at, at.normalize() * 200.0, BOLT), None);
    }
}
