//! Trees, undergrowth and stones grown in code: each a mesh from a seed, as
//! fine as it is to be seen from close by or plainer for further off.

use std::f32::consts::{FRAC_PI_2, TAU};

use bevy::asset::RenderAssetUsages;
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::prelude::*;

use super::paint::{Cell, Roll};

/// The golden angle, which spreads boughs about a trunk.
const GOLDEN: f32 = 2.399_963;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Oak,
    Birch,
    Spruce,
    Pine,
    Palm,
    Willow,
    Acacia,
    Snag,
    Boulder,
    Driftwood,
    /// Hewn stone, a metre a side.
    Block,
    Pillar,
}

impl Kind {
    pub const ALL: [Kind; 12] = [
        Kind::Oak,
        Kind::Birch,
        Kind::Spruce,
        Kind::Pine,
        Kind::Palm,
        Kind::Willow,
        Kind::Acacia,
        Kind::Snag,
        Kind::Boulder,
        Kind::Driftwood,
        Kind::Block,
        Kind::Pillar,
    ];

    pub fn stone(self) -> bool {
        matches!(self, Kind::Boulder | Kind::Block | Kind::Pillar)
    }

    pub fn tree(self) -> bool {
        !self.stone() && self != Kind::Driftwood
    }

    /// Metres of a trunk's radius at its foot, at a size of one.
    pub fn girth(self) -> f32 {
        match self {
            Kind::Oak => 0.3,
            Kind::Willow => 0.28,
            Kind::Birch | Kind::Palm | Kind::Snag => 0.17,
            _ => 0.22,
        }
    }

    /// Where its far pictures lie in their atlas: none for a log.
    pub fn pictures(self) -> std::ops::Range<usize> {
        match self {
            Kind::Snag => 14..15,
            Kind::Boulder => 15..16,
            Kind::Driftwood | Kind::Block | Kind::Pillar => 0..0,
            tree => {
                let first = tree as usize * 2;
                first..first + 2
            }
        }
    }
}

/// What grows under the trees and in the grass.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Low {
    Shrub,
    Fern,
    Daisy,
    Poppy,
    Violet,
    Buttercup,
    Reed,
    Scrub,
    Pebbles,
    Litter,
    Moss,
}

impl Low {
    pub const ALL: [Low; 11] = [
        Low::Shrub,
        Low::Fern,
        Low::Daisy,
        Low::Poppy,
        Low::Violet,
        Low::Buttercup,
        Low::Reed,
        Low::Scrub,
        Low::Pebbles,
        Low::Litter,
        Low::Moss,
    ];
}

/// A mesh as it grows. A colour's alpha is how loose of the wood it is in
/// the wind; the second uv's x is one on a leaf.
#[derive(Default)]
pub struct Sprout {
    pub positions: Vec<Vec3>,
    pub normals: Vec<Vec3>,
    pub uvs: Vec<Vec2>,
    pub onward: Vec<Vec2>,
    pub colours: Vec<Vec4>,
    pub faces: Vec<u32>,
}

/// A card of leaves: from `base` along `along`, `half` either side.
struct Card {
    base: Vec3,
    along: Vec3,
    half: Vec3,
    /// How far its end droops.
    droop: f32,
    bends: usize,
    uv: Rect,
    tint: Vec3,
}

impl Sprout {
    pub fn corner(&mut self, at: Vec3, normal: Vec3, uv: Vec2, onward: Vec2, colour: Vec4) -> u32 {
        self.positions.push(at);
        self.normals.push(normal);
        self.uvs.push(uv);
        self.onward.push(onward);
        self.colours.push(colour);
        self.positions.len() as u32 - 1
    }

    #[cfg(test)]
    fn triangles(&self) -> usize {
        self.faces.len() / 3
    }

    /// Wood through `path`'s places, as thick as it says at each.
    fn limb(&mut self, path: &[(Vec3, f32)], sides: u32, bark: Cell, tint: Vec3) {
        let uv = bark.uv();
        let first = self.positions.len() as u32;
        let mossy = matches!(bark, Cell::OakBark | Cell::PineBark);
        let mut side = Vec3::ZERO;
        for (i, &(at, radius)) in path.iter().enumerate() {
            let (from, to) = (
                path[i.saturating_sub(1)].0,
                path[(i + 1).min(path.len() - 1)].0,
            );
            let along = (to - from).normalize_or(Vec3::Y);
            side = match i {
                0 => along.any_orthonormal_vector(),
                _ => (side - along * side.dot(along)).normalize_or(along.any_orthonormal_vector()),
            };
            let across = along.cross(side);
            let moss = if mossy { 0.7 - 0.5 * at.y } else { 0.0 };
            let tint = tint * Vec3::ONE.lerp(Vec3::new(0.75, 1.0, 0.5), moss.clamp(0.0, 0.7));
            for k in 0..=sides {
                let u = k as f32 / sides as f32;
                let (s, c) = (u * TAU).sin_cos();
                let out = side * c + across * s;
                let v = if i % 2 == 0 { uv.max.y } else { uv.min.y };
                let onto = Vec2::new(uv.min.x + uv.width() * u, v);
                self.corner(at + out * radius, out, onto, Vec2::ZERO, tint.extend(0.0));
            }
        }
        let ring = sides + 1;
        for i in 0..path.len() as u32 - 1 {
            for k in 0..sides {
                let a = first + i * ring + k;
                let (b, c, d) = (a + 1, a + ring, a + ring + 1);
                self.faces.extend([a, c, b, b, c, d]);
            }
        }
    }

    fn card(&mut self, card: &Card, normal: impl Fn(Vec3) -> Vec3) {
        let first = self.positions.len() as u32;
        for s in 0..=card.bends {
            let t = s as f32 / card.bends as f32;
            let middle = card.base + card.along * t - Vec3::Y * card.droop * t * t;
            for (hand, u) in [(-1.0, card.uv.min.x), (1.0, card.uv.max.x)] {
                let at = middle + card.half * hand;
                let uv = Vec2::new(u, card.uv.max.y - card.uv.height() * t);
                let loose = 0.35 + 0.65 * t;
                self.corner(at, normal(at), uv, Vec2::X, card.tint.extend(loose));
            }
        }
        for s in 0..card.bends as u32 {
            let a = first + s * 2;
            self.faces.extend([a, a + 1, a + 2, a + 1, a + 3, a + 2]);
        }
    }

