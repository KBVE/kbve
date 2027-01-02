//! Painted pieces, one to a bone, laid between joints as the game's camera sees them.

use std::f32::consts::{FRAC_PI_4, FRAC_PI_6, PI, SQRT_2, TAU};
use std::sync::LazyLock;

use glam::{Quat, Vec2, Vec3};

use crate::actor::Trace;
use crate::body;
use crate::head::{FINER, Head, TILE, Tile};
use crate::light::{Lamp, Light};

pub const WIDTH: usize = 360;
pub const HEIGHT: usize = 336;
/// The pixel a body stands on.
pub const FOOT: Vec2 = Vec2::new(180.0, 240.0);
/// Pixels to a metre, at which the art is two pixels to each of its own. A tile is 144 across.
pub const SCALE: f32 = 72.0 * SQRT_2;
/// The camera's pitch below level. Two across to one up.
pub const TILT: f32 = FRAC_PI_6;
/// The camera's turn about the world's up.
pub const TURN: f32 = FRAC_PI_4;

/// Colours to a part, the first of which is nothing.
pub const COLORS: usize = 16;

/// What a piece belongs to, each with colours of its own.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Part {
    Head,
    Coat,
    Arm,
    Legs,
    Bone,
    Gear,
}

pub const PARTS: usize = 6;

/// A box of the art, and the two points in it that go on a bone's ends. All are as in the
/// eightfold picture, whose pieces point down and face left.
#[derive(Clone, Copy, Debug)]
pub struct Piece {
    pub part: Part,
    pub from: [i16; 2],
    pub to: [i16; 2],
    pub root: [f32; 2],
    pub tip: [f32; 2],
}

const fn piece(part: Part, from: [i16; 2], to: [i16; 2], root: [f32; 2], tip: [f32; 2]) -> Piece {
    Piece {
        part,
        from,
        to,
        root,
        tip,
    }
}

pub const HEAD: Piece = piece(
    Part::Head,
    [150, 13],
    [238, 117],
    [192.0, 100.0],
    [192.0, 20.0],
);
pub const HEAD_LIT: Piece = piece(
    Part::Head,
    [150, 117],
    [238, 221],
    [192.0, 204.0],
    [192.0, 124.0],
);
/// Hips, the near thigh's and the far one's joint in the art, and then those of the coat.
pub const HIPS_FRONT: Piece = piece(
    Part::Legs,
    [151, 421],
    [262, 494],
    [206.0, 462.0],
    [206.0, 426.0],
);
pub const HIPS_SIDE: Piece = piece(
    Part::Legs,
    [639, 333],
    [710, 405],
    [674.0, 374.0],
    [674.0, 338.0],
);
pub const COAT_FRONT: Piece = piece(
    Part::Coat,
    [127, 229],
    [271, 414],
    [199.0, 396.0],
    [194.0, 246.0],
);
pub const COAT_SIDE: Piece = piece(
    Part::Coat,
    [622, 117],
    [726, 309],
    [678.0, 292.0],
    [662.0, 136.0],
);
pub const COAT_BACK: Piece = piece(
    Part::Coat,
    [847, 126],
    [991, 306],
    [918.0, 290.0],
    [914.0, 142.0],
);
pub const SHOULDER: Piece = piece(Part::Coat, [0, 0], [0, 0], [0.0, 0.0], [0.0, 1.0]);
pub const UPPERARM: [Piece; 2] = [
    piece(
        Part::Coat,
        [302, 229],
        [358, 365],
        [324.0, 246.0],
        [338.0, 352.0],
    ),
    piece(
        Part::Coat,
        [46, 229],
        [102, 365],
        [78.0, 246.0],
        [68.0, 352.0],
    ),
];
pub const FOREARM: [Piece; 2] = [
    piece(
        Part::Arm,
        [326, 397],
        [350, 485],
        [338.0, 408.0],
        [342.0, 482.0],
    ),
    piece(
        Part::Arm,
        [78, 397],
        [102, 485],
        [90.0, 408.0],
        [86.0, 482.0],
    ),
];
pub const HAND: [Piece; 2] = [
    piece(
        Part::Arm,
        [342, 501],
        [366, 533],
        [352.0, 506.0],
        [354.0, 531.0],
    ),
    piece(
        Part::Arm,
        [62, 501],
        [86, 533],
        [76.0, 506.0],
        [74.0, 531.0],
    ),
];
pub const THIGH: [Piece; 2] = [
    piece(
        Part::Legs,
        [238, 517],
        [294, 669],
        [266.0, 546.0],
        [262.0, 652.0],
    ),
    piece(
        Part::Legs,
        [134, 517],
        [198, 669],
        [166.0, 546.0],
        [158.0, 652.0],
    ),
];
pub const CALF: [Piece; 2] = [
    piece(
        Part::Legs,
        [238, 685],
        [294, 813],
        [266.0, 702.0],
        [270.0, 806.0],
    ),
    piece(
        Part::Legs,
        [134, 685],
        [190, 813],
        [162.0, 702.0],
        [166.0, 806.0],
    ),
];
pub const BOOT: [Piece; 2] = [
    piece(
        Part::Legs,
        [230, 829],
        [286, 869],
        [270.0, 836.0],
        [240.0, 862.0],
    ),
    piece(
        Part::Legs,
        [118, 829],
        [182, 869],
        [166.0, 836.0],
        [128.0, 862.0],
    ),
];
pub const SWORD: Piece = piece(
    Part::Gear,
    [438, 701],
    [742, 717],
    [721.0, 709.0],
    [442.0, 709.0],
);

