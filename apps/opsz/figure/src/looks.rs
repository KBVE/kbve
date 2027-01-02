//! Which pieces someone is put together from, in what order, and their colours.

use std::f32::consts::{FRAC_PI_2, FRAC_PI_3, PI};

use glam::{Quat, Vec2, Vec3};

use crate::draw::*;
use crate::head::{self, HEART, Head, SHADES};
use crate::light::{self, Light, in_view};
use crate::rig::{ARMS, Bone, LEGS, Pose};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Look {
    Operative,
    Zombie,
    Skeleton,
}

impl Look {
    pub const ALL: [Look; 3] = [Look::Operative, Look::Zombie, Look::Skeleton];
}

/// The art's own colours, from nothing on, and then three for the plain cloth under clothes.
const ART: [u32; 15] = [
    0, 0x32163e, 0x432151, 0x73265f, 0xab1d63, 0xd1497d, 0xfa2a7b, 0xea94cb, 0xffc9e0, 0xffffff,
    0x42a2ff, 0x48d6ff, 0x4b4f63, 0x666c84, 0x8b92aa,
];

/// A scheme: for each part, the colours that are not as the art has them.
type Scheme = [&'static [(usize, u32)]; PARTS];

const SICK: [(usize, u32); 2] = [(7, 0x6f8f5e), (8, 0xa3bd7f)];
const ASHEN: [(usize, u32); 2] = [(7, 0x7c8798), (8, 0xb0bcc4)];

const IVORY: [(usize, u32); 5] = [
    (1, 0x54424f),
    (2, 0x94826f),
    (3, 0xcdbb98),
    (4, 0xf3e9cb),
    (6, 0xff4a3c),
];
const OLD: [(usize, u32); 5] = [
    (1, 0x3f2c2b),
    (2, 0x77583f),
    (3, 0xa98659),
    (4, 0xd6b982),
    (6, 0xffb13c),
];
const MOSSY: [(usize, u32); 5] = [
    (1, 0x35403f),
    (2, 0x6b7a5c),
    (3, 0xa3ab82),
    (4, 0xd8dbb9),
    (6, 0x6cf0c2),
];

/// The first three are for the living and the last three for the dead.
pub const SCHEMES: [Scheme; 6] = [
    [&[], &[], &[], &[], &IVORY, &[]],
    [
        &[(2, 0x3a2a20), (3, 0x6b4630), (1, 0x2a1c18)],
        &[
            (4, 0x1565a0),
            (5, 0x6cc4ee),
            (6, 0x1f9be0),
            (10, 0xffa62e),
            (11, 0xffd35c),
        ],
        &[],
        &[(1, 0x1b2340), (2, 0x2a3560), (10, 0xffa62e), (11, 0xffd35c)],
        &IVORY,
        &[(10, 0xffa62e), (11, 0xffd35c)],
    ],
    [
        &[
            (2, 0x1f1a24),
            (3, 0x3a3040),
            (1, 0x17131b),
            (7, 0x9a5f45),
            (8, 0xc98a63),
        ],
        &[
            (4, 0xb5720f),
            (5, 0xffe08a),
            (6, 0xf7b52c),
            (7, 0x9a5f45),
            (8, 0xc98a63),
        ],
        &[(7, 0x9a5f45), (8, 0xc98a63)],
        &[(1, 0x22301f), (2, 0x354a30)],
        &IVORY,
        &[],
    ],
    [
        &[
            (1, 0x241c22),
            (2, 0x33282e),
            (3, 0x4d3c40),
            (7, 0x6f8f5e),
            (8, 0xa3bd7f),
            (9, 0xffe04a),
        ],
        &[
            (1, 0x2b2530),
            (2, 0x3b3340),
            (4, 0x5d4a52),
            (5, 0x8d3038),
            (6, 0x8a7076),
            (7, 0x6f8f5e),
            (8, 0xa3bd7f),
            (10, 0x8d3038),
            (11, 0xa83a3c),
        ],
        &SICK,
        &[(1, 0x252a38), (2, 0x343c50), (10, 0x8d3038), (11, 0x8d3038)],
        &IVORY,
        &[],
    ],
    [
        &[
            (1, 0x2b2018),
            (2, 0x46341f),
            (3, 0x6a5030),
            (7, 0x7c8798),
            (8, 0xb0bcc4),
            (9, 0xffe04a),
        ],
        &[
            (1, 0x22282c),
            (2, 0x30393f),
            (4, 0x3f5a66),
            (5, 0x8d3038),
            (6, 0x5f8291),
            (7, 0x7c8798),
            (8, 0xb0bcc4),
            (10, 0x8d3038),
            (11, 0xa83a3c),
        ],
        &ASHEN,
        &[(1, 0x33291f), (2, 0x4a3c2c), (10, 0x8d3038), (11, 0x8d3038)],
        &OLD,
        &[],
    ],
    [
        &[
            (1, 0x1c1c20),
            (2, 0x2b2b30),
            (3, 0x45454c),
            (7, 0x6f8f5e),
            (8, 0xa3bd7f),
            (9, 0xffe04a),
        ],
        &[
            (1, 0x2a1d18),
            (2, 0x3a2a22),
            (4, 0x7d4526),
            (5, 0x8d1f28),
            (6, 0xb06a38),
            (7, 0x6f8f5e),
            (8, 0xa3bd7f),
            (10, 0x8d1f28),
            (11, 0xa83a3c),
        ],
        &SICK,
        &[(1, 0x22262a), (2, 0x343a3f), (10, 0x8d1f28), (11, 0x8d1f28)],
        &MOSSY,
        &[],
    ],
];

/// A colour, a part of the way to white.
fn lighter(rgb: u32, part: u32) -> u32 {
    [16, 8, 0].iter().fold(0, |all, at| {
        let light = (rgb >> at) & 255;
        all | (light + (255 - light) / part) << at
    })
}

/// Every scheme, a row each, as RGBA: the colours of each part in turn.
pub fn palette() -> Vec<u8> {
    let mut out = Vec::new();
    for scheme in SCHEMES {
        for (i, part) in scheme.into_iter().enumerate() {
            for color in 0..COLORS {
                let own = part.iter().find(|(c, _)| *c == color).map(|(_, rgb)| *rgb);
                let mut rgb = own.or(ART.get(color).copied()).unwrap_or(0);
                // The air a blade went through is paler than the blade.
                if i == Part::Gear as usize && (AIR..AIR + 3).contains(&(color as u8)) {
                    let blade = part
                        .iter()
                        .find(|(c, _)| *c == 11)
                        .map_or(ART[11], |(_, rgb)| *rgb);
                    rgb = [blade, lighter(blade, 2), lighter(blade, 1)][color - AIR as usize];
                }
                if i == Part::Gear as usize && color == HANDLE {
                    rgb = lighter(rgb, 3);
                }
                out.extend_from_slice(&rgb.to_be_bytes()[1..]);
                out.push(255);
            }
        }
    }
    out
}

fn between(a: u32, b: u32, t: f32) -> u32 {
    [16, 8, 0].iter().fold(0, |all, at| {
        let [a, b] = [a, b].map(|c| ((c >> at) & 255) as f32);
        all | ((a + (b - a) * t) as u32) << at
    })
}

fn shining(rgb: u32, much: f32) -> u32 {
    [16, 8, 0].iter().fold(0, |all, at| {
        let own = ((rgb >> at) & 255) as f32;
        all | ((own * much + 10.0 * much).min(255.0) as u32) << at
    })
}

const IRISES: [u32; 6] = [0x2fb4e8, 0x4fae5a, 0x8a5424, 0xffe04a, 0xffe04a, 0xffe04a];

fn face_colors(scheme: usize) -> [u32; SHADES] {
    let of = |color: usize| {
        let own = SCHEMES[scheme][Part::Head as usize];
        own.iter()
            .find(|(own, _)| *own == color)
            .map_or(ART[color], |(_, rgb)| *rgb)
    };
    let [dark, low, hair, lip, shade, skin] = [1, 2, 3, 5, 7, 8].map(of);
    let lip = between(lip, shade, 0.25);
    let skins = [
        between(shade, dark, 0.55),
        between(shade, dark, 0.26),
        shade,
        between(shade, skin, 0.6),
        skin,
        between(skin, 0xfff6e8, 0.5),
    ];
    let hairs = [dark, low, hair, shining(hair, 1.35), shining(hair, 1.9)];
    let iris = IRISES[scheme];
    let mut all = [0; SHADES];
    let mut put = |from: u8, colors: &[u32]| {
        all[usize::from(from)..][..colors.len()].copy_from_slice(colors);
    };
    put(head::SKIN, &skins);
    put(head::HAIR, &hairs);
    put(
        head::IRIS,
        &[between(iris, dark, 0.3), between(iris, 0xffffff, 0.15)],
    );
    put(
        head::LIP,
        &[between(lip, dark, 0.6), between(lip, dark, 0.2), lip],
    );
    put(head::LASH, &[between(dark, 0, 0.3)]);
    put(head::DIM, &[0xb9a9b8, 0xf6f1ee]);
    put(head::BLUSH, &skins.map(|rgb| between(rgb, lip, 0.24)));
    put(head::MAW, &[0x2a0e16, 0xd8cfa8]);
    put(head::EMBER, &[iris, 0xfff6c0]);
    put(head::SORE, &[0x6e1f28, 0xa83a3c]);
    all
}

pub fn face_palette() -> Vec<u8> {
    (0..SCHEMES.len())
        .flat_map(face_colors)
        .flat_map(|rgb| {
            let [_, r, g, b] = rgb.to_be_bytes();
            [r, g, b, 255]
        })
        .collect()
}

/// How far down a foot slopes from its ankle to its ball when it stands flat.
const SOLE: f32 = 0.54;
const HEEL: Vec2 = Vec2::new(0.056, 0.018);
const TOES_PAST: f32 = 0.035;
/// How near to upright a head is to be shown as quite so, as a cosine.
const UPRIGHT: f32 = 0.96;

/// What the skeleton says of a bone: the way it points on screen, and how much of its length
/// is seen, against one that hangs straight down.
pub(crate) fn aim(camera: &Camera, a: Vec3, b: Vec3, least: f32) -> (Vec2, f32) {
    let seen = camera.see(b) - camera.see(a);
    let full = a.distance(b) * SCALE * TILT.cos();
    (
        seen.try_normalize().unwrap_or(Vec2::Y),
        (seen.length() / full.max(0.01)).hypot(least).min(1.0),
    )
}

/// The pieces for a way of facing, and whether they are turned over.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct View {
    side: Side,
    pub(crate) over: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Side {
    Front,
    Flank,
    Back,
}

/// How much further round than where the view changes one has to go for it to change back.
const KEEP: f32 = 0.09;

impl View {
    fn of(facing: f32) -> Self {
        let side = if facing.abs() < FRAC_PI_3 {
            Side::Front
        } else if facing.abs() < 2.0 * FRAC_PI_3 {
            Side::Flank
        } else {
            Side::Back
        };
        // The art faces left.
        Self {
            side,
            over: facing > 0.0,
        }
    }

    /// The view of someone who turned to `yaw`, and was seen so before.
    pub fn after(was: Option<Self>, yaw: f32) -> Self {
        let facing = Camera::new(yaw).facing;
        was.filter(|was| [-KEEP, KEEP].iter().any(|d| Self::of(facing + d) == *was))
            .unwrap_or(Self::of(facing))
    }

    pub(crate) fn trunk(self) -> &'static Trunk {
        match self.side {
            Side::Front => &FRONT,
            Side::Flank => &SIDE,
            Side::Back => &BACK,
        }
    }

    fn wide(self, turned: f32) -> f32 {
        let slant = |from: f32| smooth((from - FLAT) / (FRAC_PI_3 - FLAT));
        match self.side {
            Side::Front => 1.0 - 0.15 * slant(turned),
            Side::Back => 1.0 - 0.15 * slant(PI - turned),
            Side::Flank => {
                1.0 + 0.18 * smooth((turned - FRAC_PI_2).abs() / (FRAC_PI_2 - FRAC_PI_3))
            }
        }
    }
}