    /// Leaves over a ball: `cards` of them, lit as the ball is and darker
    /// under it and within.
    fn crown(
        &mut self,
        roll: &mut Roll,
        ball: (Vec3, Vec3),
        cards: usize,
        size: f32,
        uv: Rect,
        tint: Vec3,
    ) {
        let (centre, radii) = ball;
        for k in 0..cards {
            let y = 1.0 - 1.85 * (k as f32 + 0.5) / cards as f32;
            let a = k as f32 * GOLDEN + roll.off(0.3);
            let flat = (1.0 - y * y).max(0.0).sqrt();
            let out = Vec3::new(a.cos() * flat, y, a.sin() * flat);
            let depth = roll.between(0.66, 1.0);
            let at = centre + out * radii * depth;
            let faces = (out + Vec3::new(roll.off(0.8), roll.off(0.6), roll.off(0.8)))
                .normalize_or(Vec3::Y);
            let spin = Quat::from_axis_angle(faces, roll.between(0.0, TAU));
            let along = spin * faces.any_orthonormal_vector();
            let half = along.cross(faces);
            let size = size * roll.between(0.8, 1.2);
            let shade = (0.6 + 0.25 * (y * 0.5 + 0.5) + 0.35 * (depth - 0.66) / 0.34)
                * roll.between(0.92, 1.08);
            self.card(
                &Card {
                    base: at - along * size * 0.5,
                    along: along * size,
                    half: half * size * 0.5,
                    droop: 0.0,
                    bends: 1,
                    uv,
                    tint: tint * shade,
                },
                |at| ((at - centre) / radii + Vec3::Y * 0.3).normalize_or(Vec3::Y),
            );
        }
    }

    /// A small stone, its ball `size` over.
    fn stone(&mut self, seed: u32, size: Vec3, at: Vec3) {
        let mut stone = boulder(seed, 1);
        let first = self.positions.len() as u32;
        self.positions
            .extend(stone.positions.iter().map(|p| *p * size + at));
        self.normals
            .extend(stone.normals.iter().map(|n| (*n / size).normalize_or(*n)));
        self.uvs.append(&mut stone.uvs);
        self.onward.append(&mut stone.onward);
        self.colours.append(&mut stone.colours);
        self.faces.extend(stone.faces.iter().map(|f| f + first));
    }

    /// As high and as far out as it reaches.
    pub fn reach(&self) -> (f32, f32) {
        let wide = self
            .positions
            .iter()
            .map(|p| p.xz().length())
            .fold(0.1, f32::max);
        let tall = self.positions.iter().map(|p| p.y).fold(0.1, f32::max);
        (wide, tall)
    }

    pub fn mesh(self) -> Mesh {
        let mesh = Mesh::new(
            PrimitiveTopology::TriangleList,
            RenderAssetUsages::RENDER_WORLD,
        )
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, self.positions)
        .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, self.normals)
        .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, self.uvs)
        .with_inserted_attribute(Mesh::ATTRIBUTE_UV_1, self.onward)
        .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, self.colours);
        mesh.with_inserted_indices(Indices::U32(self.faces))
    }
}

/// A limb from `from`, leaving `way`, `long`, curving toward `bent`.
fn curved(
    from: Vec3,
    way: Vec3,
    long: f32,
    bent: Vec3,
    thick: (f32, f32),
    points: usize,
) -> Vec<(Vec3, f32)> {
    (0..=points)
        .map(|i| {
            let t = i as f32 / points as f32;
            (
                from + way * long * t + bent * t * t,
                thick.0.lerp(thick.1, t),
            )
        })
        .collect()
}

/// A trunk `tall`, wandering a little, flared at its foot and sunk under it.
fn trunk(
    roll: &mut Roll,
    tall: f32,
    foot: f32,
    top: f32,
    wander: f32,
    points: usize,
) -> Vec<(Vec3, f32)> {
    let lean = Vec3::new(roll.off(wander), 0.0, roll.off(wander));
    let bow = Vec3::new(roll.off(wander), 0.0, roll.off(wander));
    let mut path = vec![
        (Vec3::NEG_Y * 0.6, foot * 1.9),
        (Vec3::Y * 0.05, foot * 1.5),
    ];
    for i in 1..=points {
        let t = i as f32 / points as f32;
        let at = Vec3::Y * tall * t + lean * t + bow * (t * std::f32::consts::PI).sin();
        path.push((at, (foot * 1.05).lerp(top, t)));
    }
    path
}

fn round(a: f32, up: f32) -> Vec3 {
    Vec3::new(a.cos() * up.cos(), up.sin(), a.sin() * up.cos())
}

/// A tree of `kind` from `seed`: `fine`, as it is from close by.
pub fn tree(kind: Kind, seed: u32, fine: bool) -> Sprout {
    let mut roll = Roll::new(seed.wrapping_mul(31) ^ ((kind as u32 + 1) * 977));
    let mut out = Sprout::default();
    let sides = if fine { 9 } else { 4 };
    match kind {
        Kind::Oak => oak(&mut out, &mut roll, sides, fine),
        Kind::Birch => birch(&mut out, &mut roll, sides, fine),
        Kind::Spruce => spruce(&mut out, &mut roll, sides, fine),
        Kind::Pine => pine(&mut out, &mut roll, sides, fine),
        Kind::Palm => palm(&mut out, &mut roll, sides, fine),
        Kind::Willow => willow(&mut out, &mut roll, sides, fine),
        Kind::Acacia => acacia(&mut out, &mut roll, sides, fine),
        Kind::Snag => snag(&mut out, &mut roll, sides, fine),
        Kind::Boulder => return boulder(seed, if fine { 6 } else { 2 }),
        Kind::Driftwood => driftwood(&mut out, &mut roll),
        Kind::Block => return hewn(seed, Vec3::ONE, fine),
        Kind::Pillar => return hewn(seed + 9, PILLAR, fine),
    }
    out
}

