//! What a shot looks like: the flash at its muzzle and the light it throws,
//! its tracer, and what it strikes up where it lands: sparks off metal, chips
//! off stone, dust off the ground, spray off water, and the scorch it leaves.
//!
//! Every part is laid out at the start and lent out in turn (`impacts.wesl`
//! draws each from when it began), so a shot spawns nothing.

use avian3d::prelude::{SpatialQuery, SpatialQueryFilter};
use bevy::asset::uuid_handle;
use bevy::camera::visibility::{NoFrustumCulling, VisibilitySystems};
use bevy::ecs::system::SystemParam;
use bevy::light::{NotShadowCaster, NotShadowReceiver};
use bevy::mesh::{Indices, MeshVertexBufferLayoutRef, PrimitiveTopology};
use bevy::pbr::{Material, MaterialPipeline, MaterialPipelineKey, MaterialPlugin};
use bevy::prelude::*;
use bevy::render::render_resource::{
    AsBindGroup, RenderPipelineDescriptor, SpecializedMeshPipelineError,
};
use bevy::shader::ShaderRef;

use crate::craft::ship::Ship;
use crate::places::scene::pieces::{Part, Placed};
use crate::places::solid::Layer;
use crate::world::ocean::ripples::Ripples;
use crate::world::terrain::{SEA, height, normal};

#[path = "impacts_hud.rs"]
pub mod hud;

/// How many of each are drawn at once, at most.
const BURSTS: usize = 48;
const TRACERS: usize = 24;
const SCARS: usize = 48;
const LIGHTS: usize = 5;
/// Quads to a burst; the shader gives the last two to its flash and ring.
const QUADS: usize = 48;
/// Seconds a tracer is drawn, and a light takes to die.
const TRACED: f32 = 0.22;
const LIT: f32 = 0.11;
/// Metres past where a shot stopped that what it meets is looked for.
const PAST: f32 = 60.0;
/// Seconds a pipeline is kept in view at the start, to be made before the
/// first shot needs it.
const PRIMED: f32 = 10.0;

pub const BULLET: LinearRgba = LinearRgba::rgb(9.0, 5.6, 2.2);
pub const PULSE: LinearRgba = LinearRgba::rgb(1.6, 8.0, 3.0);

const SHADER: Handle<Shader> = uuid_handle!("7b1f6d02-8e43-4a95-b6c7-29d05a3e81f4");

pub struct ImpactsPlugin;

impl Plugin for ImpactsPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins((MaterialPlugin::<ImpactMaterial>::default(), hud::HudPlugin))
            .add_message::<Effect>()
            .add_message::<Landed>()
            .add_systems(Startup, (compile, laid_out))
            .add_systems(
                PostUpdate,
                (drawn, rest)
                    .chain()
                    .in_set(Drawn)
                    .before(TransformSystems::Propagate)
                    .before(VisibilitySystems::VisibilityPropagate),
            );
    }
}

/// Run as what was sent this frame is drawn.
#[derive(SystemSet, Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct Drawn;

#[derive(Message, Clone, Copy, Debug)]
pub enum Effect {
    /// A muzzle's flash, pointing `way`.
    Fired {
        at: Vec3,
        way: Vec3,
        hot: LinearRgba,
        size: f32,
    },
    Traced {
        from: Vec3,
        to: Vec3,
        hot: LinearRgba,
    },
    /// Something struck, and the way off it.
    Met {
        at: Vec3,
        off: Vec3,
        on: Surface,
        size: f32,
    },
}

/// A shot of the player's has told on something.
#[derive(Message, Clone, Copy, Debug, PartialEq)]
pub struct Landed {
    /// Where, for one the sight is not on.
    pub at: Option<Vec3>,
    pub felled: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Surface {
    Metal,
    Stone,
    Ground,
    Water,
    Flesh,
    /// A ship's pulse on metal.
    Pulse,
    /// Something going up.
    Blast,
    /// Smoke off something burning.
    Smoke,
}

#[derive(Asset, AsBindGroup, Reflect, Clone)]
pub struct ImpactMaterial {
    #[uniform(0)]
    hot: Vec4,
    #[uniform(1)]
    pale: Vec4,
    #[uniform(2)]
    state: Vec4,
    #[uniform(3)]
    parts: Vec4,
    #[uniform(4)]
    flung: Vec4,
}

impl ImpactMaterial {
    fn unlit(kind: f32) -> Self {
        Self {
            hot: Vec4::ZERO,
            pale: Vec4::ONE,
            state: Vec4::new(kind, -1e4, 0.0, 1.0),
            parts: Vec4::ZERO,
            flung: Vec4::ZERO,
        }
    }
}

impl Material for ImpactMaterial {
    fn vertex_shader() -> ShaderRef {
        SHADER.into()
    }