/// How long a blade is, in metres.
pub const BLADE: f32 = 0.75;
/// How far from straight on a view is as it was painted.
const FLAT: f32 = 0.52;

fn smooth(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// What someone has on. Under it is what they always have on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Wear {
    pub coat: bool,
    pub trousers: bool,
    pub boots: bool,
    pub blade: bool,
}

impl Wear {
    pub const ALL: Wear = Wear {
        coat: true,
        trousers: true,
        boots: true,
        blade: true,
    };
    pub const NONE: Wear = Wear {
        coat: false,
        trousers: false,
        boots: false,
        blade: false,
    };
}

/// The shape of a body, against the one the art was painted for. Face and legs are everyone's.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Build {
    /// How broad the chest is, and how thick the arms.
    pub chest: f32,
    pub arms: f32,
    /// With a man's trunk and short hair.
    pub male: bool,
}

impl Build {
    pub const FEMALE: Build = Build {
        chest: 1.0,
        arms: 1.0,
        male: false,
    };
    pub const MALE: Build = Build {
        chest: 1.13,
        arms: 1.12,
        male: true,
    };
}

const FLATTER: f32 = 0.3;
const SLOPE: f32 = 0.015;
const RIBS: Vec2 = Vec2::new(0.15, 0.1);
const SLEEVE: f32 = 0.06;
const WRIST: f32 = 0.032;