/// The coat and hips of a view, and where in them the limbs and head go.
pub struct Trunk {
    pub hips: Piece,
    pub coat: Piece,
    pub neck: [f32; 2],
    /// The near shoulder and the far one, in the coat.
    pub shoulders: [[f32; 2]; 2],
    /// The near thigh and the far one, in the hips.
    pub thighs: [[f32; 2]; 2],
}

pub const FRONT: Trunk = Trunk {
    hips: HIPS_FRONT,
    coat: COAT_FRONT,
    neck: COAT_FRONT.tip,
    shoulders: [[250.0, 268.0], [146.0, 268.0]],
    thighs: [[234.0, 470.0], [180.0, 470.0]],
};
pub const SIDE: Trunk = Trunk {
    hips: HIPS_SIDE,
    coat: COAT_SIDE,
    neck: [674.0, 138.0],
    shoulders: [[692.0, 172.0], [650.0, 168.0]],
    thighs: [[678.0, 380.0], [668.0, 380.0]],
};
/// Seen from behind, the near side is the one on the left.
pub const BACK: Trunk = Trunk {
    hips: HIPS_FRONT,
    coat: COAT_BACK,
    neck: COAT_BACK.tip,
    shoulders: [[872.0, 172.0], [966.0, 172.0]],
    thighs: [[180.0, 470.0], [234.0, 470.0]],
};

struct Art {
    across: usize,
    down: usize,
    colors: Vec<u8>,
}

/// Pixels of the eightfold picture to one as drawn, and to one of `pieces.bin`, and where that
/// starts in it.
pub(crate) const STEP: f32 = 4.0;
const GRAIN: f32 = 2.0;
const CORNER: Vec2 = Vec2::new(6.0, 5.0);

/// The art is the painter's own, and is not in a copy of the repository made without access to
/// it: there, this is a few lines of text that say where it is kept.
const PIECES: &[u8] = include_bytes!("pieces.bin");

static ART: LazyLock<Art> =
    LazyLock::new(|| Art::read(PIECES).unwrap_or_else(|| Art::paint(body::plain)));
static BARE: LazyLock<Art> = LazyLock::new(|| Art::paint(body::bare));
static BARE_MALE: LazyLock<Art> = LazyLock::new(|| Art::paint(body::bare_male));