    fn fragment_shader() -> ShaderRef {
        SHADER.into()
    }

    fn specialize(
        _: &MaterialPipeline,
        descriptor: &mut RenderPipelineDescriptor,
        _: &MeshVertexBufferLayoutRef,
        _: MaterialPipelineKey<Self>,
    ) -> Result<(), SpecializedMeshPipelineError> {
        descriptor.primitive.cull_mode = None;
        Ok(())
    }

    /// Light and cover both: the shader says how much of each.
    fn alpha_mode(&self) -> AlphaMode {
        AlphaMode::Premultiplied
    }

    /// Drawn after the sea, which is blended too.
    fn depth_bias(&self) -> f32 {
        200.0
    }

    fn enable_prepass() -> bool {
        false
    }

    fn enable_shadows() -> bool {
        false
    }
}

fn compile(mut shaders: ResMut<Assets<Shader>>) {
    let _ = shaders.insert(
        &SHADER,
        Shader::from_wesl(
            include_str!("impacts.wesl"),
            "rentearth/impacts.wesl".to_owned(),
        ),
    );
}

/// The shader's kinds.
const BURST: f32 = 0.0;
const TRACER: f32 = 1.0;
const BOLT: f32 = 2.0;
const SCORCH: f32 = 3.0;

const FLASHES: f32 = 1.0;
const RINGS: f32 = 2.0;
const FIRE: f32 = 4.0;

/// How a burst is made up.
#[derive(Clone, Copy, Debug)]
struct Burst {
    hot: LinearRgba,
    pale: LinearRgba,
    /// Sparks, chips, dust, and the extras.
    parts: [f32; 4],
    /// Speed, spread, the flash's size and the dust's.
    flung: [f32; 4],
    lasts: f32,
    /// Lumens by day and the metres it throws them.
    light: Option<(f32, f32)>,
    /// Metres across the mark it leaves, and seconds that stays.
    scar: Option<(f32, f32)>,
}

const PLAIN: Burst = Burst {
    hot: BULLET,
    pale: LinearRgba::new(0.2, 0.19, 0.18, 0.5),
    parts: [0.0; 4],
    flung: [4.0, 0.8, 0.2, 0.2],
    lasts: 1.0,
    light: None,
    scar: None,
};

impl Surface {
    fn burst(self) -> Burst {
        match self {
            Surface::Metal => Burst {
                parts: [26.0, 4.0, 5.0, FLASHES],
                flung: [9.0, 0.85, 0.28, 0.14],
                pale: LinearRgba::new(0.16, 0.16, 0.17, 0.4),
                lasts: 0.9,
                light: Some((250_000.0, 5.0)),
                scar: Some((0.14, 14.0)),
                ..PLAIN
            },
            Surface::Stone => Burst {
                hot: BULLET * 0.8,
                parts: [8.0, 14.0, 14.0, FLASHES],
                flung: [5.5, 0.8, 0.16, 0.24],
                pale: LinearRgba::new(0.32, 0.3, 0.27, 0.55),
                lasts: 1.3,
                scar: Some((0.18, 14.0)),
                ..PLAIN
            },
            Surface::Ground => Burst {
                hot: BULLET * 0.25,
                parts: [0.0, 16.0, 22.0, 0.0],
                flung: [5.0, 0.55, 0.1, 0.3],
                pale: match crate::world::planet::now().land.sea {
                    true => LinearRgba::new(0.27, 0.21, 0.14, 0.6),
                    false => LinearRgba::new(0.36, 0.17, 0.08, 0.65),
                },
                lasts: 1.6,
                scar: Some((0.22, 12.0)),
                ..PLAIN
            },
            Surface::Water => Burst {
                hot: LinearRgba::BLACK,
                parts: [0.0, 30.0, 12.0, 0.0],
                flung: [6.5, 0.32, 0.1, 0.26],
                pale: LinearRgba::new(0.8, 0.85, 0.88, 0.45),
                lasts: 1.0,
                ..PLAIN
            },
            Surface::Flesh => Burst {
                hot: BULLET * 0.6,
                parts: [7.0, 18.0, 7.0, 0.0],
                flung: [3.6, 0.7, 0.1, 0.16],
                pale: LinearRgba::new(0.16, 0.025, 0.02, 0.5),
                lasts: 0.8,
                ..PLAIN
            },
            Surface::Pulse => Burst {
                hot: PULSE,
                parts: [32.0, 0.0, 5.0, FLASHES + RINGS],
                flung: [8.0, 1.1, 0.75, 0.3],
                pale: LinearRgba::new(0.12, 0.13, 0.13, 0.35),
                lasts: 0.9,
                light: Some((2_500_000.0, 14.0)),
                ..PLAIN
            },
            Surface::Blast => Burst {
                hot: LinearRgba::rgb(12.0, 5.0, 1.4),
                parts: [18.0, 8.0, 20.0, FLASHES + RINGS + FIRE],
                flung: [7.0, 1.6, 1.3, 0.6],
                pale: LinearRgba::new(0.06, 0.055, 0.05, 0.8),
                lasts: 1.9,
                light: Some((14_000_000.0, 26.0)),
                scar: Some((0.9, 24.0)),
            },
            Surface::Smoke => Burst {
                hot: LinearRgba::rgb(7.0, 2.4, 0.5),
                parts: [3.0, 0.0, 5.0, FIRE],
                flung: [1.6, 1.4, 0.1, 0.32],
                pale: LinearRgba::new(0.05, 0.05, 0.05, 0.6),
                lasts: 1.3,
                ..PLAIN
            },
        }
    }
}

fn muzzle(hot: LinearRgba) -> Burst {
    Burst {
        hot,
        parts: [9.0, 0.0, 5.0, FLASHES],
        flung: [11.0, 0.22, 0.34, 0.09],
        pale: LinearRgba::new(0.3, 0.3, 0.3, 0.16),
        lasts: 0.55,
        light: Some((700_000.0, 9.0)),
        ..PLAIN
    }
}

/// One of a pool's parts: what it is drawn with, when it is free again, and
/// whether it is shown.
struct Lent {
    part: Entity,
    look: Handle<ImpactMaterial>,
    until: f32,
    shown: bool,
}

struct Pool {
    lent: Vec<Lent>,
    next: usize,
}

impl Pool {
    /// The next one free, or the one lent longest ago.
    fn take(&mut self, now: f32, lasts: f32) -> &Lent {
        let all = self.lent.len();
        let at = (0..all)
            .map(|step| (self.next + step) % all)
            .find(|at| self.lent[*at].until <= now)
            .unwrap_or(self.next);
        self.next = (at + 1) % all;
        let lent = &mut self.lent[at];
        lent.until = now + lasts;
        lent.shown = true;
        lent
    }
}

#[derive(Resource)]
struct Pools {
    bursts: Pool,
    tracers: Pool,
    scars: Pool,
    lights: Vec<Glow>,
    /// Seconds in until which the pipeline is kept in view, by what.
    primer: Option<Entity>,
    seed: f32,
}

struct Glow {
    part: Entity,
    /// Lumens it began at, and seconds left of it.
    full: f32,
    left: f32,
}

/// What a bolt in the air is drawn with.
#[derive(Resource)]
pub struct BoltLook {
    pub mesh: Handle<Mesh>,
    pub look: Handle<ImpactMaterial>,
}

#[derive(Component)]
struct Lendable;

/// Quads a shader lays, their places spread to the corners of a box `half`
/// each way, which is what is culled.
fn quads(count: usize, half: Vec3) -> Mesh {
    let corners = [
        Vec2::new(-1.0, -1.0),
        Vec2::new(1.0, -1.0),
        Vec2::new(1.0, 1.0),
        Vec2::new(-1.0, 1.0),
    ];
    let (mut places, mut uvs, mut which, mut indices) = (vec![], vec![], vec![], vec![]);
    for quad in 0..count as u32 {
        for (n, corner) in corners.into_iter().enumerate() {
            let over = if (quad + n as u32).is_multiple_of(2) {
                1.0
            } else {
                -1.0
            };
            places.push((Vec3::new(corner.x, over, corner.y) * half).to_array());
            uvs.push(corner.to_array());
            which.push([quad as f32, 0.0]);
        }
        indices.extend([0, 1, 2, 0, 2, 3].map(|n: u32| quad * 4 + n));
    }
    Mesh::new(PrimitiveTopology::TriangleList, default())
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, places)
        .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, uvs)
        .with_inserted_attribute(Mesh::ATTRIBUTE_UV_1, which)
        .with_inserted_indices(Indices::U32(indices))
}