fn oak(out: &mut Sprout, roll: &mut Roll, sides: u32, fine: bool) {
    let tint = Vec3::ONE;
    let stem = trunk(roll, 4.8, 0.28, 0.15, 0.4, if fine { 6 } else { 3 });
    out.limb(&stem, sides, Cell::OakBark, tint);
    let boughs = if fine { 8 } else { 4 };
    for k in 0..boughs {
        let t = 0.45 + 0.5 * k as f32 / boughs as f32;
        let from = stem[1 + (t * (stem.len() - 2) as f32) as usize].0;
        let a = k as f32 * GOLDEN + roll.off(0.4);
        let way = round(a, roll.between(0.45, 0.95));
        let long = roll.between(2.2, 3.1);
        let bough = curved(
            from,
            way,
            long,
            Vec3::Y * 0.5,
            (0.11, 0.03),
            if fine { 4 } else { 2 },
        );
        out.limb(&bough, if fine { 5 } else { 3 }, Cell::OakBark, tint);
        if fine {
            for j in 0..2 {
                let (at, thick) = bough[2 + j];
                let off = round(a + roll.off(1.4), roll.between(0.1, 0.9));
                let twig = curved(at, off, 1.3, Vec3::Y * 0.2, (thick * 0.7, 0.012), 2);
                out.limb(&twig, 3, Cell::OakBark, tint);
            }
        }
    }
    // A broad ball with three lesser ones leaning out of it.
    let (cards, size) = if fine { (120, 1.35) } else { (36, 2.3) };
    let uv = Cell::Oak.uv();
    out.crown(
        roll,
        (Vec3::new(0.0, 5.7, 0.0), Vec3::new(2.5, 2.1, 2.5)),
        cards,
        size,
        uv,
        tint,
    );
    let first = roll.between(0.0, TAU);
    for k in 0..3 {
        let a = first + k as f32 * TAU / 3.0 + roll.off(0.4);
        let at = Vec3::new(a.cos() * 1.9, roll.between(4.4, 5.4), a.sin() * 1.9);
        let radii = Vec3::new(1.5, 1.15, 1.5) * roll.between(0.85, 1.15);
        out.crown(roll, (at, radii), cards / 3, size * 0.92, uv, tint * 0.94);
    }
}

fn birch(out: &mut Sprout, roll: &mut Roll, sides: u32, fine: bool) {
    let tint = Vec3::ONE;
    let stem = trunk(roll, 8.4, 0.15, 0.04, 0.5, if fine { 8 } else { 3 });
    out.limb(&stem, sides.min(7), Cell::BirchBark, tint);
    let boughs = if fine { 11 } else { 5 };
    let uv = Cell::Birch.uv();
    for k in 0..boughs {
        let t = 0.3 + 0.66 * k as f32 / boughs as f32;
        let from = Vec3::Y * 8.4 * t;
        let a = k as f32 * GOLDEN + roll.off(0.4);
        let long = 2.4 * (1.15 - t);
        let way = round(a, 0.75);
        let end = from + way * long;
        if fine {
            let bough = curved(from, way, long, Vec3::NEG_Y * 0.3, (0.04, 0.01), 2);
            out.limb(&bough, 3, Cell::BirchBark, Vec3::splat(0.6));
        }
        let radii = Vec3::new(0.95, 0.85, 0.95) * (1.25 - 0.5 * t);
        let cards = if fine { 15 } else { 7 };
        out.crown(
            roll,
            (end - way * long * 0.25, radii),
            cards,
            if fine { 1.0 } else { 1.6 },
            uv,
            tint,
        );
    }
    out.crown(
        roll,
        (Vec3::Y * 8.5, Vec3::new(0.7, 1.0, 0.7)),
        if fine { 14 } else { 5 },
        if fine { 0.95 } else { 1.4 },
        uv,
        tint,
    );
}

/// Metres a spruce's lowest sprays stay over its foot.
const CLEAR: f32 = 0.45;

fn spruce(out: &mut Sprout, roll: &mut Roll, sides: u32, fine: bool) {
    let tall = 12.5;
    let stem = trunk(roll, tall, 0.21, 0.015, 0.1, if fine { 8 } else { 3 });
    out.limb(&stem, sides.min(7), Cell::PineBark, Vec3::splat(0.85));
    let (whorls, step) = if fine { (22, 0.51) } else { (15, 0.75) };
    let uv = Cell::Spruce.uv();
    let outward = |at: Vec3| {
        let out = Vec3::new(at.x, 0.0, at.z).normalize_or(Vec3::X);
        (out * 0.85 + Vec3::Y * 0.6).normalize()
    };
    for w in 0..whorls {
        let y = 1.0 + w as f32 * step + roll.off(0.1);
        let t = (y / tall).min(1.0);
        let long = (2.75 * (1.0 - t).powf(0.85) + 0.25) * roll.between(0.88, 1.08);
        let arms = if fine {
            6 - (t * 2.5) as usize
        } else {
            5 - (t * 2.0) as usize
        };
        if fine {
            // Dead and shaded growth, so that the trunk is not seen through.
            for _ in 0..2 {
                let way = round(roll.between(0.0, TAU), -0.2) * long * 0.6;
                out.card(
                    &Card {
                        base: Vec3::Y * y - way * 0.2,
                        along: way * 1.2,
                        half: Vec3::Y * (long * 0.24).max(0.2),
                        droop: 0.0,
                        bends: 1,
                        uv,
                        tint: Vec3::splat(0.42),
                    },
                    outward,
                );
            }
        }
        for k in 0..arms {
            let a = (k as f32 + roll.off(0.22)) / arms as f32 * TAU + w as f32 * 1.3;
            let long = long * roll.between(0.8, 1.12);
            // Boughs at the top reach up, and hang at the foot.
            let along = round(a, -0.2 + 0.75 * t + roll.off(0.14)) * long;
            let base = Vec3::Y * (y + roll.off(0.22)).min(tall - 0.2);
            let side = along.cross(Vec3::Y).normalize_or(Vec3::X);
            let sag = 0.2 * long * (1.0 - 1.5 * t);
            let bough = |s: f32| base + along * s - Vec3::Y * sag * s * s;
            let way = |s: f32| (along - Vec3::Y * 2.0 * sag * s).normalize_or(Vec3::Y);
            let shade = roll.between(0.86, 1.1) + 0.16 * t;
            let mut spray = |at: Vec3, along: Vec3, half: Vec3, droop: f32, bends, tone: f32| {
                // The lowest are held clear of the ground.
                let dips = CLEAR + half.y.abs() + droop;
                let base = at.with_y(at.y.max(dips));
                let along = along.with_y(along.y.max(dips - base.y));
                let card = Card {
                    base,
                    along,
                    half,
                    droop,
                    bends,
                    uv,
                    tint: Vec3::splat(shade * tone),
                };
                out.card(&card, outward);
            };
            if !fine {
                let wide = (long * 0.5).max(0.4);
                spray(base, along * 1.05, side * wide, sag, 1, 0.95);
                let hung = (Vec3::Y * 0.9 + side * 0.4) * wide * 0.7;
                spray(base - Vec3::Y * 0.1, along * 0.95, hung, sag, 1, 0.75);
                continue;
            }
            let hung = (Vec3::Y * 0.9 + side * roll.off(0.5)) * long * 0.2;
            spray(bough(0.1) - hung * 0.5, along * 0.75, hung, sag, 1, 0.66);
            let end = long * 0.5 + 0.2;
            spray(
                bough(0.55),
                way(0.7) * end,
                side * end * 0.45,
                end * 0.14,
                2,
                1.06,
            );
            let sprays = 1 + (long / 0.45) as usize;
            for j in 0..sprays {
                let s = 0.16 + 0.74 * (j as f32 + roll.between(0.3, 0.7)) / sprays as f32;
                let hand = if j % 2 == 0 { 1.0 } else { -1.0 };
                let turned = Quat::from_rotation_y(hand * roll.between(0.5, 1.0)) * way(s);
                let heading = (turned - Vec3::Y * roll.between(0.1, 0.4)).normalize();
                let reach = (0.42 * long * (1.1 - s) + 0.36) * roll.between(0.85, 1.15);
                let flat = heading.cross(Vec3::Y).normalize_or(Vec3::X);
                let half = Quat::from_axis_angle(heading, roll.off(0.65)) * flat * reach * 0.46;
                let bends = if reach > 0.9 { 2 } else { 1 };
                spray(
                    bough(s),
                    heading * reach,
                    half,
                    reach * 0.2,
                    bends,
                    0.7 + 0.34 * s,
                );
            }
        }
    }
}

