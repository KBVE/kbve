//! Meridian's drift: a ring of rock the station keeps the middle of. Within
//! some tens of kilometres it is rocks, a few shapes drawn many times over;
//! from there out to its rim it is points of sunlit stone, one mesh of them,
//! and over the station a beacon seen from a third of the way to a planet.
//!
//! It is made off the thread the first time the ship is out of the air, and
//! hung on one entity put where the station lies from the ship.

use bevy::asset::{RenderAssetUsages, uuid_handle};
use bevy::camera::visibility::VisibilityRange;
use bevy::light::{NotShadowCaster, NotShadowReceiver};
use bevy::math::{DMat3, DVec3};
use bevy::mesh::{Indices, VertexAttributeValues};
use bevy::pbr::{Material, MaterialPlugin};
use bevy::prelude::*;
use bevy::render::render_resource::AsBindGroup;
use bevy::render::storage::ShaderBuffer;
use bevy::shader::ShaderRef;

use crate::actors::camera::Followed;
use crate::base::Offload;
use crate::craft::ship::Ship;
use crate::places::station::lights::{self, Burn, Light, Lit};
use crate::places::station::{Docking, orbit};
use crate::world::backdrop::{TOLD, fbm, noise};
use crate::world::planet::Globe;
use crate::world::space::{Space, ochre_at};

const SHADER: Handle<Shader> = uuid_handle!("f17a5c3e-8b42-4d09-a6e8-3c90b2d7f461");
/// Shapes the rocks come in, and how finely each is cut near and far.
const SHAPES: usize = 6;
const FINE: u32 = 36;
const COARSE: u32 = 7;
/// Of its radius, how near a rock is drawn fine.
const FINE_TO: f32 = 45.0;
const ROCKS: usize = 420;
const MOTES: usize = 14_000;
/// Metres from the station the rocks lie between, clear of where ships dock
/// with it, and how far out the points go.
const NEAR: f32 = 11_500.0;
const ROCKS_TO: f32 = 75_000.0;
const RIM: f32 = 900_000.0;
/// Metres across a rock's middle, least and most, few of them large.
const SIZES: (f32, f32) = (28.0, 1_700.0);
/// How far from the ring's plane it spreads, of how far out.
const THICK: f32 = 0.085;
const THIN: f32 = 0.03;
/// Radians either side of the ways to the planets kept clear of rock.
const LANE: f32 = 0.22;
/// Metres from the station past which the rocks, and all of it, are not drawn.
const ROCKS_SEEN: f64 = 450_000.0;
const SEEN: f64 = 130_000_000.0;
const BEACON_SEEN: f32 = 120_000_000.0;
/// A rock's radius a ship is held off by, of what it is drawn as.
const HELD: f64 = 1.02;

pub struct AsteroidsPlugin;

impl Plugin for AsteroidsPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins(MaterialPlugin::<Rock>::default())
            .init_resource::<Drift>()
            .add_systems(Startup, compile)
            .add_systems(Update, (make, hold_off.after(crate::base::Phase::Fly)))
            .add_systems(PostUpdate, place.in_set(crate::base::Phase::Framed));
    }
}

#[derive(Asset, TypePath, AsBindGroup, Clone)]
struct Rock {
    #[storage(0, read_only)]
    told: Handle<ShaderBuffer>,
}

impl Material for Rock {
    fn fragment_shader() -> ShaderRef {
        SHADER.into()
    }

    #[cfg(feature = "meshlets")]
    fn meshlet_mesh_prepass_fragment_shader() -> ShaderRef {
        crate::world::space::UNMESHED.into()
    }

    #[cfg(feature = "meshlets")]
    fn meshlet_mesh_deferred_fragment_shader() -> ShaderRef {
        crate::world::space::UNMESHED.into()
    }
}

/// One rock: where its middle is from the station in home's axes, its radius,
/// its shape and how it is turned.
#[derive(Clone, Copy, Debug)]
struct Placed {
    at: Vec3,
    radius: f32,
    shape: usize,
    turn: Quat,
}

