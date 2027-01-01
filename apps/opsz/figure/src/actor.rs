//! Someone in motion: which clips they are in, and how much of each.

use std::f32::consts::{PI, TAU};
use std::ops::{Add, Mul, Sub};

use glam::{Quat, Vec2, Vec3};

use crate::clips::Clip;
use crate::draw::{Camera, Cell, Piece, SWORD, Trunk};
use crate::head::Head;
use crate::looks::{Build, Look, Stance, View, Wear, arrange};
use crate::rig::{Bone, Pose};

/// Further than this in a moment is being put somewhere, and not a step.
const PUT: f32 = 1.5;
/// How quickly each comes to where it is going, as the stiffness of a spring that does not swing.
const PACE: f32 = 22.0;
const GOING: f32 = 16.0;
const TURNING: f32 = 15.0;
/// The head goes first, as far as a neck lets it.
const GAZING: f32 = 24.0;
const NECK: f32 = 1.25;
const LEANING: f32 = 14.0;
/// For a blade, which the clips have at very different angles.
const SWINGING: f32 = 30.0;
/// Radians of lean to a metre per second squared, and the most of it.
const LEAN: f32 = 0.014;
const LEAN_MOST: f32 = 0.16;
/// Seconds to come into a blow, and to go out of it.
const BLOW_IN: f32 = 0.1;
const BLOW_OUT: f32 = 0.34;
/// Seconds a blow is held at its end, for it to be over before they go out of it.
const HELD: f32 = 0.2;
/// How much of a blow's lunge the legs make. All of it is too deep to read from before or behind.
const LUNGE: f32 = 0.45;

/// Something on its way to where it is to be, that neither starts nor stops at once.
#[derive(Clone, Copy, Default)]
struct Spring<T> {
    at: T,
    speed: T,
}

impl<T> Spring<T>
where
    T: Copy + Add<Output = T> + Sub<Output = T> + Mul<f32, Output = T>,
{
    fn go(&mut self, to: T, stiff: f32, dt: f32) -> T {
        let off = self.at - to;
        let pull = self.speed + off * stiff;
        let left = (-stiff * dt).exp();
        self.at = to + (off + pull * dt) * left;
        self.speed = (self.speed - pull * (stiff * dt)) * left;
        self.at
    }
}

/// A cut: seconds to draw the blade back, and then to bring it through.
const DRAWN: f32 = 0.1;
const CUT: f32 = 0.15;
/// Where the arm and the blade are at either end of one, in radians round the plane of the cut: 0 is
/// straight ahead, and up is over the right shoulder. The blade goes much the further.
const HIGH: [f32; 2] = [1.45, 2.4];
const LOW: [f32; 2] = [-0.7, -1.75];
/// How far the body turns with a cut and bows into it, in radians, at its high end and its low one.
const TWIST: [f32; 2] = [-0.4, 0.45];
const BOW: [f32; 2] = [-0.1, 0.26];
/// Where the other hand is for balance at either end, from its shoulder and in lengths of the arm.
const OTHER: [Vec3; 2] = [Vec3::new(0.25, -0.4, 0.62), Vec3::new(0.5, -0.62, -0.25)];
/// Places a blade is seen at between one picture and the next, for its trail to be round.
const TRACES: usize = 4;
/// How long the air shows where a blade went.
const TRAIL: f32 = 0.085;

/// A blade as it is seen, for a moment after it was there.
#[derive(Clone, Copy, Debug)]
pub struct Trace {
    pub hilt: Vec2,
    pub tip: Vec2,
    /// Whether it is nearer than the body.
    pub near: bool,
    pub age: f32,
}

