//! Someone in motion: which clips they are in, and how much of each.

use std::f32::consts::{PI, TAU};
use std::ops::{Add, Mul, Sub};

use glam::{Quat, Vec2, Vec3};

use crate::clips::Clip;
use crate::draw::{Camera, Cell, FOOT, Piece, SCALE, SWORD, Trunk};
use crate::head::Head;
use crate::looks::{BLADE, Build, Look, Stance, Tread, View, Wear, arrange, paint};
use crate::rig::{ARMS, Bone, LEGS, Pose};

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
/// For a sword arm on its way back to where it carries its blade. Less lets a cut run on further.
const BEARING: f32 = 12.5;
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

/// How far a foot is left from where it would stand, in metres and in radians, before it steps there.
const STRAY: f32 = 0.13;
const AWRY: f32 = 0.6;
/// Seconds a step takes, and how high it goes.
const STEPS: f32 = 0.15;
const LIFT: f32 = 0.07;
/// How much of them goes along for their feet to go by their gait, and how little for them to stand.
const AFOOT: [f32; 2] = [0.12, 0.2];
/// How quickly feet that go along lose what they were off by as they set out.
const FALL_IN: f32 = 11.0;
/// How far apart they stand, against the clips, which are of someone braced for a blow all day.
const APART: f32 = 0.4;
/// How near to straight their legs are as they stand.
const UPRIGHT: f32 = 0.997;
/// How far the one foot is ahead and the other behind as they wait for the next cut, further than as
/// they stand, and how far down the hips are.
const BRACED: [f32; 2] = [0.14, -0.1];
const LOWERED: f32 = 0.04;
/// How much of a cut's lunge the legs make, of one who stands.
const LUNGES: f32 = 0.85;
/// Seconds without going anywhere before they have stopped. One picture may come before its news.
const STOPPED: f32 = 0.035;
/// How far their weight goes from one leg to the other as they stand, and down with a breath, in metres.
const SHIFT: f32 = 0.014;
const BREATH: f32 = 0.0025;
/// How much of its swing out and back the free arm keeps, for an elbow not to come up by the chin.
const TUCKED: [f32; 2] = [0.6, 0.62];
/// How long the steps of the dead are against those of the clips, how high their bad foot comes, how
/// far they roll over that leg, in radians, and where those who reach have their hands.
const SHAMBLES: f32 = 0.78;
const DRAGS: f32 = 0.45;
const ROLLS: f32 = 0.11;
const REACHES: Vec3 = Vec3::new(-0.12, -0.12, 0.8);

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

impl<T> Spring<T>
where
    T: Copy + Add<Output = T> + Sub<Output = T> + Mul<f32, Output = T>,
{
    /// Comes back to nothing by way of the other side, as a body does that is knocked.
    fn rock(&mut self, dt: f32) {
        let mut left = dt.min(0.1);
        while left > 0.0 {
            let dt = left.min(1.0 / 120.0);
            self.speed = self.speed - (self.at * 190.0 + self.speed * 15.0) * dt;
            self.at = self.at + self.speed * dt;
            left -= dt;
        }
    }
}

/// How hard a blow knocks a body over, in radians a second.
const KNOCK: f32 = 13.0;
/// How much of the speed they lose goes into their knees, and the furthest they sink, in metres.
const SINK: f32 = 0.5;
const SUNK: f32 = 0.15;
/// The hardest stop that knees feel, in metres per second squared. More is a snap.
const SLOWS: f32 = 20.0;
/// Seconds that a blow all but stops for as it lands.
const BITES: f32 = 0.055;
/// How a blade is carried, standing and running: the way it points, and where its hand is from the
/// shoulder in lengths of the arm. The clips are of empty hands, which pump as high as the chin.
const CARRIED: [Vec3; 2] = [Vec3::new(-0.3, -0.48, 0.82), Vec3::new(-0.5, -0.08, 0.86)];
const HELD_AT: [Vec3; 2] = [Vec3::new(-0.29, -0.91, 0.08), Vec3::new(-0.42, -0.74, 0.22)];

/// How they wait for the next cut, blade up on the side the last one came to: the hand and the blade
/// as above, after a cut and after the one back. And how many seconds they wait.
const GUARD: [[Vec3; 2]; 2] = [
    [Vec3::new(0.2, -0.58, 0.55), Vec3::new(0.25, 0.3, 0.9)],
    [Vec3::new(-0.3, -0.5, 0.5), Vec3::new(-0.3, 0.4, 0.85)],
];
const READY: f32 = 0.8;

/// How fast they turn to whom they strike, and how fast their legs take up another way than theirs.
const FACING: f32 = 34.0;
const STRIDING: f32 = 16.0;
/// How far from where they face they still run ahead. Past it they go backward.
const ASTRIDE: f32 = 1.8;

/// A cut: seconds to draw the blade back, and then to bring it through. Drawn any quicker, the
/// drawing looks to be the blow.
const DRAWN: f32 = 0.18;
const CUT: f32 = 0.16;
/// The cut and the one back from there: when in its clip, in seconds, they are come in at, and the
/// blade is drawn back, and is through.
const CUTS: [(Clip, [f32; 3]); 2] = [
    (Clip::Cut, [0.07, 0.15, 0.3]),
    (Clip::CutBack, [0.1, 0.2, 0.28]),
];
/// The way a blade points half way to being drawn back, for either.
const RIGHT: Vec3 = Vec3::new(-0.85, 0.5, 0.2);
/// The ways a cut may be tipped over from its clip's, in radians, to be seen better.
const TIPPED: [f32; 13] = [
    0.0, 0.15, -0.15, 0.3, -0.3, 0.5, -0.5, 0.75, -0.75, 1.0, -1.0, 1.3, -1.3,
];
const SLACK: [f32; 2] = [0.25, 0.45];
const FADES: f32 = 0.16;
const FOLLOWS: [f32; 4] = [0.15, 0.45, 0.45, 0.45];
const FOLLOWS_MOST: f32 = 0.6;
/// How long an arm is, in metres.
const ARM: f32 = 0.5;
/// How far down the picture a blade a metre long comes in a cut at the least, in metres.
const FALLS: f32 = 0.8;
/// When the body begins to go out of a cut that is through.
const EASING: f32 = 0.1;
/// How fast a blade goes for the air to show it, in radians a second.
const SEEN: f32 = 7.0;
/// How much of how far a cut turns the chest is a turn of the picture, and the most of it in radians.
const TWIST: f32 = 0.4;
const TWISTS: f32 = 0.7;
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

/// A foot on the ground, or on its way to another place on it. All are as the world has them.
#[derive(Clone, Copy, Debug, Default)]
struct Foot {
    ankle: Vec3,
    yaw: f32,
    /// Where it was when it was lifted, and how much of its step it has made.
    step: Option<(Vec3, f32, f32)>,
}

#[derive(Clone)]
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
    hips: Option<View>,
    chest: f32,
    twisted: f32,
    legs: Option<Tread>,
    /// The sword hand from its shoulder, in lengths of the arm, and then the way the blade points.
    hand: Spring<Vec3>,
    blade: Option<Spring<Vec3>>,
    phase: f32,
    idle: f32,
    seed: u32,
    blow: Option<f32>,
    /// Whether this blow goes back the way the last one came.
    back: bool,
    /// How much of the last blow was left, and where its arm and blade were, as this one began.
    left: f32,
    /// Which cut the last one was, and where in its clip it was left.
    last: Option<(usize, f32)>,
    /// Where the hand and the blade were as it began.
    drew: [Vec3; 2],
    /// How far their legs go to the side of where they face, and whether they go backward.
    astride: Spring<f32>,
    backward: bool,
    /// Seconds left of waiting for another.
    ready: f32,
    /// How far the cut is tipped over from its clip's way.
    steep: f32,
    /// How far they are turned from where they face, by a cut.
    twist: f32,
    trail: Vec<Trace>,
    fell: Option<f32>,
    /// How many blows they have struck and taken, for one not to be like the last.
    count: usize,
    nth: usize,
    /// How they take the last blow, and how long ago it came.
    flinch: Option<(Clip, f32)>,
    flinched: Option<(Clip, f32, f32)>,
    struck: Option<(Clip, f32, f32, f32)>,
    /// How far over a blow has them, along the ground.
    knock: Spring<Vec2>,
    /// How far down their knees have let them.
    sunk: Spring<f32>,
    bites: f32,
    feet: Option<[Foot; 2]>,
    /// Whether their feet go by their gait, and not each where it was put.
    afoot: bool,
    /// How much they stand as one does who cuts.
    braced: Spring<f32>,
    /// Seconds since they went anywhere.
    rests: f32,
}