#[cfg(test)]
pub(crate) fn painted() -> bool {
    Art::read(PIECES).is_some()
}

impl Art {
    const ACROSS: usize = 586;
    const DOWN: usize = 440;

    fn read(bytes: &[u8]) -> Option<Self> {
        let side = |i: usize| {
            Some(usize::from(u16::from_le_bytes([
                *bytes.get(i)?,
                *bytes.get(i + 1)?,
            ])))
        };
        let (across, down) = (side(0)?, side(2)?);
        (bytes.len() == 4 + across * down).then(|| Self {
            across,
            down,
            colors: bytes[4..].to_vec(),
        })
    }

    fn paint(by: fn(Vec2) -> u8) -> Self {
        let at = |i: usize| {
            Vec2::new(
                (i % Self::ACROSS) as f32 + 0.5,
                (i / Self::ACROSS) as f32 + 0.5,
            )
        };
        Self {
            across: Self::ACROSS,
            down: Self::DOWN,
            colors: (0..Self::ACROSS * Self::DOWN)
                .map(|i| by(at(i) * GRAIN + CORNER))
                .collect(),
        }
    }
}

/// The camera's right, up and back, for a body that has turned by `yaw`.
pub struct Camera {
    pub right: Vec3,
    pub up: Vec3,
    pub back: Vec3,
    /// Which way the body faces as it is seen: 0 is to the camera, and then round by its left.
    pub facing: f32,
}

impl Camera {
    pub fn new(yaw: f32) -> Self {
        let view = Quat::from_rotation_y(TURN - yaw) * Quat::from_rotation_x(-TILT);
        Self {
            right: view * Vec3::X,
            up: view * Vec3::Y,
            back: view * Vec3::Z,
            facing: (yaw - TURN + PI).rem_euclid(TAU) - PI,
        }
    }

    pub fn see(&self, at: Vec3) -> Vec2 {
        FOOT + Vec2::new(at.dot(self.right), -at.dot(self.up)) * SCALE
    }

    pub fn depth(&self, at: Vec3) -> f32 {
        at.dot(self.back)
    }
}

/// What is added to a pixel of the right leg.
pub const RIGHT_LEG: u8 = 128;

/// What is added to the air where there is a body behind it, which does cast a shadow.
pub const BEHIND: u8 = 128;

/// A byte to a pixel: 0 where there is nothing, and else its part times `COLORS` plus its colour,
/// and `RIGHT_LEG` or `BEHIND` if it is that.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Cell(pub Vec<u8>, pub Option<Seat>);

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Seat {
    pub corner: [u16; 2],
    pub tile: Vec<u8>,
}

pub const STRIP: usize = (4 + TILE * TILE).div_ceil(WIDTH);

impl Default for Cell {
    fn default() -> Self {
        Self(vec![0; WIDTH * HEIGHT], None)
    }
}

/// How a piece is laid down: where its root goes, the way it points, and its size against the art.
#[derive(Clone, Copy, Debug)]
pub struct Lay {
    pub root: Vec2,
    pub along: Vec2,
    /// Less than 1 as it points to or from the camera.
    pub long: f32,
    /// Turned over, to face right.
    pub over: bool,
    /// For a head, what there is to see of it, which is by rule and not from the art.
    pub head: Option<Head>,
    /// Its breadth against the art, as what it is on turns from the camera.
    pub wide: f32,
    /// What is under it instead of it.
    pub bare: bool,
    /// Of a man, for what is under it is his.
    pub male: bool,
    pub foot: Option<[Vec2; 3]>,
    pub shoulder: Option<Vec2>,
    pub within: Option<[(Vec2, f32); 3]>,
    /// Of the right leg, which has a shadow from its own foot.
    pub right_leg: bool,
    pub light: Option<Light>,
    pub round: Option<Fist>,
}