struct Made {
    rocks: Vec<Placed>,
    /// Each shape cut fine and coarse.
    shapes: Vec<[Mesh; 2]>,
    motes: Mesh,
}

#[derive(Resource, Default)]
struct Drift {
    making: Offload<Made>,
    asked: bool,
    rocks: Vec<Placed>,
}

/// On the drift's one entity, and on what holds its rocks.
#[derive(Component)]
struct Whole;
#[derive(Component)]
struct Rocks;

fn compile(mut shaders: ResMut<Assets<Shader>>) {
    let _ = shaders.insert(
        &SHADER,
        Shader::from_wesl(
            include_str!("asteroids.wesl"),
            "rentearth/asteroids.wesl".to_owned(),
        ),
    );
}

struct Dice(u64);

impl Dice {
    fn roll(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 40) as f32 / (1u64 << 24) as f32
    }

    fn way(&mut self) -> Vec3 {
        let up = self.roll() * 2.0 - 1.0;
        let round = self.roll() * std::f32::consts::TAU;
        let flat = (1.0 - up * up).sqrt();
        Vec3::new(flat * round.cos(), up, flat * round.sin())
    }
}

/// The ring's plane: its way up, in home's axes.
fn upward() -> Vec3 {
    Vec3::new(0.34, 1.0, 0.18).normalize()
}

/// Somewhere in the ring, `out` from its middle.
fn in_ring(dice: &mut Dice, out: f32, thick: f32) -> Vec3 {
    let up = upward();
    let side = up.any_orthonormal_vector();
    let round = dice.roll() * std::f32::consts::TAU;
    let off = (dice.roll() + dice.roll() - 1.0) * thick * out;
    (side * round.cos() + up.cross(side) * round.sin()) * out + up * off
}

/// The rocks: none in the way from the station to either planet, nor within
/// [`NEAR`] of it.
fn scattered(ways: &[Vec3]) -> Vec<Placed> {
    let mut dice = Dice(0x51ab_77c3_0d19_e64f);
    let mut rocks = Vec::with_capacity(ROCKS);
    while rocks.len() < ROCKS {
        let out = NEAR + (ROCKS_TO - NEAR) * dice.roll().powf(1.4);
        let at = in_ring(&mut dice, out, THICK);
        let radius = SIZES.0 * (SIZES.1 / SIZES.0).powf(dice.roll().powf(2.3));
        let shape = (dice.roll() * SHAPES as f32) as usize % SHAPES;
        let turn = Quat::from_axis_angle(dice.way(), dice.roll() * std::f32::consts::TAU);
        let blocks = ways
            .iter()
            .any(|way| way.angle_between(at) < LANE + radius / at.length());
        let fits = at.length() - radius * 1.2 > NEAR
            && rocks
                .iter()
                .all(|r: &Placed| r.at.distance(at) > (r.radius + radius) * 1.3);
        if fits && !blocks {
            rocks.push(Placed {
                at,
                radius,
                shape,
                turn,
            });
        }
    }
    rocks
}

/// How far out a rock of shape `seed` stands along `way`, about one, and how
/// open to the sky it is there.
fn stands(way: Vec3, seed: u32, craters: &[(Vec3, f32)]) -> (f32, f32) {
    let offset = Vec3::splat(seed as f32 * 9.7);
    let lumps = fbm(way * 1.25 + offset, 3, seed) - 0.5;
    let ridge = 1.0 - (noise(way * 2.4 + offset, seed + 40) * 2.0 - 1.0).abs();
    let rough = fbm(way * 4.0 + offset, 5, seed + 80) - 0.5;
    let facets = (noise(way * 3.1 + offset, seed + 120) - 0.5).abs();
    let mut out = 0.86 + lumps * 0.6 + ridge * 0.08 + facets * 0.22 + rough * 0.24;
    let mut open = 1.0 + rough;
    for (middle, wide) in craters {
        let d = way.distance(*middle) / wide;
        if d < 1.5 {
            let bowl = (d * d - 1.0).min(0.0);
            let rim = (-((d - 1.0) / 0.2).powi(2)).exp();
            out += wide * (bowl * 0.34 + rim * 0.09);
            open += bowl * 0.45;
        }
    }
    (out.max(0.35), open.clamp(0.25, 1.0))
}

