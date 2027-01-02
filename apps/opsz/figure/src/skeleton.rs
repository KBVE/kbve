use std::sync::LazyLock;

use glam::{Mat3, Quat, Vec2, Vec3};

use crate::draw::{COLORS, Camera, Cell, HEIGHT, Lay, Part, RIGHT_LEG, SWORD, WIDTH};
use crate::head::EYE;
use crate::light::SUN;
use crate::looks::{BLADE, Stance, aim};
use crate::rig::{BONES, Bone, Pose};

const TENTH_OF_A_MILLIMETRE: f32 = 1e-4;
const LIT: [f32; 3] = [-0.1, 0.35, 0.75];
const EDGE: f32 = 0.05;
const DARK: u8 = 1;
const GLOW: u8 = 6;
const SOCKET: f32 = 0.04;
const GRIP: f32 = 0.075;
const FRAMES: usize = 19;
const CENTRE: f32 = 0.51;

struct Corner {
    at: Vec3,
    normal: Vec3,
    frames: [u8; 2],
    second: f32,
}

struct Model {
    stands: Pose,
    corners: Vec<Corner>,
    faces: Vec<[u16; 3]>,
}

static MODEL: LazyLock<Model> = LazyLock::new(|| Model::read(include_bytes!("skeleton.bin")));

impl Model {
    fn read(bytes: &[u8]) -> Self {
        let short = |at: usize| i16::from_le_bytes([bytes[at], bytes[at + 1]]);
        let point = |at: usize| {
            Vec3::from_array([0, 2, 4].map(|by| f32::from(short(at + by)))) * TENTH_OF_A_MILLIMETRE
        };
        let mut next = BONES * 6;
        let [corners, faces] = [0, 2].map(|by| short(next + by) as u16 as usize);
        next += 4;
        let corner = |i: usize| {
            let at = next + i * 12;
            Corner {
                at: point(at),
                normal: Vec3::from_array(
                    [6, 7, 8].map(|by| f32::from(bytes[at + by] as i8) / 127.0),
                ),
                frames: [bytes[at + 9], bytes[at + 10]],
                second: f32::from(bytes[at + 11]) / 255.0,
            }
        };
        let after = next + corners * 12;
        Self {
            stands: Pose(std::array::from_fn(|i| point(i * 6))),
            corners: (0..corners).map(corner).collect(),
            faces: (0..faces)
                .map(|i| [0, 2, 4].map(|by| short(after + i * 6 + by) as u16))
                .collect(),
        }
    }
}

#[derive(Clone, Copy)]
struct Frame {
    at: Vec3,
    turn: Mat3,
    long: f32,
}

impl Frame {
    fn new(at: Vec3, along: Vec3, toward: Vec3, long: f32) -> Self {
        let x = along.normalize_or(Vec3::X);
        let y = toward
            .reject_from(x)
            .normalize_or(x.any_orthonormal_vector());
        Self {
            at,
            turn: Mat3::from_cols(x, y, x.cross(y)),
            long,
        }
    }

    fn moves(from: &Frame, to: &Frame) -> Move {
        let stretch = Mat3::from_diagonal(Vec3::new(to.long / from.long, 1.0, 1.0));
        Move {
            from: from.at,
            to: to.at,
            by: to.turn * stretch * from.turn.transpose(),
            turn: to.turn * from.turn.transpose(),
        }
    }
}

struct Move {
    from: Vec3,
    to: Vec3,
    by: Mat3,
    turn: Mat3,
}

impl Move {
    fn of(&self, at: Vec3) -> Vec3 {
        self.to + self.by * (at - self.from)
    }
}

