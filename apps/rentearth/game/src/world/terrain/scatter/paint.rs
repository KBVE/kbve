//! The pictures plants are drawn in, painted in code: leaves, fronds, bark
//! and petals in one atlas, a stone's grain, and each tree as it looks from
//! far off.

use std::f32::consts::TAU;

use bevy::asset::RenderAssetUsages;
use bevy::image::{ImageAddressMode, ImageFilterMode, ImageSampler, ImageSamplerDescriptor};
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};

use super::grow::Sprout;

/// Texels a side of an atlas, cells a side of it, and of a cell.
const SIDE: usize = 1024;
const CELLS: usize = 4;
const CELL: usize = SIDE / CELLS;
/// Texels of a cell's edge kept out of its leaves' uvs.
const INSET: f32 = 2.0;
/// The alpha a texel is drawn from.
pub const CUT: f32 = 0.45;
/// Texels a side of a stone's grain.
const GRAIN: usize = 256;

/// The leaf atlas's cells, in order.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Cell {
    Oak,
    Birch,
    Spruce,
    Pine,
    Fern,
    Shrub,
    Palm,
    Willow,
    OakBark,
    BirchBark,
    PineBark,
    GreyBark,
    Flowers,
    Reed,
    Scrub,
    Leaf,
}

/// Where cell `n` of an atlas lies in it.
pub fn cell(n: usize) -> Rect {
    let corner = Vec2::new((n % CELLS) as f32, (n / CELLS) as f32) * CELL as f32;
    Rect::from_corners(
        (corner + INSET) / SIDE as f32,
        (corner + CELL as f32 - INSET) / SIDE as f32,
    )
}

impl Cell {
    pub fn uv(self) -> Rect {
        cell(self as usize)
    }

    /// The half of the leaf's cell that is all leaf.
    pub fn blade() -> Rect {
        let whole = Cell::Leaf.uv();
        Rect::from_corners(
            whole.min,
            Vec2::new(whole.min.x + whole.width() * 0.44, whole.max.y),
        )
    }

    /// The half of it strewn with fallen ones.
    pub fn fallen() -> Rect {
        let whole = Cell::Leaf.uv();
        Rect::from_corners(Vec2::new(whole.center().x, whole.min.y), whole.max)
    }

    /// One of the four flowers painted in the flowers' cell.
    pub fn flower(n: usize) -> Rect {
        let whole = Cell::Flowers.uv();
        let half = whole.size() / 2.0;
        let corner = whole.min + half * Vec2::new((n % 2) as f32, (n / 2 % 2) as f32);
        Rect::from_corners(corner, corner + half)
    }
}

/// Numbers from nought to one, the same from the same seed.
pub struct Roll(u32);

impl Roll {
    pub fn new(seed: u32) -> Self {
        Self(seed.wrapping_mul(0x9e37_79b9) ^ 0x5bd1_e995 | 1)
    }

    pub fn next(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        (self.0 >> 8) as f32 / 0x00ff_ffff as f32
    }

    pub fn between(&mut self, low: f32, high: f32) -> f32 {
        low + (high - low) * self.next()
    }

    /// Either side of nought.
    pub fn off(&mut self, by: f32) -> f32 {
        self.between(-by, by)
    }
}

/// An atlas as it is painted: sRGB colour and alpha, nought to one.
pub struct Picture {
    texels: Vec<Vec4>,
}

fn lattice(x: i32, y: i32, period: IVec2, salt: u32) -> f32 {
    let (x, y) = (x.rem_euclid(period.x) as u32, y.rem_euclid(period.y) as u32);
    let mut h = x.wrapping_mul(0x8da6_b343) ^ y.wrapping_mul(0xd816_3841) ^ salt;
    h ^= h >> 13;
    h = h.wrapping_mul(0x5bd1_e995);
    (h ^ (h >> 15)) as f32 / u32::MAX as f32
}

/// Value noise whose lattice repeats every `period` cells across.
fn noise(x: f32, y: f32, period: i32, salt: u32) -> f32 {
    repeating(x, y, IVec2::new(period, 1024), salt)
}

fn repeating(x: f32, y: f32, period: IVec2, salt: u32) -> f32 {
    let (cx, cy) = (x.floor(), y.floor());
    let smooth = |t: f32| t * t * (3.0 - 2.0 * t);
    let (fx, fy) = (smooth(x - cx), smooth(y - cy));
    let (ix, iy) = (cx as i32, cy as i32);
    let at = |i, j| lattice(ix + i, iy + j, period, salt);
    at(0, 0)
        .lerp(at(1, 0), fx)
        .lerp(at(0, 1).lerp(at(1, 1), fx), fy)
}