impl Build {
    fn fit(&self, mut pose: Pose, camera: &Camera, flatter: f32) -> Pose {
        use Bone::*;
        let middle = (pose[UpperarmL] + pose[UpperarmR]) / 2.0;
        let keep = if self.male { 0.9 } else { 0.78 };
        let away = camera.back.with_y(0.0).normalize();
        for [_, upper, lower, hand] in ARMS {
            let out = pose[upper] - middle;
            let deep = away * out.dot(away);
            let by = (out - deep) * (keep - 1.0) + deep * (flatter - 1.0) - Vec3::Y * SLOPE;
            for bone in [upper, lower, hand] {
                pose.0[bone as usize] += by;
            }
            if hand == HandR {
                pose.0[Blade as usize] += by;
            }
        }
        pose
    }
}

/// How the legs go: the way they face, which in a blow is not the way the body does, and which of
/// them is painted as the near one.
#[derive(Clone, Copy, Debug)]
pub struct Tread {
    pub yaw: f32,
    pub left_near: bool,
    /// Whether the toes point to the right.
    pub over: bool,
}

/// How far round legs go past where the other is the nearer before they are painted so, as a sine.
/// Any less, and they would change places with each turn of a fight.
const SWAPS: f32 = 0.55;
/// The same, for the toes to point the other way.
const TOES: f32 = 0.15;

impl Tread {
    /// The tread of legs that turned to `yaw`, and were painted so before.
    pub fn after(was: Option<Self>, yaw: f32) -> Self {
        let facing = Camera::new(yaw).facing;
        let left_near = match was {
            Some(was) if facing.sin().abs() < SWAPS => was.left_near,
            _ => facing <= 0.0,
        };
        let over = match was {
            Some(was) if facing.sin().abs() < TOES => was.over,
            _ => facing > 0.0,
        };
        Self {
            yaw,
            left_near,
            over,
        }
    }
}

/// Everything there is to know of someone to draw them.
pub struct Stance {
    pub look: Look,
    pub pose: Pose,
    pub yaw: f32,
    /// Which way the head has turned.
    pub gaze: f32,
    /// What the eyes and the hair are about.
    pub face: Head,
    /// Whether their eyes glow.
    pub lit: bool,
    pub wear: Wear,
    pub build: Build,
    pub view: View,
    pub hips: View,
    pub chest: f32,
    pub tread: Tread,
}

impl Stance {
    pub fn bones(&self) -> Pose {
        self.posed(FLATTER)
    }

    pub(crate) fn deep(&self) -> Pose {
        self.posed(1.0)
    }

    fn posed(&self, flatter: f32) -> Pose {
        let camera = Camera::new(self.yaw);
        let mut pose = match self.look {
            Look::Skeleton => self.pose,
            _ => self.build.fit(self.pose, &camera, flatter),
        };
        if self.look != Look::Zombie {
            uncurl(&mut pose);
        }
        let (ahead, crown) = self.head(&pose, &camera);
        for (bone, way) in [(Bone::Face, ahead), (Bone::Crown, crown)] {
            pose.0[bone as usize] = pose[Bone::Head] + way * 0.1;
        }
        pose
    }

    fn head(&self, pose: &Pose, camera: &Camera) -> (Vec3, Vec3) {
        let crown = (pose[Bone::Crown] - pose[Bone::Head]).normalize_or(Vec3::Y);
        let much = if self.look == Look::Zombie { 0.7 } else { 2.0 };
        let crown = (crown + Vec3::Y * much).normalize_or(Vec3::Y);
        let pitch = (crown.dot(camera.back).asin() - LOWER).clamp(-0.4, 0.7);
        let over = Vec2::new(crown.dot(camera.right), crown.dot(camera.up)).normalize_or(Vec2::Y);
        let over = if over.y > UPRIGHT { Vec2::Y } else { over };
        let (right, up) = (
            camera.right * over.y - camera.up * over.x,
            camera.right * over.x + camera.up * over.y,
        );
        let ((low, high), (sin, cos)) = (pitch.sin_cos(), Camera::new(self.gaze).facing.sin_cos());
        let near = camera.back * high - up * low;
        (near * cos + right * sin, up * high + camera.back * low)
    }

    pub fn new(look: Look, pose: Pose, yaw: f32) -> Self {
        Self {
            look,
            pose,
            yaw,
            gaze: yaw,
            face: Head::default(),
            lit: false,
            wear: Wear {
                blade: false,
                ..Wear::ALL
            },
            build: Build::FEMALE,
            view: View::after(None, yaw),
            hips: View::after(None, yaw),
            chest: 0.0,
            tread: Tread::after(None, yaw),
        }
    }
}

const CHEST: Vec2 = Vec2::new(0.14, 0.1);
const SKULL: f32 = 0.1;

