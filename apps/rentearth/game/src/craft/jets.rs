//! A ship's jets: a flame or a puff of cold gas on every thruster its
//! `docs/vehicledb` hull lists, each burning for its share of what the pilot
//! asks. Ported from LuckyNumbers' ShipView: no list says which jets yaw or
//! lift; a jet fires for whatever it helps with, from where it sits and which
//! way it points.
//!
//! Mains idle while the engines run and spool up and down; manoeuvring jets
//! burn short past a share; cold gas puffs, again and again while held. Their
//! looks are LuckyNumbers' `engines.txtpb`, the mains tinted to fighter1's
//! green nozzles.
//!
//! `RENTEARTH_THRUST=px,py,pz,tx,ty,tz` runs every ship's engines with that
//! push and turn whether anyone is aboard or not, so a shot can show them:
//! the shot ignores the keys.

use bevy::asset::{RenderAssetUsages, uuid_handle};
use bevy::camera::visibility::NoFrustumCulling;
use bevy::light::{NotShadowCaster, NotShadowReceiver};
use bevy::mesh::MeshVertexBufferLayoutRef;
use bevy::mesh::{Indices, MeshTag, PrimitiveTopology};
use bevy::pbr::{Material, MaterialPipeline, MaterialPipelineKey, MaterialPlugin};
use bevy::prelude::*;
use bevy::render::render_resource::{
    AsBindGroup, RenderPipelineDescriptor, SpecializedMeshPipelineError,
};
use bevy::shader::ShaderRef;
use kbve_proto::kbve::vehicle::v1::Hull;

use crate::craft::ship::Ship;

/// Seconds for a flame to come up to what is asked, and to die back down.
const SPOOL_UP: f32 = 0.12;
const SPOOL_DOWN: f32 = 0.35;
/// How many times as long a big ship's mains take.
const HEAVY: f32 = 2.6;
/// A main's flame with nothing asked of it while the engines run: low in the
/// air, lower sat on the ground.
pub const IDLE: f32 = 0.015;
pub const PARKED_IDLE: f32 = 0.005;
/// The belly flames' burn holding it up in the air with nothing asked.
pub const HOVER: f32 = 0.3;
/// Of a full turn, how far the mains burn apart: the outer up, the inner down.
const MAIN_TURN: f32 = 0.45;
/// A manoeuvring flame fires only past this share, so a nudge does not light
/// every jet; cold gas past a smaller one, for the small corrections.
const RCS_THRESHOLD: f32 = 0.12;
const GAS_THRESHOLD: f32 = 0.04;
/// How long a puff lasts, and how far through it the next starts while held.
const GAS_LIFE: f32 = 0.55;
const GAS_REPEAT: f32 = 0.4;
/// How much longer the mains burn at full boost.
const BOOST_STRETCH: f32 = 1.6;
/// And how much longer again on the drive.
const DRIVE_STRETCH: f32 = 0.7;
/// The most a jet's burn is told its shader as, boost and drive included.
const MOST: f32 = 2.5;
/// How thick the air must be, and how hard a main burn, for its heat to
/// shimmer.
const SHIMMER_AIR: f32 = 0.2;
const SHIMMER_BURN: f32 = 0.06;

const SHADER: Handle<Shader> = uuid_handle!("4d8a2f61-93c7-4e0b-b5a6-1f72c8d3e940");

const SHIMMER: Handle<Shader> = uuid_handle!("a93d57c0-2e14-4b8f-8c6a-f50b1d7e4926");

pub struct JetsPlugin;

impl Plugin for JetsPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins(MaterialPlugin::<JetMaterial>::default())
            .add_plugins(MaterialPlugin::<ShimmerMaterial>::default())
            .add_systems(Startup, compile)
            .add_systems(
                Update,
                (fit_jets, held, burn)
                    .chain()
                    .in_set(crate::base::Phase::React),
            );
    }
}