/// A rock of shape `seed`, a ball cut `cuts` times pushed in and out, longer
/// one way than the others.
fn rock(seed: u32, cuts: u32) -> Option<Mesh> {
    let mut dice = Dice(0x9d2c_5680_1111_0001 ^ (u64::from(seed) << 20));
    let craters: Vec<(Vec3, f32)> = (0..14)
        .map(|_| (dice.way(), 0.1 + 0.5 * dice.roll().powi(3)))
        .collect();
    let long = Vec3::new(1.0, 0.62 + 0.3 * dice.roll(), 0.7 + 0.25 * dice.roll());
    let mut mesh = Sphere::new(1.0).mesh().ico(cuts).ok()?;
    let VertexAttributeValues::Float32x3(at) = mesh.attribute_mut(Mesh::ATTRIBUTE_POSITION)? else {
        return None;
    };
    let mut hollows = Vec::with_capacity(at.len());
    for at in at.iter_mut() {
        let way = Vec3::from_array(*at).normalize();
        let (out, open) = stands(way, seed, &craters);
        *at = (way * out * long).to_array();
        hollows.push([open, open, open, 1.0]);
    }
    let at: Vec<Vec3> = at.iter().map(|at| Vec3::from_array(*at)).collect();
    let mut normals = vec![Vec3::ZERO; at.len()];
    let faces: Vec<usize> = match mesh.indices()? {
        Indices::U16(list) => list.iter().map(|n| usize::from(*n)).collect(),
        Indices::U32(list) => list.iter().map(|n| *n as usize).collect(),
    };
    for face in faces.as_chunks::<3>().0 {
        let across = (at[face[1]] - at[face[0]]).cross(at[face[2]] - at[face[0]]);
        for &corner in face {
            normals[corner] += across;
        }
    }
    let normals: Vec<[f32; 3]> = normals
        .iter()
        .map(|n| n.normalize_or(Vec3::Y).to_array())
        .collect();
    mesh.insert_attribute(Mesh::ATTRIBUTE_NORMAL, normals);
    mesh.insert_attribute(Mesh::ATTRIBUTE_COLOR, hollows);
    mesh.asset_usage = RenderAssetUsages::RENDER_WORLD;
    Some(mesh)
}

/// The points: stones too many and too far to draw, thickest nearest in.
fn motes() -> Vec<Light> {
    let mut dice = Dice(0x7f4a_7c15_9e37_79b9);
    (0..MOTES)
        .map(|_| {
            let out = ROCKS_TO * 0.35 * (RIM / (ROCKS_TO * 0.35)).powf(dice.roll());
            let warm = dice.roll();
            Light {
                at: in_ring(&mut dice, out, THIN),
                colour: Vec3::new(0.78, 0.74, 0.7).lerp(Vec3::new(1.0, 0.82, 0.62), warm),
                bright: 0.08 + 0.9 * dice.roll().powi(5),
                burn: Burn::Steady,
            }
        })
        .collect()
}

fn made(ways: &[Vec3]) -> Made {
    Made {
        rocks: scattered(ways),
        shapes: (0..SHAPES as u32)
            .filter_map(|seed| Some([rock(seed, FINE)?, rock(seed, COARSE)?]))
            .collect(),
        motes: lights::mesh(&motes()),
    }
}