#[derive(Clone, Copy, Debug)]
pub struct Fist {
    pub at: Vec2,
    pub along: Vec2,
    pub long: f32,
}

impl Fist {
    const HALF: Vec2 = Vec2::new(4.0, 3.2);
    const PALM: f32 = 2.6;

    fn at(&self, wrist: Vec2, on: Vec2) -> Option<u8> {
        let out = (self.at - wrist).reject_from(self.along);
        let out = out.normalize_or(self.along.perp());
        let off = on - self.at;
        let (by, far) = (off.dot(self.along), off.dot(out));
        let half = Vec2::new((Self::HALF.x * self.long).max(Self::HALF.y), Self::HALF.y);
        let fingers = (Vec2::new(by, far) / half).abs().powf(3.0).element_sum() < 1.0;
        if fingers {
            return Some(if far > half.y - 1.6 { 7 } else { 8 });
        }
        let way = self.at - wrist;
        let t = ((on - wrist).dot(way) / way.length_squared().max(1.0)).clamp(0.0, 1.0);
        (on.distance(wrist + way * t) < Self::PALM).then_some(8)
    }
}

static WAYS: LazyLock<[Vec2; 32]> =
    LazyLock::new(|| std::array::from_fn(|i| Vec2::from_angle(i as f32 * TAU / 32.0)));

struct Hull([(Vec2, f32); 32]);

impl Hull {
    fn new(round: [(Vec2, f32); 3]) -> Self {
        Self(WAYS.map(|way| {
            let most = round.map(|(to, r)| to.dot(way) + r);
            (way, most.into_iter().fold(f32::MIN, f32::max))
        }))
    }

    fn holds(&self, at: Vec2) -> bool {
        self.0.iter().all(|(way, most)| at.dot(*way) <= *most)
    }
}

impl Lay {
    pub fn new(root: Vec2, along: Vec2, long: f32, over: bool) -> Self {
        Self {
            root,
            along,
            long,
            over,
            head: None,
            wide: 1.0,
            bare: false,
            male: false,
            foot: None,
            shoulder: None,
            within: None,
            right_leg: false,
            light: None,
            round: None,
        }
    }

    /// Where a point comes to that is so far along a piece from its root, and so far across it.
    pub fn put(&self, off: Vec2) -> Vec2 {
        let side = self.along.perp() * if self.over { -1.0 } else { 1.0 };
        self.root + (self.along * off.x * self.long + side * off.y * self.wide) / STEP
    }
}

impl Piece {
    /// The way it points as it is painted.
    pub fn painted(&self, over: bool) -> Vec2 {
        let way = (Vec2::from(self.tip) - Vec2::from(self.root)).normalize();
        if over { Vec2::new(-way.x, way.y) } else { way }
    }

    /// How far along the piece from its root a point of the art is, and how far across it.
    pub fn off(&self, art: [f32; 2]) -> Vec2 {
        let bone = (Vec2::from(self.tip) - Vec2::from(self.root)).normalize();
        let off = Vec2::from(art) - Vec2::from(self.root);
        Vec2::new(off.dot(bone), off.dot(bone.perp()))
    }

    /// Where a point of the art comes to when the piece is laid.
    pub fn place(&self, lay: &Lay, art: [f32; 2]) -> Vec2 {
        lay.put(self.off(art))
    }
}

/// The colours of gear that the air behind a blade is painted in, which casts no shadow.
pub const AIR: u8 = 13;

impl Cell {
    pub fn bytes(&self) -> Vec<u8> {
        let mut all = self.0.clone();
        if let Some(Seat { corner, tile }) = &self.1 {
            all.extend(corner.iter().flat_map(|at| at.to_le_bytes()));
            all.extend_from_slice(tile);
        }
        all.resize(WIDTH * (HEIGHT + STRIP), 0);
        all
    }