pub struct Actor {
    pub look: Look,
    pub wear: Wear,
    pub build: Build,
    was: Option<Vec2>,
    pace: Spring<Vec2>,
    speed: f32,
    /// From 0 as they stand to 1 as they go along.
    going: Spring<f32>,
    lean: Spring<Vec2>,
    yaw: Option<f32>,
    turn: Spring<f32>,
    gaze: Spring<f32>,
    /// How far loose hair has swung, in the art's pixels across the picture.
    sway: Spring<f32>,
    view: Option<View>,
    blade: Option<Spring<Vec3>>,
    phase: f32,
    idle: f32,
    blow: Option<f32>,
    /// Whether this blow goes back the way the last one came.
    back: bool,
    /// How much of the last blow was left, and where its arm and blade were, as this one began.
    left: f32,
    from: [f32; 2],
    /// How steep the cut is: 0 is level, and a quarter turn is straight down.
    steep: f32,
    /// How far they are turned from where they face, by a cut.
    twist: f32,
    trail: Vec<Trace>,
    fell: Option<f32>,
}

fn smooth(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// An angle as the shorter way round.
fn round(angle: f32) -> f32 {
    (angle + PI).rem_euclid(TAU) - PI
}

/// Whether a bone goes with the arms in a blow, rather than with the legs.
fn upper(bone: Bone) -> bool {
    use Bone::*;
    !matches!(
        bone,
        Pelvis | ThighL | CalfL | FootL | BallL | ThighR | CalfR | FootR | BallR
    )
}

impl Actor {
    /// `seed` keeps two who stand together from breathing together.
    pub fn new(look: Look, seed: u32) -> Self {
        Self {
            look,
            wear: Wear {
                blade: look == Look::Operative,
                ..Wear::ALL
            },
            build: Build::FEMALE,
            was: None,
            pace: Spring::default(),
            speed: 0.0,
            going: Spring::default(),
            lean: Spring::default(),
            yaw: None,
            turn: Spring::default(),
            gaze: Spring::default(),
            sway: Spring::default(),
            view: None,
            blade: None,
            phase: 0.0,
            idle: (seed % 97) as f32 * 0.37,
            blow: None,
            back: false,
            left: 0.0,
            from: HIGH,
            steep: 0.76,
            twist: 0.0,
            trail: Vec::new(),
            fell: None,
        }
    }

    /// The clip of a blow, where it is come in at, and how fast it goes.
    fn attack(&self) -> (Clip, f32, f32) {
        match self.look {
            Look::Operative => (Clip::Slash, 0.0, 1.1),
            Look::Zombie => (Clip::DeadScratch, 0.5, 1.4),
        }
    }

    pub fn strike(&mut self) {
        let again = self.look == Look::Operative && self.blow.is_some_and(|t| t > DRAWN + CUT);
        self.left = self.blow.map_or(0.0, |t| self.in_blow(t));
        self.from = match self.blow {
            Some(t) => self.swing(t),
            None => HIGH,
        };
        if !again && self.blow.is_none() {
            self.steep = Self::plainest(self.turn.at);
        }
        self.back = again && !self.back;
        self.blow = Some(0.0);
    }

    fn blow_time(&self) -> f32 {
        let (clip, from, rate) = self.attack();
        (clip.seconds() - from) / rate + HELD
    }

    /// How much of them is in a blow so long after it began.
    fn in_blow(&self, t: f32) -> f32 {
        let come = self.left + (1.0 - self.left) * smooth(t / BLOW_IN);
        come.min(smooth((self.blow_time() - t) / BLOW_OUT))
    }

    /// The steepness that shows the most of a cut from where it is seen. Any other may be edge on.
    fn plainest(yaw: f32) -> f32 {
        let back = Camera::new(yaw).back;
        let shown = |steep: f32| {
            let [ahead, side] = Self::plane(steep);
            ahead.cross(side).dot(back).abs()
        };
        [-0.2, 0.2, 0.45, 0.76, 1.1, 1.4]
            .into_iter()
            .max_by(|a, b| shown(*a).total_cmp(&shown(*b)))
            .unwrap_or(0.76)
    }

    /// Straight ahead in a cut, and over the right shoulder.
    fn plane(steep: f32) -> [Vec3; 2] {
        let side = Vec3::new(-steep.cos(), steep.sin(), 0.0);
        [Vec3::new(0.0, -0.12, 1.0).normalize(), side]
    }

    /// Where the arm and the blade are round the plane of a cut.
    fn swing(&self, t: f32) -> [f32; 2] {
        let (start, end) = if self.back { (LOW, HIGH) } else { (HIGH, LOW) };
        let through = (t - DRAWN) / CUT;
        std::array::from_fn(|i| {
            if through <= 0.0 {
                return self.from[i] + (start[i] - self.from[i]) * smooth(t / DRAWN);
            }
            // The arm goes first, and the blade is flung after it and past it.
            let late = if i == 0 { 0.0 } else { 0.12 };
            start[i] + (end[i] - start[i]) * smooth((through - late) / (1.0 - late))
        })
    }

    /// How far through a cut the arm is, from its high end to its low one.
    fn lowered(&self, t: f32) -> f32 {
        (HIGH[0] - self.swing(t)[0]) / (HIGH[0] - LOW[0])
    }

    /// Whether the blow is a cut, which is laid down here and not in a clip.
    fn cutting(&self) -> Option<f32> {
        self.blow
            .filter(|_| self.look == Look::Operative && self.wear.blade)
    }

    /// Seconds until the blow they are in lands, or 0 if it has or there is none.
    pub fn lands(&self) -> f32 {
        let Some(t) = self.blow else {
            return 0.0;
        };
        let at = |i: usize| i as f32 * 0.005;
        let many = (self.blow_time() / 0.005) as usize;
        let when = if self.look == Look::Operative {
            (0..many)
                .map(at)
                .find(|t| *t > DRAWN && (self.swing(*t)[1] > 0.0) == self.back)
        } else {
            // When either hand is furthest out before them.
            let (clip, from, rate) = self.attack();
            let out = |t: f32| {
                let pose = clip.at(((from + t * rate) / clip.seconds()).min(1.0));
                pose[Bone::HandL].z.max(pose[Bone::HandR].z) - pose[Bone::Pelvis].z
            };
            (0..many).map(at).max_by(|a, b| out(*a).total_cmp(&out(*b)))
        };
        (when.unwrap_or(0.0) - t).max(0.0)
    }

    /// The body of a cut from the hips up: it turns and bows with the blade, the sword arm serves
    /// the blade, and the other arm balances it.
    fn cut(&self, pose: &mut Pose, t: f32) {
        let [arm, blade] = self.swing(t);
        let low = self.lowered(t);
        let bow = Quat::from_rotation_x(BOW[0] + (BOW[1] - BOW[0]) * low);
        let hips = pose[Bone::Pelvis];
        for bone in Bone::ALL.into_iter().filter(|b| upper(*b)) {
            pose[bone] = hips + bow * (pose[bone] - hips);
        }

        // The cut keeps its plane while the body turns under it.
        let turned = Quat::from_rotation_y(-self.twist);
        let [ahead, side] = Self::plane(self.steep).map(|way| turned * way);
        let way = |round: f32| (ahead * round.cos() + side * round.sin()).normalize();
        let length = |pose: &Pose, [a, b, c]: [Bone; 3]| {
            pose[a].distance(pose[b]) + pose[b].distance(pose[c])
        };

        let right = [Bone::UpperarmR, Bone::LowerarmR, Bone::HandR];
        let long = length(pose, right);
        // Bent as it is drawn back, and nearly straight as it goes by.
        let reach = 0.62 + 0.3 * arm.cos().max(0.0);
        let sword = pose[Bone::Blade].distance(pose[Bone::HandR]);
        let hand = way(arm) * reach;
        bend(pose, right, hand, long, Vec3::new(-0.5, -0.85, 0.0));
        pose[Bone::Blade] = pose[Bone::HandR] + way(blade) * sword;

        let left = [Bone::UpperarmL, Bone::LowerarmL, Bone::HandL];
        let long = length(pose, left);
        let hand = OTHER[0].lerp(OTHER[1], low);
        bend(pose, left, hand, long, Vec3::new(0.6, -0.5, -0.6));
    }

    pub fn fall(&mut self) {
        self.fell.get_or_insert(0.0);
    }

    pub fn moving(&self) -> bool {
        self.speed > 0.4
            || self.blow.is_some()
            || self.fell.is_some_and(|t| t < Clip::Fall.seconds())
    }

    /// Brings them to `at` on the ground, turning toward `yaw`.
    pub fn step(&mut self, dt: f32, at: Vec2, yaw: f32) {
        if dt <= 0.0 {
            return;
        }
        let went = at - self.was.replace(at).unwrap_or(at);
        let went = if went.length() > PUT {
            Vec2::ZERO
        } else {
            went
        };
        self.speed = self.pace.go(went / dt, PACE, dt).length();
        let push = (self.pace.speed * LEAN).clamp_length_max(LEAN_MOST);
        self.lean.go(push, LEANING, dt);
        let first = self.stills().1;
        let usual = first.stride() / first.seconds();
        self.going.go(smooth(self.speed / (0.8 * usual)), GOING, dt);

        // Both are kept as turns from one way, so that there is no seam to go over.
        let gaze = yaw + self.glance();
        if self.view.is_none() {
            self.turn.at = yaw;
            self.gaze.at = gaze;
        }
        let mine = self.turn.at;
        self.turn.go(mine + round(yaw - mine), TURNING, dt);
        let seen = self.gaze.at;
        self.gaze.go(seen + round(gaze - seen), GAZING, dt);
        self.gaze.at = self.turn.at + round(self.gaze.at - self.turn.at).clamp(-NECK, NECK);
        // Hair is left behind by a turn and by going along, and swings back past where it hangs.
        let across = Camera::new(0.0).right;
        let drift = self.pace.at.x * across.x + self.pace.at.y * across.z;
        let step = (self.phase * 2.0 * TAU).sin() * self.going.at * 2.5;
        let to = (-self.gaze.speed * 2.2 - drift * 2.4).clamp(-16.0, 16.0) + step;
        self.sway.speed += ((to - self.sway.at) * 130.0 - self.sway.speed * 9.0) * dt.min(0.03);
        self.sway.at += self.sway.speed * dt.min(0.03);

        self.phase = (self.phase + went.length() / self.gait().1).fract();
        self.idle += dt;
        let long = self.blow_time();
        self.blow = self.blow.map(|t| t + dt).filter(|t| *t < long);
        self.fell = self.fell.map(|t| t + dt);
        // They turn to whom they strike as the blade is drawn back, so the cut is not settled till then.
        if !self.back && self.blow.is_some_and(|t| t < DRAWN) {
            self.steep += (Self::plainest(yaw) - self.steep) * smooth(dt * 25.0);
        }
        self.turn_with_blow();
        self.view = Some(View::after(self.view, self.turn.at + self.twist));

        let pose = self.posed();
        let way = (pose[Bone::Blade] - pose[Bone::HandR]).normalize_or(Vec3::Z);
        self.blade.get_or_insert(Spring {
            at: way,
            speed: Vec3::ZERO,
        });
        // In a cut it goes just where it is told.
        let much = self.blow.map_or(0.0, |t| self.in_blow(t));
        let blade = self.blade.as_mut().unwrap();
        if much > 0.99 {
            *blade = Spring {
                at: way,
                speed: Vec3::ZERO,
            };
        } else {
            blade.go(way, SWINGING + 60.0 * much, dt);
        }
        self.leave_trail(dt);
    }

    fn turn_with_blow(&mut self) {
        self.twist = self.cutting().map_or(0.0, |t| {
            (TWIST[0] + (TWIST[1] - TWIST[0]) * self.lowered(t)) * self.in_blow(t)
        });
        self.yaw = Some(self.turn.at + self.twist);
    }

    fn leave_trail(&mut self, dt: f32) {
        for trace in &mut self.trail {
            trace.age += dt / TRAIL;
        }
        self.trail.retain(|trace| trace.age < 1.0);
        let Some(now) = self.cutting() else {
            return;
        };
        let blade = self.blade;
        for i in (0..TRACES).rev() {
            let ago = dt * i as f32 / TRACES as f32;
            if !(DRAWN..DRAWN + CUT + dt / TRACES as f32).contains(&(now - ago)) {
                continue;
            }
            self.blow = Some(now - ago);
            self.turn_with_blow();
            let pose = self.posed();
            if let Some(blade) = &mut self.blade {
                blade.at = (pose[Bone::Blade] - pose[Bone::HandR]).normalize_or(Vec3::Z);
            }
            let laid = arrange(&self.stance());
            let at = |piece: &Piece| laid.iter().find(|(_, p, _)| p.from == piece.from);
            if let (Some((sword, _, lay)), Some((body, ..))) = (at(&SWORD), at(&self.trunk().coat))
            {
                self.trail.push(Trace {
                    hilt: lay.root,
                    tip: SWORD.place(lay, SWORD.tip),
                    near: sword > body,
                    age: ago / TRAIL,
                });
            }
        }
        self.blade = blade;
        self.blow = Some(now);
        self.turn_with_blow();
    }

    fn trunk(&self) -> &'static Trunk {
        self.stance().view.trunk()
    }

    /// How they stand, and how they go when they are slow.
    fn stills(&self) -> (Clip, Clip) {
        match self.look {
            Look::Operative => (Clip::Idle, Clip::Walk),
            Look::Zombie => (Clip::DeadIdle, Clip::DeadWalk),
        }
    }

    /// How far to the side they look of where they face, now and then, when they have nothing else to do.
    fn glance(&self) -> f32 {
        if self.speed > 0.4 || self.blow.is_some() {
            return 0.0;
        }
        let t = self.idle;
        let wander = (t * 0.53).sin() + (t * 0.31 + 2.0).sin();
        // Mostly ahead, and then held to one side.
        (wander.abs() - 0.7).clamp(0.0, 0.5) * wander.signum() * 1.3
    }

    /// How they go along at their speed, and the ground a cycle of it covers.
    fn gait(&self) -> (Pose, f32) {
        let steps: &[Clip] = match self.look {
            Look::Operative => &[Clip::Walk, Clip::Jog, Clip::Sprint],
            Look::Zombie => &[Clip::DeadWalk],
        };
        let usual = |clip: Clip| clip.stride() / clip.seconds();
        let (slow, fast) = steps
            .windows(2)
            .map(|pair| (pair[0], pair[1]))
            .find(|(_, fast)| self.speed < usual(*fast))
            .unwrap_or((steps[steps.len().saturating_sub(2)], steps[steps.len() - 1]));
        let much = if slow == fast {
            0.0
        } else {
            ((self.speed - usual(slow)) / (usual(fast) - usual(slow))).clamp(0.0, 1.0)
        };
        let pose = slow.at(self.phase).mix(&fast.at(self.phase), much);
        (pose, slow.stride() + (fast.stride() - slow.stride()) * much)
    }

    pub fn pose(&self) -> Pose {
        let mut pose = self.posed();
        if let Some(blade) = &self.blade {
            let long = pose[Bone::Blade].distance(pose[Bone::HandR]);
            pose[Bone::Blade] = pose[Bone::HandR] + blade.at.normalize_or(Vec3::Z) * long;
        }
        pose
    }

    /// As the clips have them.
    fn posed(&self) -> Pose {
        let still = self.stills().0;
        let going = self.going.at;
        let mut pose = still
            .at(self.idle / still.seconds())
            .mix(&self.gait().0, going);

        if let Some(t) = self.blow {
            let (clip, from, rate) = self.attack();
            let much = self.in_blow(t);
            let along = (from + t * rate).min(clip.seconds());
            let along = if self.back {
                clip.seconds() - along
            } else {
                along
            };
            let mut blow = clip.at(along / clip.seconds());
            if self.cutting().is_some() {
                let down = blow[Bone::Pelvis] - pose[Bone::Pelvis];
                for bone in Bone::ALL.into_iter().filter(|b| upper(*b)) {
                    blow[bone] = pose[bone] + down;
                }
                self.cut(&mut blow, t);
            }
            // A lunge is for the legs to show. Where they are is for the game to say.
            let off = pose[Bone::Pelvis] - blow[Bone::Pelvis];
            let carry = off.with_y(off.y * (1.0 - LUNGE * (1.0 - going)));
            for bone in Bone::ALL {
                let much = if upper(bone) {
                    much
                } else {
                    much * LUNGE * (1.0 - going)
                };
                pose[bone] = pose[bone].lerp(blow[bone] + carry, much);
            }
        }

        // The body goes before the feet when it speeds up, and after them when it slows.
        let (sin, cos) = self.yaw.unwrap_or(0.0).sin_cos();
        let lean = Vec3::new(
            self.lean.at.x * cos - self.lean.at.y * sin,
            0.0,
            self.lean.at.x * sin + self.lean.at.y * cos,
        );
        for at in &mut pose.0 {
            *at += lean * at.y;
        }

        if let Some(t) = self.fell {
            pose = pose.mix(&Clip::Fall.at(t / Clip::Fall.seconds()), smooth(t / 0.2));
        }
        pose
    }

    fn face(&self) -> Head {
        // Now and then, and now and then twice.
        let t = self.idle % 7.3;
        let shut = self.look == Look::Operative
            && self.blow.is_none()
            && [1.1, 4.6, 4.9]
                .iter()
                .any(|at| (0.0..0.11).contains(&(t - at)));
        Head {
            shut: shut || (self.look == Look::Operative && self.fell.is_some()),
            glance: round(self.gaze.at - self.turn.at).clamp(-1.0, 1.0),
            sway: self.sway.at,
            ..Head::default()
        }
    }

    fn stance(&self) -> Stance {
        let yaw = self.yaw.unwrap_or(0.0);
        Stance {
            gaze: self.gaze.at,
            face: self.face(),
            lit: self.blow.is_some(),
            wear: Wear {
                blade: self.wear.blade && self.fell.is_none(),
                ..self.wear
            },
            build: self.build,
            view: self.view.unwrap_or(View::after(None, yaw)),
            ..Stance::new(self.look, self.pose(), yaw)
        }
    }

    pub fn draw(&self) -> Cell {
        let mut cell = Cell::default();
        cell.smear(&self.trail, false);
        for (_, piece, lay) in &arrange(&self.stance()) {
            cell.lay(piece, lay);
        }
        cell.smear(&self.trail, true);
        cell
    }
}