const HIPS: Vec2 = Vec2::new(0.27, 0.18);
const HAUNCH: f32 = 0.06;
const WAIST: f32 = 0.37;
const THIGH_TOP: f32 = 4.5;
const KNEE: f32 = 7.0;
const UPRIGHT_COAT: f32 = 0.85;
const FIST: f32 = 1.3;
const HANDLE: usize = 2;

struct Body<'a> {
    camera: &'a Camera,
    spine: [Vec3; 4],
    left: Vec3,
    ahead: Vec3,
    head: Vec3,
}

impl<'a> Body<'a> {
    fn new(p: &Pose, camera: &'a Camera) -> Self {
        use Bone::*;
        let spine = [(p[ThighL] + p[ThighR]) / 2.0, p[Spine3], p[Spine5], p[Neck]];
        let up = (spine[3] - spine[0]).normalize_or(Vec3::Y);
        let left = (p[UpperarmL] - p[UpperarmR])
            .reject_from(up)
            .normalize_or(Vec3::X);
        let [face, crown] = [Face, Crown].map(|to| (p[to] - p[Head]).normalize_or(Vec3::Y));
        Self {
            camera,
            spine,
            left,
            ahead: left.cross(up),
            head: p[Head] + crown * HEART.y + face * HEART.z,
        }
    }

    fn nearest(&self, at: Vec3) -> Vec3 {
        let on = self.spine.windows(2).map(|ends| {
            let way = ends[1] - ends[0];
            let along = (at - ends[0]).dot(way) / way.length_squared().max(0.0001);
            ends[0] + way * along.clamp(0.0, 1.0)
        });
        on.min_by(|a, b| at.distance(*a).total_cmp(&at.distance(*b)))
            .unwrap_or(at)
    }

    fn passes(&self, [a, b]: [Vec3; 2]) -> [Option<f32>; 2] {
        let (view, right) = (self.camera.back, self.camera.right);
        let (mut chest, mut head) = ((0.0, false), (0.0, false));
        for at in (1..=8).map(|i| a.lerp(b, i as f32 / 8.0)) {
            let off = at - self.nearest(at);
            let beyond = off.dot(self.left.cross(self.ahead)).abs();
            if beyond < 0.06 && off.dot(right).abs() < CHEST.x {
                chest.0 += off.dot(self.left) * view.dot(self.left) / CHEST.x.powi(2)
                    + off.dot(self.ahead) * view.dot(self.ahead) / CHEST.y.powi(2);
                chest.1 = true;
            }
            let off = at - self.head;
            if off.reject_from(view).length() < SKULL {
                head.0 += off.dot(view);
                head.1 = true;
            }
        }
        [chest, head].map(|(much, passes)| passes.then_some(much))
    }

    fn layers(&self, arm: [Vec3; 3], coat: f32, head: f32) -> [f32; 2] {
        let halves = [[arm[0], arm[1]], [arm[1], arm[2]]];
        let passes = halves.map(|ends| self.passes(ends));
        let middle = self.camera.depth((self.spine[0] + self.spine[3]) / 2.0);
        [0, 1].map(|i| {
            let depth = self.camera.depth((halves[i][0] + halves[i][1]) / 2.0);
            let [own, other] = [passes[i][0], passes[1 - i][0]].map(|p| p.unwrap_or(0.0));
            let chest = if own.abs() < 0.8 && other.abs() > own.abs() {
                other
            } else {
                own
            };
            let before = if chest == 0.0 {
                depth > middle
            } else {
                chest > 0.0
            };
            let layer = if before {
                coat + 0.02
            } else {
                depth.min(coat - 0.06)
            };
            let layer = match passes[i][1] {
                Some(much) if much > 0.0 => layer.max(head + 0.02),
                Some(_) => layer.min(head - 0.02),
                None => layer,
            };
            layer + depth * 0.002
        })
    }
}

fn span(piece: &Piece, lay: Lay, to: Vec2, least: f32) -> Lay {
    let way = to - lay.root;
    let long = (Vec2::from(piece.tip) - Vec2::from(piece.root)).length() / STEP;
    Lay {
        along: way.normalize_or(lay.along),
        long: (way.length() / long).clamp(least, 1.8),
        ..lay
    }
}

const NAPE: f32 = 0.25;
const UNCURLED: f32 = 0.7;
const LESS: f32 = 0.4;

fn uncurl(pose: &mut Pose) {
    use Bone::*;
    let blade = pose[Blade] - pose[HandR];
    let left = pose[UpperarmL] - pose[UpperarmR];
    let way = |pose: &Pose, a: Bone, b: Bone| (pose[b] - pose[a]).normalize_or(Vec3::Y);
    let turn = |pose: &mut Pose, [pivot, end]: [Bone; 2], to: Vec3, much: f32, bones: &[Bone]| {
        let by = Quat::from_rotation_arc(way(pose, pivot, end), to);
        let by = Quat::IDENTITY.slerp(by, much);
        let at = pose[pivot];
        for &bone in bones {
            pose.0[bone as usize] = at + by * (pose[bone] - at);
        }
    };
    let above = [
        Spine3, Spine5, Neck, Head, Face, Crown, ClavicleL, UpperarmL, LowerarmL, HandL, ClavicleR,
        UpperarmR, LowerarmR, HandR, Blade,
    ];
    let low = way(pose, Pelvis, Spine5);
    let upright = LESS * (1.0 - smooth((low.angle_between(Vec3::Y) - 0.6) / 0.4));
    turn(pose, [Pelvis, Spine5], Vec3::Y, upright, &above);
    let low = way(pose, Pelvis, Spine5);
    turn(pose, [Spine5, Neck], low, UNCURLED, &above[2..]);
    let chest = way(pose, Spine5, Neck);
    let nape = Quat::from_axis_angle(left.normalize_or(Vec3::X), NAPE) * chest;
    turn(pose, [Neck, Head], nape, UNCURLED, &above[3..6]);
    pose.0[Blade as usize] = pose[HandR] + blade;
}

const LOWER: f32 = 0.35;

pub fn dress(stance: &Stance) -> Cell {
    let mut cell = Cell::default();
    paint(&mut cell, stance);
    cell
}