fn laid_out(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut looks: ResMut<Assets<ImpactMaterial>>,
) {
    let burst = meshes.add(quads(QUADS, Vec3::splat(3.0)));
    let tracer = meshes.add(quads(2, Vec3::new(0.2, 0.5, 0.2)));
    let scar = meshes.add(quads(1, Vec3::new(1.5, 0.5, 1.5)));
    let mut pool = |count: usize, mesh: &Handle<Mesh>, kind: f32| Pool {
        lent: (0..count)
            .map(|_| {
                let look = looks.add(ImpactMaterial::unlit(kind));
                let part = commands
                    .spawn((
                        Lendable,
                        Mesh3d(mesh.clone()),
                        MeshMaterial3d(look.clone()),
                        Transform::default(),
                        Visibility::Hidden,
                        NotShadowCaster,
                        NotShadowReceiver,
                    ))
                    .id();
                Lent {
                    part,
                    look,
                    until: 0.0,
                    shown: false,
                }
            })
            .collect(),
        next: 0,
    };
    let bursts = pool(BURSTS, &burst, BURST);
    let tracers = pool(TRACERS, &tracer, TRACER);
    let scars = pool(SCARS, &scar, SCORCH);
    let lights = (0..LIGHTS)
        .map(|_| Glow {
            part: commands
                .spawn((
                    Lendable,
                    PointLight {
                        intensity: 0.0,
                        shadow_maps_enabled: false,
                        ..default()
                    },
                    Transform::default(),
                    Visibility::Hidden,
                ))
                .id(),
            full: 0.0,
            left: 0.0,
        })
        .collect();
    let primer = commands
        .spawn((
            Mesh3d(scar.clone()),
            MeshMaterial3d(looks.add(ImpactMaterial::unlit(BURST))),
            NoFrustumCulling,
            NotShadowCaster,
        ))
        .id();
    commands.insert_resource(Pools {
        bursts,
        tracers,
        scars,
        lights,
        primer: Some(primer),
        seed: 0.0,
    });
    commands.insert_resource(BoltLook {
        mesh: meshes.add(quads(4, Vec3::new(1.0, 5.0, 1.0))),
        look: looks.add(ImpactMaterial {
            hot: PULSE.to_vec4(),
            ..ImpactMaterial::unlit(BOLT)
        }),
    });
}