/// Puts a hand so far from its shoulder, in lengths of the arm, with the elbow out toward `out`.
fn bend(pose: &mut Pose, [shoulder, elbow, hand]: [Bone; 3], to: Vec3, long: f32, out: Vec3) {
    let root = pose[shoulder];
    let off = (1.0 - to.length_squared()).max(0.0).sqrt() * long * 0.5;
    pose[hand] = root + to * long;
    pose[elbow] =
        root + to * long / 2.0 + out.reject_from(to.normalize_or(Vec3::Z)).normalize_or(out) * off;
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use super::*;
    use crate::draw::{BOOT, CALF, FOREARM, HAND, HEIGHT, THIGH, UPPERARM, WIDTH};
    use crate::rig::LEGS;

    const DT: f32 = 1.0 / 60.0;

    fn clear(actor: &Actor, what: &str) {
        let cell = actor.draw();
        let edge = (0..WIDTH).any(|x| cell.at(x, 0) + cell.at(x, HEIGHT - 1) > 0)
            || (0..HEIGHT).any(|y| cell.at(0, y) + cell.at(WIDTH - 1, y) > 0);
        assert!(
            !edge,
            "{:?} {what} is cut off at yaw {:?}",
            actor.look, actor.yaw
        );
    }

    #[test]
    fn a_blow_lands_as_the_blade_goes_by_ahead_either_way() {
        let mut a = Actor::new(Look::Operative, 0);
        a.step(DT, Vec2::ZERO, 0.0);
        for back in [false, true] {
            a.strike();
            assert_eq!(a.back, back);
            let waits = a.lands();
            assert!((DRAWN..DRAWN + CUT).contains(&waits), "{waits}");
            a.step(waits, Vec2::ZERO, 0.0);
            assert!(a.lands() < 0.006);
            let pose = a.pose();
            let way = Quat::from_rotation_y(a.twist) * (pose[Bone::Blade] - pose[Bone::HandR]);
            assert!(way.normalize().z > 0.9, "{way}");
            a.step(0.1, Vec2::ZERO, 0.0);
        }
        let mut z = Actor::new(Look::Zombie, 0);
        assert_eq!(z.lands(), 0.0);
        z.strike();
        assert!((0.05..0.6).contains(&z.lands()), "{}", z.lands());
    }

    #[test]
    fn a_cut_is_seen_from_every_side_even_when_they_turn_to_make_it() {
        for eighth in 0..16 {
            for turned in [-1.5, 0.0, 1.5] {
                let yaw = eighth as f32 * TAU / 16.0;
                let mut a = Actor::new(Look::Operative, 0);
                for _ in 0..30 {
                    a.step(DT, Vec2::ZERO, yaw - turned);
                }
                a.strike();
                let (mut swept, mut last) = (0.0, None);
                for _ in 0..20 {
                    a.step(DT, Vec2::ZERO, yaw);
                    if let Some(new) = a.trail.last().filter(|t| t.age == 0.0) {
                        let way = new.tip - new.hilt;
                        swept += last.map_or(0.0, |was: Vec2| was.perp_dot(way).abs() / 2.0);
                        last = Some(way);
                    }
                }
                assert!(swept > 3000.0, "{swept} at {yaw}, turned {turned}");
            }
        }
    }

    #[test]
    fn nobody_is_cut_off_by_the_edge_of_their_cell() {
        // The tallest and broadest there is.
        for look in Look::ALL {
            for eighth in 0..8 {
                let yaw = eighth as f32 * TAU / 8.0;
                let way = Vec2::new(yaw.sin(), yaw.cos());
                for speed in [0.0, 1.0, 3.4, 6.6] {
                    for (act, blow, fall) in [
                        ("at a pace", false, false),
                        ("in a blow", true, false),
                        ("falling", false, true),
                    ] {
                        let mut a = Actor::new(look, 0);
                        a.build = Build::MALE;
                        for i in 0..160 {
                            if i == 60 && blow {
                                a.strike();
                            }
                            if i == 60 && fall {
                                a.fall();
                            }
                            a.step(
                                DT,
                                way * speed * DT * i.min(if fall { 60 } else { 160 }) as f32,
                                yaw,
                            );
                            if i % 5 == 0 {
                                clear(&a, act);
                            }
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn the_head_goes_round_before_the_body_and_no_further_than_a_neck_can() {
        let mut a = Actor::new(Look::Operative, 0);
        a.step(DT, Vec2::ZERO, 0.0);
        let mut led: f32 = 0.0;
        for i in 1..60 {
            a.step(DT, Vec2::new(0.06 * i as f32, 0.0), 2.5);
            let ahead = round(a.gaze.at - a.yaw.unwrap());
            assert!((-0.01..=NECK + 0.01).contains(&ahead), "{ahead} at {i}");
            led = led.max(ahead);
        }
        assert!(led > 0.5);
        assert!(round(a.gaze.at - 2.5).abs() < 0.05 && round(a.yaw.unwrap() - 2.5).abs() < 0.05);
    }

    /// The most that any piece's end strays, in pixels, from going on as it was going.
    fn jerk(scene: fn(f32) -> (f32, f32, bool)) -> (f32, String) {
        let mut a = Actor::new(Look::Operative, 0);
        let mut at = Vec2::ZERO;
        let mut ends: HashMap<(usize, bool), Vec<Vec2>> = HashMap::new();
        let mut worst = (0.0, String::new());
        for i in 0..200 {
            let t = i as f32 * DT;
            let (speed, yaw, strikes) = scene(t);
            if strikes {
                a.strike();
            }
            at += Vec2::new(yaw.sin(), yaw.cos()) * speed * DT;
            a.step(DT, at, yaw);
            for (_, piece, lay) in arrange(&a.stance()) {
                let pairs = [UPPERARM, FOREARM, HAND, THIGH, CALF, BOOT];
                let found = pairs.iter().enumerate().find_map(|(limb, pair)| {
                    let side = pair.iter().position(|p| p.from == piece.from)?;
                    Some((limb, (side == 0) != lay.over))
                });
                let Some(limb) = found else { continue };
                let past = ends.entry(limb).or_default();
                past.push(piece.place(&lay, piece.tip));
                if let [.., a, b, c] = past[..] {
                    let off = (c - b).distance(b - a);
                    if i > 30 && off > worst.0 {
                        worst = (off, format!("{limb:?} at {t:.2}"));
                    }
                }
            }
        }
        worst
    }

    #[test]
    fn nobody_jerks_on_screen() {
        type Scene = fn(f32) -> (f32, f32, bool);
        let scenes: [(&str, f32, Scene); 7] = [
            ("standing", 1.0, |_| (0.0, 0.6, false)),
            ("walking", 6.0, |_| (3.4, 0.3, false)),
            ("walking away", 6.0, |_| (3.4, 3.6, false)),
            ("running", 9.0, |_| (6.6, 2.2, false)),
            ("starting and stopping", 6.0, |t| {
                (if (1.0..2.0).contains(&t) { 3.4 } else { 0.0 }, 1.5, false)
            }),
            ("turning", 12.0, |t| {
                (3.4, if t < 1.5 { 0.0 } else { 2.6 }, false)
            }),
            // The clip itself goes this fast.
            ("striking", 50.0, |t| (0.0, 1.3, (t - 1.0).abs() < 0.009)),
        ];
        for (name, most, scene) in scenes {
            let (off, which) = jerk(scene);
            assert!(off < most, "{name}: {off} pixels, {which}");
        }
    }

    /// The furthest any point goes in a moment, against the body, as it starts, slashes, turns and stops.
    #[test]
    fn nothing_jumps() {
        for look in Look::ALL {
            let mut a = Actor::new(look, 0);
            let (mut at, mut speed) = (Vec2::ZERO, 0.0_f32);
            a.step(DT, at, 0.0);
            let mut before = a.pose();
            for i in 0..400 {
                let wish = if (40..260).contains(&i) { 3.4 } else { 0.0 };
                speed += (wish - speed).clamp(-0.5, 0.5);
                if i == 150 || i == 320 {
                    a.strike();
                }
                let yaw = if i < 200 { 0.0 } else { 2.0 };
                at += Vec2::new(f32::sin(yaw), f32::cos(yaw)) * speed * DT;
                a.step(DT, at, yaw);
                let now = a.pose();
                for bone in Bone::ALL {
                    let went = now[bone].distance(before[bone]);
                    let most = if a.blow.is_some() { 0.5 } else { 0.2 };
                    assert!(went < most, "{look:?} {} goes {went} at {i}", bone.name());
                }
                before = now;
            }
        }
    }

    #[test]
    fn a_planted_foot_hardly_slides() {
        for (look, speed) in [
            (Look::Operative, 1.0),
            (Look::Operative, 5.6),
            (Look::Zombie, 1.0),
        ] {
            let mut a = Actor::new(look, 0);
            let (mut slid, mut down) = (0.0, 0);
            let mut before: Option<Pose> = None;
            for i in 0..400 {
                a.step(DT, Vec2::new(0.0, speed * DT * i as f32), 0.0);
                let now = a.pose();
                if let Some(was) = before.filter(|_| i > 100) {
                    for [.., ball] in LEGS {
                        if now[ball].y < 0.035 && was[ball].y < 0.035 {
                            slid += (now[ball].z - was[ball].z + speed * DT).abs();
                            down += 1;
                        }
                    }
                }
                before = Some(now);
            }
            let slide = slid / down as f32 / DT / speed;
            assert!(
                slide < 0.3,
                "{look:?} at {speed}: planted feet go at {slide} of its speed"
            );
        }
    }
}