    pub fn fine(&self, x: usize, y: usize) -> Option<u8> {
        let Seat { corner, tile } = self.1.as_ref()?;
        let [x, y] =
            [(x, corner[0]), (y, corner[1])].map(|(at, from)| at.wrapping_sub(from.into()));
        (x < TILE && y < TILE)
            .then(|| tile[y * TILE + x])
            .filter(|c| *c > 0)
    }

    fn seat(&mut self, head: &Head, middle: Vec2) {
        let most = Vec2::new(
            (WIDTH * FINER - TILE) as f32,
            (HEIGHT * FINER - TILE) as f32,
        );
        let corner = (middle * FINER as f32 - TILE as f32 / 2.0)
            .round()
            .clamp(Vec2::ZERO, most);
        let corner = [corner.x as u16, corner.y as u16];
        let painted: &Tile = &head.tile();
        let mut tile = vec![0; TILE * TILE];
        let mut covers = vec![0u8; WIDTH * HEIGHT];
        for (i, pixel) in tile.iter_mut().enumerate() {
            let (x, y) = (i % TILE, i / TILE);
            let on =
                (y + usize::from(corner[1])) / FINER * WIDTH + (x + usize::from(corner[0])) / FINER;
            let color = painted.at(x, y);
            if color == 0 || painted.neck(x, y) && self.0[on] > 0 {
                continue;
            }
            *pixel = color;
            covers[on] += 1;
        }
        let over = covers
            .iter()
            .zip(&mut self.0)
            .filter(|(n, c)| **n > 1 && **c == 0);
        for (_, pixel) in over {
            *pixel = 1;
        }
        self.1 = Some(Seat { corner, tile });
    }

    fn cover(&mut self, hidden: impl Fn(usize) -> bool) {
        let Some(Seat { corner, tile }) = &mut self.1 else {
            return;
        };
        for (i, pixel) in tile.iter_mut().enumerate() {
            let on = (i / TILE + usize::from(corner[1])) / FINER * WIDTH
                + (i % TILE + usize::from(corner[0])) / FINER;
            if hidden(on) {
                *pixel = 0;
            }
        }
    }

    pub(crate) fn add(&mut self, over: &Cell) {
        self.cover(|i| over.0[i] > 0);
        for (pixel, color) in self.0.iter_mut().zip(&over.0).filter(|(_, c)| **c > 0) {
            *pixel = *color;
        }
    }

    pub(crate) fn smear_before(&mut self, trail: &[Trace]) {
        let was = self.0.clone();
        self.smear(trail, true);
        let now = std::mem::take(&mut self.0);
        self.cover(|i| was[i] != now[i]);
        self.0 = now;
    }

    /// Paints where a blade went: whole at its edge, and broken up and narrower the longer ago it was.
    pub fn smear(&mut self, trail: &[Trace], near: bool) {
        for pair in trail.windows(2).filter(|pair| pair[1].near == near) {
            let [a, b] = [pair[0], pair[1]];
            let [from, to] = [a, b].map(|t| t.tip - t.hilt);
            let turn = from.angle_to(to);
            // Close enough together to leave no gaps at the tip.
            let many = ((turn.abs() * to.length().max(from.length()) + (b.hilt - a.hilt).length())
                * 1.5)
                .ceil();
            for i in 0..many as usize {
                let t = i as f32 / many;
                let age = a.age + (b.age - a.age) * t;
                let hilt = a.hilt.lerp(b.hilt, t);
                let way = Vec2::from_angle(turn * t).rotate(from.normalize_or(Vec2::X));
                let long = from.length() + (to.length() - from.length()) * t;
                let inner = 0.3 + 0.65 * age;
                for j in (long * inner) as usize..=long as usize {
                    let at = hilt + way * j as f32;
                    if at.x < 0.0 || at.y < 0.0 || at.x >= WIDTH as f32 || at.y >= HEIGHT as f32 {
                        continue;
                    }
                    let (x, y) = (at.x as usize, at.y as usize);
                    let out = (j as f32 / long - inner) / (1.0 - inner);
                    if out < 0.5 && (x + y) % 2 == 0 || out < 0.25 && y % 2 == 0 {
                        continue;
                    }
                    let color = AIR + u8::from(out > 0.6) + u8::from(out > 0.88);
                    let pixel = &mut self.0[y * WIDTH + x];
                    let gear = Part::Gear as u8 * COLORS as u8;
                    // Over more air, whatever was behind that still is.
                    let body = (*pixel > 0 && *pixel < gear) || *pixel & BEHIND > 0;
                    *pixel = gear + color + if body { BEHIND } else { 0 };
                }
            }
        }
    }