fn smooth(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// An angle as the shorter way round.
fn round(angle: f32) -> f32 {
    (angle + PI).rem_euclid(TAU) - PI
}

fn faces_of(pose: &Pose, left: Bone, right: Bone) -> f32 {
    let across = pose[left] - pose[right];
    (-across.z).atan2(across.x)
}

fn past_slack(turned: f32) -> f32 {
    turned * smooth((turned.abs() - SLACK[0]) / (SLACK[1] - SLACK[0]))
}

/// Whether a bone goes with the arms in a blow, rather than with the legs.
fn upper(bone: Bone) -> bool {
    use Bone::*;
    !matches!(
        bone,
        Pelvis | ThighL | CalfL | FootL | BallL | ThighR | CalfR | FootR | BallR
    )
}

fn on_ground(bone: Bone) -> bool {
    LEGS.iter().any(|leg| leg[2..].contains(&bone))
}

impl Actor {
    /// `seed` keeps two who stand together from breathing together.
    pub fn new(look: Look, seed: u32) -> Self {
        Self {
            look,
            wear: Wear {
                blade: look != Look::Zombie,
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
            hips: None,
            chest: 0.0,
            twisted: 0.0,
            legs: None,
            blade: None,
            phase: 0.0,
            idle: (seed % 97) as f32 * 0.37,
            seed,
            blow: None,
            back: false,
            left: 0.0,
            last: None,
            drew: [HELD_AT[0], CARRIED[0]],
            hand: Spring::default(),
            astride: Spring::default(),
            backward: false,
            ready: 0.0,
            steep: 0.0,
            twist: 0.0,
            trail: Vec::new(),
            fell: None,
            count: seed as usize,
            nth: seed as usize,
            flinch: None,
            flinched: None,
            struck: None,
            knock: Spring::default(),
            sunk: Spring::default(),
            bites: 0.0,
            feet: None,
            afoot: false,
            braced: Spring::default(),
            rests: 0.0,
        }
    }

    /// The clip of a blow, where it is come in at, and how fast it goes.
    fn attack(&self) -> (Clip, f32, f32) {
        match self.look {
            Look::Operative | Look::Skeleton => (Clip::Slash, 0.0, 1.1),
            Look::Zombie if self.nth.is_multiple_of(3) => (Clip::DeadBite, 0.3, 1.4),
            Look::Zombie => (Clip::DeadScratch, 0.5, 1.4),
        }
    }

    pub fn strike(&mut self) {
        let again = self.cuts() && self.ready > 0.0;
        let left = self.blow.map_or(0.0, |t| self.in_blow(t));
        self.struck = self.blow.filter(|_| !self.cuts()).map(|t| {
            let (clip, from, rate) = self.attack();
            (clip, from + t * rate, left, 0.0)
        });
        self.count += 1;
        self.nth = self.count;
        self.left = if self.cuts() { left } else { 0.0 };
        self.last = self
            .cutting()
            .map(|t| (usize::from(self.back), self.in_clip(t)));
        self.drew = [self.hand.at, self.blade.map_or(CARRIED[0], |b| b.at)];
        self.back = again && !self.back;
        self.steep = self.plainest(self.turn.at);
        self.ready = 0.0;
        self.blow = Some(0.0);
    }

    /// Takes a blow that pushes them `way` along the ground.
    pub fn hit(&mut self, way: Vec2) {
        self.knock.speed += way.normalize_or_zero() * KNOCK;
        self.count += 1;
        // From their left or their right, or else from before or behind.
        let side = way.normalize_or_zero().dot(Vec2::from_angle(-self.turn.at));
        let clip = match self.count % 3 {
            _ if side > 0.7 => Clip::HitRight,
            _ if side < -0.7 => Clip::HitLeft,
            0 => Clip::HitChest,
            1 => Clip::HitHead,
            _ => Clip::HitStomach,
        };
        self.flinched = self.flinch.map(|(clip, t)| (clip, t, 0.0));
        self.flinch = Some((clip, 0.0));
        self.sunk.speed += 1.4;
    }

    /// The blow they are in has met something.
    pub fn bite(&mut self) {
        self.bites = BITES;
    }

    fn blow_time(&self) -> f32 {
        if self.cuts() {
            return DRAWN + CUT + EASING + BLOW_OUT;
        }
        let (clip, from, rate) = self.attack();
        (clip.seconds() - from) / rate + HELD
    }

    /// How much of them is in a blow so long after it began.
    fn in_blow(&self, t: f32) -> f32 {
        let come = self.left + (1.0 - self.left) * smooth(t / BLOW_IN);
        come.min(smooth((self.blow_time() - t) / BLOW_OUT))
    }

    /// How a cut is to be tipped over to show the most from where it is seen. Any other may be edge
    /// on, or go up the picture, as a flat one does for who sees their back.
    fn plainest(&self, yaw: f32) -> f32 {
        let camera = Camera::new(yaw);
        let foot = camera.see(Vec3::ZERO);
        let (clip, [_, back, past]) = CUTS[usize::from(self.back)];
        let ways: [[Vec3; 2]; 9] = std::array::from_fn(|i| {
            bears(&clip.at((back + (past - back) * i as f32 / 8.0) / clip.seconds()))
        });
        let shown = |tipped: f32| {
            let round = Quat::from_rotation_z(tipped);
            let seen = |at: Vec3| (camera.see(round * at) - foot) / SCALE;
            let at = ways.map(|[_, way]| seen(way));
            let swept: f32 = at.windows(2).map(|w| w[0].perp_dot(w[1]).abs()).sum();
            let tip = |i: usize| seen(ways[i][0] * ARM + ways[i][1]).y;
            swept + (tip(8) - tip(0) - FALLS).min(0.0) * 4.0 - tipped.abs() * 0.25
        };
        TIPPED
            .into_iter()
            .max_by(|a, b| shown(*a).total_cmp(&shown(*b)))
            .unwrap_or(0.0)
    }

    /// Where in its clip a cut is so long after it began.
    fn in_clip(&self, t: f32) -> f32 {
        let [from, back, past] = CUTS[usize::from(self.back)].1;
        if t < DRAWN {
            from + (back - from) * smooth(t / DRAWN)
        } else {
            // It starts from a stop, and is at its fastest as it comes through.
            let x = ((t - DRAWN) / CUT).min(1.0);
            back + (past - back) * x * x.sqrt() + (t - DRAWN - CUT).max(0.0)
        }
    }

    /// The body of a cut as its clip has it, out of that of the cut before.
    fn body(&self, t: f32) -> Pose {
        let pose = |which: usize, at: f32| {
            let clip = CUTS[which].0;
            clip.at(at / clip.seconds())
        };
        let now = pose(usize::from(self.back), self.in_clip(t));
        match self.last {
            Some((which, at)) if t < DRAWN => {
                pose(which, at + t).mix(&now, smooth(t / (DRAWN * 0.7)))
            }
            _ => now,
        }
    }

    /// How long they have been in a cut, if the blow is one.
    fn cutting(&self) -> Option<f32> {
        self.blow.filter(|_| self.cuts())
    }

    fn cuts(&self) -> bool {
        self.look != Look::Zombie && self.wear.blade
    }

    /// Seconds until the blow they are in lands, or 0 if it has or there is none.
    pub fn lands(&self) -> f32 {
        let Some(t) = self.blow else {
            return 0.0;
        };
        let at = |i: usize| i as f32 * 0.005;
        let many = (self.blow_time() / 0.005) as usize;
        let when = if self.look != Look::Zombie {
            let ahead = |t: f32| bears(&self.body(t))[1].z;
            (0..many)
                .map(at)
                .filter(|t| (DRAWN..DRAWN + CUT).contains(t))
                .max_by(|a, b| ahead(*a).total_cmp(&ahead(*b)))
        } else {
            // When either hand is furthest out before them, or their teeth.
            let (clip, from, rate) = self.attack();
            let out = |t: f32| {
                let pose = clip.at(((from + t * rate) / clip.seconds()).min(1.0));
                let most = if clip == Clip::DeadBite {
                    pose[Bone::Face].z
                } else {
                    pose[Bone::HandL].z.max(pose[Bone::HandR].z)
                };
                most - pose[Bone::Pelvis].z
            };
            (0..many).map(at).max_by(|a, b| out(*a).total_cmp(&out(*b)))
        };
        (when.unwrap_or(0.0) - t).max(0.0)
    }

    /// Where the sword hand and the blade are when they have nothing to do.
    fn held(&self) -> [Vec3; 2] {
        let fast = smooth((self.speed - 0.5) / 4.0);
        // They still give a little to each step.
        let step = (self.phase * TAU).sin() * self.going.at;
        let bob = Vec3::new(0.0, 0.03, 0.09) * step;
        if self.ready > 0.0 {
            let [hand, way] = GUARD[usize::from(self.back)];
            return [hand + bob * 0.5, way.normalize()];
        }
        let way = CARRIED[0].lerp(CARRIED[1], fast) + Vec3::Y * 0.05 * step;
        [HELD_AT[0].lerp(HELD_AT[1], fast) + bob, way.normalize()]
    }

    /// Where they are so long into a cut that is not through yet.
    fn served(&self, t: f32) -> [Vec3; 2] {
        // The cut keeps its plane while the body turns under it.
        let round = Quat::from_rotation_y(-self.twist) * Quat::from_rotation_z(self.steep);
        let to = bears(&self.body(t.max(DRAWN))).map(|way| round * way);
        // Half eased, for it not to whip half way.
        let much = (smooth(t / DRAWN) + (t / DRAWN).min(1.0)) / 2.0;
        // Drawn back by way of their right, and not through themselves.
        let right = round * RIGHT.normalize();
        let way = self.drew[1].normalize_or(to[1]);
        let way = way.slerp(right, much).slerp(right.slerp(to[1], much), much);
        [
            self.drew[0].lerp(to[0], much) + Vec3::Z * 0.6 * much * (1.0 - much),
            way,
        ]
    }

    /// A cut says where the hand and the blade are. Once it is through they go on as they were
    /// going, and are brought round to where they are carried.
    fn bear(&mut self, dt: f32, went: f32) {
        // From the moment it is through.
        self.ready -= dt;
        if self
            .blow
            .is_some_and(|t| t > DRAWN + CUT && t - went <= DRAWN + CUT)
        {
            self.ready = READY;
        }
        let held = self.held();
        let mut blade = self.blade.unwrap_or(Spring {
            at: held[1],
            speed: Vec3::ZERO,
        });
        if self.blade.is_none() {
            self.hand.at = held[0];
        }
        if let Some(t) = self.cutting().filter(|t| *t <= DRAWN + CUT) {
            let now = self.served(t);
            self.hand.speed = (now[0] - self.hand.at) / dt;
            blade.speed = (now[1] - blade.at) / dt;
            self.hand.at = now[0];
            blade.at = now[1];
        } else {
            self.hand.go(held[0], BEARING, dt);
            blade.go(held[1], BEARING, dt);
            let way = blade.at.normalize_or(held[1]);
            blade.speed = blade.speed.reject_from_normalized(way);
            blade.at = way;
        }
        self.blade = Some(blade);
    }

    fn usual(&self) -> Vec3 {
        let fast = smooth((self.speed - 0.5) / 4.0);
        let rests = HELD_AT[0].lerp(HELD_AT[1], fast);
        match self.cutting() {
            Some(t) => {
                let cut = Quat::from_rotation_y(-self.twist) * bears(&self.body(t))[0];
                rests.lerp(cut, self.in_blow(t))
            }
            None => rests,
        }
    }

    fn follow(&self, pose: &mut Pose) {
        let [from, to] = [self.usual(), self.hand.at].map(|way| way.normalize_or(Vec3::NEG_Y));
        let (axis, angle) = Quat::from_rotation_arc(from, to).to_axis_angle();
        let across = (pose[Bone::UpperarmL] - pose[Bone::UpperarmR]).normalize_or(Vec3::X);
        let up = (pose[Bone::Neck] - pose[Bone::Spine3]).normalize_or(Vec3::Y);
        let ahead = across.cross(up).normalize_or(Vec3::Z);
        let off = axis * angle;
        let bow = off.dot(across);
        let bend = across * bow * FOLLOWS[usize::from(bow > 0.0)]
            + up * off.dot(up) * FOLLOWS[2]
            + ahead * off.dot(ahead) * FOLLOWS[3];
        let bend = Quat::from_scaled_axis(bend.clamp_length_max(FOLLOWS_MOST) / 3.0);
        for pivot in [Bone::Pelvis, Bone::Spine3, Bone::Spine5] {
            let root = pose[pivot];
            for bone in Bone::ALL {
                if upper(bone) && bone as usize > pivot as usize {
                    pose[bone] = root + bend * (pose[bone] - root);
                }
            }
        }
    }

    /// Lays the sword arm and the sword as they are borne.
    fn arm(&self, pose: &mut Pose) {
        let arm = [Bone::UpperarmR, Bone::LowerarmR, Bone::HandR];
        let long = pose[arm[0]].distance(pose[arm[1]]) + pose[arm[1]].distance(pose[arm[2]]);
        let sword = pose[Bone::Blade].distance(pose[Bone::HandR]);
        // It goes round before the shoulder and not through it.
        let near = (0.6 - self.hand.at.length()).max(0.0);
        let to = (self.hand.at + Vec3::new(-0.5, 0.0, 0.85) * near * 1.4).clamp_length_max(0.97);
        bend(pose, arm, to, long, Vec3::new(-0.5, -0.6, -0.55));
        let way = self.blade.map_or(CARRIED[0], |b| b.at);
        pose[Bone::Blade] = pose[Bone::HandR] + way.normalize_or(Vec3::Z) * sword;
    }

    /// How they fall: some forward, and some where they stand.
    fn end(&self) -> Clip {
        if self.look == Look::Skeleton || self.look == Look::Zombie && self.seed % 2 == 1 {
            Clip::Collapse
        } else {
            Clip::Fall
        }
    }

    pub fn fall(&mut self) {
        self.fell.get_or_insert(0.0);
    }

    pub fn moving(&self) -> bool {
        self.speed > 0.4
            || self.blow.is_some()
            || self.fell.is_some_and(|t| t < self.end().seconds())
    }

    /// Brings them to `at` on the ground, turning toward `yaw`.
    pub fn step(&mut self, dt: f32, at: Vec2, yaw: f32) {
        if dt <= 0.0 {
            return;
        }
        let went = at - self.was.replace(at).unwrap_or(at);
        let went = if went.length() > PUT {
            self.feet = None;
            Vec2::ZERO
        } else {
            went
        };
        self.speed = self.pace.go(went / dt, PACE, dt).length();
        self.rests = if went.length() > 0.3 * dt {
            0.0
        } else {
            self.rests + dt
        };
        let push = (self.pace.speed * LEAN).clamp_length_max(LEAN_MOST);
        self.lean.go(push, LEANING, dt);
        let slows = -self.pace.speed.dot(self.pace.at.normalize_or_zero());
        self.sunk.speed += slows.clamp(0.0, SLOWS) * SINK * dt;
        self.sunk.rock(dt);
        self.sunk.at = self.sunk.at.clamp(-0.02, SUNK);
        self.knock.rock(dt);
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
        let fast = if self.cutting().is_some() {
            FACING
        } else {
            TURNING
        };
        self.turn.go(mine + round(yaw - mine), fast, dt);
        self.stride(dt);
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

        let along = went.length() / self.gait().1;
        self.phase = (self.phase + if self.backward { -along } else { along }).rem_euclid(1.0);
        self.idle += dt;
        let long = self.blow_time();
        let went = if self.bites > 0.0 { dt * 0.1 } else { dt };
        self.bites -= dt;
        self.blow = self.blow.map(|t| t + went).filter(|t| *t < long);
        self.struck = self
            .struck
            .map(|(clip, at, much, t)| (clip, at + went, much, t + went))
            .filter(|(.., t)| *t < FADES);
        self.flinched = self
            .flinched
            .map(|(clip, at, t)| (clip, at + dt, t + dt))
            .filter(|(clip, at, t)| *t < FADES && *at < clip.seconds());
        self.fell = self.fell.map(|t| t + dt);
        self.flinch = self
            .flinch
            .map(|(clip, t)| (clip, t + dt))
            .filter(|(clip, t)| *t < clip.seconds());
        // They turn to whom they strike as the blade is drawn back, so the cut is not settled till then.
        if self.blow.is_some_and(|t| t < DRAWN) {
            self.steep += (self.plainest(yaw) - self.steep) * smooth(dt * 25.0);
        }
        self.turn_with_blow();
        if self.cuts() {
            self.bear(dt, went);
        }
        let pose = self.pose();
        let faces = self.turn.at + self.twist;
        let twisted = self.blow.is_some() || self.flinch.is_some() || self.fell.is_some();
        self.twisted += (f32::from(u8::from(twisted)) - self.twisted) * (dt / FADES).min(1.0);
        let twisted = if twisted { 1.0 } else { self.twisted };
        self.chest = twisted * past_slack(faces_of(&pose, Bone::ClavicleL, Bone::ClavicleR));
        let below = past_slack(faces_of(&pose, Bone::ThighL, Bone::ThighR));
        self.view = Some(View::after(self.view, faces + self.chest));
        self.hips = Some(View::after(self.hips, faces + below));
        let brace = self.ready > 0.0 || self.cutting().is_some_and(|t| t < DRAWN + CUT + EASING);
        self.braced.go(f32::from(u8::from(brace)), GOING, dt);
        self.legs = Some(Tread::after(self.legs, self.turn.at + self.astride.at));
        self.tread(dt);
        self.leave_trail(dt, went);
    }

    /// Where a foot is to be: as the pose has it, and turned the way the legs go.
    fn footing(&self) -> [Foot; 2] {
        let pose = self.unplanted();
        let (at, round) = self.stands();
        LEGS.map(|[_, _, foot, _]| Foot {
            ankle: at + round * pose[foot],
            yaw: self.turn.at + self.astride.at,
            step: None,
        })
    }

    /// Where the body is in the world, and how it is turned.
    fn stands(&self) -> (Vec3, Quat) {
        let at = self.was.unwrap_or_default();
        (
            Vec3::new(at.x, 0.0, at.y),
            Quat::from_rotation_y(self.yaw.unwrap_or(0.0)),
        )
    }

    /// Keeps each foot where it was put down until the body has gone too far from it, and then
    /// takes a step with it. While they go along, their gait has the feet.
    fn tread(&mut self, dt: f32) {
        let to = self.footing();
        let feet = self.feet.get_or_insert(to);
        // Who stops puts down the foot before them and brings up the other, and does not glide.
        let set_out = self.going.at > AFOOT[usize::from(!self.afoot)] && self.rests < STOPPED;
        if set_out != self.afoot {
            self.afoot = set_out;
            for (foot, to) in feet.iter_mut().zip(&to) {
                // What is in the air comes down.
                let up = !set_out && foot.ankle.y > to.ankle.y + 0.02;
                foot.step = (set_out || up).then_some((
                    if set_out {
                        foot.ankle - to.ankle
                    } else {
                        foot.ankle
                    },
                    if set_out {
                        round(foot.yaw - to.yaw)
                    } else {
                        foot.yaw
                    },
                    if set_out { 1.0 } else { 0.0 },
                ));
            }
        }
        if self.afoot {
            for (foot, to) in feet.iter_mut().zip(&to) {
                let (off, awry, much) = foot.step.unwrap_or_default();
                let much = much * (-FALL_IN * dt).exp();
                *foot = Foot {
                    ankle: to.ankle + off * much,
                    yaw: to.yaw + awry * much,
                    step: Some((off, awry, much)),
                };
            }
            return;
        }
        let strays = [0, 1].map(|i| {
            let off = (to[i].ankle - feet[i].ankle).with_y(0.0).length();
            (off / STRAY).max(round(to[i].yaw - feet[i].yaw).abs() / AWRY)
        });
        let first = usize::from(strays[1] > strays[0]);
        for i in [first, 1 - first] {
            let other = feet[1 - i].step.is_some();
            let foot = &mut feet[i];
            // One at a time, unless they would fall over.
            if foot.step.is_none() && strays[i] > if other { 5.0 } else { 1.0 } {
                foot.step = Some((foot.ankle, foot.yaw, 0.0));
            }
            let Some((from, yaw, much)) = foot.step else {
                continue;
            };
            // A long one takes longer.
            let far = from.distance(to[i].ankle);
            let much = much + dt / (STEPS * (1.0 + far));
            let along = smooth(much);
            foot.ankle = from.lerp(to[i].ankle, along) + Vec3::Y * LIFT * (along * PI).sin();
            foot.yaw = yaw + round(to[i].yaw - yaw) * along;
            foot.step = (much < 1.0).then_some((from, yaw, much));
        }
    }

    /// Bends the legs so that the feet are where they were put.
    fn plant(&self, pose: &mut Pose) {
        let Some(feet) = &self.feet else {
            return;
        };
        let (at, round) = self.stands();
        let yaw = self.yaw.unwrap_or(0.0);
        let bones = self.stills().0.at(0.0);
        // Hips are no higher than legs reach from where the feet are, as they come up out of a lunge.
        let mut high: f32 = 0.0;
        for ([thigh, calf, foot, _], put) in LEGS.into_iter().zip(feet) {
            let long = bones[thigh].distance(bones[calf]) + bones[calf].distance(bones[foot]);
            let off = pose[thigh] - round.inverse() * (put.ankle - at);
            let most = ((long * UPRIGHT).powi(2) - off.with_y(0.0).length_squared()).max(0.0);
            high = high.max(off.y - most.sqrt());
        }
        let down = high * (1.0 - self.going.at.clamp(0.0, 1.0));
        for bone in Bone::ALL.into_iter().filter(|b| !on_ground(*b)) {
            pose[bone].y -= down;
        }
        for ([thigh, calf, foot, ball], put) in LEGS.into_iter().zip(feet) {
            let (hip, knee, ankle) = (pose[thigh], pose[calf], pose[foot]);
            // As the bones are, and not as what moved the hips left them. A gait is of two clips at
            // once, whose legs come out shorter, and keeps to that.
            let long = |a: Bone, b: Bone| {
                let (bone, here) = (bones[a].distance(bones[b]), pose[a].distance(pose[b]));
                bone + (here - bone) * self.going.at.clamp(0.0, 1.0)
            };
            let (upper, lower) = (long(thigh, calf), long(calf, foot));
            let mut way = round.inverse() * (put.ankle - at) - hip;
            way = way.clamp_length_max((upper + lower) * 0.999);
            let long = way.length().max(0.01);
            let along = way / long;
            let ahead = Quat::from_rotation_y(put.yaw - yaw);
            // The knee keeps to the side it was on, and that is never behind.
            let old = (knee - hip).reject_from((ankle - hip).normalize_or(Vec3::NEG_Y));
            let out = (old + ahead * Vec3::Z * 0.03)
                .reject_from(along)
                .normalize_or(Vec3::Z);
            let near = ((upper * upper - lower * lower + long * long) / (2.0 * long)).min(upper);
            pose[calf] = hip + along * near + out * (upper * upper - near * near).max(0.0).sqrt();
            let legs = Quat::from_rotation_y(self.turn.at + self.astride.at - yaw);
            let sole = legs.inverse() * (pose[ball] - ankle);
            pose[foot] = hip + way;
            pose[ball] = pose[foot] + ahead * sole;
        }
    }

    /// Lets the legs go on the way they were going while the rest of them faces whom they strike.
    fn stride(&mut self, dt: f32) {
        let mut to = 0.0;
        if self.cutting().is_some() && self.speed > 0.5 {
            to = round(self.pace.at.x.atan2(self.pace.at.y) - self.turn.at);
            // Not to and fro when it is about there.
            let past = if self.backward {
                ASTRIDE - 0.3
            } else {
                ASTRIDE
            };
            self.backward = to.abs() > past;
            if self.backward {
                to = round(to + PI);
            }
        } else if self.cutting().is_none() {
            self.backward = false;
        }
        let at = self.astride.at;
        self.astride.go(at + round(to - at), STRIDING, dt);
    }

    fn turn_with_blow(&mut self) {
        self.twist = self.cutting().map_or(0.0, |t| {
            let pose = self.body(t);
            let across = pose[Bone::UpperarmL] - pose[Bone::UpperarmR];
            let turned = (-across.z).atan2(across.x);
            (turned * TWIST).clamp(-TWISTS, TWISTS) * self.in_blow(t)
        });
        self.yaw = Some(self.turn.at + self.twist);
    }

    /// `went` is how much of `dt` the blow went on for.
    fn leave_trail(&mut self, dt: f32, went: f32) {
        for trace in &mut self.trail {
            trace.age += dt / TRAIL;
        }
        self.trail.retain(|trace| trace.age < 1.0);
        let Some(now) = self.cutting() else {
            return;
        };
        let (hand, blade) = (self.hand, self.blade);
        if now > DRAWN + CUT {
            if blade.is_some_and(|b| b.speed.length() > SEEN) {
                self.trace(0.0);
            }
            return;
        }
        for i in (0..TRACES).rev() {
            let ago = went * i as f32 / TRACES as f32;
            if now - ago < DRAWN {
                continue;
            }
            self.blow = Some(now - ago);
            self.turn_with_blow();
            let [to, way] = self.served(now - ago);
            self.hand.at = to;
            if let Some(blade) = &mut self.blade {
                blade.at = way;
            }
            self.trace(ago / TRAIL);
        }
        (self.hand, self.blade) = (hand, blade);
        self.blow = Some(now);
        self.turn_with_blow();
    }

    /// Notes where the blade is seen now, or was so long ago.
    fn trace(&mut self, age: f32) {
        if self.look == Look::Skeleton {
            let [hilt, tip, off] = crate::skeleton::blade(&self.stance());
            self.trail.push(Trace {
                hilt,
                tip,
                near: off.x > 0.0,
                age,
            });
            return;
        }
        let laid = arrange(&self.stance());
        let at = |piece: &Piece| laid.iter().find(|(_, p, _)| p.from == piece.from);
        if let (Some((sword, _, lay)), Some((body, ..))) = (at(&SWORD), at(&self.trunk().coat)) {
            self.trail.push(Trace {
                hilt: lay.root,
                tip: SWORD.place(lay, SWORD.tip),
                near: sword > body,
                age,
            });
        }
    }

    fn trunk(&self) -> &'static Trunk {
        self.stance().view.trunk()
    }

    /// How they stand, and how they go when they are slow.
    fn stills(&self) -> (Clip, Clip) {
        match self.look {
            Look::Operative | Look::Skeleton => (Clip::Idle, Clip::Walk),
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
            Look::Operative | Look::Skeleton => Clip::gaits(),
            Look::Zombie => &[Clip::DeadWalk, Clip::DeadRun],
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
        let mut pose = slow.at(self.phase).mix(&fast.at(self.phase), much);
        let stride = slow.stride() + (fast.stride() - slow.stride()) * much;
        if self.look == Look::Zombie {
            self.shamble(&mut pose);
            return (pose, stride * SHAMBLES);
        }
        let [upper, lower, hand] = [Bone::UpperarmL, Bone::LowerarmL, Bone::HandL];
        let (arm, fore) = (pose[lower] - pose[upper], pose[hand] - pose[lower]);
        let tucked = Vec3::new(
            arm.x * TUCKED[0],
            arm.y,
            if arm.z < 0.0 {
                arm.z * TUCKED[1]
            } else {
                arm.z
            },
        );
        pose[lower] = pose[upper] + tucked.normalize_or(Vec3::NEG_Y) * arm.length();
        pose[hand] = pose[lower] + fore;
        (pose, stride)
    }

    /// The dead have a bad leg, which they drag and roll over, and some hold their hands out.
    fn shamble(&self, pose: &mut Pose) {
        let bad = (self.seed / 2 % 2) as usize;
        let hips = pose[Bone::Pelvis];
        for (i, [thigh, calf, foot, ball]) in LEGS.into_iter().enumerate() {
            let (hip, knee, ankle) = (pose[thigh], pose[calf], pose[foot]);
            let (upper, lower) = (hip.distance(knee), knee.distance(ankle));
            let mut to = ankle;
            to.z = hips.z + (ankle.z - hips.z) * SHAMBLES;
            if i == bad {
                to.y = ankle.y.min(0.18 + (ankle.y - 0.18) * DRAGS);
            }
            let way = (to - hip).clamp_length_max((upper + lower) * 0.995);
            let long = way.length().max(0.01);
            let along = way / long;
            let near = ((upper * upper - lower * lower + long * long) / (2.0 * long)).min(upper);
            let out = (knee - hip + Vec3::Z * 0.05)
                .reject_from(along)
                .normalize_or(Vec3::Z);
            pose[calf] = hip + along * near + out * (upper * upper - near * near).max(0.0).sqrt();
            pose[ball] += hip + way - ankle;
            pose[foot] = hip + way;
        }
        let side = if bad == 0 { 1.0 } else { -1.0 };
        let roll = Quat::from_rotation_z(
            -side * ROLLS * (0.4 + (self.phase * TAU + bad as f32 * PI).cos()),
        );
        for bone in Bone::ALL.into_iter().filter(|b| upper(*b)) {
            pose[bone] = hips + roll * (pose[bone] - hips);
        }
        if self.seed.is_multiple_of(3) {
            let sway = (self.phase * TAU).sin() * 0.08;
            for (i, [_, arm, fore, hand]) in ARMS.into_iter().enumerate() {
                let side = if i == 0 { -1.0 } else { 1.0 };
                let long = pose[arm].distance(pose[fore]) + pose[fore].distance(pose[hand]);
                let to = REACHES * Vec3::new(-side, 1.0, 1.0) + Vec3::Y * sway * side;
                bend(
                    pose,
                    [arm, fore, hand],
                    to,
                    long,
                    Vec3::new(-side * 0.5, -1.0, 0.0),
                );
            }
        }
    }

    /// The tip of their blade from where they stand, along the world's axes.
    pub fn tip(&self) -> Vec3 {
        let pose = self.pose();
        let way = (pose[Bone::Blade] - pose[Bone::HandR]).normalize_or(Vec3::Z);
        Quat::from_rotation_y(self.yaw.unwrap_or(0.0)) * (pose[Bone::HandR] + way * BLADE)
    }

    /// Where the ground under each foot is in the picture, from the pixel they stand on.
    pub fn soles(&self) -> [Vec2; 2] {
        let pose = self.pose();
        let camera = self.camera();
        LEGS.map(|[_, _, foot, _]| camera.see(pose[foot].with_y(0.0)) - FOOT)
    }

    pub fn camera(&self) -> Camera {
        Camera::new(self.yaw.unwrap_or(0.0))
    }

    pub fn pose(&self) -> Pose {
        let mut pose = self.unplanted();
        self.plant(&mut pose);
        if let Some(t) = self.fell {
            pose = pose.mix(&self.end().at(t / self.end().seconds()), smooth(t / 0.2));
        }
        pose
    }

    fn lay_blow(&self, pose: &mut Pose, blow: &Pose, much: f32, lunge: f32) {
        let off = pose[Bone::Pelvis] - blow[Bone::Pelvis];
        let carry = off.with_y(off.y * (1.0 - lunge));
        for bone in Bone::ALL {
            let much = if upper(bone) { much } else { much * lunge };
            pose[bone] = pose[bone].lerp(blow[bone] + carry, much);
        }
    }

    /// As their clips and all that moves them have them, but for what keeps their feet in place.
    fn unplanted(&self) -> Pose {
        let still = self.stills().0;
        let going = self.going.at;
        let mut pose = still
            .at(self.idle / still.seconds())
            .mix(&self.gait().0, going);

        if let Some((clip, at, much, t)) = self.struck {
            let blow = clip.at((at / clip.seconds()).min(1.0));
            let much = much * (1.0 - smooth(t / FADES));
            self.lay_blow(&mut pose, &blow, much, LUNGE * (1.0 - going));
        }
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
            let mut lunge = LUNGE;
            if self.cutting().is_some() {
                blow = self.body(t);
                lunge = LUNGES;
                // The picture is turned with the chest, which so is turned no more by as much.
                let hips = blow[Bone::Pelvis];
                let back = Quat::from_rotation_y(-self.twist);
                for bone in Bone::ALL.into_iter().filter(|b| upper(*b)) {
                    blow[bone] = hips + back * (blow[bone] - hips);
                }
            }
            self.lay_blow(&mut pose, &blow, much, lunge * (1.0 - going));
        }

        if let Some((clip, at, t)) = self.flinched {
            recoil(&mut pose, clip, at, 1.0 - smooth(t / FADES));
        }
        if let Some((clip, t)) = self.flinch {
            recoil(&mut pose, clip, t, 1.0);
        }

        // A cut turns the body on its legs, and not the legs.
        let hips = pose[Bone::Pelvis];
        let round = Quat::from_rotation_y(self.astride.at - self.twist);
        for bone in LEGS.into_iter().flatten() {
            pose[bone] = hips + round * (pose[bone] - hips);
        }
        // Who is in a cut stands as it has them.
        let cut = self.cutting().map_or(0.0, |t| self.in_blow(t));
        let still = (1.0 - going) * (1.0 - cut);
        let mut rise = f32::INFINITY;
        for [thigh, calf, foot, ball] in LEGS {
            let long = pose[thigh].distance(pose[calf]) + pose[calf].distance(pose[foot]);
            let off = (pose[foot] - hips).with_y(0.0) * (APART - 1.0) * still;
            pose[foot] += off;
            pose[ball] += off;
            // Feet closer together are under hips that are higher, or else the knees would stay bent.
            let leg = pose[thigh] - pose[foot];
            let wide = leg.with_y(0.0).length();
            rise = rise.min(((long * UPRIGHT).powi(2) - wide * wide).max(0.0).sqrt() - leg.y);
        }
        for bone in Bone::ALL.into_iter().filter(|b| !on_ground(*b)) {
            pose[bone].y += rise.max(0.0) * still;
        }
        let easy =
            still * (1.0 - self.braced.at) * (1.0 - self.blow.map_or(0.0, |t| self.in_blow(t)));
        let by = Vec3::new(
            (self.idle * 0.9).sin() * SHIFT,
            ((self.idle * 2.1).sin() - 1.0) * BREATH,
            0.0,
        );
        for bone in Bone::ALL.into_iter().filter(|b| !on_ground(*b)) {
            pose[bone] += by * easy;
        }
        let braced = self.braced.at * still;
        if braced > 0.001 {
            let ahead = Quat::from_rotation_y(-self.twist) * Vec3::Z;
            let first = usize::from((pose[Bone::FootR] - pose[Bone::FootL]).dot(ahead) > 0.0);
            for (i, [_, _, foot, ball]) in LEGS.into_iter().enumerate() {
                let by = ahead * BRACED[usize::from(i != first)] * braced;
                pose[foot] += by;
                pose[ball] += by;
            }
            for bone in Bone::ALL.into_iter().filter(|b| !on_ground(*b)) {
                pose[bone].y -= LOWERED * braced;
            }
        }
        if self.cuts() {
            self.follow(&mut pose);
            self.arm(&mut pose);
        }

        // The body goes before the feet when it speeds up, and after them when it slows.
        let (sin, cos) = self.yaw.unwrap_or(0.0).sin_cos();
        let mine = |way: Vec2| Vec3::new(way.x * cos - way.y * sin, 0.0, way.x * sin + way.y * cos);
        let lean = mine(self.lean.at);
        for at in &mut pose.0 {
            *at += lean * at.y;
        }
        self.give(&mut pose, mine(self.knock.at));
        pose
    }

    /// Lets a body go over as far as it is knocked, and down as far as its knees have given.
    fn give(&self, pose: &mut Pose, knock: Vec3) {
        let over = Quat::from_scaled_axis(Vec3::new(knock.z, 0.0, -knock.x));
        let hips = pose[Bone::Pelvis];
        for bone in Bone::ALL.into_iter().filter(|b| upper(*b)) {
            pose[bone] = hips + over * (pose[bone] - hips);
        }
        let neck = pose[Bone::Neck];
        for bone in [Bone::Head, Bone::Face, Bone::Crown] {
            pose[bone] = neck + over * (pose[bone] - neck);
        }

        let down = Vec3::NEG_Y * self.sunk.at;
        for bone in Bone::ALL.into_iter().filter(|b| upper(*b)) {
            pose[bone] += down;
        }
        pose[Bone::Pelvis] += down;
        for [thigh, calf, foot, _] in LEGS {
            let (hip, knee, ankle) = (pose[thigh], pose[calf], pose[foot]);
            let long = hip.distance(knee) + knee.distance(ankle);
            // How far a knee is off the straight line, by how far apart its ends are.
            let off = |hip: Vec3| {
                let much = (hip.distance(ankle) / long).min(1.0);
                (1.0 - much * much).sqrt() * long / 2.0
            };
            let out = (off(hip + down) - off(hip)) * Vec3::Z;
            pose[thigh] = hip + down;
            pose[calf] = knee + down / 2.0 + out;
        }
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
            who: (self.seed % 31 * 7 + self.seed / 31) as u8 % 8,
            ..Head::default()
        }
    }

    pub(crate) fn stance(&self) -> Stance {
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
            hips: self.hips.unwrap_or(View::after(None, yaw)),
            chest: self.chest,
            tread: self.legs.unwrap_or(Tread::after(None, yaw)),
            ..Stance::new(self.look, self.pose(), yaw)
        }
    }

    pub fn draw(&self) -> Cell {
        let mut cell = Cell::default();
        cell.smear(&self.trail, false);
        paint(&mut cell, &self.stance());
        cell.smear_before(&self.trail);
        cell
    }
}