fn frames(p: &Pose) -> [Frame; FRAMES] {
    use Bone::*;
    let hips = p[ThighL] - p[ThighR];
    let shoulders = p[UpperarmL] - p[UpperarmR];
    let pelvis = Frame::new(p[Pelvis], hips, p[Spine3] - p[Pelvis], 1.0);
    let chest = Frame::new(p[Neck], p[Neck] - p[Spine5], shoulders, 1.0);
    let head = Frame::new(p[Head], p[Crown] - p[Head], p[Face] - p[Head], 1.0);
    let mut all = [pelvis; FRAMES];
    all[1] = chest;
    all[2] = head;
    let sides = [
        [UpperarmL, LowerarmL, HandL, ThighL, CalfL, FootL, BallL],
        [UpperarmR, LowerarmR, HandR, ThighR, CalfR, FootR, BallR],
    ];
    for (side, [upper, lower, hand, thigh, calf, foot, ball]) in sides.into_iter().enumerate() {
        let (arm, fore) = (p[lower] - p[upper], p[hand] - p[lower]);
        let bend = arm.cross(fore);
        let bend = if bend.length() > 0.004 {
            bend
        } else {
            Vec3::NEG_X
        };
        let (upper_leg, shin, sole) = (p[calf] - p[thigh], p[foot] - p[calf], p[ball] - p[foot]);
        let limbs = [
            chest,
            Frame::new(p[upper], arm, bend, arm.length()),
            Frame::new(p[lower], fore, bend, fore.length()),
            Frame::new(p[hand], fore, bend, 1.0),
            Frame::new(p[thigh], upper_leg, sole, upper_leg.length()),
            Frame::new(p[calf], shin, sole, shin.length()),
            Frame::new(p[foot], sole, shin, 1.0),
            Frame::new(p[ball], sole, shin, 1.0),
        ];
        all[3 + side * 8..][..8].copy_from_slice(&limbs);
    }
    all
}

static STANDS: LazyLock<[Frame; FRAMES]> = LazyLock::new(|| frames(&MODEL.stands));

fn moves(p: &Pose) -> [Move; FRAMES] {
    let now = frames(p);
    let mut all: [Move; FRAMES] = std::array::from_fn(|i| Frame::moves(&STANDS[i], &now[i]));
    for (shoulder, arm) in [(3, Bone::UpperarmL), (11, Bone::UpperarmR)] {
        let off = p[arm] - all[shoulder].of(MODEL.stands[arm]);
        all[shoulder].to += off;
    }
    all
}

#[derive(Clone, Copy, Default)]
struct Seen {
    at: Vec2,
    depth: f32,
    light: f32,
}

pub(crate) struct Bared {
    depth: Vec<f32>,
    color: Vec<u8>,
}

fn of_right_leg(frame: u8) -> bool {
    (15..19).contains(&frame)
}

impl Bared {
    pub(crate) fn new(pose: &Pose, yaw: f32) -> Self {
        let camera = &Camera::new(yaw);
        let moves = moves(pose);
        let sun = Quat::from_rotation_y(-yaw) * SUN;
        let corners: Vec<Seen> = MODEL
            .corners
            .iter()
            .map(|c| {
                let [a, b] = c.frames.map(|f| &moves[f as usize]);
                let at = a.of(c.at).lerp(b.of(c.at), c.second);
                let normal = (a.turn * c.normal).lerp(b.turn * c.normal, c.second);
                Seen {
                    at: camera.see(at),
                    depth: camera.depth(at),
                    light: normal.dot(sun),
                }
            })
            .collect();
        let mut bared = Self {
            depth: vec![f32::MIN; WIDTH * HEIGHT],
            color: vec![0; WIDTH * HEIGHT],
        };
        for face in &MODEL.faces {
            let leg = of_right_leg(MODEL.corners[face[0] as usize].frames[0]);
            bared.face(face.map(|i| corners[i as usize]), leg);
        }
        bared.edge();
        bared.eyes(pose, camera);
        bared
    }