fn pine(out: &mut Sprout, roll: &mut Roll, sides: u32, fine: bool) {
    let stem = trunk(roll, 9.2, 0.24, 0.07, 0.7, if fine { 9 } else { 3 });
    out.limb(&stem, sides, Cell::PineBark, Vec3::ONE);
    let top = stem[stem.len() - 1].0;
    let clumps = if fine { 11 } else { 6 };
    for k in 0..clumps {
        let t = k as f32 / (clumps - 1) as f32;
        let from = top * (0.6 + 0.4 * t);
        let a = k as f32 * GOLDEN + roll.off(0.4);
        let long = 2.5 * (1.0 - t * 0.75) * roll.between(0.8, 1.15);
        let way = round(a, 0.2 + 0.7 * t);
        let bough = curved(
            from,
            way,
            long,
            Vec3::Y * 0.35,
            (0.07, 0.02),
            if fine { 3 } else { 1 },
        );
        out.limb(&bough, if fine { 4 } else { 3 }, Cell::PineBark, Vec3::ONE);
        let at = bough[bough.len() - 1].0 + Vec3::Y * 0.1;
        let radii = Vec3::new(1.15, 0.55, 1.15) * roll.between(0.85, 1.2);
        let cards = if fine { 16 } else { 7 };
        out.crown(
            roll,
            (at, radii),
            cards,
            if fine { 1.15 } else { 1.7 },
            Cell::Pine.uv(),
            Vec3::ONE,
        );
    }
}

fn palm(out: &mut Sprout, roll: &mut Roll, sides: u32, fine: bool) {
    let lean = roll.between(0.0, TAU);
    let off = Vec3::new(lean.cos(), 0.0, lean.sin()) * roll.between(0.6, 1.6);
    let rings = if fine { 9 } else { 4 };
    let path: Vec<(Vec3, f32)> = (0..=rings)
        .map(|i| {
            let t = i as f32 / rings as f32;
            let thick = 0.14 + 0.1 * (1.0 - t).powi(6);
            (Vec3::Y * (7.2 * t - 0.5) + off * t * t, thick)
        })
        .collect();
    out.limb(
        &path,
        sides.min(7),
        Cell::GreyBark,
        Vec3::new(0.9, 0.82, 0.7),
    );
    let top = path[rings].0;
    let fronds = if fine { 18 } else { 11 };
    for k in 0..fronds {
        let t = k as f32 / fronds as f32;
        let a = k as f32 * GOLDEN;
        let long = roll.between(2.5, 3.1);
        let along = round(a, 1.15 - 1.5 * t) * long;
        let side = along.cross(Vec3::Y).normalize_or(Vec3::X);
        let shade = roll.between(0.8, 1.0) * (1.05 - 0.35 * t);
        for roof in [-1.0f32, 1.0] {
            let turned = Quat::from_axis_angle(along.normalize(), roof * 0.3);
            out.card(
                &Card {
                    base: top,
                    along,
                    half: turned * side * 0.62,
                    droop: 1.1 + 0.5 * t,
                    bends: if fine { 4 } else { 2 },
                    uv: Cell::Palm.uv(),
                    tint: Vec3::splat(shade)
                        .lerp(Vec3::new(0.75, 0.55, 0.3), (t - 0.8).max(0.0) * 3.0),
                },
                |at| ((at - top) * 0.25 + Vec3::Y).normalize(),
            );
            if !fine {
                break;
            }
        }
    }
}