/// A leaf's outline: how wide it is, of its widest, `t` of the way along.
#[derive(Clone, Copy)]
enum Outline {
    Leaf,
    Needle,
    Petal,
    Twig,
}

impl Outline {
    fn at(self, t: f32) -> f32 {
        match self {
            Outline::Leaf => (std::f32::consts::PI * t.powf(0.8)).sin().max(0.0),
            Outline::Needle => (1.0 - t).min(t * 6.0).clamp(0.0, 1.0).sqrt(),
            Outline::Petal => (std::f32::consts::PI * t.powf(1.7))
                .sin()
                .max(0.0)
                .powf(0.7),
            Outline::Twig => 1.0 - 0.65 * t,
        }
    }
}

impl Picture {
    fn blank() -> Self {
        Self {
            texels: vec![Vec4::ZERO; SIDE * SIDE],
        }
    }

    /// The texel `uv` lies in.
    pub fn sample(&self, uv: Vec2) -> Vec4 {
        let at = (uv * SIDE as f32)
            .as_ivec2()
            .clamp(IVec2::ZERO, IVec2::splat(SIDE as i32 - 1));
        self.texels[at.y as usize * SIDE + at.x as usize]
    }

    /// One leaf in cell `n`, from `at` (in cells, y up) toward `way`.
    #[allow(clippy::too_many_arguments)]
    fn leaf(
        &mut self,
        n: usize,
        at: Vec2,
        way: Vec2,
        length: f32,
        width: f32,
        colour: Vec3,
        outline: Outline,
    ) {
        let side = CELL as f32;
        let place = |p: Vec2| Vec2::new(p.x * side, (1.0 - p.y) * side);
        let way = way.normalize_or(Vec2::Y);
        let (from, to) = (place(at), place(at + way * length));
        let along = (to - from).normalize_or(Vec2::Y);
        let across = along.perp();
        let (long, wide) = (length * side, width * side);
        let pad = Vec2::splat(wide + 1.0);
        let low = (from.min(to) - pad).max(Vec2::splat(INSET + 1.0));
        let high = (from.max(to) + pad).min(Vec2::splat(side - INSET - 2.0));
        let corner = Vec2::new((n % CELLS) as f32, (n / CELLS) as f32) * side;
        for y in low.y as i32..=high.y as i32 {
            for x in low.x as i32..=high.x as i32 {
                let off = Vec2::new(x as f32 + 0.5, y as f32 + 0.5) - from;
                let t = off.dot(along) / long;
                if !(0.0..=1.0).contains(&t) {
                    continue;
                }
                let s = off.dot(across);
                let half = 0.5 * wide * outline.at(t);
                let cover = (half - s.abs() + 0.5).clamp(0.0, 1.0);
                if cover <= 0.0 {
                    continue;
                }
                let shade = match outline {
                    Outline::Leaf => {
                        let vein = (1.0 - s.abs() / (0.08 * wide).max(0.7)).max(0.0);
                        let ribs = 0.05 * (t * 34.0 - s.abs() / wide * 22.0).sin();
                        0.86 + 0.2 * t + 0.05 * s.signum() + 0.16 * vein + ribs
                    }
                    Outline::Petal => 0.72 + 0.32 * t,
                    Outline::Needle => 0.8 + 0.3 * t,
                    Outline::Twig => 1.0 - 0.3 * (s / half.max(0.5)),
                };
                let at = (corner.y as usize + y as usize) * SIDE + corner.x as usize + x as usize;
                let under = &mut self.texels[at];
                let mixed = match under.w > 0.0 {
                    true => under.truncate().lerp(colour * shade, cover),
                    false => colour * shade,
                };
                *under = mixed.extend(under.w.max(cover));
            }
        }
    }

    fn fill(&mut self, n: usize, colour: impl Fn(f32, f32) -> Vec3) {
        let (cx, cy) = (n % CELLS * CELL, n / CELLS * CELL);
        for y in 0..CELL {
            for x in 0..CELL {
                let (u, v) = (x as f32 / CELL as f32, y as f32 / CELL as f32);
                self.texels[(cy + y) * SIDE + cx + x] = colour(u, v).extend(1.0);
            }
        }
    }