    fn face(&mut self, [a, b, c]: [Seen; 3], right_leg: bool) {
        let (ab, ac) = (b.at - a.at, c.at - a.at);
        let area = ab.perp_dot(ac);
        if area.abs() < 1e-6 {
            return;
        }
        let low = (a.at.min(b.at).min(c.at) - CENTRE).ceil().max(Vec2::ZERO);
        let high = (a.at.max(b.at).max(c.at) - 1.0 + CENTRE).floor();
        if high.x < low.x || high.y < low.y {
            return;
        }
        let side = area.signum();
        for y in low.y as usize..(high.y as usize + 1).min(HEIGHT) {
            for x in low.x as usize..(high.x as usize + 1).min(WIDTH) {
                let off = Vec2::new(x as f32 + 0.5, y as f32 + 0.5) - a.at;
                let (u, v) = (off.perp_dot(ac), ab.perp_dot(off));
                if u * side < 0.0 || v * side < 0.0 {
                    continue;
                }
                let (u, v) = (u / area, v / area);
                if u + v > 1.0 {
                    continue;
                }
                let mix =
                    |of: fn(&Seen) -> f32| of(&a) + (of(&b) - of(&a)) * u + (of(&c) - of(&a)) * v;
                let depth = mix(|s| s.depth);
                let i = y * WIDTH + x;
                if depth > self.depth[i] {
                    let light = mix(|s| s.light);
                    let tone = DARK + LIT.iter().filter(|over| light > **over).count() as u8;
                    self.depth[i] = depth;
                    self.color[i] = tone + if right_leg { RIGHT_LEG } else { 0 };
                }
            }
        }
    }

    fn edge(&mut self) {
        for i in WIDTH..WIDTH * (HEIGHT - 1) {
            if self.color[i] == 0 {
                continue;
            }
            let over = self.depth[i] + EDGE;
            if [i - 1, i + 1, i - WIDTH, i + WIDTH]
                .into_iter()
                .any(|n| self.depth[n] > over)
            {
                self.color[i] = self.color[i] & RIGHT_LEG | DARK;
            }
        }
    }

    fn eyes(&mut self, p: &Pose, camera: &Camera) {
        let [ahead, up] =
            [Bone::Face, Bone::Crown].map(|to| (p[to] - p[Bone::Head]).normalize_or(Vec3::Y));
        let left = up.cross(ahead);
        for side in [-1.0, 1.0] {
            let eye = p[Bone::Head] + left * EYE.x * side + up * EYE.y + ahead * (EYE.z - 0.01);
            let at = camera.see(eye);
            let inside = at.x >= 0.0 && at.y >= 0.0 && at.x < WIDTH as f32 && at.y < HEIGHT as f32;
            if ahead.dot(camera.back) < 0.1 || !inside {
                continue;
            }
            let i = at.y as usize * WIDTH + at.x as usize;
            if self.depth[i] < camera.depth(eye) + SOCKET {
                self.color[i] = GLOW;
            }
        }
    }
}

struct Sword {
    hilt: Vec3,
    tip: Vec3,
    lay: Lay,
}

impl Sword {
    fn new(stance: &Stance, p: &Pose, camera: &Camera) -> Self {
        let way = (p[Bone::Blade] - p[Bone::HandR]).normalize_or(Vec3::Z);
        let fore = (p[Bone::HandR] - p[Bone::LowerarmR]).normalize_or(Vec3::Y);
        let hilt = p[Bone::HandR] + fore * GRIP;
        let tip = hilt + way * BLADE;
        let aimed = aim(camera, hilt, hilt + way * 0.1, 0.25);
        let lay = Lay::new(camera.see(hilt), aimed.0, aimed.1, stance.view.over);
        Self { hilt, tip, lay }
    }
}

pub(crate) fn blade(stance: &Stance) -> [Vec2; 3] {
    let camera = Camera::new(stance.yaw);
    let p = stance.bones();
    let sword = Sword::new(stance, &p, &camera);
    let off = camera.depth((sword.hilt + sword.tip) / 2.0) - camera.depth(p[Bone::Spine5]);
    [
        sword.lay.root,
        SWORD.place(&sword.lay, SWORD.tip),
        Vec2::splat(off),
    ]
}

