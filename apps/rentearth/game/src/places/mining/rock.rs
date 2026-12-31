//! An outcrop's shape: shards of rock, each a solid cut by planes, sunk in
//! the ground, with its ore set in them along a seam and gone bit by bit as
//! it is mined.

use std::f32::consts::TAU;

use avian3d::prelude::Collider;
use bevy::asset::RenderAssetUsages;
use bevy::mesh::PrimitiveTopology;
use bevy::prelude::*;

/// How many shapes an outcrop comes in, and how many sizes its ore is drawn
/// at on the way to none.
pub const SHAPES: usize = 4;
pub const STAGES: usize = 4;
/// How high over its foot a blow falls on it.
pub const STRUCK: f32 = 1.0;
/// Metres it goes down into the ground.
const SUNK: f32 = 2.0;
/// Metres the rock's picture is wide.
const PICTURE: f32 = 1.6;
const NUGGETS: usize = 150;

/// A run of numbers from a seed, splitmix64's.
pub struct Dice(pub u64);

impl Dice {
    /// From nought to one.
    pub fn roll(&mut self) -> f32 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        ((z ^ (z >> 31)) >> 40) as f32 / (1u64 << 24) as f32
    }

    pub fn within(&mut self, from: f32, to: f32) -> f32 {
        from + (to - from) * self.roll()
    }

    /// Any way at all.
    pub fn way(&mut self) -> Vec3 {
        let y = self.within(-1.0, 1.0);
        let a = self.within(0.0, TAU);
        let r = (1.0 - y * y).sqrt();
        Vec3::new(r * a.cos(), y, r * a.sin())
    }
}

/// A solid: what lies under every one of its planes.
#[derive(Clone, Debug, Default)]
struct Solid(Vec<(Vec3, f32)>);

impl Solid {
    fn under(&mut self, normal: Vec3, at: f32) {
        self.0.push((normal, at));
    }

    /// A plane through `on`.
    fn through(&mut self, normal: Vec3, on: Vec3) {
        let normal = normal.normalize();
        self.0.push((normal, normal.dot(on)));
    }

    fn moved(mut self, turn: Quat, by: Vec3) -> Self {
        for (normal, at) in &mut self.0 {
            *normal = turn * *normal;
            *at += normal.dot(by);
        }
        self
    }

    /// Each face's normal and corners, in order round it.
    fn faces(&self) -> Vec<(Vec3, Vec<Vec3>)> {
        let mut faces = Vec::new();
        for (i, (normal, at)) in self.0.iter().enumerate() {
            let (a, b) = normal.any_orthonormal_pair();
            let middle = *normal * *at;
            let mut ring: Vec<Vec3> = [(1.0, 1.0), (-1.0, 1.0), (-1.0, -1.0), (1.0, -1.0)]
                .map(|(x, y)| middle + (a * x + b * y) * 20.0)
                .to_vec();
            for (j, (n, d)) in self.0.iter().enumerate() {
                if i == j {
                    continue;
                }
                let mut cut = Vec::with_capacity(ring.len() + 1);
                for k in 0..ring.len() {
                    let (p, q) = (ring[k], ring[(k + 1) % ring.len()]);
                    let (over_p, over_q) = (n.dot(p) - d, n.dot(q) - d);
                    if over_p <= 0.0 {
                        cut.push(p);
                    }
                    if (over_p < 0.0) != (over_q < 0.0) && over_p != over_q {
                        cut.push(p + (q - p) * (over_p / (over_p - over_q)));
                    }
                }
                ring = cut;
                if ring.len() < 3 {
                    break;
                }
            }
            if ring.len() >= 3 {
                faces.push((*normal, ring));
            }
        }
        faces
    }