    pub fn at(&self, x: usize, y: usize) -> u8 {
        self.0[y * WIDTH + x] & !RIGHT_LEG
    }

    fn shoulder(&mut self, lay: &Lay, to: Vec2) {
        let lamp = lay.light.map(Lamp::new);
        let color = match lay.bare {
            true => Part::Arm as u8 * COLORS as u8 + 8,
            false => Part::Coat as u8 * COLORS as u8 + 6,
        };
        let way = to - lay.root;
        let (low, high) = (lay.root.min(to) - 5.0, lay.root.max(to) + 5.0);
        for y in low.y.max(0.0) as usize..(high.y.max(0.0) as usize).min(HEIGHT) {
            for x in low.x.max(0.0) as usize..(high.x.max(0.0) as usize).min(WIDTH) {
                let at = Vec2::new(x as f32 + 0.5, y as f32 + 0.5);
                let along = (at - lay.root).dot(way) / way.length_squared().max(0.01);
                if at.distance(lay.root + way * along.clamp(0.0, 1.0)) < 4.5 {
                    self.0[y * WIDTH + x] = lamp.as_ref().map_or(color, |l| l.falls(color, at));
                }
            }
        }
    }

    fn fist(&mut self, fist: &Fist, lay: &Lay) {
        let lamp = lay.light.map(Lamp::new);
        let (low, high) = (fist.at.min(lay.root) - 6.0, fist.at.max(lay.root) + 6.0);
        for y in low.y.max(0.0) as usize..(high.y.max(0.0) as usize).min(HEIGHT) {
            for x in low.x.max(0.0) as usize..(high.x.max(0.0) as usize).min(WIDTH) {
                let on = Vec2::new(x as f32 + 0.5, y as f32 + 0.5);
                if let Some(own) = fist.at(lay.root, on) {
                    let color = Part::Arm as u8 * COLORS as u8 + own;
                    self.0[y * WIDTH + x] = lamp.as_ref().map_or(color, |l| l.falls(color, on));
                }
            }
        }
    }

    fn foot(&mut self, lay: &Lay, on: [Vec2; 3], dark: bool) {
        let [heel, ball, toes] = on.map(|at| lay.root + at);
        let near = |at: Vec2, a: Vec2, b: Vec2| {
            let way = b - a;
            let t = (at - a).dot(way) / way.length_squared().max(0.01);
            a + way * t.clamp(0.0, 1.0)
        };
        let all = [lay.root, heel, ball, toes];
        let low = all.into_iter().fold(Vec2::INFINITY, Vec2::min) - 5.0;
        let high = all.into_iter().fold(Vec2::NEG_INFINITY, Vec2::max) + 5.0;
        let colors = match (lay.bare, dark) {
            (false, true) => [1, 1],
            (false, false) => [2, 1],
            (true, true) => [7, 7],
            (true, false) => [8, 7],
        };
        let part = if lay.bare { Part::Arm } else { Part::Legs } as u8 * COLORS as u8;
        for y in low.y.max(0.0) as usize..(high.y.max(0.0) as usize).min(HEIGHT) {
            for x in low.x.max(0.0) as usize..(high.x.max(0.0) as usize).min(WIDTH) {
                let at = Vec2::new(x as f32 + 0.5, y as f32 + 0.5);
                let sole =
                    [(heel, ball, 3.2), (ball, toes, 2.9)].map(|(a, b, r)| (near(at, a, b), r));
                let on_sole = sole.iter().find(|(to, r)| at.distance(*to) < *r);
                let above = at.distance(near(at, lay.root, heel)) < 3.4
                    || at.distance(near(at, lay.root, ball)) < 2.4;
                let color = match on_sole {
                    Some((to, _)) if at.y > to.y + 1.6 => colors[1],
                    Some(_) => colors[0],
                    None if above => colors[0],
                    None => continue,
                };
                self.0[y * WIDTH + x] = part + color + if lay.right_leg { RIGHT_LEG } else { 0 };
            }
        }
    }