/// How bright a light of so many lumens by day is made, so it is seen a
/// little brighter by night and not as many times as the eye opens.
pub fn dimmed(day: Option<&crate::world::sky::Day>) -> f32 {
    day.map_or(1.0, |day| (2.5 - 1.5 * day.light()) / day.gain())
}

type Parts<'w, 's> =
    Query<'w, 's, (&'static mut Transform, &'static mut Visibility), With<Lendable>>;

#[derive(SystemParam)]
struct Stage<'w, 's> {
    looks: ResMut<'w, Assets<ImpactMaterial>>,
    parts: Parts<'w, 's>,
    lights: Query<'w, 's, &'static mut PointLight, With<Lendable>>,
}

impl Stage<'_, '_> {
    fn lay(&mut self, lent: &Lent, at: Transform, look: ImpactMaterial) {
        if let Some(mut drawn) = self.looks.get_mut(&lent.look) {
            *drawn = look;
        }
        self.show(lent.part, at);
    }

    fn show(&mut self, part: Entity, at: Transform) {
        if let Ok((mut place, mut seen)) = self.parts.get_mut(part) {
            *place = at;
            seen.set_if_neq(Visibility::Visible);
        }
    }
}

/// What was sent this frame, drawn.
fn drawn(
    time: Res<Time>,
    mut effects: MessageReader<Effect>,
    pools: Option<ResMut<Pools>>,
    mut stage: Stage,
    day: Option<Res<crate::world::sky::Day>>,
    mut ripples: Option<ResMut<Ripples>>,
) {
    let Some(mut pools) = pools else {
        return;
    };
    let pools = &mut *pools;
    let now = time.elapsed_secs();
    let began = time.elapsed_secs_wrapped();
    for effect in effects.read() {
        pools.seed = (pools.seed + 0.618_034).fract();
        let seed = pools.seed;
        let (at, off, burst, size) = match *effect {
            Effect::Traced { from, to, hot } => {
                let Ok(way) = Dir3::new(to - from) else {
                    continue;
                };
                let place = Transform {
                    translation: from.midpoint(to),
                    rotation: Quat::from_rotation_arc(Vec3::Y, *way),
                    scale: Vec3::new(1.0, from.distance(to), 1.0),
                };
                let look = ImpactMaterial {
                    hot: hot.to_vec4(),
                    state: Vec4::new(TRACER, began, seed, TRACED),
                    ..ImpactMaterial::unlit(TRACER)
                };
                stage.lay(pools.tracers.take(now, TRACED), place, look);
                continue;
            }
            Effect::Fired { at, way, hot, size } => (at, way, muzzle(hot), size),
            Effect::Met { at, off, on, size } => {
                if on == Surface::Water
                    && let Some(ripples) = ripples.as_mut()
                {
                    ripples.push(at.xz(), 0.4 * size, 0.09 * size);
                    ripples.splash(at, 5.0 * size);
                }
                (at, off, on.burst(), size)
            }
        };
        let turned = Transform {
            translation: at,
            rotation: Quat::from_rotation_arc(Vec3::Y, off.normalize_or(Vec3::Y)),
            scale: Vec3::splat(size),
        };
        let look = ImpactMaterial {
            hot: burst.hot.to_vec4(),
            pale: burst.pale.to_vec4(),
            state: Vec4::new(BURST, began, seed, burst.lasts),
            parts: burst.parts.into(),
            flung: burst.flung.into(),
        };
        stage.lay(pools.bursts.take(now, burst.lasts), turned, look);
        if let Some((wide, stays)) = burst.scar {
            let place = turned.with_scale(Vec3::splat(wide * size));
            let look = ImpactMaterial {
                hot: burst.hot.to_vec4() * 0.4,
                state: Vec4::new(SCORCH, began, seed, stays),
                ..ImpactMaterial::unlit(SCORCH)
            };
            stage.lay(pools.scars.take(now, stays), place, look);
        }
        if let Some((lumens, reach)) = burst.light {
            let full = lumens * size * dimmed(day.as_deref());
            // Over the dimmest of those lit, so a blast is not cut short.
            let Some(glow) = pools
                .lights
                .iter_mut()
                .min_by(|a, b| (a.full * a.left).total_cmp(&(b.full * b.left)))
            else {
                continue;
            };
            (glow.full, glow.left) = (full, LIT);
            if let Ok(mut light) = stage.lights.get_mut(glow.part) {
                light.range = reach * size.max(1.0);
                light.color = Color::LinearRgba(burst.hot / burst.hot.red.max(burst.hot.green));
            }
            let lifted = at + off.normalize_or(Vec3::Y) * 0.35 * size;
            stage.show(glow.part, Transform::from_translation(lifted));
        }
    }
}