    /// How far along a ray meets it, and the face it meets.
    fn met(&self, from: Vec3, way: Vec3) -> Option<(f32, Vec3)> {
        let (mut into, mut out, mut face) = (f32::MIN, f32::MAX, Vec3::Y);
        for (normal, at) in &self.0 {
            let (toward, off) = (normal.dot(way), at - normal.dot(from));
            if toward.abs() < 1e-6 {
                if off < 0.0 {
                    return None;
                }
            } else if toward < 0.0 {
                if off / toward > into {
                    (into, face) = (off / toward, *normal);
                }
            } else {
                out = out.min(off / toward);
            }
        }
        (into < out && into > 0.0).then_some((into, face))
    }
}

/// A shard `wide` and `tall`, its foot at the origin.
fn shard(dice: &mut Dice, wide: f32, tall: f32) -> Solid {
    let mut solid = Solid::default();
    for n in 0..8 {
        let a = TAU * (n as f32 + dice.within(-0.3, 0.3)) / 8.0;
        let out = Vec3::new(a.cos(), dice.within(0.02, 0.22), a.sin()).normalize();
        solid.under(out, wide * dice.within(0.78, 1.05));
    }
    for n in 0..6 {
        let a = TAU * (n as f32 + dice.within(-0.4, 0.4)) / 6.0;
        let out = Vec3::new(a.cos(), dice.within(0.5, 1.1), a.sin());
        let on = Vec3::new(
            a.cos() * wide * 0.8,
            tall * dice.within(0.55, 0.85),
            a.sin() * wide * 0.8,
        );
        solid.through(out, on);
    }
    for _ in 0..2 {
        let way = dice.way() * 0.55;
        solid.through(
            Vec3::new(way.x, 1.0, way.z),
            Vec3::Y * tall * dice.within(0.88, 1.0),
        );
    }
    solid.under(Vec3::NEG_Y, SUNK);
    solid
}

/// One of the shapes an outcrop comes in.
#[derive(Clone, Debug, Default)]
pub struct Rock(Vec<Solid>);

impl Rock {
    pub fn shaped(nth: usize) -> Self {
        let mut dice = Dice(0x0c3e + nth as u64 * 7919);
        let mut solids = vec![{
            let (wide, tall) = (dice.within(0.62, 0.8), dice.within(1.7, 2.2));
            shard(&mut dice, wide, tall)
        }];
        let spun = dice.within(0.0, TAU);
        for n in 0..4 {
            let a = spun + TAU * (n as f32 + dice.within(-0.3, 0.3)) / 4.0;
            let way = Vec3::new(a.cos(), 0.0, a.sin());
            let (wide, tall) = (dice.within(0.38, 0.6), dice.within(0.8, 1.5));
            let lean = Quat::from_axis_angle(Vec3::Y.cross(way), dice.within(0.1, 0.4));
            let foot = way * dice.within(0.6, 0.95);
            solids.push(shard(&mut dice, wide, tall).moved(lean, foot));
        }
        for _ in 0..7 {
            let a = dice.within(0.0, TAU);
            let foot = Vec3::new(a.cos(), 0.0, a.sin()) * dice.within(1.3, 2.3);
            let (wide, tall) = (dice.within(0.12, 0.3), dice.within(0.12, 0.35));
            let lean = Quat::from_axis_angle(dice.way(), dice.within(0.0, 0.5));
            solids.push(shard(&mut dice, wide, tall).moved(lean, foot));
        }
        Self(solids)
    }

    /// Where a ray meets it, and the way the rock faces there.
    fn met(&self, from: Vec3, way: Vec3) -> Option<(Vec3, Vec3)> {
        self.0
            .iter()
            .filter_map(|solid| solid.met(from, way))
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .map(|(far, face)| (from + way * far, face))
    }

    /// Metres from its middle to its face on a level way out, where a blow
    /// falls.
    pub fn girth(&self, way: Vec3) -> f32 {
        let from = way * 6.0 + Vec3::Y * STRUCK;
        self.met(from, -way)
            .map_or(0.5, |(at, _)| at.with_y(0.0).dot(way).max(0.3))
    }