pub(crate) fn paint(cell: &mut Cell, stance: &Stance) {
    if stance.look == Look::Skeleton {
        return crate::skeleton::paint(cell, stance);
    }
    let pieces = arrange(stance);
    let head = pieces.iter().position(|(_, _, lay)| lay.head.is_some());
    let (under, over) = pieces.split_at(head.map_or(0, |at| at + 1));
    for (_, piece, lay) in under {
        cell.lay(piece, lay);
    }
    let mut rest = Cell::default();
    for (_, piece, lay) in over {
        rest.lay(piece, lay);
    }
    cell.add(&rest);
}

/// The pieces of someone as they are laid, the furthest first.
pub(crate) fn arrange(stance: &Stance) -> Vec<(f32, Piece, Lay)> {
    use Bone::*;
    let Stance {
        look,
        pose: _,
        yaw,
        gaze,
        face,
        lit,
        wear,
        build,
        view,
        hips: below,
        chest,
        tread,
    } = stance;
    let camera = Camera::new(*yaw);
    let p = &stance.bones();
    let turned = Camera::new(*yaw + *chest).facing.abs();
    let (trunk, over) = (view.trunk(), view.over);
    let behind = view.side == Side::Back;
    let wide = view.wide(turned);
    let lay = |root: Vec2, (along, long): (Vec2, f32), worn: bool| Lay {
        bare: !worn,
        male: build.male,
        ..Lay::new(root, along, long, over)
    };
    let broad = |lay: Lay, wide: f32| Lay { wide, ..lay };
    let mut pieces: Vec<(f32, Piece, Lay)> = Vec::with_capacity(18);
    let deep = stance.deep();
    let body = Body::new(&deep, &camera);

    let middle = (p[ThighL] + p[ThighR]) / 2.0;
    let mid = camera.depth(middle);
    let spine = aim(&camera, middle, p[Neck], 0.5);
    let pants = below.trunk().hips;
    let hips = Lay {
        over: below.over,
        ..lay(
            camera.see(middle),
            ((spine.0 * 3.0 + Vec2::NEG_Y).normalize_or(spine.0), 1.0),
            wear.trousers,
        )
    };
    let waist = pants.place(&hips, pants.tip);
    let bent = smooth((UPRIGHT_COAT - spine.1) / 0.25);
    let neck = camera
        .see(p[Neck])
        .lerp(camera.see((p[UpperarmL] + p[UpperarmR]) / 2.0), bent);
    let mut coat = span(&trunk.coat, lay(waist, spine, wear.coat), neck, 0.6);
    coat.root += neck - trunk.coat.place(&coat, trunk.neck);
    let across = (p[ThighL] - p[ThighR])
        .normalize_or(Vec3::X)
        .dot(camera.right)
        .abs();
    let seen = (across * HIPS.x).hypot((1.0 - across * across).sqrt() * HIPS.y);
    let pelvis = seen * SCALE * STEP / f32::from(pants.to[0] - pants.from[0]);
    let joint = |thigh: Bone| (camera.see(p[thigh]), HAUNCH * SCALE);
    let hips = Lay {
        within: Some([(waist, seen * SCALE * WAIST), joint(ThighL), joint(ThighR)]),
        ..broad(hips, pelvis)
    };
    let away = camera.depth(p[Pelvis]) - camera.depth(p[Spine5]) > 0.16;
    pieces.push((mid + if away { 0.095 } else { 0.04 }, pants, hips));
    let reach = |over: Vec2| over.dot(coat.along.perp()).abs();
    let apart = reach(camera.see(p[UpperarmL]) - camera.see(p[UpperarmR]));
    let [one, other] = trunk.shoulders.map(|at| trunk.coat.place(&coat, at));
    let wide = (wide * build.chest).max((apart / reach(one - other).max(1.0)).min(1.5) * bent);
    let seen = |at: Vec3| in_view(&camera, at);
    let limbs = ARMS.map(|[_, a, b, c]| {
        [
            [seen(deep[a]), seen(deep[b])],
            [seen(deep[b]), seen(deep[c])],
        ]
    });
    let trunk_ends = [seen(deep[Pelvis]), seen(deep[Neck])];
    let [[a, b], [c, d]] = limbs;
    let coat = broad(coat, wide);
    let [from, to] = [trunk.coat.from, trunk.coat.to].map(|at| at.map(f32::from));
    let middle_of_coat = (from[0] + to[0]) / 2.0;
    let on_coat = |down: f32, depth: f32| {
        let at = trunk.coat.place(&coat, [middle_of_coat, down]) - FOOT;
        Vec3::new(at.x, -at.y, depth * SCALE) / SCALE
    };
    let chest_light = Light {
        ends: [
            on_coat(to[1], trunk_ends[0].z),
            on_coat(from[1], trunk_ends[1].z),
        ],
        half: (to[0] - from[0]) / 2.0 / STEP * coat.wide / SCALE,
        deep: RIBS.y,
        casts: [a, b, c, d].map(light::arm),
        even: false,
        flat: true,
    };
    let coat = Lay {
        light: Some(chest_light),
        ..coat
    };
    pieces.push((mid + 0.09, trunk.coat, coat));

    let [ahead, crown] = [Face, Crown].map(|to| (p[to] - p[Head]).normalize_or(Vec3::Y));
    let heart = p[Head] + crown * HEART.y + ahead * HEART.z;
    let head = Lay {
        head: Some(crate::head::Head {
            facing: Camera::new(*gaze).facing,
            pitch: crown.dot(camera.back).asin(),
            roll: crown.dot(camera.right).atan2(crown.dot(camera.up)),
            lit: *lit || *look == Look::Zombie,
            male: build.male,
            dead: *look == Look::Zombie,
            ..*face
        }),
        ..lay(camera.see(heart), (Vec2::NEG_Y, 1.0), true)
    };
    // Hung forward and seen from behind, a head is beyond the shoulders.
    let hung = camera.depth(heart) < camera.depth(p[Spine5]) - if behind { 0.1 } else { 0.16 };
    let head_at = mid + if hung { 0.05 } else { 0.2 };
    pieces.push((head_at, HEAD, head));

    // Facing left, the left side is the near one. The hips may twist the other way, but the art does not.
    let left_near = !over;
    for (i, [_, upper, lower, hand]) in ARMS.into_iter().enumerate() {
        let far = usize::from((i == 0) != left_near);
        let [shoulder, elbow, wrist] = [upper, lower, hand].map(|bone| camera.see(p[bone]));
        let sleeve = lay(shoulder, aim(&camera, p[upper], p[lower], 0.2), wear.coat);
        let sleeve = broad(span(&UPPERARM[far], sleeve, elbow, 0.2), build.arms);
        let fore = lay(elbow, aim(&camera, p[lower], p[hand], 0.2), true);
        let fore = broad(span(&FOREARM[far], fore, wrist, 0.2), build.arms);
        let blade = (hand == HandR && wear.blade).then(|| aim(&camera, p[HandR], p[Blade], 0.25));
        // A fist goes round a hilt, as far as a wrist lets it, and not along it.
        let along = blade.map_or(fore.along, |(way, _)| {
            (fore.along - way * way.dot(fore.along) * 0.75).normalize_or(fore.along)
        });
        let wrist = lay(wrist, (along, 1.0), true);
        let wrist = Lay {
            long: FIST,
            ..broad(wrist, build.arms)
        };
        let on_limb = |ends: [Vec3; 2], half: f32| {
            Some(Light {
                ends,
                half,
                deep: half,
                casts: [Some((trunk_ends, RIBS.y)), None, None, None],
                even: far == 1,
                flat: false,
            })
        };
        let drawn = [upper, lower, hand].map(|bone| {
            in_view(&camera, p[bone])
                .truncate()
                .extend(camera.depth(deep[bone]))
        });
        let past = drawn[2] + (drawn[2] - drawn[1]) * 0.3;
        let sleeve = Lay {
            light: on_limb([drawn[0], drawn[1]], SLEEVE),
            ..sleeve
        };
        let fore = Lay {
            light: on_limb([drawn[1], drawn[2]], WRIST),
            ..fore
        };
        let wrist = Lay {
            light: on_limb([drawn[2], past], WRIST),
            ..wrist
        };
        let arm = [upper, lower, hand].map(|bone| deep[bone]);
        let [over, fold] = body.layers(arm, mid + 0.09, head_at);
        let between = |what: f32| (over > what) != (fold > what);
        let over = if between(mid + 0.09) || between(head_at) {
            over
        } else {
            over.max(fold + 0.002)
        };
        let chest = camera.see(p[Neck].lerp(p[Spine5], 0.35));
        let joint = Lay {
            shoulder: Some(shoulder - chest),
            light: Some(chest_light),
            ..lay(chest, (Vec2::Y, 1.0), wear.coat)
        };
        pieces.push((mid + 0.085, SHOULDER, joint));
        pieces.push((fold, FOREARM[far], fore));
        let mut grasp = fold + 0.001;
        let mut round = None;
        pieces.push((over, UPPERARM[far], sleeve));
        if let Some(blade) = blade {
            let grip = wrist.root.lerp(HAND[far].place(&wrist, HAND[far].tip), 0.6);
            let hilt = deep[HandR];
            let tip = hilt + (deep[Blade] - hilt).normalize_or(Vec3::Z) * BLADE;
            let order = match body.passes([hilt, tip])[0] {
                Some(much) if much > 0.0 => (fold + 0.0005).max(mid + 0.1),
                Some(_) => (fold + 0.0005).min(mid - 0.25),
                None => {
                    let off =
                        camera.depth((hilt + tip) / 2.0) - camera.depth((middle + p[Neck]) / 2.0);
                    if off < -0.12 {
                        (fold + 0.0005).min(mid - 0.25)
                    } else if off > 0.12 {
                        (fold + 0.0005).max(mid + 0.1)
                    } else {
                        fold + 0.0005
                    }
                }
            };
            pieces.push((order, SWORD, lay(grip, blade, true)));
            round = Some(Fist {
                at: grip,
                along: blade.0,
                long: blade.1,
            });
            if body.passes([hilt, hilt])[0].is_none_or(|much| much > 0.0) {
                grasp = grasp.max(order + 0.0005);
            }
        }
        pieces.push((grasp, HAND[far], Lay { round, ..wrist }));
    }

    for (i, [thigh, calf, foot, ball]) in LEGS.into_iter().enumerate() {
        // The painted legs are not alike, so each keeps to its own.
        let own = usize::from((i == 0) != tread.left_near);
        // Legs pass one before the other by which is the near one, and not by which foot is ahead.
        let depth = mid - 0.1 - 0.1 * own as f32;
        let lifted = camera.depth(p[calf]) - camera.depth(p[thigh]) > 0.2;
        let folded = camera.depth(p[thigh]) - camera.depth(p[foot]) > 0.0;
        let depth = if lifted { mid + 0.06 } else { depth };
        let shin = depth + if folded { -0.01 } else { 0.01 };
        let [hip, knee, ankle] = [thigh, calf, foot].map(|bone| camera.see(p[bone]));
        let upper = lay(hip, aim(&camera, p[thigh], p[calf], 0.25), wear.trousers);
        let upper = Lay {
            within: Some([(hip, THIGH_TOP), (knee, KNEE), (knee, KNEE)]),
            ..span(&THIGH[own], upper, knee, 0.02)
        };
        let lower = lay(knee, aim(&camera, p[calf], p[foot], 0.25), wear.trousers);
        let lower = span(&CALF[own], lower, ankle, 0.02);
        let sole = p[foot] - p[ball];
        let ahead = (-sole).with_y(0.0).normalize_or(Vec3::Z);
        let tip = sole.y.atan2(sole.with_y(0.0).length()) - SOLE;
        let (along, up) = (
            ahead * tip.cos() - Vec3::Y * tip.sin(),
            ahead * tip.sin() + Vec3::Y * tip.cos(),
        );
        let flat = smooth(1.0 - (p[ball].y - 0.03) / 0.06);
        let toes = along.lerp(ahead, flat).normalize_or(ahead);
        let ball = p[ball] + up * 0.015;
        let heel = p[foot] - up * HEEL.x - along * HEEL.y;
        let on = [heel, ball, ball + toes * TOES_PAST].map(|at| camera.see(at) - ankle);
        let boot = Lay {
            foot: Some(on),
            ..lay(ankle, (Vec2::Y, 1.0), wear.boots)
        };
        let [upper, lower, boot] = [upper, lower, boot].map(|part| Lay {
            over: tread.over,
            right_leg: i == 1,
            ..part
        });
        pieces.push((depth, THIGH[own], upper));
        pieces.push((shin, CALF[own], lower));
        let kicked = camera.depth(p[foot]) - camera.depth(p[calf]) > 0.15;
        pieces.push((shin + if kicked { 0.002 } else { -0.005 }, BOOT[own], boot));
    }

    pieces.sort_by(|a, b| a.0.total_cmp(&b.0));
    pieces
}