    /// Leaves thick about twigs, the dark ones behind.
    fn sprig(&mut self, n: Cell, colour: Vec3, leaves: usize, length: f32, width: f32) {
        let mut roll = Roll::new(n as u32 + 11);
        let n = n as usize;
        let foot = Vec2::new(0.5, 0.02);
        let wood = Vec3::new(0.3, 0.23, 0.15);
        let twigs: Vec<(Vec2, Vec2)> = (0..7)
            .map(|k| {
                let a = (k as f32 / 6.0 - 0.5) * 1.9 + roll.off(0.12);
                (
                    Vec2::new(a.sin(), a.cos()),
                    Vec2::new(0.0, 0.16 + 0.1 * (k % 2) as f32),
                )
            })
            .map(|(way, lift)| (foot + lift, way))
            .collect();
        self.leaf(n, foot, Vec2::Y, 0.6, 0.03, wood, Outline::Twig);
        for (at, way) in &twigs {
            self.leaf(n, *at, *way, 0.5, 0.018, wood, Outline::Twig);
        }
        for (shade, share) in [(0.5, 0.4), (0.75, 0.35), (1.0, 0.25)] {
            for _ in 0..(leaves as f32 * share) as usize {
                let (at, way) = twigs[(roll.next() * 6.99) as usize];
                let t = roll.next().sqrt();
                let side = if roll.next() > 0.5 { 1.0 } else { -1.0 };
                let grows = Vec2::from_angle(side * roll.between(0.2, 1.25)).rotate(way);
                let tone = shade * roll.between(0.88, 1.12);
                let warm = Vec3::new(1.0 + roll.off(0.1), 1.0, 1.0 + roll.off(0.12));
                self.leaf(
                    n,
                    at + way * (0.06 + 0.44 * t),
                    grows,
                    length * roll.between(0.75, 1.15),
                    width * roll.between(0.8, 1.15),
                    colour * tone * warm,
                    Outline::Leaf,
                );
            }
        }
    }

    /// A spray: twigs bristling with needles, the air seen between them.
    fn spruce(&mut self) {
        let mut roll = Roll::new(71);
        let n = Cell::Spruce as usize;
        let green = Vec3::new(0.23, 0.35, 0.2);
        let wood = Vec3::new(0.26, 0.19, 0.13);
        let foot = Vec2::new(0.5, 0.01);
        let mut twigs: Vec<(Vec2, Vec2, f32, f32)> = vec![(foot, Vec2::Y, 0.93, 0.8)];
        for (shade, step) in [(0.55, 0.1), (0.95, 0.085)] {
            let mut t = 0.03f32;
            while t < 0.88 {
                for side in [-1.0f32, 1.0] {
                    let long = (0.5 * (1.0 - t).powf(0.8) + 0.08) * roll.between(0.75, 1.1);
                    let way = Vec2::from_angle(side * roll.between(0.6, 0.95)).rotate(Vec2::Y);
                    let at = foot + Vec2::Y * (t + roll.off(0.02));
                    twigs.push((at, way, long, shade));
                }
                t += step;
            }
        }
        twigs.sort_by(|a, b| a.3.total_cmp(&b.3));
        for (at, way, long, shade) in twigs {
            self.leaf(n, at, way, long, 0.012, wood * shade, Outline::Twig);
            let mut d = 0.0;
            while d < long {
                for hand in [-1.0f32, 1.0] {
                    let needle = Vec2::from_angle(hand * roll.between(0.4, 0.9)).rotate(way);
                    let tone = shade * (0.7 + 0.6 * d / long) * roll.between(0.85, 1.15);
                    self.leaf(
                        n,
                        at + way * d,
                        needle,
                        roll.between(0.035, 0.052),
                        0.013,
                        green * tone,
                        Outline::Needle,
                    );
                }
                d += 0.012;
            }
        }
    }

    fn pine(&mut self) {
        let mut roll = Roll::new(83);
        let n = Cell::Pine as usize;
        let green = Vec3::new(0.25, 0.37, 0.2);
        let wood = Vec3::new(0.36, 0.25, 0.17);
        let tufts = [
            (0.5, 0.36),
            (0.27, 0.48),
            (0.73, 0.46),
            (0.5, 0.6),
            (0.3, 0.7),
            (0.71, 0.69),
            (0.5, 0.8),
        ];
        let foot = Vec2::new(0.5, 0.02);
        for (x, y) in tufts {
            let to = Vec2::new(x, y);
            self.leaf(
                n,
                foot,
                to - foot,
                to.distance(foot),
                0.022,
                wood,
                Outline::Twig,
            );
        }
        for (x, y) in tufts {
            let at = Vec2::new(x, y);
            let way = (at - foot).normalize();
            for k in 0..90 {
                let shade = 0.6 + 0.5 * k as f32 / 90.0;
                let needle = Vec2::from_angle(roll.off(2.0)).rotate(way);
                self.leaf(
                    n,
                    at,
                    needle,
                    roll.between(0.13, 0.2),
                    0.011,
                    green * shade * roll.between(0.9, 1.1),
                    Outline::Needle,
                );
            }
        }
    }