    pub fn mesh(&self) -> Mesh {
        let mut built = Built::default();
        for solid in &self.0 {
            built.solid(solid, |at| {
                let lit = 0.55 + 0.45 * (at.y / 0.8).clamp(0.0, 1.0);
                [lit, lit, lit, 1.0]
            });
        }
        built.mesh()
    }

    /// What of it cannot be walked through: its shards, without the rubble.
    pub fn collider(&self) -> Option<Collider> {
        let hulls: Vec<_> = self
            .0
            .iter()
            .take(5)
            .filter_map(|solid| {
                let corners: Vec<Vec3> = solid
                    .faces()
                    .into_iter()
                    .flat_map(|(_, ring)| ring)
                    .collect();
                Some((Vec3::ZERO, Quat::IDENTITY, Collider::convex_hull(&corners)?))
            })
            .collect();
        (!hulls.is_empty()).then(|| Collider::compound(hulls))
    }

    /// Its ore, whole first and least last.
    pub fn ore(&self, nth: usize, crystal: bool, colours: [LinearRgba; 2]) -> [Mesh; STAGES] {
        let mut dice = Dice(0x00e0 + nth as u64 * 104_729);
        let seam = Vec2::from_angle(dice.within(0.0, TAU)) * 0.45;
        let mut bits: Vec<(Solid, [f32; 4])> = Vec::new();
        for _ in 0..4_000 {
            if bits.len() >= NUGGETS {
                break;
            }
            let a = dice.within(0.0, TAU);
            let out = Vec3::new(a.cos(), 0.0, a.sin());
            let side = out.cross(Vec3::Y) * dice.within(-1.2, 1.2);
            let from = out * 6.0 + side + Vec3::Y * dice.within(0.12, 1.75);
            let Some((at, face)) = self.met(from, -out) else {
                continue;
            };
            let off = (at.y - 0.8 - seam.dot(at.xz())).abs();
            if off > 0.28 && dice.roll() > 0.1 {
                continue;
            }
            let mix = dice.roll().powi(2);
            let lit = dice.within(0.75, 1.15);
            let tone = (colours[0] * (1.0 - mix) + colours[1] * mix) * lit;
            let tone = [tone.red, tone.green, tone.blue, 1.0];
            match crystal {
                true => {
                    for _ in 0..3 {
                        let way = (face + dice.way() * 0.55).normalize();
                        let spot = at + dice.way() * 0.07;
                        bits.push((prism(&mut dice, way, spot), tone));
                    }
                }
                false => bits.push((nugget(&mut dice, at - face * 0.02), tone)),
            }
        }
        std::array::from_fn(|stage| {
            let kept = bits.len() * (STAGES - stage) / STAGES;
            let mut built = Built::default();
            for (solid, tone) in &bits[..kept] {
                built.solid(solid, |_| *tone);
            }
            built.mesh()
        })
    }
}

fn nugget(dice: &mut Dice, at: Vec3) -> Solid {
    let size = dice.within(0.03, 0.1);
    let mut solid = Solid::default();
    for way in [Vec3::X, Vec3::Y, Vec3::Z] {
        solid.under(way, size * dice.within(0.7, 1.1));
        solid.under(-way, size * dice.within(0.7, 1.1));
    }
    for _ in 0..14 {
        solid.under(dice.way(), size * dice.within(0.72, 0.95));
    }
    let turn = Quat::from_axis_angle(dice.way(), dice.within(0.0, TAU));
    solid.moved(turn, at)
}