/// Moves a body from the hips up as a clip does from how it began, with each bone as long as it was.
fn recoil(pose: &mut Pose, clip: Clip, t: f32, much: f32) {
    let (first, now) = (clip.at(0.0), clip.at(t / clip.seconds()));
    // The clip does not end quite as it began.
    let much = much * smooth((clip.seconds() - t) / 0.15);
    let was = *pose;
    for bone in Bone::ALL.into_iter().filter(|b| upper(*b)) {
        let Some(from) = bone.parent() else {
            continue;
        };
        let way = was[bone] - was[from];
        let by = (now[bone] - now[from]) - (first[bone] - first[from]);
        pose[bone] = pose[from] + (way + by * much).normalize_or(way) * way.length();
    }
}

/// Where a pose has the sword hand from its shoulder, in lengths of the arm, and the way the blade points.
fn bears(pose: &Pose) -> [Vec3; 2] {
    let [shoulder, elbow, hand] = [Bone::UpperarmR, Bone::LowerarmR, Bone::HandR].map(|b| pose[b]);
    let long = shoulder.distance(elbow) + elbow.distance(hand);
    [
        (hand - shoulder) / long,
        (pose[Bone::Blade] - hand).normalize_or(Vec3::Z),
    ]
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

    use glam::Vec3Swizzles;

    use super::*;
    use crate::draw::{BOOT, CALF, COLORS, FOREARM, HAND, HEIGHT, Part, THIGH, UPPERARM, WIDTH};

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
                for back in [false, true] {
                    a.strike();
                    assert_eq!(a.back, back);
                    let (mut swept, mut last) = (0.0, None);
                    for _ in 0..27 {
                        a.step(DT, Vec2::ZERO, yaw);
                        if let Some(new) = a.trail.last().filter(|t| t.age == 0.0) {
                            let way = new.tip - new.hilt;
                            swept += last.map_or(0.0, |was: Vec2| was.perp_dot(way).abs() / 2.0);
                            last = Some(way);
                        }
                    }
                    assert!(swept > 2700.0, "{swept} at {yaw}, turned {turned}, {back}");
                }
            }
        }
    }

    #[test]
    fn a_blow_knocks_them_the_way_it_goes_and_they_come_back() {
        for look in Look::ALL {
            let mut a = Actor::new(look, 0);
            a.step(DT, Vec2::ZERO, 1.0);
            let still = a.pose();
            // Along x, for one who faces another way.
            a.hit(Vec2::X);
            let mut most: f32 = 0.0;
            for _ in 0..60 {
                a.step(DT, Vec2::ZERO, 1.0);
                let pose = a.pose();
                let off = Quat::from_rotation_y(1.0) * (pose[Bone::Neck] - pose[Bone::Pelvis]);
                let was = Quat::from_rotation_y(1.0) * (still[Bone::Neck] - still[Bone::Pelvis]);
                most = most.max((off - was).x);
            }
            assert!((0.12..0.4).contains(&most), "{look:?} {most}");
            assert!(a.knock.at.length() < 0.01 && a.sunk.at.abs() < 0.005);
        }
    }

    #[test]
    fn nobody_strikes_or_takes_a_blow_the_same_way_each_time() {
        let mut z = Actor::new(Look::Zombie, 0);
        z.step(DT, Vec2::ZERO, 0.0);
        let (mut blows, mut flinches) = (Vec::new(), Vec::new());
        for _ in 0..6 {
            z.strike();
            blows.push(z.attack().0);
            assert!((0.05..0.6).contains(&z.lands()), "{}", z.lands());
        }
        for _ in 0..6 {
            z.hit(Vec2::NEG_Y);
            flinches.push(z.flinch.unwrap().0);
        }
        for clip in [Clip::DeadBite, Clip::DeadScratch] {
            assert!(blows.contains(&clip), "{clip:?}");
        }
        for clip in [Clip::HitChest, Clip::HitHead, Clip::HitStomach] {
            assert!(flinches.contains(&clip), "{clip:?}");
        }
        // They face +z, and their left is +x, as it is of every clip.
        z.hit(Vec2::NEG_X);
        assert_eq!(z.flinch.unwrap().0, Clip::HitLeft);
        z.hit(Vec2::X);
        assert_eq!(z.flinch.unwrap().0, Clip::HitRight);
    }

    #[test]
    fn who_flinches_keeps_their_bones() {
        for clip in [
            Clip::HitChest,
            Clip::HitHead,
            Clip::HitStomach,
            Clip::HitLeft,
        ] {
            let was = Clip::DeadWalk.at(0.3);
            let mut most: f32 = 0.0;
            for i in 0..=30 {
                let mut now = was;
                recoil(&mut now, clip, clip.seconds() * i as f32 / 30.0, 1.0);
                for bone in Bone::ALL.into_iter().filter(|b| upper(*b)) {
                    let long = |p: &Pose| p[bone].distance(p[bone.parent().unwrap()]);
                    assert!((long(&now) - long(&was)).abs() < 0.001, "{clip:?}");
                    most = most.max(now[bone].distance(was[bone]));
                }
            }
            assert!(most > 0.03, "{clip:?} {most}");
        }
    }

    #[test]
    fn a_stop_is_taken_in_the_knees_with_the_feet_where_they_were() {
        let mut a = Actor::new(Look::Operative, 0);
        let (mut at, mut sank) = (0.0, 0.0_f32);
        for i in 0..160 {
            at += if i < 80 { 6.6 * DT } else { 0.0 };
            a.step(DT, Vec2::new(0.0, at), 0.0);
            assert!(!(30..=75).contains(&i) || a.sunk.at.abs() < 0.01);
            sank = sank.max(a.sunk.at);
        }
        assert!((0.04..=SUNK).contains(&sank), "{sank}");
        assert!(a.sunk.at.abs() < 0.005);
        let mut low = a.pose();
        let was = low;
        a.sunk.at = 0.1;
        a.give(&mut low, Vec3::ZERO);
        for [thigh, calf, foot, _] in LEGS {
            assert_eq!(low[foot], was[foot]);
            let long = |p: &Pose| p[thigh].distance(p[calf]) + p[calf].distance(p[foot]);
            assert!((long(&low) - long(&was)).abs() < 0.05);
        }
    }

    /// What is painted against the bones themselves, from every side.
    #[test]
    fn a_blade_is_carried_low_and_goes_before_or_behind_them_as_it_does_in_life() {
        for (speed, strikes) in [(0.0, false), (3.4, false), (6.6, false), (0.0, true)] {
            for side in 0..16 {
                let yaw = side as f32 * TAU / 16.0;
                let way = Vec2::new(yaw.sin(), yaw.cos());
                let mut a = Actor::new(Look::Operative, 0);
                for i in 0..120 {
                    if strikes && i == 60 {
                        a.strike();
                    }
                    a.step(DT, way * speed * DT * i as f32, yaw);
                    if i < 60 {
                        continue;
                    }
                    let (p, camera) = (a.pose(), a.camera());
                    let what = format!("at {speed} from {side}, {i}");
                    let blade = p[Bone::Blade] - p[Bone::HandR];
                    if !strikes {
                        assert!(p[Bone::HandR].y < p[Bone::UpperarmR].y - 0.25, "{what}");
                        assert!(blade.z > 0.0 && blade.x < 0.0, "{what}");
                    }

                    let laid = arrange(&a.stance());
                    let at = |from| laid.iter().find(|(_, piece, _)| piece.from == from);
                    let (sword, _, lay) = at(SWORD.from).unwrap();
                    let seen = camera.see(p[Bone::Blade]) - camera.see(p[Bone::HandR]);
                    assert!(lay.along.angle_to(seen).abs() < 0.02, "{what}");
                    // All of the blade is well to one side of all of the chest, or it is not told.
                    let chest = [Bone::UpperarmL, Bone::UpperarmR, Bone::ThighL, Bone::ThighR]
                        .map(|b| camera.depth(p[b]));
                    let ends =
                        [0.0, 0.75].map(|m| camera.depth(p[Bone::HandR] + blade.normalize() * m));
                    let (body, ..) = at(a.trunk().coat.from).unwrap();
                    let (low, high) = (f32::min, f32::max);
                    if ends[0].min(ends[1]) > chest.into_iter().fold(f32::MIN, high) {
                        assert!(sword > body, "{what} is behind");
                    }
                    if ends[0].max(ends[1]) < chest.into_iter().fold(f32::MAX, low) {
                        assert!(sword < body, "{what} is before");
                    }
                }
            }
        }
    }

    #[test]
    fn a_blade_is_held_across_the_palm_in_a_closed_fist() {
        let skin = [7, 8].map(|own| Part::Arm as u8 * COLORS as u8 + own);
        let gear = Part::Gear as u8;
        for speed in [0.0, 1.0, 2.5, 3.4, 6.6] {
            for side in 0..16 {
                let yaw = side as f32 * TAU / 16.0;
                let way = Vec2::new(yaw.sin(), yaw.cos());
                let mut a = Actor::new(Look::Operative, 0);
                for i in 0..140 {
                    a.step(DT, way * speed * DT * i as f32, yaw);
                    if i < 80 || i % 6 > 0 {
                        continue;
                    }
                    let what = format!("at {speed} from {side}, {i}");
                    let p = a.pose();
                    let fore = p[Bone::HandR] - p[Bone::LowerarmR];
                    let off = fore.angle_between(p[Bone::Blade] - p[Bone::HandR]);
                    assert!((0.52..1.05).contains(&off), "{off} {what}");

                    let laid = arrange(&a.stance());
                    let (sword, _, lay) = laid.iter().find(|l| l.1.from == SWORD.from).unwrap();
                    let (hand, _, held) = laid.iter().find(|l| l.2.round.is_some()).unwrap();
                    let fist = held.round.unwrap();
                    assert!(fist.at.distance(lay.root) < 0.01, "{what}");
                    let cell = a.draw();
                    let at = |p: Vec2| cell.at(p.x as usize, p.y as usize);
                    if at(fist.at) / COLORS as u8 == gear {
                        assert!(hand < sword, "the handle is over the fist {what}");
                    }
                    let behind = at(fist.at - lay.along * 7.0);
                    if skin.contains(&at(fist.at)) {
                        assert!(
                            behind / COLORS as u8 != gear,
                            "the handle sticks out {what}"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn a_jacket_neither_changes_sides_nor_flickers_as_they_run_straight_on() {
        for speed in [1.0, 2.5, 3.4, 5.0, 6.6] {
            for side in 0..24 {
                let yaw = side as f32 * TAU / 24.0;
                let way = Vec2::new(yaw.sin(), yaw.cos());
                let mut a = Actor::new(Look::Operative, 0);
                let mut last: Option<(View, f32)> = None;
                for i in 0..130 {
                    a.step(DT, way * speed * DT * i as f32, yaw);
                    if i < 60 {
                        continue;
                    }
                    let (cell, view) = (a.draw(), a.stance().view);
                    let many = |own: u8| {
                        let color = Part::Coat as u8 * COLORS as u8 + own;
                        cell.0.iter().filter(|c| **c == color).count() as f32
                    };
                    let bright = many(6) / (many(6) + many(4)).max(1.0);
                    if let Some((was, before)) = last {
                        let what = format!("at {speed} from {side}, {i}");
                        assert!(view == was, "{what}");
                        let off = (bright - before).abs();
                        assert!(off < 0.14 || !crate::draw::painted(), "{off} {what}");
                    }
                    last = Some((view, bright));
                }
            }
        }
    }

    #[test]
    fn a_cut_goes_to_whom_they_face_and_the_legs_go_on_their_way() {
        for way in [0.0f32, 1.2, 2.4, PI, -1.2] {
            let along = Vec2::new(way.sin(), way.cos());
            let mut a = Actor::new(Look::Operative, 0);
            let mut at = Vec2::ZERO;
            let mut go = |a: &mut Actor, yaw: f32| {
                at += along * 6.6 * DT;
                a.step(DT, at, yaw);
            };
            for _ in 0..60 {
                go(&mut a, way);
            }
            a.strike();
            while a.lands() > 0.0 {
                go(&mut a, 0.0);
            }
            let tip = a.tip();
            let off = tip.x.atan2(tip.z).abs();
            assert!(off < 0.9, "the blade is {off} off, running {way}");
            let mut apart = Vec2::ZERO;
            for _ in 0..8 {
                go(&mut a, 0.0);
                let pose = a.pose();
                let to =
                    Quat::from_rotation_y(a.yaw.unwrap()) * (pose[Bone::FootL] - pose[Bone::FootR]);
                let (ahead, side) = (to.xz().dot(along), to.xz().perp_dot(along));
                apart = apart.max(Vec2::new(ahead.abs(), side.abs()));
            }
            assert!(
                apart.x > apart.y,
                "the feet go {apart} along and across, running {way}"
            );
        }
    }

    #[test]
    fn from_every_side_a_cut_comes_down_and_is_quicker_than_the_rest_of_it() {
        for side in 0..16 {
            for speed in [0.0, 3.4, 6.6] {
                let yaw = side as f32 * TAU / 16.0;
                let mut a = Actor::new(Look::Operative, 0);
                let mut at = Vec2::ZERO;
                let mut go = |a: &mut Actor| {
                    at += Vec2::new(yaw.sin(), yaw.cos()) * speed * DT;
                    a.step(DT, at, yaw);
                    let pose = a.pose();
                    let way = (pose[Bone::Blade] - pose[Bone::HandR]).normalize();
                    let tip = a.camera().see(pose[Bone::HandR] + way * BLADE);
                    (Quat::from_rotation_y(a.yaw.unwrap()) * way, tip.y)
                };
                for _ in 0..60 {
                    go(&mut a);
                }
                for again in 0..3 {
                    let what = format!("cut {again} from side {side} at {speed}");
                    a.strike();
                    let (mut was, _) = go(&mut a);
                    let [mut drawn, mut cut] = [0.0f32; 2];
                    let mut seen = Vec::new();
                    for _ in 0..26 {
                        let (way, tip) = go(&mut a);
                        let went = way.angle_between(was);
                        was = way;
                        match a.blow.unwrap() {
                            t if t <= DRAWN => drawn = drawn.max(went),
                            t if t <= DRAWN + CUT => {
                                cut = cut.max(went);
                                seen.push(tip);
                            }
                            _ => {}
                        }
                    }
                    assert!(
                        drawn < cut * 0.8,
                        "{what} is drawn at {drawn} and cut at {cut}"
                    );
                    let fell = seen.last().unwrap() - seen[0];
                    assert!(fell > 25.0, "{what} comes down {fell}");
                }
            }
        }
    }

    #[test]
    fn a_cut_runs_on_and_waits_blade_up_for_the_next_and_then_lowers_it() {
        for speed in [0.0, 6.6] {
            let mut a = Actor::new(Look::Operative, 0);
            let mut at = 0.0;
            let mut go = |a: &mut Actor| {
                at += speed * DT;
                a.step(DT, Vec2::new(0.0, at), 0.0);
                a.blade.unwrap().at
            };
            for _ in 0..60 {
                go(&mut a);
            }
            for back in [false, true, false] {
                a.strike();
                assert_eq!(a.back, back);
                let mut was = a.blade.unwrap().at;
                let mut fast = 0.0;
                for i in 0..50 {
                    let now = go(&mut a);
                    let turned = now.angle_between(was).to_degrees();
                    // It never stops as if it had met a wall.
                    if a.blow.is_some_and(|t| t > DRAWN + CUT / 2.0) && a.bites <= 0.0 {
                        assert!(turned > fast * 0.5 - 1.0, "{turned} after {fast} at {i}");
                    }
                    (was, fast) = (now, turned);
                }
                assert!(was.y > 0.0 && was.z > 0.7, "{was} waits at {speed}");
            }
            for _ in 0..90 {
                go(&mut a);
            }
            let rests = go(&mut a);
            assert!(rests.y < 0.0 && rests.z > 0.3, "{rests} rests at {speed}");
            a.strike();
            assert!(!a.back);
        }
    }

    #[test]
    fn nobody_is_cut_off_by_the_edge_of_their_cell() {
        // The tallest and broadest there is.
        for (look, seed) in Look::ALL
            .into_iter()
            .flat_map(|look| [(look, 0), (look, 1)])
        {
            for eighth in 0..8 {
                let yaw = eighth as f32 * TAU / 8.0;
                let way = Vec2::new(yaw.sin(), yaw.cos());
                for speed in [0.0, 1.0, 3.4, 6.6] {
                    for (act, blow, fall) in [
                        ("at a pace", false, false),
                        ("in a blow", true, false),
                        ("falling", false, true),
                    ] {
                        let mut a = Actor::new(look, seed);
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
                    let leg = limb > 2;
                    let near = if leg {
                        a.stance().tread.left_near
                    } else {
                        !lay.over
                    };
                    Some((limb, (side == 0) == near))
                });
                let Some(limb) = found else { continue };
                let past = ends.entry(limb).or_default();
                // Toes change sides as they pass the camera, so a boot is followed by its ankle.
                past.push(if limb.0 == 5 {
                    lay.root
                } else {
                    piece.place(&lay, piece.tip)
                });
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
            ("starting and stopping", 8.0, |t| {
                (if (1.0..2.0).contains(&t) { 3.4 } else { 0.0 }, 1.5, false)
            }),
            ("turning", 13.0, |t| {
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
            // As fast as the horde comes.
            (Look::Zombie, 2.5),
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

    /// Where the boots are drawn against the ground, in pixels, the left and then the right.
    fn boots(a: &Actor, at: Vec2) -> [Vec2; 2] {
        let laid = arrange(&a.stance());
        let eye = Camera::new(0.0);
        let ground = eye.see(Vec3::new(at.x, 0.0, at.y)) - crate::draw::FOOT;
        let left = a.stance().tread.left_near;
        std::array::from_fn(|i| {
            let far = usize::from((i == 0) != left);
            laid.iter()
                .find(|(_, p, _)| p.from == BOOT[far].from)
                .unwrap()
                .2
                .root
                + ground
        })
    }

    #[test]
    fn who_stands_to_cut_has_a_foot_on_the_ground_and_each_leg_stays_itself() {
        for side in 0..16 {
            let yaw = side as f32 * TAU / 16.0;
            let mut a = Actor::new(Look::Operative, 3);
            let (mut slid, mut stepped) = (0.0_f32, 0.0_f32);
            a.step(DT, Vec2::ZERO, yaw);
            let left = a.stance().tread.left_near;
            let mut old = boots(&a, Vec2::ZERO);
            for i in 0..200 {
                if i % 28 == 20 && i < 120 {
                    a.strike();
                }
                // To one and then to another, and back.
                let foe = if (48..104).contains(&i) { 0.5 } else { 0.0 };
                a.step(DT, Vec2::ZERO, yaw + foe);
                let now = boots(&a, Vec2::ZERO);
                let went = [0, 1].map(|foot| now[foot].distance(old[foot]));
                slid = slid.max(went[0].min(went[1]));
                stepped = stepped.max(went[0].max(went[1]));
                old = now;
                let round = Camera::new(a.turn.at).facing.sin().abs();
                assert!(
                    a.stance().tread.left_near == left || round > 0.5,
                    "side {side}: the legs changed places at {i}"
                );
            }
            assert!(slid < 0.1, "side {side}: both feet slid {slid} pixels");
            assert!(
                stepped < 11.0,
                "side {side}: a foot went {stepped} pixels at once"
            );
        }
    }
    #[derive(Clone, Copy, Debug)]
    enum Act {
        Strike,
        Hit,
        Fall,
    }

    type Scene = (f32, f32, &'static [(usize, Act)]);

    #[test]
    fn whatever_they_do_the_clothes_face_as_the_bones_do_and_nothing_snaps() {
        use Act::*;
        let scenes: [Scene; 12] = [
            (0.0, 0.0, &[]),
            (0.0, 3.0, &[]),
            (1.0, 0.0, &[]),
            (2.5, 3.0, &[]),
            (3.4, 0.0, &[(70, Strike), (98, Strike)]),
            (0.0, 0.0, &[(60, Strike), (88, Strike), (116, Strike)]),
            (0.0, 0.0, &[(60, Strike), (120, Strike), (180, Strike)]),
            (0.0, 0.0, &[(60, Strike), (74, Hit)]),
            (2.5, 0.0, &[(60, Hit), (68, Strike)]),
            (0.0, 0.0, &[(60, Hit), (70, Hit), (80, Hit)]),
            (0.0, 0.0, &[(60, Strike), (75, Fall)]),
            (0.0, 0.0, &[(60, Fall)]),
        ];
        let off = |view: View, yaw: f32| {
            (0..180)
                .map(|by| (by as f32).to_radians())
                .find(|by| {
                    [-by, *by]
                        .iter()
                        .any(|by| View::after(None, yaw + by) == view)
                })
                .unwrap_or(PI)
        };
        for look in Look::ALL {
            for (speed, spin, acts) in scenes {
                for start in 0..24 {
                    let mut yaw = (start % 8) as f32 * TAU / 8.0 + 0.03;
                    let mut a = Actor::new(look, start / 8);
                    let mut at = Vec2::ZERO;
                    let mut last: Option<Pose> = None;
                    for i in 0..230 {
                        let fallen = acts.iter().any(|(t, act)| matches!(act, Fall) && i >= *t);
                        yaw += if i > 60 { spin * DT } else { 0.0 };
                        at +=
                            Vec2::new(yaw.sin(), yaw.cos()) * if fallen { 0.0 } else { speed * DT };
                        for (_, act) in acts.iter().filter(|(t, _)| *t == i) {
                            match act {
                                Strike => a.strike(),
                                Hit => a.hit(Vec2::from_angle(start as f32)),
                                Fall => a.fall(),
                            }
                        }
                        a.step(DT, at, yaw);
                        let (stance, pose) = (a.stance(), a.pose());
                        let struck = a.blow.is_some() || a.flinch.is_some() || a.fell.is_some();
                        let most = if struck { 0.4 } else { 0.55 };
                        let told = || format!("{look:?} {acts:?} at {speed}, start {start}, {i}");
                        for (what, view, [left, right]) in [
                            ("jacket", stance.view, [Bone::ClavicleL, Bone::ClavicleR]),
                            ("trousers", stance.hips, [Bone::ThighL, Bone::ThighR]),
                        ] {
                            let off = off(view, stance.yaw + faces_of(&pose, left, right));
                            assert!(off < most, "{what} {off} off: {}", told());
                        }
                        if let Some(last) = last.filter(|_| i > 50) {
                            for bone in Bone::ALL {
                                let went = pose[bone].distance(last[bone]);
                                let most = match (a.blow.is_some(), look) {
                                    (false, _) => 0.25,
                                    (true, Look::Zombie) => 0.5,
                                    (true, _) => 0.6,
                                };
                                assert!(went < most, "{} {went}: {}", bone.name(), told());
                            }
                        }
                        last = Some(pose);
                    }
                }
            }
        }
    }

    #[test]
    fn the_back_bends_with_an_arm_that_reaches_past_its_clip() {
        let bent = |steep: f32| {
            let mut a = Actor::new(Look::Operative, 0);
            a.step(DT, Vec2::ZERO, 0.0);
            a.strike();
            a.blow = Some(DRAWN + CUT);
            a.steep = steep;
            a.turn_with_blow();
            a.hand.at = a.served(DRAWN + CUT)[0];
            let pose = a.unplanted();
            (pose[Bone::Neck] - pose[Bone::Pelvis]).normalize()
        };
        let plain = bent(0.0);
        for steep in [-1.3, 1.3] {
            let off = bent(steep).angle_between(plain);
            assert!((0.08..0.65).contains(&off), "{steep}: {off}");
        }
    }
}