fn willow(out: &mut Sprout, roll: &mut Roll, sides: u32, fine: bool) {
    let stem = trunk(roll, 3.4, 0.27, 0.17, 0.5, 3);
    out.limb(&stem, sides, Cell::OakBark, Vec3::splat(0.9));
    let top = stem[stem.len() - 1].0;
    let boughs = if fine { 8 } else { 5 };
    for k in 0..boughs {
        let a = k as f32 * GOLDEN + roll.off(0.3);
        let way = round(a, roll.between(0.6, 1.1));
        let bough = curved(
            top,
            way,
            2.7,
            Vec3::NEG_Y * 0.5,
            (0.12, 0.03),
            if fine { 3 } else { 1 },
        );
        out.limb(
            &bough,
            if fine { 5 } else { 3 },
            Cell::OakBark,
            Vec3::splat(0.9),
        );
    }
    let centre = top + Vec3::Y * 0.6;
    let uv = Cell::Willow.uv();
    let curtains = if fine { 64 } else { 26 };
    for k in 0..curtains {
        let a = k as f32 * GOLDEN;
        let out_by = 0.35 + 0.65 * ((k as f32 + 0.5) / curtains as f32).sqrt();
        let rim = Vec3::new(a.cos(), 0.0, a.sin()) * 2.7 * out_by;
        let hung = centre + rim + Vec3::Y * 1.9 * (1.0 - out_by * out_by).max(0.0).sqrt();
        let long = roll.between(1.7, 2.6) * (0.65 + 0.5 * out_by);
        let turn = a + FRAC_PI_2 + roll.off(0.7);
        let side = Vec3::new(turn.cos(), 0.0, turn.sin());
        let tip = -Vec3::Y * long + Vec3::new(a.cos(), 0.0, a.sin()) * 0.3;
        // Hung from its top: the cell's own top is where it leaves the bough.
        let mut uv = uv;
        std::mem::swap(&mut uv.min.y, &mut uv.max.y);
        out.card(
            &Card {
                base: hung,
                along: tip,
                half: side * if fine { 0.75 } else { 1.15 },
                droop: 0.0,
                bends: if fine { 2 } else { 1 },
                uv,
                tint: Vec3::splat(roll.between(0.68, 0.8) + 0.25 * out_by),
            },
            |at| ((at - centre) / Vec3::new(2.7, 2.4, 2.7) + Vec3::Y * 0.4).normalize_or(Vec3::Y),
        );
    }
    let cards = if fine { 40 } else { 14 };
    let dome = (centre + Vec3::Y * 0.5, Vec3::new(2.3, 1.5, 2.3));
    out.crown(
        roll,
        dome,
        cards,
        if fine { 1.3 } else { 2.0 },
        Cell::Shrub.uv(),
        Vec3::new(1.15, 1.1, 0.95),
    );
}

fn acacia(out: &mut Sprout, roll: &mut Roll, sides: u32, fine: bool) {
    let tint = Vec3::new(1.0, 0.9, 0.8);
    let stem = trunk(roll, 2.0, 0.18, 0.13, 0.3, 2);
    out.limb(&stem, sides, Cell::OakBark, tint);
    let top = stem[stem.len() - 1].0;
    let first = roll.between(0.0, TAU);
    for k in 0..4 {
        let a = first + k as f32 * TAU / 4.0 + roll.off(0.4);
        let way = round(a, roll.between(0.75, 1.0));
        let bough = curved(
            top,
            way,
            roll.between(2.3, 2.9),
            Vec3::new(a.cos(), -0.3, a.sin()) * 0.5,
            (0.1, 0.03),
            if fine { 4 } else { 2 },
        );
        out.limb(&bough, if fine { 5 } else { 3 }, Cell::OakBark, tint);
        let at = bough[bough.len() - 1].0 + Vec3::Y * 0.25;
        let radii = Vec3::new(1.6, 0.4, 1.6) * roll.between(0.85, 1.15);
        let cards = if fine { 34 } else { 11 };
        out.crown(
            roll,
            (at, radii),
            cards,
            if fine { 1.1 } else { 1.8 },
            Cell::Scrub.uv(),
            Vec3::splat(1.0),
        );
    }
}

fn snag(out: &mut Sprout, roll: &mut Roll, sides: u32, fine: bool) {
    let tint = Vec3::new(0.72, 0.7, 0.68);
    let stem = trunk(roll, 6.5, 0.17, 0.03, 0.8, if fine { 6 } else { 3 });
    out.limb(&stem, sides.min(7), Cell::GreyBark, tint);
    let boughs = if fine { 9 } else { 5 };
    for k in 0..boughs {
        let t = 0.35 + 0.55 * k as f32 / boughs as f32;
        let from = stem[1 + (t * (stem.len() - 2) as f32) as usize].0;
        let a = k as f32 * GOLDEN + roll.off(0.5);
        let way = round(a, roll.between(0.1, 0.9));
        let bough = curved(
            from,
            way,
            roll.between(0.6, 1.9),
            Vec3::Y * 0.35,
            (0.05, 0.008),
            3,
        );
        out.limb(&bough, if fine { 4 } else { 3 }, Cell::GreyBark, tint);
    }
}

/// A log's radius and length, over its size.
pub const LOG_RADIUS: f32 = 0.16;
pub const LOG_LENGTH: f32 = 3.2;

/// Lying along its x, its middle on the ground's own height.
fn driftwood(out: &mut Sprout, roll: &mut Roll) {
    let tint = Vec3::new(1.0, 0.95, 0.88);
    let points = 7;
    let path: Vec<(Vec3, f32)> = (0..=points)
        .map(|i| {
            let t = i as f32 / points as f32;
            let end = if i == 0 || i == points { 0.02 } else { 1.0 };
            let inner = t.clamp(0.04, 0.96);
            let bow = Vec3::new(0.0, 0.03, 0.12) * (t * 3.0).sin();
            let thick = LOG_RADIUS * (1.15 - 0.5 * t) * end * roll.between(0.9, 1.1);
            (Vec3::X * LOG_LENGTH * (inner - 0.5) + bow, thick)
        })
        .collect();
    out.limb(&path, 8, Cell::GreyBark, tint);
    for (k, t) in [0.3, 0.55, 0.75].into_iter().enumerate() {
        let from = Vec3::X * LOG_LENGTH * (t - 0.5);
        let way = Vec3::new(0.5, 0.6, if k % 2 == 0 { 0.8 } else { -0.8 }).normalize();
        let stub = curved(
            from,
            way,
            roll.between(0.4, 0.8),
            Vec3::Y * 0.1,
            (0.06, 0.012),
            2,
        );
        out.limb(&stub, 5, Cell::GreyBark, tint);
    }
}

/// How a boulder's ball is squashed.
const SQUASH: Vec3 = Vec3::new(1.25, 0.85, 1.05);

/// Where a boulder's ball lies once it is worn: cut by planes, lumped.
fn worn(seed: u32, way: Vec3) -> Vec3 {
    let mut roll = Roll::new(seed * 131 + 7);
    let wave = |scale: f32, off: f32| {
        let p = way * scale + off + seed as f32 * 3.7;
        (p.x + (p.y * 1.3).sin()).sin() * (p.y + (p.z * 1.1).sin()).sin()
            + (p.z * 0.9 + p.x).sin() * 0.5
    };
    let mut at = way * (1.0 + 0.1 * wave(2.1, 0.0) + 0.05 * wave(4.7, 9.0));
    for k in 0..11 {
        let y = 1.0 - 2.0 * (k as f32 + 0.5) / 11.0;
        let a = k as f32 * GOLDEN + roll.off(0.5);
        let flat = (1.0 - y * y).sqrt();
        let plane = Vec3::new(a.cos() * flat, y, a.sin() * flat);
        let over = at.dot(plane) - roll.between(0.66, 0.92);
        if over > 0.0 {
            at -= plane * over * 0.92;
        }
    }
    (at * (1.0 + 0.018 * wave(11.0, 4.0))) * SQUASH
}