/// A crystal standing out along `way`.
fn prism(dice: &mut Dice, way: Vec3, at: Vec3) -> Solid {
    let wide = dice.within(0.03, 0.065);
    let long = wide * dice.within(3.0, 5.5);
    let mut solid = Solid::default();
    let tip = Vec3::new(dice.within(-0.4, 0.4), 1.0, dice.within(-0.4, 0.4))
        * Vec3::new(wide, long, wide);
    for n in 0..6 {
        let a = TAU * n as f32 / 6.0;
        let out = Vec3::new(a.cos(), 0.0, a.sin());
        solid.under(out, wide);
        solid.through(out + Vec3::Y * 0.6, tip);
    }
    solid.under(Vec3::NEG_Y, wide);
    solid.moved(Quat::from_rotation_arc(Vec3::Y, way), at)
}

#[derive(Default)]
struct Built {
    places: Vec<Vec3>,
    normals: Vec<Vec3>,
    uvs: Vec<Vec2>,
    tangents: Vec<Vec4>,
    colours: Vec<[f32; 4]>,
}

impl Built {
    fn solid(&mut self, solid: &Solid, colour: impl Fn(Vec3) -> [f32; 4]) {
        for (normal, ring) in solid.faces() {
            let along = Vec3::Y.cross(normal).normalize_or(Vec3::X);
            let up = normal.cross(along);
            for k in 1..ring.len() - 1 {
                let mut three = [ring[0], ring[k], ring[k + 1]];
                let turned = (three[1] - three[0]).cross(three[2] - three[0]);
                if turned.length_squared() < 1e-12 {
                    continue;
                }
                if turned.dot(normal) < 0.0 {
                    three.swap(1, 2);
                }
                for at in three {
                    self.places.push(at);
                    self.normals.push(normal);
                    self.uvs
                        .push(Vec2::new(at.dot(along), -at.dot(up)) / PICTURE);
                    self.tangents.push(along.extend(1.0));
                    self.colours.push(colour(at));
                }
            }
        }
    }

    fn mesh(self) -> Mesh {
        Mesh::new(
            PrimitiveTopology::TriangleList,
            RenderAssetUsages::default(),
        )
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, self.places)
        .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, self.normals)
        .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, self.uvs)
        .with_inserted_attribute(Mesh::ATTRIBUTE_TANGENT, self.tangents)
        .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, self.colours)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_rock_is_whole_stands_up_and_cannot_be_walked_through() {
        for nth in 0..SHAPES {
            let rock = Rock::shaped(nth);
            let mesh = rock.mesh();
            let bounds = {
                let places = mesh.attribute(Mesh::ATTRIBUTE_POSITION).unwrap();
                let places = places.as_float3().unwrap();
                assert!(places.len() > 300, "{}", places.len());
                let low = places.iter().map(|p| p[1]).fold(f32::MAX, f32::min);
                let high = places.iter().map(|p| p[1]).fold(f32::MIN, f32::max);
                let wide = places
                    .iter()
                    .filter(|p| p[1] > 0.0)
                    .map(|p| p[0].hypot(p[2]))
                    .fold(0.0, f32::max);
                (low, high, wide)
            };
            assert!(
                bounds.0 < -1.0 && (1.2..2.6).contains(&bounds.1),
                "{bounds:?}"
            );
            assert!(bounds.2 < 3.2, "{bounds:?}");
            assert!(rock.collider().is_some());
            for n in 0..16 {
                let a = TAU * n as f32 / 16.0;
                let girth = rock.girth(Vec3::new(a.cos(), 0.0, a.sin()));
                assert!((0.3..2.0).contains(&girth), "shape {nth} at {a}: {girth}");
            }
        }
    }

    #[test]
    fn the_ore_goes_bit_by_bit() {
        let rock = Rock::shaped(0);
        for crystal in [false, true] {
            let ore = rock.ore(0, crystal, [LinearRgba::RED, LinearRgba::GREEN]);
            let counts: Vec<usize> = ore.iter().map(Mesh::count_vertices).collect();
            assert!(counts.is_sorted_by(|a, b| a > b), "{counts:?}");
            assert!(counts[STAGES - 1] > 0 && counts[0] < 40_000, "{counts:?}");
        }
    }
}