/// `RENTEARTH_THRUST`'s push and turn, laid over what the pilot asks.
fn held(mut ships: Query<&mut Thrust>, mut asked: Local<Option<Option<Thrust>>>) {
    let asked = asked.get_or_insert_with(|| {
        let v = crate::base::dev::get("RENTEARTH_THRUST")?;
        let n: Vec<f32> = v.split(',').filter_map(|n| n.trim().parse().ok()).collect();
        let [px, py, pz, tx, ty, tz] = n[..] else {
            return None;
        };
        Some(Thrust {
            push: Vec3::new(px, py, pz),
            turn: Vec3::new(tx, ty, tz),
            boost: 1.0,
            running: true,
            idle: IDLE,
            hover: 0.0,
        })
    });
    if let Some(asked) = asked {
        for mut thrust in &mut ships {
            *thrust = *asked;
        }
    }
}

/// What the pilot asks of the jets now, in the ship's own frame (the model's:
/// x starboard, y up, z astern): a push, each axis nought to one of what the
/// jets can do, and a turn, as a rate about each axis by the right hand.
#[derive(Component, Default, Clone, Copy, Debug, PartialEq)]
pub struct Thrust {
    pub push: Vec3,
    pub turn: Vec3,
    /// Above one stretches the mains.
    pub boost: f32,
    /// Whether the engines run: off, every flame dies down.
    pub running: bool,
    /// What the mains burn with nothing asked of them.
    pub idle: f32,
    /// What the flames that push up burn holding it in the air; nought on
    /// the ground. Cold gas does not, or a hovering ship would never stop
    /// puffing.
    pub hover: f32,
}

#[derive(Asset, AsBindGroup, Reflect, Clone)]
pub struct JetMaterial {
    #[uniform(0)]
    tint_a: Vec4,
    #[uniform(1)]
    tint_b: Vec4,
    #[uniform(2)]
    shape: Vec4,
    #[uniform(3)]
    churn: Vec4,
    #[uniform(4)]
    glow: Vec4,
    /// Its seed, and whether it is gas. How it burns is its `MeshTag`.
    #[uniform(5)]
    own: Vec4,
    alpha: AlphaMode,
}

impl Material for JetMaterial {
    fn vertex_shader() -> ShaderRef {
        SHADER.into()
    }

    /// Both faces, as LuckyNumbers' shaders draw them: culled, the tube's far
    /// wall and the nozzle's glow went missing as the view came round.
    fn specialize(
        _: &MaterialPipeline,
        descriptor: &mut RenderPipelineDescriptor,
        _: &MeshVertexBufferLayoutRef,
        _: MaterialPipelineKey<Self>,
    ) -> Result<(), SpecializedMeshPipelineError> {
        descriptor.primitive.cull_mode = None;
        Ok(())
    }

    fn fragment_shader() -> ShaderRef {
        SHADER.into()
    }

    fn alpha_mode(&self) -> AlphaMode {
        self.alpha
    }
}

/// The three looks: the mains, the small flames, and cold gas.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Kind {
    Main,
    Rcs,
    Gas,
}

impl Kind {
    fn material(self, seed: f32) -> JetMaterial {
        let rgb = |r: f32, g: f32, b: f32| Vec4::new(r, g, b, 1.0);
        let (tint_a, tint_b, shape, churn, glow, alpha) = match self {
            Kind::Main => (
                rgb(0.8, 1.0, 0.85),
                rgb(0.15, 0.9, 0.35),
                Vec4::new(2.4, 1.6, 1.4, 0.25),
                Vec4::new(6.0, 9.0, 0.45, 5.0),
                Vec4::new(0.55, 2.6, 1.4, 0.12),
                AlphaMode::Add,
            ),
            Kind::Rcs => (
                rgb(0.9, 0.95, 1.0),
                rgb(0.35, 0.55, 1.0),
                Vec4::new(1.6, 2.2, 2.2, 0.55),
                Vec4::new(4.0, 6.0, 0.7, 0.0),
                Vec4::new(0.0, 2.4, 0.9, 0.25),
                AlphaMode::Add,
            ),
            Kind::Gas => (
                rgb(0.93, 0.95, 0.98),
                Vec4::ZERO,
                Vec4::new(0.9, 1.4, 7.0, 9.0),
                Vec4::new(3.0, 2.0, 0.0, 0.0),
                Vec4::ZERO,
                AlphaMode::Premultiplied,
            ),
        };
        JetMaterial {
            tint_a,
            tint_b,
            shape,
            churn,
            glow,
            own: Vec4::new(seed, f32::from(u8::from(self == Kind::Gas)), 0.0, 0.0),
            alpha,
        }
    }
}