/// A boulder a metre or so about its middle, its ball cut `cuts` times: its
/// place rides in its uvs, for its grain.
pub fn boulder(seed: u32, cuts: u32) -> Sprout {
    let mut out = Sprout::default();
    let ball = Sphere::new(1.0).mesh().ico(cuts).expect("few enough cuts");
    let Some(ways) = ball
        .attribute(Mesh::ATTRIBUTE_POSITION)
        .and_then(|p| p.as_float3())
    else {
        return out;
    };
    // The ball's seam doubles its corners, which would show as a crease.
    for way in ways {
        let way = Vec3::from(*way).normalize();
        let at = worn(seed, way);
        let (a, b) = way.any_orthonormal_pair();
        let e = 0.9 / (cuts + 1) as f32;
        let side = |off: Vec3| worn(seed, (way + off * e).normalize());
        let normal = (side(a) - side(-a))
            .cross(side(b) - side(-b))
            .normalize_or(way);
        let normal = if normal.dot(way) < 0.0 {
            -normal
        } else {
            normal
        };
        let shade = 0.55 + 0.45 * ((at.y + 0.5) / 0.8).clamp(0.0, 1.0);
        out.corner(
            at,
            normal,
            at.xy(),
            Vec2::new(at.z, 0.0),
            Vec3::splat(shade).extend(0.0),
        );
    }
    match ball.indices() {
        Some(Indices::U32(faces)) => out.faces.extend(faces),
        Some(Indices::U16(faces)) => out.faces.extend(faces.iter().map(|f| *f as u32)),
        None => {}
    }
    out
}

/// A pillar's sides.
pub const PILLAR: Vec3 = Vec3::new(0.8, 3.2, 0.8);

/// A block of stone `size` about its middle, its edges worn and knocked off
/// here and there.
fn hewn(seed: u32, size: Vec3, fine: bool) -> Sprout {
    let mut out = Sprout::default();
    let mut roll = Roll::new(seed * 61 + 17);
    let half = size / 2.0;
    let ease = if fine { 0.07 } else { 0.0 };
    // Across a face: close together by its edges, where it rounds off.
    let steps: Vec<f32> = match fine {
        true => {
            let rim = [-1.0, -0.95, -0.86];
            let inner = (-1..=1).map(|k| k as f32 * 0.43);
            rim.into_iter()
                .chain(inner)
                .chain(rim.into_iter().rev().map(|k| -k))
                .collect()
        }
        false => vec![-1.0, 1.0],
    };
    let chips: Vec<(Vec3, f32)> = (0..7)
        .map(|k| {
            let along = roll.off(0.9);
            let (a, b) = (
                if roll.next() > 0.5 { 1.0 } else { -1.0 },
                if roll.next() > 0.3 { 1.0 } else { -1.0 },
            );
            let on = match k % 3 {
                0 => Vec3::new(along, b, a),
                1 => Vec3::new(a, b, along),
                _ => Vec3::new(a, along, b),
            };
            (on * half, roll.between(0.1, 0.24))
        })
        .collect();
    let worn = |on: Vec3| {
        let p = on * half;
        let core = p.clamp(-(half - ease), half - ease);
        let way = (p - core).normalize_or_zero();
        let mut at = core + way * ease;
        if fine {
            for (chip, wide) in &chips {
                let near = 1.0 - at.distance(*chip) / wide;
                if near > 0.0 {
                    at -= chip.normalize() * near * wide * 0.5;
                }
            }
            let p = at * 5.0 + seed as f32 * 2.3;
            at += way * 0.014 * ((p.x + p.y.sin()).sin() + (p.z * 1.3 + p.x).sin());
        }
        at
    };
    for face in 0..6 {
        let out_way = [
            Vec3::X,
            Vec3::NEG_X,
            Vec3::Y,
            Vec3::NEG_Y,
            Vec3::Z,
            Vec3::NEG_Z,
        ][face];
        let side = Vec3::new(out_way.y.abs() + out_way.z.abs(), out_way.x.abs(), 0.0);
        let over = out_way.cross(side);
        let place = |u: f32, v: f32| worn(out_way + side * u + over * v);
        let first = out.positions.len() as u32;
        for v in &steps {
            for u in &steps {
                let at = place(*u, *v);
                let normal = match fine {
                    true => {
                        let e = 0.04;
                        let across = place((u + e).min(1.0), *v) - place((u - e).max(-1.0), *v);
                        let along = place(*u, (v + e).min(1.0)) - place(*u, (v - e).max(-1.0));
                        let edge = (at / half).abs().powf(8.0).clamp(Vec3::ZERO, Vec3::ONE);
                        let round = (at.signum() * edge).normalize_or(out_way);
                        across.cross(along).normalize_or(out_way).lerp(round, 0.4)
                    }
                    false => out_way,
                };
                let shade = 0.7 + 0.3 * ((at.y + half.y) / size.y).clamp(0.0, 1.0);
                out.corner(
                    at,
                    normal.normalize_or(out_way),
                    at.xy(),
                    Vec2::new(at.z, 0.0),
                    Vec3::splat(shade).extend(0.0),
                );
            }
        }
        let n = steps.len() as u32;
        for v in 0..n - 1 {
            for u in 0..n - 1 {
                let a = first + v * n + u;
                let (b, c, d) = (a + 1, a + n, a + n + 1);
                out.faces.extend([a, b, c, b, d, c]);
            }
        }
    }
    out
}