/// What is done with put away, and the lights died down.
fn rest(mut commands: Commands, time: Res<Time>, pools: Option<ResMut<Pools>>, mut stage: Stage) {
    let Some(mut pools) = pools else {
        return;
    };
    let pools = pools.bypass_change_detection();
    let now = time.elapsed_secs();
    if now > PRIMED
        && let Some(primer) = pools.primer.take()
    {
        commands.entity(primer).despawn();
    }
    for pool in [&mut pools.bursts, &mut pools.tracers, &mut pools.scars] {
        for lent in &mut pool.lent {
            if lent.shown && lent.until <= now {
                lent.shown = false;
                if let Ok((_, mut seen)) = stage.parts.get_mut(lent.part) {
                    *seen = Visibility::Hidden;
                }
            }
        }
    }
    for glow in &mut pools.lights {
        if glow.full <= 0.0 {
            continue;
        }
        let share = (glow.left / LIT).max(0.0);
        if let Ok(mut light) = stage.lights.get_mut(glow.part) {
            light.intensity = glow.full * share * share;
        }
        glow.left -= time.delta_secs();
        if share <= 0.0 {
            glow.full = 0.0;
            if let Ok((_, mut seen)) = stage.parts.get_mut(glow.part) {
                *seen = Visibility::Hidden;
            }
        }
    }
}

type Made = Or<(With<Part>, With<Placed>, With<Ship>)>;

/// What stands in a shot's way, and what it is made of.
#[derive(SystemParam)]
pub struct Struckable<'w, 's> {
    solids: Option<SpatialQuery<'w, 's>>,
    made: Query<'w, 's, (), Made>,
    parents: Query<'w, 's, &'static ChildOf>,
}