/// The art put together as it was painted, with nothing turned: what everyone is to look like.
pub fn goal(trunk: &Trunk) -> Cell {
    let as_is = |piece: &Piece, root: Vec2| Lay::new(root, piece.painted(false), 1.0, false);
    let mut cell = Cell::default();
    let hips = as_is(&trunk.hips, FOOT - Vec2::Y * 64.0);
    let coat = as_is(&trunk.coat, trunk.hips.place(&hips, trunk.hips.tip));
    for side in [1, 0] {
        let thigh = as_is(&THIGH[side], trunk.hips.place(&hips, trunk.thighs[side]));
        let calf = as_is(&CALF[side], THIGH[side].place(&thigh, THIGH[side].tip));
        let boot = as_is(&BOOT[side], CALF[side].place(&calf, CALF[side].tip));
        cell.lay(&THIGH[side], &thigh);
        cell.lay(&BOOT[side], &boot);
        cell.lay(&CALF[side], &calf);
    }
    cell.lay(&trunk.hips, &hips);
    for side in [1, 0] {
        let sleeve = as_is(
            &UPPERARM[side],
            trunk.coat.place(&coat, trunk.shoulders[side]),
        );
        let fore = as_is(
            &FOREARM[side],
            UPPERARM[side].place(&sleeve, UPPERARM[side].tip),
        );
        let hand = as_is(&HAND[side], FOREARM[side].place(&fore, FOREARM[side].tip));
        cell.lay(&FOREARM[side], &fore);
        cell.lay(&HAND[side], &hand);
        cell.lay(&UPPERARM[side], &sleeve);
    }
    cell.lay(&trunk.coat, &coat);
    cell.lay(
        &HEAD,
        &as_is(&HEAD, trunk.coat.place(&coat, trunk.coat.tip)),
    );
    cell
}