/// A plant of the undergrowth from `seed`.
pub fn low(kind: Low, seed: u32) -> Sprout {
    let mut roll = Roll::new(seed.wrapping_mul(57) ^ ((kind as u32 + 1) * 433));
    let mut out = Sprout::default();
    match kind {
        Low::Shrub => {
            let lobes = [(0.0, 0.6, 22), (0.5, 0.42, 11), (3.3, 0.36, 9)];
            for (a, wide, cards) in lobes {
                let a = a + roll.off(0.6);
                let far = if cards > 20 { 0.0 } else { 0.5 };
                let at = Vec3::new(a.cos() * far, wide * 0.55, a.sin() * far);
                let radii = Vec3::new(wide, wide * 0.8, wide);
                let uv = Cell::Shrub.uv();
                out.crown(&mut roll, (at, radii), cards, 0.56, uv, Vec3::splat(0.95));
            }
            for k in 0..6 {
                let a = k as f32 * GOLDEN + roll.off(0.4);
                let along = round(a, roll.between(0.8, 1.3)) * roll.between(0.45, 0.65);
                let card = Card {
                    base: Vec3::Y * 0.4 + along * 0.2,
                    along,
                    half: Vec3::new(-a.sin(), 0.0, a.cos()) * 0.24,
                    droop: 0.05,
                    bends: 1,
                    uv: Cell::Shrub.uv(),
                    tint: Vec3::splat(roll.between(0.95, 1.15)),
                };
                out.card(&card, |at| (at + Vec3::Y * 0.4).normalize_or(Vec3::Y));
            }
        }
        Low::Scrub => {
            let ball = (Vec3::Y * 0.3, Vec3::new(0.5, 0.35, 0.5));
            out.crown(
                &mut roll,
                ball,
                18,
                0.55,
                Cell::Scrub.uv(),
                Vec3::new(1.05, 0.95, 0.8),
            );
        }
        Low::Fern => {
            for k in 0..13 {
                let a = k as f32 * GOLDEN + roll.off(0.2);
                let lift = 1.25 - 0.06 * k as f32 + roll.off(0.1);
                let along = round(a, lift) * roll.between(0.75, 1.05);
                let side = Vec3::new(-a.sin(), 0.0, a.cos());
                let card = Card {
                    base: Vec3::NEG_Y * 0.02,
                    along,
                    half: side * 0.19,
                    droop: roll.between(0.35, 0.6),
                    bends: 4,
                    uv: Cell::Fern.uv(),
                    tint: Vec3::splat(roll.between(0.72, 1.05)),
                };
                out.card(&card, |at| {
                    (Vec3::new(at.x, 0.8, at.z)).normalize_or(Vec3::Y)
                });
            }
        }
        Low::Litter => {
            for k in 0..9 {
                let a = k as f32 * GOLDEN + roll.off(0.4);
                let at = Vec3::new(a.cos(), 0.0, a.sin()) * 0.34 * (k as f32).sqrt();
                let turn = roll.between(0.0, TAU);
                let tilt = Vec3::new(roll.off(0.06), 1.0, roll.off(0.06)).normalize();
                let along = Quat::from_rotation_arc(Vec3::Y, tilt)
                    * Vec3::new(turn.cos(), 0.0, turn.sin())
                    * roll.between(0.8, 1.1);
                let card = Card {
                    base: at - along * 0.5 + Vec3::Y * roll.between(0.05, 0.08),
                    along,
                    half: tilt.cross(along) * 0.25,
                    droop: 0.0,
                    bends: 1,
                    uv: Cell::fallen(),
                    tint: Vec3::splat(roll.between(0.75, 1.1)),
                };
                out.card(&card, |_| Vec3::Y);
            }
            for _ in 0..3 {
                let turn = roll.between(0.0, TAU);
                let way = Vec3::new(turn.cos(), 0.05, turn.sin());
                let from = Vec3::new(roll.off(0.8), 0.04, roll.off(0.8));
                let bent = Vec3::new(roll.off(0.2), 0.0, roll.off(0.2));
                let twig = curved(from, way, roll.between(0.3, 0.7), bent, (0.012, 0.005), 2);
                out.limb(&twig, 3, Cell::GreyBark, Vec3::splat(0.7));
            }
        }
        Low::Moss => {
            for k in 0..6 {
                let a = k as f32 * GOLDEN + roll.off(0.4);
                let size = roll.between(0.06, 0.15) * Vec3::new(1.0, 0.75, 1.0);
                let at = Vec3::new(a.cos(), 0.0, a.sin()) * 0.2 * (k as f32).sqrt();
                out.stone(seed * 7 + k, size, at);
            }
        }
        Low::Reed => {
            for k in 0..9 {
                let a = k as f32 * GOLDEN;
                let base = Vec3::new(a.cos(), 0.0, a.sin()) * 0.11 * k as f32 * 0.5;
                let turn = roll.between(0.0, TAU);
                let side = Vec3::new(turn.cos(), 0.0, turn.sin());
                let tall = roll.between(0.9, 1.5);
                let card = Card {
                    base,
                    along: Vec3::new(roll.off(0.15), tall, roll.off(0.15)),
                    half: side * 0.34,
                    droop: 0.0,
                    bends: 1,
                    uv: Cell::Reed.uv(),
                    tint: Vec3::splat(roll.between(0.8, 1.05)),
                };
                out.card(&card, |at| Vec3::new(at.x, 1.2, at.z).normalize_or(Vec3::Y));
            }
        }
        Low::Daisy => flowers(&mut out, &mut roll, 0, (0.24, 0.045)),
        Low::Poppy => flowers(&mut out, &mut roll, 1, (0.42, 0.06)),
        Low::Violet => flowers(&mut out, &mut roll, 2, (0.2, 0.05)),
        Low::Buttercup => flowers(&mut out, &mut roll, 3, (0.32, 0.045)),
        Low::Pebbles => {
            for k in 0..5 {
                let a = k as f32 * GOLDEN + roll.off(0.4);
                let size = roll.between(0.05, 0.14);
                let at = Vec3::new(a.cos(), 0.0, a.sin()) * (0.14 * k as f32);
                out.stone(seed * 5 + k, Vec3::splat(size), at);
            }
        }
    }
    out
}