/// The drift asked for the first time the ship is out of the air, and hung
/// up once it is made.
fn make(
    mut commands: Commands,
    space: Res<Space>,
    mut drift: ResMut<Drift>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut rocks: ResMut<Assets<Rock>>,
    mut looks: ResMut<Assets<Lit>>,
) {
    if !drift.asked {
        let (true, Some(station)) = (space.at.is_some(), orbit()) else {
            return;
        };
        drift.asked = true;
        let ways = [-station, ochre_at() - station].map(|way| way.normalize().as_vec3());
        drift.making.start(move || made(&ways));
        return;
    }
    if !drift.making.busy() {
        return;
    }
    let Some(made) = drift.making.done() else {
        return;
    };
    let hidden = (Transform::default(), Visibility::Hidden);
    let whole = commands
        .spawn((
            Name::new("the drift"),
            Whole,
            hidden,
            crate::world::space::Aloft,
            crate::world::anchor::Unmoored,
        ))
        .id();
    commands.spawn((
        Name::new("motes"),
        Transform::default(),
        lights::set(
            meshes.add(made.motes),
            looks.add(Lit::new(30.0, 1.25, 9_000.0, SEEN as f32)),
        ),
        ChildOf(whole),
    ));
    let beacon = Light {
        at: Vec3::Y * 600.0,
        colour: Vec3::new(0.55, 0.8, 1.0),
        bright: 4.0,
        burn: Burn::Flash(0.4, 0.0),
    };
    let steady = Light {
        bright: 0.8,
        burn: Burn::Steady,
        ..beacon
    };
    commands.spawn((
        Name::new("the station's beacon"),
        Transform::default(),
        lights::set(
            meshes.add(lights::mesh(&[beacon, steady])),
            looks.add(Lit::new(25.0, 3.0, 6_000.0, BEACON_SEEN)),
        ),
        ChildOf(whole),
    ));
    let field = commands
        .spawn((
            Name::new("rocks"),
            Rocks,
            Transform::default(),
            Visibility::Inherited,
            ChildOf(whole),
        ))
        .id();
    let shapes: Vec<[Handle<Mesh>; 2]> = (made.shapes.into_iter())
        .map(|shape| shape.map(|mesh| meshes.add(mesh)))
        .collect();
    let look = rocks.add(Rock { told: TOLD });
    for rock in &made.rocks {
        let Some([fine, coarse]) = shapes.get(rock.shape) else {
            continue;
        };
        let to = rock.radius * FINE_TO;
        for (mesh, seen) in [(fine, 0.0..to), (coarse, to..1.0e9)] {
            commands.spawn((
                Mesh3d(mesh.clone()),
                MeshMaterial3d(look.clone()),
                Transform::from_translation(rock.at)
                    .with_rotation(rock.turn)
                    .with_scale(Vec3::splat(rock.radius)),
                VisibilityRange::abrupt(seen.start, seen.end),
                NotShadowCaster,
                NotShadowReceiver,
                ChildOf(field),
            ));
        }
    }
    drift.rocks = made.rocks;
}

/// The world's axes as home's are turned in them.
fn turned(globe: &Globe) -> Quat {
    let [x, y, z] = DMat3::IDENTITY
        .to_cols_array_2d()
        .map(|axis| globe.turned(DVec3::from_array(axis)));
    Quat::from_mat3(&Mat3::from_cols(x, y, z)).normalize()
}

/// The drift put where the station lies from the ship.
#[allow(clippy::type_complexity)]
fn place(
    globe: Res<Globe>,
    (space, docking): (Res<Space>, Res<Docking>),
    anchor: Query<&Transform, (With<Followed>, Without<Whole>)>,
    mut whole: Query<(&mut Transform, &mut Visibility), With<Whole>>,
    mut rocks: Query<&mut Visibility, (With<Rocks>, Without<Whole>)>,
) {
    let Ok((mut at, mut seen)) = whole.single_mut() else {
        return;
    };
    let lies = match (space.at, orbit(), anchor.single()) {
        (Some(ship), Some(station), Ok(anchor)) if ship.distance(station) < SEEN => {
            let off = ship.distance(station);
            let root = match docking.zone {
                Some(zone) => zone.root,
                None => anchor.translation + globe.turned(station - ship),
            };
            Some((root, off))
        }
        _ => None,
    };
    let Some((root, off)) = lies else {
        seen.set_if_neq(Visibility::Hidden);
        return;
    };
    seen.set_if_neq(Visibility::Visible);
    at.set_if_neq(Transform::from_translation(root).with_rotation(turned(&globe)));
    for mut seen in &mut rocks {
        seen.set_if_neq(match off < ROCKS_SEEN {
            true => Visibility::Inherited,
            false => Visibility::Hidden,
        });
    }
}