    /// A frond's leaflets either side of its stalk.
    #[allow(clippy::too_many_arguments)]
    fn frond(
        &mut self,
        n: Cell,
        colour: Vec3,
        step: f32,
        long: impl Fn(f32) -> f32,
        wide: f32,
        turn: f32,
    ) {
        let mut roll = Roll::new(n as u32 + 41);
        let n = n as usize;
        let foot = Vec2::new(0.5, 0.01);
        for shade in [0.7, 1.0] {
            let mut t = 0.06;
            while t < 0.97 {
                for side in [-1.0f32, 1.0] {
                    let way =
                        Vec2::from_angle(side * (turn - 0.5 * t + roll.off(0.07))).rotate(Vec2::Y);
                    self.leaf(
                        n,
                        foot + Vec2::Y * (t + roll.off(step * 0.4)),
                        way,
                        long(t) * roll.between(0.88, 1.06),
                        wide,
                        colour * shade * roll.between(0.88, 1.1),
                        Outline::Leaf,
                    );
                }
                t += step;
            }
        }
        self.leaf(n, foot, Vec2::Y, 0.97, 0.02, colour * 1.05, Outline::Twig);
    }

    fn willow(&mut self) {
        let mut roll = Roll::new(97);
        let n = Cell::Willow as usize;
        let green = Vec3::new(0.43, 0.52, 0.24);
        for k in 0..9 {
            let x = 0.08 + 0.105 * k as f32;
            let long = roll.between(0.7, 0.97);
            let sway = roll.off(0.06);
            let at = |t: f32| Vec2::new(x + sway * t, 0.985 - t * long);
            self.leaf(
                n,
                at(0.0),
                at(1.0) - at(0.0),
                long,
                0.008,
                green * 0.6,
                Outline::Twig,
            );
            let mut t = 0.01;
            while t < 1.0 {
                for side in [-1.0f32, 1.0] {
                    let way = Vec2::from_angle(side * roll.between(0.25, 0.65)).rotate(-Vec2::Y);
                    let tone = roll.between(0.6, 1.08);
                    self.leaf(
                        n,
                        at(t),
                        way,
                        roll.between(0.07, 0.1),
                        0.022,
                        green * tone,
                        Outline::Leaf,
                    );
                }
                t += 0.035;
            }
        }
    }

    fn reeds(&mut self) {
        let mut roll = Roll::new(103);
        let n = Cell::Reed as usize;
        for k in 0..18 {
            let x = 0.14 + 0.72 * roll.next();
            let tone = 0.65 + 0.4 * k as f32 / 18.0;
            let way = Vec2::new(roll.off(0.22) + (x - 0.5) * 0.35, 1.0);
            let colour = Vec3::new(0.42, 0.47, 0.22) * tone;
            let long = roll.between(0.55, 0.92);
            self.leaf(
                n,
                Vec2::new(x, 0.0),
                way,
                long,
                0.034,
                colour,
                Outline::Needle,
            );
        }
        for (x, top) in [(0.36, 0.86), (0.6, 0.94)] {
            let stalk = Vec3::new(0.45, 0.43, 0.24);
            self.leaf(
                n,
                Vec2::new(x, 0.0),
                Vec2::Y,
                top,
                0.014,
                stalk,
                Outline::Twig,
            );
            let head = Vec3::new(0.3, 0.19, 0.11);
            self.leaf(
                n,
                Vec2::new(x, top - 0.2),
                Vec2::Y,
                0.17,
                0.05,
                head,
                Outline::Twig,
            );
        }
    }

    /// Four flowers, a quarter of the cell each, seen from over them.
    fn flowers(&mut self) {
        let n = Cell::Flowers as usize;
        let kinds = [
            (
                13,
                0.05,
                Vec3::new(0.95, 0.94, 0.9),
                Vec3::new(0.9, 0.7, 0.12),
            ),
            (
                5,
                0.15,
                Vec3::new(0.85, 0.16, 0.1),
                Vec3::new(0.13, 0.1, 0.1),
            ),
            (
                7,
                0.085,
                Vec3::new(0.46, 0.36, 0.8),
                Vec3::new(0.85, 0.8, 0.4),
            ),
            (
                9,
                0.075,
                Vec3::new(0.95, 0.78, 0.14),
                Vec3::new(0.6, 0.38, 0.08),
            ),
        ];
        for (k, (petals, width, colour, heart)) in kinds.into_iter().enumerate() {
            let mut roll = Roll::new(k as u32 + 7);
            let middle = Vec2::new(0.25 + 0.5 * (k % 2) as f32, 0.75 - 0.5 * (k / 2) as f32);
            for p in 0..petals {
                let way = Vec2::from_angle((p as f32 + roll.off(0.2)) / petals as f32 * TAU);
                let tone = roll.between(0.88, 1.05);
                self.leaf(
                    n,
                    middle,
                    way,
                    roll.between(0.19, 0.225),
                    width,
                    colour * tone,
                    Outline::Petal,
                );
            }
            for p in 0..12 {
                let way = Vec2::from_angle(p as f32 / 12.0 * TAU);
                let tone = roll.between(0.8, 1.1);
                self.leaf(n, middle, way, 0.055, 0.04, heart * tone, Outline::Twig);
            }
        }
    }