#[cfg(test)]
mod sweep;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::clips::Clip;

    #[test]
    fn a_face_is_seen_from_before_and_not_from_behind() {
        let pose = Clip::Idle.at(0.0);
        let features = |yaw: f32| {
            let cell = dress(&Stance::new(Look::Operative, pose, yaw));
            let tile = cell.1.expect("a head").tile;
            let of = head::IRIS..head::BLUSH;
            tile.iter().filter(|c| of.contains(*c)).count()
        };
        assert!(features(TURN) > 40, "{}", features(TURN));
        assert!(features(TURN + PI / 2.0) > 8);
        assert_eq!(features(TURN + PI), 0);
    }

    #[test]
    fn limbs_hang_from_their_own_side() {
        for i in 0..72 {
            let yaw = i as f32 * PI / 36.0;
            let camera = Camera::new(yaw);
            // Side on, one shoulder hides the other.
            if camera.right.x.abs() < 0.5 {
                continue;
            }
            let stance = Stance::new(Look::Operative, Clip::Idle.at(0.0), yaw);
            let laid = arrange(&stance);
            let root = |piece: &Piece| {
                laid.iter()
                    .find(|(_, p, _)| p.from == piece.from)
                    .unwrap()
                    .2
                    .root
            };
            for [near, far] in [UPPERARM, THIGH] {
                // The near side is the left, or else the art is turned over.
                let left = (root(&near) - root(&far)).x * if stance.view.over { -1.0 } else { 1.0 };
                assert!(left * camera.right.x > 0.0, "facing {}", camera.facing);
            }
        }
    }

    #[test]
    fn a_man_differs_from_a_woman_above_the_waist_only() {
        let pixels = |build: Build, part: Part| {
            let mut stance = Stance::new(Look::Operative, Clip::Idle.at(0.0), TURN - 0.5);
            stance.build = build;
            let of = |c: u8| c as usize / COLORS == part as usize;
            let cell = dress(&stance);
            cell.0
                .iter()
                .map(|c| if of(*c) { *c } else { 0 })
                .collect::<Vec<_>>()
        };
        let differ = |part| pixels(Build::FEMALE, part) != pixels(Build::MALE, part);
        assert!(differ(Part::Head) && differ(Part::Coat));
        let low = |build| pixels(build, Part::Legs).split_off(WIDTH * (FOOT.y as usize - 49));
        assert!(low(Build::FEMALE) == low(Build::MALE));
    }

    #[test]
    fn what_is_taken_off_bares_what_is_under_it_and_nothing_else() {
        let worn = |wear: Wear| {
            let mut stance = Stance::new(Look::Operative, Clip::Idle.at(0.0), TURN - 0.5);
            stance.wear = wear;
            let cell = dress(&stance);
            [Part::Coat, Part::Legs, Part::Gear].map(|part| {
                cell.0
                    .iter()
                    .any(|c| *c > 0 && *c as usize / COLORS == part as usize)
            })
        };
        assert_eq!(worn(Wear::ALL), [true, true, true]);
        assert_eq!(worn(Wear::NONE), [false, false, false]);
        let coat = Wear {
            coat: true,
            ..Wear::NONE
        };
        assert_eq!(worn(coat), [true, false, false]);
    }

    /// Everyone who stands still has every piece whole and its own size.
    #[test]
    fn standing_still_is_the_goal() {
        let count = |cell: &Cell, part: Part| {
            cell.0
                .iter()
                .enumerate()
                .filter(|(i, _)| {
                    cell.fine(i % WIDTH * head::FINER, i / WIDTH * head::FINER)
                        .is_none()
                })
                .map(|(_, c)| c & !RIGHT_LEG)
                .filter(|c| *c > 0 && *c as usize / COLORS == part as usize)
                .count() as f32
        };
        // From the side, one leg hides as much of the other as the stance has it.
        for (trunk, turn, parts) in [
            (&FRONT, -0.5, &[Part::Coat, Part::Legs][..]),
            (&SIDE, -PI / 2.0, &[Part::Coat]),
        ] {
            let goal = goal(trunk);
            let stood = dress(&Stance::new(
                Look::Operative,
                Clip::Idle.at(0.0),
                TURN + turn,
            ));
            for &part in parts {
                let ratio = count(&stood, part) / count(&goal, part);
                let most = if part == Part::Legs { 1.3 } else { 1.15 };
                assert!((0.85..most).contains(&ratio), "{part:?} at {turn}: {ratio}");
            }
        }
    }

    fn misses(look: Look, pose: Pose, yaw: f32) -> Vec<(&'static str, Vec2)> {
        let stance = Stance::new(look, pose, yaw);
        let camera = Camera::new(yaw);
        let pose = stance.bones();
        let laid = arrange(&stance);
        let find = |piece: &Piece| laid.iter().find(|l| l.1.from == piece.from).unwrap().2;
        let near = |left: bool, left_near: bool| usize::from(left != left_near);
        let mut misses = Vec::new();
        for (i, [_, upper, lower, hand]) in ARMS.into_iter().enumerate() {
            let side = near(i == 0, !stance.view.over);
            for (name, piece, bone) in [
                ("shoulder", &UPPERARM[side], upper),
                ("elbow", &FOREARM[side], lower),
                ("wrist", &HAND[side], hand),
            ] {
                misses.push((name, find(piece).root - camera.see(pose[bone])));
            }
        }
        for (i, [thigh, calf, foot, _]) in LEGS.into_iter().enumerate() {
            let side = near(i == 0, stance.tread.left_near);
            for (name, piece, bone) in [
                ("hip", &THIGH[side], thigh),
                ("knee", &CALF[side], calf),
                ("ankle", &BOOT[side], foot),
            ] {
                misses.push((name, find(piece).root - camera.see(pose[bone])));
            }
        }
        let trunk = stance.view.trunk();
        let middle = (pose[Bone::ThighL] + pose[Bone::ThighR]) / 2.0;
        if aim(&camera, middle, pose[Bone::Neck], 0.5).1 > UPRIGHT_COAT {
            misses.push((
                "neck",
                trunk.coat.place(&find(&trunk.coat), trunk.neck) - camera.see(pose[Bone::Neck]),
            ));
        }
        misses
    }

    #[test]
    fn every_joint_is_on_its_bone() {
        let mut all: std::collections::BTreeMap<_, Vec<Vec2>> = Default::default();
        for clip in Clip::ALL {
            let look = if format!("{clip:?}").starts_with("Dead") {
                Look::Zombie
            } else {
                Look::Operative
            };
            for side in 0..8 {
                for t in 0..8 {
                    let yaw = TURN + side as f32 * PI / 4.0;
                    for (name, off) in misses(look, clip.at(t as f32 / 8.0), yaw) {
                        all.entry(name).or_default().push(off);
                    }
                }
            }
        }
        for (name, offs) in &all {
            let most = offs.iter().map(|off| off.length()).fold(0.0, f32::max);
            assert!(most < 0.01, "{name} is up to {most} pixels off");
        }
    }

    #[test]
    fn an_arm_before_the_chest_is_laid_over_it() {
        use Bone::*;
        let mut told = [0; 2];
        for side in 0..16 {
            let yaw = TURN + side as f32 * PI / 8.0;
            let camera = Camera::new(yaw);
            for clip in Clip::ALL {
                for t in 0..8 {
                    let stance = Stance::new(Look::Operative, clip.at(t as f32 / 8.0), yaw);
                    let deep = stance.deep();
                    let chest = (deep[Spine5] + deep[Neck]) / 2.0;
                    let pieces = arrange(&stance);
                    let at = |piece: &Piece| {
                        pieces
                            .iter()
                            .position(|(_, p, _)| p.from == piece.from)
                            .unwrap()
                    };
                    let coat = at(&stance.view.trunk().coat);
                    for (left, elbow, hand) in [(true, LowerarmL, HandL), (false, LowerarmR, HandR)]
                    {
                        let off = (deep[elbow] + deep[hand]) / 2.0 - chest;
                        let depth = off.dot(camera.back);
                        if off.reject_from(camera.back).length() > 0.14 || depth.abs() < 0.15 {
                            continue;
                        }
                        let over = at(&FOREARM[usize::from(left == stance.view.over)]) > coat;
                        assert_eq!(
                            over,
                            depth > 0.0,
                            "{clip:?} at {t}, side {side}, left {left}"
                        );
                        told[usize::from(over)] += 1;
                    }
                }
            }
        }
        assert!(told[0] >= 5 && told[1] >= 5, "{told:?}");
    }

    #[test]
    fn nobody_alive_goes_hunched() {
        use Bone::*;
        for clip in [Clip::Idle].iter().chain(Clip::gaits()) {
            for t in 0..8 {
                let pose = clip.at(t as f32 / 8.0);
                let bones = Stance::new(Look::Operative, pose, TURN).bones();
                let lean =
                    |a: Bone, b: Bone| (bones[b] - bones[a]).angle_between(Vec3::Y).to_degrees();
                let (low, chest) = (lean(Pelvis, Spine5), lean(Spine5, Neck));
                assert!(
                    low < 24.0 && chest < low + 12.0,
                    "{clip:?}: {low} then {chest}"
                );
            }
        }
    }

    #[test]
    fn a_scheme_changes_colors_and_not_the_drawing() {
        let palette = palette();
        assert_eq!(palette.len(), SCHEMES.len() * PARTS * COLORS * 4);
        assert_eq!(&palette[6 * 4..6 * 4 + 3], &[0xfa, 0x2a, 0x7b]);
    }
}