/// On a ship whose mains burn a look of their own, not the fighter's green:
/// the flame's core and outer colours, each at its brightest, and, where
/// given, the shader's shape, churn and glow (see `jet.wesl`).
#[derive(Component, Clone, Copy, Debug)]
pub struct JetLook {
    pub core: Vec3,
    pub outer: Vec3,
    pub shape: Option<Vec4>,
    pub churn: Option<Vec4>,
    pub glow: Option<Vec4>,
}

/// One jet on a ship: which way it pushes and turns it, and how it burns now.
#[derive(Component)]
pub struct Jet {
    kind: Kind,
    push: Vec3,
    turn: Vec3,
    lever: f32,
    target: f32,
    value: f32,
    /// A puff's way through its life, nought to one.
    age: f32,
    heavy: bool,
    shimmer: Option<Entity>,
}

/// What a jet's shader is told of it: how hard it burns, a puff's age and
/// the air it burns in, packed as `jet.wesl` reads them.
fn told(burn: f32, age: f32, air: f32) -> u32 {
    let part = |x: f32, most: u32| (x.clamp(0.0, 1.0) * most as f32).round() as u32;
    part(burn / MOST, 0xfff) | (part(age, 0x3ff) << 12) | (part(air, 0x3ff) << 22)
}

/// The air over a main's flame, bent by its heat: what is drawn behind it,
/// seen a little aside (`shimmer.wesl`).
#[derive(Asset, AsBindGroup, Reflect, Clone)]
pub struct ShimmerMaterial {
    #[uniform(0)]
    own: Vec4,
}

impl Material for ShimmerMaterial {
    fn vertex_shader() -> ShaderRef {
        SHIMMER.into()
    }

    fn fragment_shader() -> ShaderRef {
        SHIMMER.into()
    }

    fn reads_view_transmission_texture(&self) -> bool {
        true
    }

    fn enable_prepass() -> bool {
        false
    }

    fn enable_shadows() -> bool {
        false
    }

    fn specialize(
        _: &MaterialPipeline,
        descriptor: &mut RenderPipelineDescriptor,
        _: &MeshVertexBufferLayoutRef,
        _: MaterialPipelineKey<Self>,
    ) -> Result<(), SpecializedMeshPipelineError> {
        descriptor.primitive.cull_mode = None;
        if let Some(depth) = descriptor.depth_stencil.as_mut() {
            depth.depth_write_enabled = Some(false);
        }
        Ok(())
    }
}

fn compile(mut shaders: ResMut<Assets<Shader>>) {
    let _ = shaders.insert(
        &SHADER,
        Shader::from_wesl(include_str!("jet.wesl"), "rentearth/jet.wesl".to_owned()),
    );
    let _ = shaders.insert(
        &SHIMMER,
        Shader::from_wesl(
            include_str!("shimmer.wesl"),
            "rentearth/shimmer.wesl".to_owned(),
        ),
    );
}