    fn barks(&mut self) {
        // Plates parted by furrows that run up the trunk: how far into a
        // plate, nought to one, and the plate's own number.
        let plated = |u: f32, v: f32, across: i32, down: f32, salt: u32| {
            let x = u * across as f32 + (noise(u * 6.0, v * 6.0, 6, salt ^ 9) - 0.5) * 1.1;
            let y = v * down + (noise(u * 9.0, v * 4.0, 9, salt ^ 3) - 0.5) * 0.6;
            let (mut first, mut second, mut own) = (9.0f32, 9.0f32, 0.0);
            for j in -1..=1 {
                for i in -1..=1 {
                    let c = IVec2::new(x.floor() as i32 + i, y.floor() as i32 + j);
                    let period = IVec2::new(across, 1024);
                    let spot = Vec2::new(
                        c.x as f32 + 0.15 + 0.7 * lattice(c.x, c.y, period, salt),
                        c.y as f32 + lattice(c.x, c.y, period, salt ^ 77),
                    );
                    let d = spot.distance(Vec2::new(x, y));
                    if d < first {
                        (first, second) = (d, first);
                        own = lattice(c.x, c.y, period, salt ^ 41);
                    } else {
                        second = second.min(d);
                    }
                }
            }
            let t = ((second - first) / 0.45).clamp(0.0, 1.0);
            (t * t * (3.0 - 2.0 * t), own)
        };
        // Fine threads up the grain.
        let threads = |u: f32, v: f32, salt: u32| {
            0.6 * noise(u * 56.0, v * 9.0, 56, salt)
                + 0.4 * noise(u * 110.0, v * 34.0, 110, salt ^ 5)
        };
        let rough = |u: f32, v: f32, across: i32, down: f32, salt: u32| {
            let (inner, own) = plated(u, v, across, down, salt);
            (0.06 + inner * (0.34 + 0.16 * own) + 0.9 * (threads(u, v, salt) - 0.28))
                .clamp(0.0, 1.0)
        };
        self.fill(Cell::OakBark as usize, |u, v| {
            let h = rough(u, v, 21, 1.5, 21);
            let moss = noise(u * 7.0, v * 5.0, 7, 33);
            Vec3::new(0.25, 0.2, 0.155)
                .lerp(Vec3::new(0.54, 0.47, 0.38), h)
                .lerp(
                    Vec3::new(0.33, 0.36, 0.2),
                    ((moss - 0.6) * 1.6).clamp(0.0, 0.3),
                )
        });
        self.fill(Cell::BirchBark as usize, |u, v| {
            let fine = noise(u * 30.0, v * 30.0, 30, 3);
            let lines = noise(u * 5.0, v * 36.0, 5, 8);
            let scar = noise(u * 3.0, v * 5.0, 3, 14);
            let dark = ((lines - 0.72) * 9.0)
                .clamp(0.0, 0.9)
                .max(((scar - 0.8) * 9.0).clamp(0.0, 0.95));
            Vec3::new(0.86, 0.84, 0.79)
                .lerp(Vec3::new(0.72, 0.69, 0.64), fine)
                .lerp(Vec3::new(0.14, 0.12, 0.11), dark)
        });
        self.fill(Cell::PineBark as usize, |u, v| {
            let h = rough(u, v, 14, 2.6, 51);
            let tint = noise(u * 6.0, v * 6.0, 6, 4);
            Vec3::new(0.25, 0.18, 0.14).lerp(
                Vec3::new(0.54, 0.39, 0.29).lerp(Vec3::new(0.46, 0.41, 0.36), tint),
                h,
            )
        });
        self.fill(Cell::GreyBark as usize, |u, v| {
            let ring = noise(u * 3.0, v * 14.0, 3, 6);
            let h = threads(u, v, 77) * 0.7 + ring * 0.3;
            Vec3::new(0.34, 0.3, 0.26).lerp(Vec3::new(0.58, 0.54, 0.48), h)
        });
        let n = Cell::Leaf as usize;
        self.fill(n, |u, v| {
            let fine = noise(u * 20.0, v * 20.0, 20, 2);
            Vec3::new(0.3, 0.42, 0.18) * (0.85 + 0.25 * fine)
        });
        let (cx, cy) = (n % CELLS * CELL, n / CELLS * CELL);
        for y in 0..CELL {
            let row = (cy + y) * SIDE + cx;
            self.texels[row + CELL * 47 / 100..row + CELL].fill(Vec4::ZERO);
        }
        let mut roll = Roll::new(131);
        let browns = [
            Vec3::new(0.46, 0.32, 0.17),
            Vec3::new(0.56, 0.42, 0.21),
            Vec3::new(0.36, 0.25, 0.15),
            Vec3::new(0.52, 0.31, 0.14),
            Vec3::new(0.46, 0.45, 0.22),
        ];
        for k in 0..74 {
            let at = Vec2::new(roll.between(0.62, 0.88), roll.between(0.08, 0.92));
            let way = Vec2::from_angle(roll.between(0.0, TAU));
            let tone = (0.6 + 0.4 * k as f32 / 74.0) * roll.between(0.85, 1.1);
            self.leaf(
                n,
                at,
                way,
                roll.between(0.07, 0.11),
                roll.between(0.035, 0.055),
                browns[(roll.next() * 4.99) as usize] * tone,
                Outline::Leaf,
            );
        }
    }