    pub fn lay(&mut self, piece: &Piece, lay: &Lay) {
        if let Some(head) = &lay.head {
            return self.seat(head, lay.root);
        }
        if let Some(on) = lay.foot {
            return self.foot(lay, on, piece.from == BOOT[1].from);
        }
        if let Some(to) = lay.shoulder {
            return self.shoulder(lay, lay.root + to);
        }
        if let Some(fist) = &lay.round {
            return self.fist(fist, lay);
        }
        let root = Vec2::from(piece.root);
        let bone = (Vec2::from(piece.tip) - root).normalize();
        let over = if lay.over { -1.0 } else { 1.0 };
        let (mut low, mut high) = (Vec2::INFINITY, Vec2::NEG_INFINITY);
        for x in [piece.from[0], piece.to[0]] {
            for y in [piece.from[1], piece.to[1]] {
                let at = piece.place(lay, [f32::from(x), f32::from(y)]);
                (low, high) = (low.min(at), high.max(at));
            }
        }
        let (low, high) = (low.floor().max(Vec2::ZERO), high.ceil().max(Vec2::ZERO));
        let ends = [[0, 0], [1, 0], [1, 1], [0, 1]].map(|[x, y]: [usize; 2]| {
            let x = [piece.from[0], piece.to[0]][x];
            let y = [piece.from[1], piece.to[1]][y];
            piece.place(lay, [f32::from(x), f32::from(y)])
        });
        let across = |y: f32| {
            let (mut from, mut to) = (f32::INFINITY, f32::NEG_INFINITY);
            for (a, b) in (0..4).map(|i| (ends[i], ends[(i + 1) % 4])) {
                let (top, bottom) = (a.y.min(b.y) - 1.0, a.y.max(b.y) + 1.0);
                if y < top || y > bottom {
                    continue;
                }
                let at = |y: f32| match (b.y - a.y).abs() < 1e-3 {
                    true => [a.x, b.x],
                    false => [a.x + (b.x - a.x) * ((y - a.y) / (b.y - a.y)).clamp(0.0, 1.0); 2],
                };
                for x in [at(y - 1.0), at(y + 1.0)].into_iter().flatten() {
                    (from, to) = (from.min(x - 2.0), to.max(x + 2.0));
                }
            }
            (from, to)
        };
        let art = match (lay.bare, lay.male) {
            (false, _) => &*ART,
            (true, false) => &*BARE,
            (true, true) => &*BARE_MALE,
        };
        let lamp = lay.light.map(Lamp::new);
        let hull = lay.within.map(Hull::new);
        let holds = |on: Vec2| hull.as_ref().is_none_or(|hull| hull.holds(on));
        for y in low.y as usize..(high.y as usize).min(HEIGHT) {
            let (from, to) = across(y as f32 + 0.5);
            let (from, to) = (from.max(low.x), to.min(high.x));
            for x in from as usize..(to.max(0.0) as usize).min(WIDTH) {
                let on = Vec2::new(x as f32 + 0.5, y as f32 + 0.5);
                let off = on - lay.root;
                let at = bone * (off.dot(lay.along) / lay.long)
                    + bone.perp() * (off.dot(lay.along.perp()) * over / lay.wide);
                let at = root + at * STEP;
                let inside = at.x >= f32::from(piece.from[0])
                    && at.x < f32::from(piece.to[0])
                    && at.y >= f32::from(piece.from[1])
                    && at.y < f32::from(piece.to[1]);
                let at = (at - CORNER) / GRAIN;
                if !inside || at.x < 0.0 || at.y < 0.0 {
                    continue;
                }
                let (u, v) = (at.x as usize, at.y as usize);
                if u >= art.across || v >= art.down {
                    continue;
                }
                let color = art.colors[v * art.across + u];
                if color == 0 || !holds(on) {
                    continue;
                }
                // What is bare has its part with it, for skin is the same wherever it is.
                let color = if lay.bare {
                    color
                } else {
                    piece.part as u8 * COLORS as u8 + color
                };
                let color = lamp.as_ref().map_or(color, |l| l.falls(color, on));
                self.0[y * WIDTH + x] = color | if lay.right_leg { RIGHT_LEG } else { 0 };
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn without_the_art_there_is_something_to_see_in_every_box() {
        assert!(Art::read(b"version https://git-lfs.github.com/spec/v1").is_none());
        let plain = Art::paint(body::plain);
        for p in [
            HEAD, HEAD_LIT, HIPS_FRONT, HIPS_SIDE, COAT_FRONT, COAT_SIDE, COAT_BACK, SWORD,
        ]
        .into_iter()
        .chain(
            [UPPERARM, FOREARM, HAND, THIGH, CALF, BOOT]
                .into_iter()
                .flatten(),
        ) {
            for art in [&plain, &*BARE] {
                if std::ptr::eq(art, &*BARE) && matches!(p.part, Part::Head | Part::Gear) {
                    continue;
                }
                let at = |p: [i16; 2]| p.map(|n| usize::from(n.unsigned_abs() - 5) / 2);
                let ([left, top], [right, bottom]) = (at(p.from), at(p.to));
                let drawn = (top..bottom)
                    .flat_map(|y| (left..right).map(move |x| y * art.across + x))
                    .filter(|i| art.colors[*i] > 0)
                    .count();
                let all = (right - left) * (bottom - top);
                assert!(drawn * 4 > all, "{p:?}: {drawn} of {all}");
            }
        }
    }

    #[test]
    fn a_tile_is_two_across_to_one_down() {
        let camera = Camera::new(0.0);
        let off = |at| camera.see(at) - camera.see(Vec3::ZERO);
        assert!(off(Vec3::X).distance(Vec2::new(72.0, 36.0)) < 1e-3);
        assert!(off(Vec3::Z).distance(Vec2::new(-72.0, 36.0)) < 1e-3);
    }

    #[test]
    fn a_piece_laid_as_it_was_painted_comes_out_as_it_was_painted() {
        for p in [HEAD, COAT_FRONT, COAT_SIDE, COAT_BACK, THIGH[0], SWORD] {
            let root = Vec2::splat(100.0) + ((Vec2::from(p.root) - CORNER) / STEP).fract();
            let lay = Lay::new(root, p.painted(false), 1.0, false);
            let mut cell = Cell::default();
            cell.lay(&p, &lay);
            let drawn = cell.0.iter().filter(|c| **c > 0).count();
            let mut painted = 0;
            for y in (p.from[1]..p.to[1]).step_by(4) {
                for x in (p.from[0]..p.to[0]).step_by(4) {
                    let at = (Vec2::new(f32::from(x), f32::from(y)) + 2.0 - CORNER) / GRAIN;
                    painted +=
                        usize::from(ART.colors[at.y as usize * ART.across + at.x as usize] > 0);
                }
            }
            assert!(
                drawn.abs_diff(painted) * 20 < painted,
                "{p:?}: {drawn} of {painted}"
            );
        }
    }
}