/// The hull of `frame` in the vehicle table.
pub fn hull(frame: &str) -> Option<Hull> {
    crate::base::rows::vehicles()
        .vehicles
        .iter()
        .find(|vehicle| vehicle.r#ref == frame)
        .and_then(|vehicle| vehicle.hull.clone())
}

/// Jets as `frame`'s hull has them, on a craft nobody flies: a visitor at a
/// station, its [`Thrust`] set by what moves it.
#[derive(Component)]
pub struct JetsOf(pub &'static str);

type Craft<'a> = (Entity, AnyOf<(&'a Ship, &'a JetsOf)>, Option<&'a JetLook>);
type NewCraft = Or<(Added<Ship>, Added<JetsOf>)>;

/// A jet on every thruster of each new ship's hull, under the ship so it
/// moves and turns with it.
fn fit_jets(
    mut commands: Commands,
    ships: Query<Craft, NewCraft>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<JetMaterial>>,
    mut shimmers: ResMut<Assets<ShimmerMaterial>>,
    mut plume: Local<Option<Handle<Mesh>>>,
    mut quad: Local<Option<Handle<Mesh>>>,
) {
    for (entity, (ship, of), tint) in &ships {
        let frame = ship.map_or_else(|| of.map_or("", |of| of.0), |ship| ship.frame);
        let Some(hull) = hull(frame) else {
            continue;
        };
        let plume = plume
            .get_or_insert_with(|| meshes.add(plume_mesh()))
            .clone();
        let v = |v: Option<&kbve_proto::kbve::common::v1::Vec3F>| {
            v.map_or(Vec3::ZERO, |v| Vec3::new(v.x, v.y, v.z))
        };
        let centre = v(hull.centre.as_ref());
        let reach = hull
            .thrusters
            .iter()
            .map(|t| (v(t.position.as_ref()) - centre).length())
            .fold(1e-3, f32::max);
        commands.entity(entity).insert(Thrust::default());
        for (n, t) in hull.thrusters.iter().enumerate() {
            let kind = match (t.main, t.gas) {
                (true, _) => Kind::Main,
                (false, true) => Kind::Gas,
                (false, false) => Kind::Rcs,
            };
            let at = v(t.position.as_ref()) * hull.scale;
            let dir = v(t.direction.as_ref()).normalize_or(Vec3::Z);
            let push = -dir;
            let torque = (v(t.position.as_ref()) - centre).cross(push);
            let mut look = kind.material(n as f32 * 0.618);
            if let (Kind::Main, Some(own)) = (kind, tint) {
                // The core a white-hot share of its colour, as the green's is.
                look.tint_a = own.core.lerp(Vec3::ONE, 0.6).extend(1.0);
                look.tint_b = own.outer.extend(1.0);
                look.shape = own.shape.unwrap_or(look.shape);
                look.churn = own.churn.unwrap_or(look.churn);
                look.glow = own.glow.unwrap_or(look.glow);
            }
            let material = materials.add(look);
            let jet = commands.spawn_empty().id();
            let shimmer = (kind == Kind::Main).then(|| {
                let quad = quad
                    .get_or_insert_with(|| meshes.add(Rectangle::new(2.0, 2.0)))
                    .clone();
                commands
                    .spawn((
                        Name::new("jet shimmer"),
                        Mesh3d(quad),
                        MeshMaterial3d(shimmers.add(ShimmerMaterial {
                            own: Vec4::new(n as f32 * 3.7, 0.0, 0.0, 0.0),
                        })),
                        // Told round the flame it is drawn over, so it is
                        // not drawn, nor the frame copied, out of sight.
                        bevy::camera::primitives::Aabb::from_min_max(
                            Vec3::new(-2.5, -2.5, 0.0),
                            Vec3::new(2.5, 2.5, 1.5),
                        ),
                        bevy::camera::visibility::NoAutoAabb,
                        MeshTag::new(0),
                        Visibility::Hidden,
                        NotShadowCaster,
                        NotShadowReceiver,
                        ChildOf(jet),
                    ))
                    .id()
            });
            commands.entity(jet).insert((
                ChildOf(entity),
                Name::new(t.name.clone()),
                MeshTag::new(0),
                Jet {
                    kind,
                    push,
                    turn: torque.normalize_or_zero(),
                    lever: (torque.length() / reach * 1.5).clamp(0.0, 1.0),
                    target: 0.0,
                    value: 0.0,
                    age: 1.0,
                    heavy: tint.is_some(),
                    shimmer,
                },
                Mesh3d(plume.clone()),
                MeshMaterial3d(material),
                Transform::from_translation(at)
                    .with_rotation(Quat::from_rotation_arc(Vec3::Z, dir))
                    .with_scale(Vec3::new(t.radius, t.radius, t.length) * hull.scale),
                Visibility::Hidden,
                NoFrustumCulling,
                NotShadowCaster,
                NotShadowReceiver,
            ));
        }
    }
}

/// Each jet's share of what is asked, then its flame spooled toward it, or
/// its puffs run, and its shader told.
#[allow(clippy::type_complexity)]
pub fn burn(
    time: Res<Time>,
    ships: Query<(Entity, &Thrust, &Children, &GlobalTransform)>,
    mut jets: Query<(&mut Jet, &mut Visibility, &mut MeshTag)>,
    mut shimmers: Query<
        (&mut Visibility, &mut MeshTag),
        (With<MeshMaterial3d<ShimmerMaterial>>, Without<Jet>),
    >,
    (space, feel, rig): (
        Option<Res<crate::world::space::Space>>,
        Option<Res<crate::craft::feel::Feel>>,
        Option<Res<crate::craft::launch::Rig>>,
    ),
) {
    let out = space.is_some_and(|space| space.at.is_some());
    let dt = time.delta_secs();
    let rate = |up: bool, heavy: bool| {
        let over = match (up, heavy) {
            (true, false) => SPOOL_UP,
            (false, false) => SPOOL_DOWN,
            (true, true) => SPOOL_UP * HEAVY,
            (false, true) => SPOOL_DOWN * HEAVY,
        };
        1.0 - (-dt / over).exp()
    };
    for (ship, thrust, children, at) in &ships {
        let drive = match (&rig, &feel) {
            (Some(rig), Some(feel)) if rig.root == ship => feel.drive,
            _ => 0.0,
        };
        let stretch = 1.0
            + (BOOST_STRETCH - 1.0) * (thrust.boost - 1.0).clamp(0.0, 1.0)
            + DRIVE_STRETCH * drive;
        let air = match out {
            true => 0.0,
            false => crate::world::space::air_at(f64::from(
                (at.translation().y - crate::world::terrain::SEA).max(0.0),
            )),
        };
        let mut iter = jets.iter_many_mut(children);
        while let Some(next) = iter.fetch_next() {
            let Ok((mut jet, mut seen, mut tag)) = next else {
                continue;
            };
            jet.target = match thrust.running {
                false => 0.0,
                true => share(&jet, thrust),
            };
            if jet.kind == Kind::Gas {
                jet.age = (jet.age + dt / GAS_LIFE).min(1.0);
                if jet.target > 0.0 && jet.age >= GAS_REPEAT {
                    jet.age = 0.0;
                    // Even a nudge makes a puff that can be seen.
                    jet.value = jet.target.max(0.35);
                }
                if jet.age >= 1.0 {
                    jet.value = 0.0;
                }
            } else {
                let rate = rate(jet.target > jet.value, jet.heavy);
                jet.value += (jet.target - jet.value) * rate;
                if jet.value < 0.002 && jet.target <= 0.0 {
                    jet.value = 0.0;
                }
            }
            let on = jet.value > 0.0;
            let shown = if on {
                Visibility::Inherited
            } else {
                Visibility::Hidden
            };
            seen.set_if_neq(shown);
            let shimmers_now = jet.value > SHIMMER_BURN && air > SHIMMER_AIR;
            let mut shimmer = jet.shimmer.and_then(|e| shimmers.get_mut(e).ok());
            if let Some((seen, _)) = shimmer.as_mut() {
                seen.set_if_neq(match shimmers_now {
                    true => Visibility::Inherited,
                    false => Visibility::Hidden,
                });
            }
            if !on {
                continue;
            }
            let boost = if jet.kind == Kind::Main { stretch } else { 1.0 };
            let now = told(jet.value * boost, jet.age, air);
            if tag.value != now {
                tag.value = now;
            }
            if let Some((_, mut tag)) = shimmer.filter(|_| shimmers_now)
                && tag.value != now
            {
                tag.value = now;
            }
        }
    }
}

/// How hard a jet burns for `thrust`: its push along what is asked, and its
/// turn along the turn asked, by how far it sits from the centre. A main
/// turns by [`MAIN_TURN`] of that, the outer one up and the inner down, idles
/// when nothing is asked and goes out braking, or it would fight the retros.
/// A flame that pushes up adds the hover.
fn share(jet: &Jet, thrust: &Thrust) -> f32 {
    let push = jet.push.dot(thrust.push);
    let turn = jet.turn.dot(thrust.turn) * jet.lever;
    if jet.kind == Kind::Main {
        return match push < 0.0 {
            true => 0.0,
            false => (push.min(1.0).max(thrust.idle) + turn * MAIN_TURN).clamp(0.0, 1.0),
        };
    }
    let hover = match jet.kind {
        Kind::Rcs => jet.push.y.max(0.0) * thrust.hover,
        _ => 0.0,
    };
    let share = push + hover + turn;
    let threshold = match jet.kind {
        Kind::Gas => GAS_THRESHOLD,
        _ => RCS_THRESHOLD,
    };
    if share > threshold {
        share.clamp(0.0, 1.0)
    } else {
        0.0
    }
}

/// A unit tube along +z (radius one at z nought, rings to z one; uv around
/// and along), denser near the nozzle where it changes most, a quad at the
/// nozzle and one for a flame's volume, marked one and two in `uv_b`, that the
/// shader turns to the eye.
fn plume_mesh() -> Mesh {
    const SIDES: u32 = 16;
    const RINGS: u32 = 12;
    let mut positions = Vec::new();
    let mut uv = Vec::new();
    let mut kind = Vec::new();
    let mut indices = Vec::new();
    for k in 0..=RINGS {
        let mut z = k as f32 / RINGS as f32;
        z *= z * 0.35 + 0.65;
        for s in 0..=SIDES {
            let a = s as f32 / SIDES as f32 * std::f32::consts::TAU;
            positions.push([a.cos(), a.sin(), z]);
            uv.push([s as f32 / SIDES as f32, z]);
            kind.push([0.0, 0.0]);
        }
    }
    for k in 0..RINGS {
        for s in 0..SIDES {
            let a = k * (SIDES + 1) + s;
            let b = a + SIDES + 1;
            indices.extend([a, b, a + 1, a + 1, b, b + 1]);
        }
    }
    let quad = positions.len() as u32;
    for corner in [[-1.0, -1.0], [1.0, -1.0], [1.0, 1.0], [-1.0, 1.0]] {
        positions.push([0.0, 0.0, 0.0]);
        uv.push(corner);
        kind.push([1.0, 0.0]);
    }
    indices.extend([quad, quad + 2, quad + 1, quad, quad + 3, quad + 2]);
    let volume = positions.len() as u32;
    for corner in [[-1.0, -1.0], [1.0, -1.0], [1.0, 1.0], [-1.0, 1.0]] {
        positions.push([0.0, 0.0, 0.0]);
        uv.push(corner);
        kind.push([2.0, 0.0]);
    }
    indices.extend([
        volume,
        volume + 2,
        volume + 1,
        volume,
        volume + 3,
        volume + 2,
    ]);
    Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::RENDER_WORLD,
    )
    .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions)
    .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, uv)
    .with_inserted_attribute(Mesh::ATTRIBUTE_UV_1, kind)
    .with_inserted_indices(Indices::U32(indices))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn jets() -> Vec<(String, Jet)> {
        let hull = hull("fighter").expect("the fighter has a hull");
        let v = |v: Option<&kbve_proto::kbve::common::v1::Vec3F>| {
            v.map_or(Vec3::ZERO, |v| Vec3::new(v.x, v.y, v.z))
        };
        let centre = v(hull.centre.as_ref());
        let reach = hull
            .thrusters
            .iter()
            .map(|t| (v(t.position.as_ref()) - centre).length())
            .fold(1e-3, f32::max);
        hull.thrusters
            .iter()
            .map(|t| {
                let push = -v(t.direction.as_ref()).normalize();
                let torque = (v(t.position.as_ref()) - centre).cross(push);
                let kind = match (t.main, t.gas) {
                    (true, _) => Kind::Main,
                    (false, true) => Kind::Gas,
                    (false, false) => Kind::Rcs,
                };
                (
                    t.name.clone(),
                    Jet {
                        kind,
                        push,
                        turn: torque.normalize_or_zero(),
                        lever: (torque.length() / reach * 1.5).clamp(0.0, 1.0),
                        target: 0.0,
                        value: 0.0,
                        age: 1.0,
                        heavy: false,
                        shimmer: None,
                    },
                )
            })
            .collect()
    }

    fn firing(push: Vec3, turn: Vec3) -> Vec<String> {
        let thrust = Thrust {
            push,
            turn,
            boost: 1.0,
            running: true,
            idle: IDLE,
            hover: 0.0,
        };
        let mut lit: Vec<String> = jets()
            .into_iter()
            .filter(|(_, jet)| jet.kind != Kind::Main && share(jet, &thrust) > 0.0)
            .map(|(name, _)| name)
            .collect();
        lit.sort();
        lit
    }

    #[test]
    fn forward_burns_the_mains_and_braking_the_retros() {
        let thrust = Thrust {
            push: Vec3::NEG_Z,
            turn: Vec3::ZERO,
            boost: 1.0,
            running: true,
            idle: IDLE,
            hover: 0.0,
        };
        for (name, jet) in jets() {
            if jet.kind == Kind::Main {
                assert_eq!(share(&jet, &thrust), 1.0, "{name} at full");
            }
        }
        assert_eq!(firing(Vec3::Z, Vec3::ZERO), ["retro_l", "retro_r"]);
    }

    #[test]
    fn climbing_fires_what_points_down_and_strafing_what_points_out() {
        let up = firing(Vec3::Y, Vec3::ZERO);
        assert!(up.contains(&"lift_belly".to_string()), "{up:?}");
        assert!(
            up.iter()
                .all(|name| name.starts_with("lift") || name.starts_with("under")),
            "{up:?}"
        );
        assert_eq!(firing(Vec3::X, Vec3::ZERO), ["side_l", "side_nose_l"]);
    }

    #[test]
    fn a_turn_to_port_fires_the_jets_at_the_far_ends_against_each_other() {
        let lit = firing(Vec3::ZERO, Vec3::Y);
        assert!(lit.contains(&"side_nose_r".to_string()), "{lit:?}");
        assert!(lit.contains(&"side_l".to_string()), "{lit:?}");
        assert!(!lit.contains(&"side_nose_l".to_string()), "{lit:?}");
    }

    fn burning(thrust: Thrust) -> Vec<(String, f32)> {
        let mut lit: Vec<(String, f32)> = jets()
            .into_iter()
            .map(|(name, jet)| (name, share(&jet, &thrust)))
            .filter(|(_, share)| *share > 0.0)
            .collect();
        lit.sort_by(|a, b| a.0.cmp(&b.0));
        lit
    }

    #[test]
    fn braking_puts_the_mains_out() {
        let lit = burning(Thrust {
            push: Vec3::Z,
            running: true,
            boost: 1.0,
            idle: IDLE,
            ..default()
        });
        assert!(
            lit.iter().all(|(name, _)| !name.starts_with("main")),
            "{lit:?}"
        );
        assert!(
            lit.iter().any(|(name, _)| name.starts_with("retro")),
            "{lit:?}"
        );
    }

    #[test]
    fn hovering_burns_the_belly_flames_low_and_puffs_nothing() {
        let lit = burning(Thrust {
            running: true,
            boost: 1.0,
            idle: IDLE,
            hover: HOVER,
            ..default()
        });
        let names: Vec<&str> = lit.iter().map(|(name, _)| name.as_str()).collect();
        assert_eq!(
            names,
            ["lift_belly", "lift_l", "lift_r", "main_l", "main_r"]
        );
        for (name, share) in &lit {
            let expect = if name.starts_with("main") {
                IDLE
            } else {
                HOVER
            };
            assert!((share - expect).abs() < 1e-4, "{name} at {share}");
        }
    }

    #[test]
    fn engines_off_nothing_burns_and_on_the_mains_idle() {
        for (_, jet) in jets() {
            let idle = Thrust {
                running: true,
                boost: 1.0,
                idle: IDLE,
                ..default()
            };
            let expect = if jet.kind == Kind::Main { IDLE } else { 0.0 };
            assert_eq!(share(&jet, &idle), expect);
        }
    }

    #[test]
    fn a_turn_burns_the_outer_main_harder_and_the_inner_softer() {
        let cruise = |turn: f32| {
            burning(Thrust {
                push: Vec3::NEG_Z * 0.6,
                turn: Vec3::Y * turn,
                running: true,
                boost: 1.0,
                idle: IDLE,
                ..default()
            })
            .into_iter()
            .filter(|(name, _)| name.starts_with("main"))
            .collect::<std::collections::HashMap<_, _>>()
        };
        let (port, level) = (cruise(1.0), cruise(0.0));
        assert!(port["main_r"] > level["main_r"], "{port:?} {level:?}");
        assert!(port["main_l"] < level["main_l"], "{port:?} {level:?}");
        let starboard = cruise(-1.0);
        assert!(starboard["main_l"] > starboard["main_r"], "{starboard:?}");
    }
}