    /// The plants' atlas.
    pub fn leaves() -> Self {
        let mut made = Self::blank();
        made.sprig(Cell::Oak, Vec3::new(0.35, 0.45, 0.18), 150, 0.17, 0.085);
        made.sprig(Cell::Birch, Vec3::new(0.46, 0.55, 0.22), 170, 0.12, 0.075);
        made.sprig(Cell::Shrub, Vec3::new(0.34, 0.45, 0.21), 190, 0.13, 0.055);
        made.sprig(Cell::Scrub, Vec3::new(0.47, 0.48, 0.27), 210, 0.1, 0.04);
        made.spruce();
        made.pine();
        let fern = Vec3::new(0.35, 0.5, 0.18);
        made.frond(
            Cell::Fern,
            fern,
            0.044,
            |t| 0.46 * (1.0 - t).powf(0.8) * (0.5 + 2.2 * t).min(1.0) + 0.02,
            0.034,
            1.3,
        );
        let palm = Vec3::new(0.36, 0.48, 0.2);
        made.frond(
            Cell::Palm,
            palm,
            0.02,
            |t| 0.5 * (1.0 - 0.75 * t) * (0.5 + 3.0 * t).min(1.0),
            0.032,
            1.0,
        );
        made.willow();
        made.reeds();
        made.flowers();
        made.barks();
        made
    }

    /// `sprout` as it stands, turned `yaw`, drawn into cell `n` of `colours`
    /// and its normals into the same of `normals`: `wide` metres either side
    /// and `tall` up fill the cell.
    pub fn portray(
        &self,
        sprout: &Sprout,
        (yaw, stone): (f32, bool),
        (wide, tall): (f32, f32),
        n: usize,
        colours: &mut Picture,
        normals: &mut Picture,
    ) {
        let side = CELL as f32;
        let inner = side - 2.0 * INSET;
        let turn = Quat::from_rotation_y(yaw);
        let corner = Vec2::new((n % CELLS) as f32, (n / CELLS) as f32) * side;
        let (low, high) = (INSET as i32, (side - INSET) as i32 - 1);
        let mut deep = vec![f32::MIN; CELL * CELL];
        for face in sprout.faces.as_chunks::<3>().0 {
            let v = face.map(|i| i as usize);
            let at = v.map(|i| {
                let p = turn * sprout.positions[i];
                Vec3::new(
                    INSET + (p.x / wide * 0.5 + 0.5) * inner,
                    INSET + (1.0 - p.y / tall) * inner,
                    p.z,
                )
            });
            let cross = |a: Vec2, b: Vec2| a.perp_dot(b);
            let area = cross((at[1] - at[0]).xy(), (at[2] - at[0]).xy());
            if area.abs() < 1e-4 {
                continue;
            }
            let min = at[0].min(at[1]).min(at[2]);
            let max = at[0].max(at[1]).max(at[2]);
            for y in (min.y as i32).max(low)..=(max.y as i32).min(high) {
                for x in (min.x as i32).max(low)..=(max.x as i32).min(high) {
                    let p = Vec2::new(x as f32 + 0.5, y as f32 + 0.5);
                    let w1 = cross(p - at[0].xy(), (at[2] - at[0]).xy()) / area;
                    let w2 = cross((at[1] - at[0]).xy(), p - at[0].xy()) / area;
                    let w = [1.0 - w1 - w2, w1, w2];
                    if w.iter().any(|w| *w < 0.0) {
                        continue;
                    }
                    let depth = w[0] * at[0].z + w[1] * at[1].z + w[2] * at[2].z;
                    let place = y as usize * CELL + x as usize;
                    if depth <= deep[place] {
                        continue;
                    }
                    let uv: Vec2 = (0..3).map(|k| sprout.uvs[v[k]] * w[k]).sum();
                    let texel = match stone {
                        true => Vec4::new(0.5, 0.49, 0.47, 1.0),
                        false => self.sample(uv),
                    };
                    if texel.w < CUT {
                        continue;
                    }
                    deep[place] = depth;
                    let tint: Vec3 = (0..3).map(|k| sprout.colours[v[k]].truncate() * w[k]).sum();
                    let mut normal: Vec3 = (0..3).map(|k| turn * sprout.normals[v[k]] * w[k]).sum();
                    normal.z = normal.z.max(0.1);
                    let normal = normal.normalize_or(Vec3::Z) * 0.5 + 0.5;
                    // The tint is linear, the texel as it is stored.
                    let seen = texel.truncate() * tint.max(Vec3::ZERO).powf(1.0 / 2.2);
                    let into =
                        (corner.y as usize + y as usize) * SIDE + corner.x as usize + x as usize;
                    colours.texels[into] = seen.extend(1.0);
                    normals.texels[into] = normal.extend(1.0);
                }
            }
        }
    }