pub(crate) fn paint(cell: &mut Cell, stance: &Stance) {
    let camera = Camera::new(stance.yaw);
    let p = stance.bones();
    let bared = Bared::new(&p, stance.yaw);
    let bone = Part::Bone as u8 * COLORS as u8;
    for (pixel, color) in cell.0.iter_mut().zip(&bared.color).filter(|(_, c)| **c > 0) {
        *pixel = bone + color;
    }
    if !stance.wear.blade {
        return;
    }
    let sword = Sword::new(stance, &p, &camera);
    let (from, to) = (camera.see(sword.hilt), camera.see(sword.tip));
    let mut drawn = Cell::default();
    drawn.lay(&SWORD, &sword.lay);
    for (i, color) in drawn.0.iter().enumerate().filter(|(_, c)| **c > 0) {
        let at = Vec2::new((i % WIDTH) as f32 + 0.5, (i / WIDTH) as f32 + 0.5);
        let t = (at - from).dot(to - from) / (to - from).length_squared().max(1.0);
        if camera.depth(sword.hilt.lerp(sword.tip, t.clamp(-0.2, 1.0))) >= bared.depth[i] {
            cell.0[i] = *color;
        }
    }
}

#[cfg(test)]
pub(crate) fn off_joints(p: &Pose) -> f32 {
    use crate::rig::{ARMS, LEGS};
    let moves = moves(p);
    let mut most: f32 = 0.0;
    for side in 0..2 {
        let [_, arm, fore, hand] = ARMS[side];
        let [thigh, calf, foot, ball] = LEGS[side];
        let first = 3 + side * 8;
        for (frame, ends) in [
            (0, [arm, arm]),
            (1, [arm, fore]),
            (2, [fore, hand]),
            (3, [hand, hand]),
            (4, [thigh, calf]),
            (5, [calf, foot]),
            (6, [foot, foot]),
            (7, [ball, ball]),
        ] {
            for end in ends {
                let at = moves[first + frame].of(MODEL.stands[end]);
                most = most.max(at.distance(p[end]));
            }
        }
    }
    most
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::clips::Clip;
    use crate::draw::TURN;
    use crate::looks::{Look, Wear, dress};

    #[test]
    fn it_stands_as_it_was_baked() {
        for (frame, at) in moves(&MODEL.stands).iter().zip(&*STANDS) {
            assert!(frame.of(at.at).distance(at.at) < 0.001);
            assert!(frame.turn.abs_diff_eq(Mat3::IDENTITY, 0.001));
        }
    }

    #[test]
    fn a_fist_is_round_the_hilt() {
        let p = &MODEL.stands;
        for (frame, hand, fore) in [
            (6, Bone::HandL, Bone::LowerarmL),
            (14, Bone::HandR, Bone::LowerarmR),
        ] {
            let way = (p[hand] - p[fore]).normalize();
            let grip = p[hand] + way * GRIP;
            let on: Vec<_> = MODEL
                .corners
                .iter()
                .filter(|c| c.frames[0] == frame)
                .collect();
            assert!(on.len() > 100);
            for c in on {
                assert!(c.at.distance(grip) < 0.12, "{}", c.at.distance(grip));
            }
        }
    }

    #[test]
    fn the_blade_goes_behind_the_bones_when_it_is() {
        let gear = |blade: bool, side: usize, t: f32| {
            let yaw = TURN + side as f32 * std::f32::consts::FRAC_PI_4;
            let stance = Stance {
                wear: Wear { blade, ..Wear::ALL },
                ..Stance::new(Look::Skeleton, Clip::Slash.at(t), yaw)
            };
            dress(&stance)
        };
        let (mut over, mut under) = (0, 0);
        for side in 0..8 {
            for t in 0..8 {
                let (with, without) = (
                    gear(true, side, t as f32 / 8.0),
                    gear(false, side, t as f32 / 8.0),
                );
                for (a, b) in with.0.iter().zip(&without.0).filter(|(_, b)| **b > 0) {
                    if a == b {
                        under += 1;
                    } else {
                        over += 1;
                    }
                }
            }
        }
        assert!(over > 200 && under > over, "{over} over, {under} not");
    }
}