impl Struckable<'_, '_> {
    /// What a shot from `from`, stopped at `to`, met: where, the way off it,
    /// and what. Stopped short in the air, what is past that.
    pub fn met(&self, from: Vec3, to: Vec3) -> Option<(Vec3, Vec3, Surface)> {
        let way = Dir3::new(to - from).ok()?;
        let ground = earth(from, *way, from.distance(to));
        let solid = self.solids.as_ref().and_then(|solids| {
            let back = from.distance(to).min(0.4);
            let start = to - *way * back;
            let props = SpatialQueryFilter::from_mask(Layer::Prop);
            let hit = solids.cast_ray(start, way, PAST + back, true, &props)?;
            let at = start + *way * hit.distance;
            let nearer = ground.is_none_or(|(on, ..)| from.distance(at) < from.distance(on));
            nearer.then_some((at, hit.normal, self.made_of(hit.entity)))
        });
        solid.or(ground)
    }

    fn made_of(&self, struck: Entity) -> Surface {
        let built = std::iter::once(struck)
            .chain(self.parents.iter_ancestors(struck))
            .any(|entity| self.made.contains(entity));
        match built {
            true => Surface::Metal,
            false => Surface::Stone,
        }
    }
}

/// Where a line from `from` along `way` comes to the ground or the sea,
/// between a little short of `far` along it and a way past: or sooner, for
/// the sea, which stops no shot.
fn earth(from: Vec3, way: Vec3, far: f32) -> Option<(Vec3, Vec3, Surface)> {
    let wet = crate::world::planet::now().land.sea;
    if wet && from.y > SEA && way.y < 0.0 {
        let along = (SEA - from.y) / way.y;
        let at = from + way * along;
        if along < far + PAST && height(at.x, at.z) < SEA {
            return Some((at, Vec3::Y, Surface::Water));
        }
    }
    // As far apart as the rifle's own steps along it.
    const STEPS: f32 = 1.5;
    let under = |along: f32| {
        let at = from + way * along;
        at.y < height(at.x, at.z)
    };
    let mut clear = (far - STEPS).max(0.0);
    if under(clear) {
        return None;
    }
    let mut along = clear;
    while !under(along) {
        clear = along;
        along += STEPS;
        if along > far + PAST {
            return None;
        }
    }
    for _ in 0..8 {
        let middle = (clear + along) * 0.5;
        match under(middle) {
            true => along = middle,
            false => clear = middle,
        }
    }
    let at = from + way * clear;
    Some((at, normal(at.x, at.z), Surface::Ground))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pool(count: usize) -> Pool {
        Pool {
            lent: (0..count)
                .map(|n| Lent {
                    part: Entity::from_raw_u32(n as u32 + 1).unwrap(),
                    look: Handle::default(),
                    until: 0.0,
                    shown: false,
                })
                .collect(),
            next: 0,
        }
    }

    #[test]
    fn a_pool_lends_what_is_free_and_then_what_was_lent_first() {
        let mut pool = pool(3);
        let parts: Vec<Entity> = pool.lent.iter().map(|lent| lent.part).collect();
        assert_eq!(pool.take(0.0, 9.0).part, parts[0]);
        assert_eq!(pool.take(0.0, 1.0).part, parts[1]);
        assert_eq!(pool.take(0.0, 9.0).part, parts[2]);
        assert_eq!(pool.take(2.0, 9.0).part, parts[1], "the one done");
        assert_eq!(pool.take(2.0, 9.0).part, parts[2], "none done: in turn");
        assert_eq!(pool.lent.len(), 3);
    }

    #[test]
    fn a_shot_down_into_the_ground_meets_it_where_it_lies() {
        let (x, z) = (0.0, 0.0);
        let floor = height(x, z);
        assert!(floor > SEA, "the home island stands here");
        let from = Vec3::new(x, floor + 10.0, z);
        let (at, off, on) = earth(from, Vec3::NEG_Y, 10.6).expect("the ground is there");
        assert_eq!(on, Surface::Ground);
        assert!((at.y - floor).abs() < 0.05, "{at} over {floor}");
        assert!(off.y > 0.5);
        assert!(earth(from, Vec3::Y, 10.0).is_none());
    }

    #[test]
    fn a_burst_fits_its_quads() {
        for on in [
            Surface::Metal,
            Surface::Stone,
            Surface::Ground,
            Surface::Water,
            Surface::Flesh,
            Surface::Pulse,
            Surface::Blast,
            Surface::Smoke,
        ] {
            let [sparks, chips, dust, _] = on.burst().parts;
            assert!(sparks + chips + dust <= (QUADS - 2) as f32, "{on:?}");
        }
    }
}