    pub fn blanks() -> [Self; 2] {
        [Self::blank(), Self::blank()]
    }

    /// As the GPU has it, with mips whose leaves cover as much of each cell
    /// as the whole picture's do: plain mips thin them to nothing.
    pub fn image(self, srgb: bool) -> Image {
        let mut level = self.texels;
        let mut side = SIDE;
        let means: Vec<Vec3> = (0..CELLS * CELLS)
            .map(|n| {
                let sum = texels_of(n, side)
                    .map(|at| level[at])
                    .fold(Vec4::ZERO, |sum, t| sum + (t.truncate() * t.w).extend(t.w));
                sum.truncate() / sum.w.max(1.0)
            })
            .collect();
        let covered: Vec<f32> = (0..CELLS * CELLS)
            .map(|n| coverage(&level, n, side, 1.0))
            .collect();
        let mut data = Vec::with_capacity(SIDE * SIDE * 6);
        let mut levels = 0;
        loop {
            levels += 1;
            let across = side / CELLS;
            let scales: Vec<f32> = match across >= 2 && levels > 1 {
                true => (0..CELLS * CELLS)
                    .map(|n| keeping(&level, n, side, covered[n]))
                    .collect(),
                false => vec![1.0; CELLS * CELLS],
            };
            for y in 0..side {
                for x in 0..side {
                    let n = (y * CELLS / side) * CELLS + x * CELLS / side;
                    let t = level[y * side + x];
                    let colour = match t.w > 0.0 {
                        true => t.truncate(),
                        false => means[n],
                    };
                    data.extend(
                        colour
                            .to_array()
                            .map(|c| (c.clamp(0.0, 1.0) * 255.0 + 0.5) as u8),
                    );
                    data.push(((t.w * scales[n]).clamp(0.0, 1.0) * 255.0 + 0.5) as u8);
                }
            }
            if side == 1 {
                break;
            }
            let half = side / 2;
            let mut next = vec![Vec4::ZERO; half * half];
            for (at, into) in next.iter_mut().enumerate() {
                let (x, y) = (at % half * 2, at / half * 2);
                let four =
                    [(0, 0), (1, 0), (0, 1), (1, 1)].map(|(i, j)| level[(y + j) * side + x + i]);
                let whole: f32 = four.iter().map(|t| t.w).sum();
                if whole > 0.0 {
                    let colour: Vec3 = four.iter().map(|t| t.truncate() * t.w).sum();
                    *into = (colour / whole).extend(whole / 4.0);
                }
            }
            level = next;
            side = half;
        }
        imaged(SIDE, data, levels, srgb, ImageAddressMode::ClampToEdge)
    }
}

fn texels_of(n: usize, side: usize) -> impl Iterator<Item = usize> {
    let across = side / CELLS;
    let (cx, cy) = (n % CELLS * across, n / CELLS * across);
    (0..across * across).map(move |k| (cy + k / across) * side + cx + k % across)
}