/// A drift of flowers on thin stems: `n` of those painted, so `tall` with
/// heads so `wide`.
fn flowers(out: &mut Sprout, roll: &mut Roll, n: usize, (tall, wide): (f32, f32)) {
    for k in 0..11 {
        let a = k as f32 * GOLDEN;
        let root = Vec3::new(a.cos(), 0.0, a.sin()) * 0.16 * (k as f32).sqrt();
        let lean = Vec3::new(
            roll.off(0.06),
            tall * roll.between(0.7, 1.2),
            roll.off(0.06),
        );
        let turn = roll.between(0.0, TAU);
        let side = Vec3::new(turn.cos(), 0.0, turn.sin());
        let stem = Card {
            base: root,
            along: lean,
            half: side * 0.008,
            droop: 0.0,
            bends: 1,
            uv: Cell::blade(),
            tint: Vec3::splat(0.7),
        };
        out.card(&stem, |_| Vec3::Y);
        let faces = Vec3::new(roll.off(0.7), 1.0, roll.off(0.7)).normalize();
        let across = faces.cross(side).normalize_or(Vec3::X);
        let ahead = across.cross(faces);
        let size = wide * roll.between(0.75, 1.15);
        let head = Card {
            base: root + lean - ahead * size,
            along: ahead * size * 2.0,
            half: across * size,
            droop: 0.0,
            bends: 1,
            uv: Cell::flower(n),
            tint: Vec3::splat(roll.between(0.85, 1.05)),
        };
        out.card(&head, |_| faces);
        for _ in 0..2 {
            let turn = roll.between(0.0, TAU);
            let way = Vec3::new(turn.cos(), 0.7, turn.sin());
            let leaf = Card {
                base: root,
                along: way * tall * 0.5,
                half: Vec3::new(-turn.sin(), 0.0, turn.cos()) * 0.02,
                droop: tall * 0.15,
                bends: 1,
                uv: Cell::blade(),
                tint: Vec3::splat(0.75),
            };
            out.card(&leaf, |_| Vec3::Y);
        }
    }
}

/// Metres a side of a tile of grass.
pub const TILE: f32 = 4.0;

/// A tile of `blades`, each `bends` long and a tip, its root in its second
/// uv and its place among them in its colour's alpha.
pub fn turf(blades: usize, bends: usize, seed: u32, dry: bool) -> Sprout {
    let mut roll = Roll::new(seed * 71 + 3);
    let mut out = Sprout::default();
    let (soil, green, tip) = match dry {
        true => (
            Vec3::new(0.1, 0.085, 0.045),
            Vec3::new(0.2, 0.19, 0.08),
            Vec3::new(0.42, 0.36, 0.17),
        ),
        false => (
            Vec3::new(0.055, 0.07, 0.025),
            Vec3::new(0.085, 0.165, 0.035),
            Vec3::new(0.25, 0.36, 0.1),
        ),
    };
    let side = (blades as f32).sqrt().ceil();
    for k in 0..blades {
        let spot = Vec2::new(k as f32 % side, (k as f32 / side).floor());
        let root = ((spot + Vec2::new(roll.next(), roll.next())) / side - 0.5) * TILE;
        let own = roll.next();
        let turn = Quat::from_rotation_y(roll.between(0.0, TAU));
        let lean = Quat::from_rotation_x(roll.off(0.35)) * Quat::from_rotation_z(roll.off(0.25));
        let turn = turn * lean;
        let (tall, wide, bend) = (
            roll.between(0.22, 0.6) * if bends > 1 { 1.0 } else { 0.9 },
            roll.between(0.016, 0.03) * if bends > 1 { 1.0 } else { 1.7 },
            roll.between(0.06, 0.24),
        );
        let (across, ahead, up) = (turn * Vec3::X, turn * Vec3::Z, turn * Vec3::Y);
        let tone = roll.between(0.8, 1.15);
        let straw = if roll.next() > 0.9 { 0.5 } else { 0.0 };
        let mut at = |t: f32, hand: f32| {
            let place = Vec3::new(root.x, 0.0, root.y)
                + up * tall * t
                + ahead * bend * t * t
                + across * hand * wide * (1.0 - t * 0.75);
            let shade = match t < 0.4 {
                true => soil.lerp(green, t / 0.4),
                false => green.lerp(tip, (t - 0.4) / 0.6),
            };
            let shade = shade.lerp(Vec3::new(0.4, 0.34, 0.15) * (0.4 + 0.6 * t), straw) * tone;
            let normal = (ahead + up * 0.3 + across * hand * 0.6).normalize();
            out.corner(
                place,
                normal,
                Vec2::new(hand * 0.5 + 0.5, t),
                root,
                shade.extend(own),
            )
        };
        let mut faces = Vec::new();
        let mut low = [at(0.0, -1.0), at(0.0, 1.0)];
        for s in 1..bends {
            let t = s as f32 / bends as f32;
            let high = [at(t, -1.0), at(t, 1.0)];
            faces.extend([low[0], low[1], high[0], low[1], high[1], high[0]]);
            low = high;
        }
        let end = at(1.0, 0.0);
        faces.extend([low[0], low[1], end]);
        out.faces.extend(faces);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_grows_is_whole_and_within_its_budget() {
        let sound = |sprout: &Sprout, what: &str| {
            let n = sprout.positions.len();
            assert!(sprout.faces.iter().all(|f| (*f as usize) < n), "{what}");
            assert!(
                sprout
                    .normals
                    .iter()
                    .all(|n| (n.length() - 1.0).abs() < 1e-2),
                "{what}'s normals"
            );
            assert!(sprout.positions.iter().all(|p| p.is_finite()), "{what}");
        };
        for kind in Kind::ALL {
            for seed in 0..3 {
                let (fine, plain) = (tree(kind, seed, true), tree(kind, seed, false));
                sound(&fine, &format!("{kind:?}"));
                sound(&plain, &format!("a plain {kind:?}"));
                let most = if kind == Kind::Spruce { 2_300 } else { 1_500 };
                assert!(fine.triangles() <= most, "{kind:?} is {}", fine.triangles());
                if kind != Kind::Driftwood {
                    assert!(
                        plain.triangles() <= 420,
                        "plain {kind:?} is {}",
                        plain.triangles()
                    );
                }
            }
        }
        for kind in Low::ALL {
            let grown = low(kind, 1);
            sound(&grown, &format!("{kind:?}"));
            assert!(
                grown.triangles() <= 520,
                "{kind:?} is {}",
                grown.triangles()
            );
        }
        sound(&turf(50, 2, 1, false), "turf");
    }

    #[test]
    fn far_pictures_do_not_overlap() {
        let mut taken = [false; 16];
        for slot in Kind::ALL.into_iter().flat_map(Kind::pictures) {
            assert!(!std::mem::replace(&mut taken[slot], true), "{slot} twice");
        }
    }
}