/// The way out of the rock that `at`, from the station, is inside of, and how
/// far from the station its face is there.
fn inside(rocks: &[Placed], at: DVec3) -> Option<(DVec3, DVec3)> {
    rocks.iter().find_map(|rock| {
        let middle = rock.at.as_dvec3();
        let held = f64::from(rock.radius) * HELD;
        let off = at - middle;
        let way = off.try_normalize()?;
        (off.length_squared() < held * held).then(|| (way, middle + way * held))
    })
}

/// A ship flown into a rock slides round it rather than through.
fn hold_off(
    globe: Res<Globe>,
    docking: Res<Docking>,
    drift: Res<Drift>,
    mut space: ResMut<Space>,
    mut ships: Query<&mut Ship, Without<crate::craft::ship::Parked>>,
) {
    let (Some(at), Some(station), None) = (space.at, orbit(), docking.zone) else {
        return;
    };
    if at.distance(station) > f64::from(ROCKS_TO) * 1.2 {
        return;
    }
    let Some((way, face)) = inside(&drift.rocks, at - station) else {
        return;
    };
    space.at = Some(station + face);
    let way = globe.turned(way);
    for mut ship in &mut ships {
        let into = ship.velocity.dot(way).min(0.0);
        ship.velocity -= way * into;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ways() -> [Vec3; 2] {
        let station = orbit().unwrap();
        [-station, ochre_at() - station].map(|way| way.normalize().as_vec3())
    }

    #[test]
    fn no_rock_lies_where_ships_dock_or_on_the_way_to_a_planet() {
        let rocks = scattered(&ways());
        assert_eq!(rocks.len(), ROCKS);
        for rock in &rocks {
            let nearest = rock.at.length() - rock.radius;
            assert!(f64::from(nearest) > crate::places::station::DOCK_AT + 2_000.0);
            for way in ways() {
                assert!(way.angle_between(rock.at) > LANE);
            }
        }
    }

    #[test]
    fn a_ship_in_a_rock_is_put_out_on_its_face() {
        let rocks = scattered(&ways());
        let rock = rocks[0];
        let middle = rock.at.as_dvec3();
        let (way, face) = inside(&rocks, middle + DVec3::X * 0.5).unwrap();
        assert!((way - DVec3::X).length() < 1e-9);
        assert!(inside(&rocks, face + way).is_none());
    }

    #[test]
    fn every_rock_is_about_its_size_and_faces_out() {
        for seed in 0..SHAPES as u32 {
            let mesh = rock(seed, COARSE).expect("a rock");
            let at = mesh
                .attribute(Mesh::ATTRIBUTE_POSITION)
                .and_then(VertexAttributeValues::as_float3)
                .unwrap();
            let normals = mesh
                .attribute(Mesh::ATTRIBUTE_NORMAL)
                .and_then(VertexAttributeValues::as_float3)
                .unwrap();
            for (at, n) in at.iter().zip(normals) {
                let (at, n) = (Vec3::from_array(*at), Vec3::from_array(*n));
                assert!(at.length() < 1.35, "{} out", at.length());
                assert!(n.dot(at) > 0.0, "a face turned in");
            }
        }
    }

    #[test]
    fn homes_axes_turned_into_the_worlds_are_a_turn() {
        let globe = Globe::starter();
        let turn = turned(&globe);
        for way in [DVec3::X, DVec3::Y, DVec3::new(0.3, -0.5, 0.8)] {
            assert!((turn * way.as_vec3() - globe.turned(way)).length() < 1e-5);
        }
    }
}