/// The share of cell `n` drawn with its alpha scaled.
fn coverage(level: &[Vec4], n: usize, side: usize, scale: f32) -> f32 {
    let drawn = texels_of(n, side)
        .filter(|at| level[*at].w * scale >= CUT)
        .count();
    let across = side / CELLS;
    drawn as f32 / (across * across) as f32
}

/// The scale of cell `n`'s alpha that keeps it as covered as `wanted`.
fn keeping(level: &[Vec4], n: usize, side: usize, wanted: f32) -> f32 {
    let (mut low, mut high) = (0.5, 4.0);
    for _ in 0..8 {
        let middle = (low + high) / 2.0;
        match coverage(level, n, side, middle) < wanted {
            true => low = middle,
            false => high = middle,
        }
    }
    high
}

fn imaged(side: usize, data: Vec<u8>, levels: u32, srgb: bool, edge: ImageAddressMode) -> Image {
    let mut image = Image {
        data: Some(data),
        asset_usage: RenderAssetUsages::RENDER_WORLD,
        sampler: ImageSampler::Descriptor(ImageSamplerDescriptor {
            mag_filter: ImageFilterMode::Linear,
            min_filter: ImageFilterMode::Linear,
            mipmap_filter: ImageFilterMode::Linear,
            anisotropy_clamp: 8,
            address_mode_u: edge,
            address_mode_v: edge,
            ..default()
        }),
        ..default()
    };
    let descriptor = &mut image.texture_descriptor;
    descriptor.size = Extent3d {
        width: side as u32,
        height: side as u32,
        depth_or_array_layers: 1,
    };
    descriptor.dimension = TextureDimension::D2;
    descriptor.format = match srgb {
        true => TextureFormat::Rgba8UnormSrgb,
        false => TextureFormat::Rgba8Unorm,
    };
    descriptor.mip_level_count = levels;
    image
}

/// A stone's grain: lumps, grit and the dark of its cracks, repeating.
pub fn grain() -> Image {
    let mut data = Vec::with_capacity(GRAIN * GRAIN * 4);
    for y in 0..GRAIN {
        for x in 0..GRAIN {
            let (u, v) = (x as f32 / GRAIN as f32, y as f32 / GRAIN as f32);
            let each = |across: i32, salt| {
                let a = across as f32;
                repeating(u * a, v * a, IVec2::splat(across), salt)
            };
            let lump = |across: i32, salt| each(across, salt) * 0.6 + each(across * 2, salt) * 0.4;
            let crack = (each(6, 61) - 0.5).abs() * 2.0;
            let crack = (crack * 7.0).min(1.0);
            let shade =
                0.42 + 0.4 * lump(4, 17) + 0.3 * (lump(16, 5) - 0.5) + 0.18 * (lump(48, 29) - 0.5);
            let shade = shade * (0.72 + 0.28 * crack);
            let warm = 0.04 * (lump(3, 41) - 0.5);
            for c in [shade + warm, shade, shade - warm] {
                data.push((c.clamp(0.0, 1.0) * 255.0) as u8);
            }
            data.push(255);
        }
    }
    let mut image = imaged(GRAIN, data, 1, true, ImageAddressMode::Repeat);
    let sampler = image.sampler.clone();
    crate::actors::model::mipmapped(&mut image);
    image.sampler = sampler;
    image
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_atlas_fills_its_cells_and_keeps_to_them() {
        let leaves = Picture::leaves();
        for n in 0..CELLS * CELLS {
            let share = coverage(&leaves.texels, n, SIDE, 1.0);
            assert!(share > 0.2, "cell {n} is {share} drawn");
            assert!(
                n >= 8 && n != 12 && n != 13 && n != 14 || share < 0.9,
                "cell {n} is solid"
            );
        }
    }

    #[test]
    fn a_far_mip_is_as_leafy_as_the_whole() {
        let leaves = Picture::leaves();
        let whole = coverage(&leaves.texels, Cell::Pine as usize, SIDE, 1.0);
        let image = leaves.image(true);
        let data = image.data.as_ref().unwrap();
        let skipped: usize = (0..4).map(|l| (SIDE >> l) * (SIDE >> l) * 4).sum();
        let side = SIDE >> 4;
        let level: Vec<Vec4> = data[skipped..skipped + side * side * 4]
            .chunks(4)
            .map(|t| Vec4::new(0.0, 0.0, 0.0, t[3] as f32 / 255.0))
            .collect();
        let far = coverage(&level, Cell::Pine as usize, side, 1.0);
        assert!((far - whole).abs() < 0.12, "{whole} to {far}");
    }
}
