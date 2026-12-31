//! The sea: a surface at [`SEA`] out to the horizon, waved near the camera and
//! flat beyond, lit by the sun and the sky it reflects, and seen into by how
//! much water lies over the ground behind it.
//!
//! Two meshes follow the camera: a fine grid that carries the waves and a
//! ring of large flat faces round it out to the horizon. Each is moved in
//! whole steps of the grid's spacing, so the waves, which are a function of
//! world position, never swim; the grid's waves die away before its edge, so
//! it meets the flat ring without a seam.

use bevy::asset::{RenderAssetUsages, uuid_handle};
use bevy::light::NotShadowCaster;
use bevy::mesh::MeshVertexBufferLayoutRef;
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::pbr::{
    ExtendedMaterial, MaterialExtension, MaterialExtensionKey, MaterialExtensionPipeline,
    MaterialPlugin,
};
use bevy::prelude::*;

use crate::world::anchor::CarryApp;
use bevy::render::render_resource::{
    AsBindGroup, RenderPipelineDescriptor, SpecializedMeshPipelineError,
};
use bevy::shader::ShaderRef;

use crate::actors::camera::Eye;
use crate::world::terrain::SEA;
use crate::world::terrain::shore;
use crate::world::weathering::falling::Falling;

/// Half the waved grid's side, and metres between its vertices.
// Wide enough that the beach's run-up, which only this grid can carry over
// the sand, reaches well past where it is seen; at 80 it ended in view.
const NEAR: f32 = 128.0;
const SPACING: f32 = 0.5;
/// Beyond the waved grid the sea is rings about the camera, each this much
/// wider than the last, which the vertex stage wraps over the planet. Coarser,
/// the horizon seen from high up was a row of straight pieces.
const WIDER: f32 = 1.12;
const SPOKES: u32 = 256;

pub struct OceanPlugin;

impl Plugin for OceanPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins((
            MaterialPlugin::<Water>::default(),
            ripples::RipplesPlugin,
            buoyancy::BuoyancyPlugin,
            spray::SprayPlugin,
        ))
        .add_systems(Startup, (compile, spawn, picture))
        .add_systems(
            Update,
            (
                wake,
                downwash,
                out_of_sight,
                coast
                    .after(shore::Followed)
                    .run_if(resource_changed::<shore::Laid>),
                pitted.run_if(resource_changed::<Falling>),
            ),
        )
        .carry_patterns::<Sea>()
        .add_systems(
            PostUpdate,
            (follow.before(TransformSystems::Propagate), far_first),
        );
    }
}

pub mod buoyancy;
pub mod foam;
pub mod ripples;
pub mod spray;
pub mod waves;

pub type Water = ExtendedMaterial<StandardMaterial, Sea>;

#[derive(Asset, AsBindGroup, Reflect, Clone)]
pub struct Sea {
    /// The water's colour where it is deep, and over shallows.
    #[uniform(100)]
    deep: Vec4,
    #[uniform(101)]
    shallow: Vec4,
    /// The coast about the eye (`shore::Laid`): where each window of it lies
    /// and what it holds.
    #[uniform(102)]
    near: Vec4,
    #[texture(103)]
    #[sampler(104)]
    near_seabed: Handle<Image>,
    #[uniform(114)]
    far: Vec4,
    #[texture(115)]
    far_seabed: Handle<Image>,
    /// `waves::SHAPE`, and the shore swell's amplitude, the depth it feels
    /// the bottom at, the breaking limit and the open swell's heading.
    #[uniform(105)]
    waves: [Vec4; waves::COUNT],
    #[uniform(106)]
    shore_swell: Vec4,
    /// The ripple square's heights, and where it lies: its west and north
    /// edge, metres a cell, cells a side.
    #[texture(107, sample_type = "float", filterable = false)]
    ripples: Handle<Image>,
    #[uniform(108)]
    ripples_at: Vec4,
    /// How far the open waves' sideways pull sharpens them (`waves::chop`).
    #[uniform(109)]
    sea: Vec4,
    /// What foam is drawn from (`foam::image`).
    #[texture(110)]
    #[sampler(111)]
    foam: Handle<Image>,
    /// Where the world's origin lies from the coast's, `waves::steepness`
    /// and `waves::slope_variance`.
    #[uniform(113)]
    home: Vec4,
    /// Each wave's heading, wavenumber and turning rate (`waves::rates`).
    #[uniform(112)]
    rates: [Vec4; waves::COUNT],
    /// x: how hard rain strikes the sea about the eye, 0 to 1.
    #[uniform(116)]
    rain: Vec4,
}

impl MaterialExtension for Sea {
    fn vertex_shader() -> ShaderRef {
        SHADER.into()
    }

    fn fragment_shader() -> ShaderRef {
        SHADER.into()
    }

    /// `FURTHEST` is for the sort alone, not the depth test.
    fn specialize(
        _: &MaterialExtensionPipeline,
        descriptor: &mut RenderPipelineDescriptor,
        _: &MeshVertexBufferLayoutRef,
        _: MaterialExtensionKey<Self>,
    ) -> Result<(), SpecializedMeshPipelineError> {
        if let Some(depth) = descriptor.depth_stencil.as_mut() {
            depth.bias.constant = 0;
        }
        Ok(())
    }
}

/// The sea is drawn before every other see-through thing: sorted by its
/// middle, under the eye, it covers the clouds when the eye looks level or up.
const FURTHEST: f32 = -1.0e9;

const SHADER: Handle<Shader> = uuid_handle!("2f8a6c41-93d7-4e0b-b5a2-7c19e4d03f68");

fn compile(mut shaders: ResMut<Assets<Shader>>) {
    let _ = shaders.insert(
        &SHADER,
        Shader::from_wesl(
            include_str!("ocean.wesl"),
            "rentearth/ocean/ocean.wesl".to_owned(),
        ),
    );
}

fn picture(mut images: ResMut<Assets<Image>>) {
    let _ = images.insert(&foam::FOAM, foam::image());
}

/// On the sea's meshes, which follow the camera.
#[derive(Component)]
struct Surface;

fn spawn(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut waters: ResMut<Assets<Water>>,
) {
    let (table, shore_swell) = waves::uniforms();
    let water = waters.add(Water {
        base: StandardMaterial {
            base_color: Color::WHITE,
            perceptual_roughness: 0.05,
            reflectance: 0.5,
            alpha_mode: AlphaMode::Blend,
            depth_bias: FURTHEST,
            ..default()
        },
        extension: Sea {
            deep: Vec4::new(0.003, 0.03, 0.058, 1.0),
            shallow: Vec4::new(0.07, 0.24, 0.21, 1.0),
            near: Vec4::ZERO,
            near_seabed: Handle::default(),
            far: Vec4::ZERO,
            far_seabed: Handle::default(),
            waves: table,
            shore_swell,
            ripples: ripples::TEXTURE,
            ripples_at: Vec4::new(0.0, 0.0, ripples::CELL, ripples::SIDE as f32),
            sea: Vec4::new(waves::chop(), crate::world::planet::RADIUS as f32, 0.0, 0.0),
            foam: foam::FOAM,
            rates: waves::rates(),
            home: Vec4::new(0.0, 0.0, waves::steepness(), waves::slope_variance()),
            rain: Vec4::ZERO,
        },
    });
    let ways = FAR_FIRST.map(|way| meshes.add(grid(way)));
    commands.spawn((
        Surface,
        Mesh3d(ways[0].clone()),
        Waved { ways },
        MeshMaterial3d(water.clone()),
        Transform::from_xyz(0.0, SEA, 0.0),
        // Water casts no shadow; what lies on it shades it.
        NotShadowCaster,
    ));
    commands.spawn((
        Surface,
        Mesh3d(meshes.add(far())),
        MeshMaterial3d(water),
        Transform::from_xyz(0.0, SEA, 0.0),
        NotShadowCaster,
    ));
}

/// The ways the eye may be looking, by which the waved grid's faces are
/// ordered: toward +x, -x, +z and -z.
const FAR_FIRST: [IVec2; 4] = [IVec2::X, IVec2::NEG_X, IVec2::Y, IVec2::NEG_Y];

/// The waved grid, with its faces in each of the four orders.
#[derive(Component)]
struct Waved {
    ways: [Handle<Mesh>; 4],
}

/// The waved grid is drawn far side first, as the eye looks.
///
/// Water is seen through, so it is drawn without marking how near it is, and
/// its faces go down in the order the mesh lists them, each over the last. A
/// bore tall enough to hide the water behind it was painted over by that
/// water wherever the mesh happened to list it later: a band of green sea
/// lay across the bore's white face, and at the bore's end the faces showed
/// through one by one, a row of teeth. Listed from the far side to the near,
/// whichever way that is, the near wave is always drawn last.
fn far_first(eye: Query<&GlobalTransform, With<Eye>>, mut grids: Query<(&mut Mesh3d, &Waved)>) {
    let Ok(eye) = eye.single() else {
        return;
    };
    let looks = eye.forward().xz();
    let way = match looks.x.abs() > looks.y.abs() {
        true if looks.x > 0.0 => 0,
        true => 1,
        false if looks.y > 0.0 => 2,
        false => 3,
    };
    for (mut mesh, waved) in &mut grids {
        if mesh.0 != waved.ways[way] {
            mesh.0 = waved.ways[way].clone();
        }
    }
}

fn follow(
    eye: Query<&GlobalTransform, With<Eye>>,
    mut surfaces: Query<&mut Transform, With<Surface>>,
) {
    let Ok(eye) = eye.single() else {
        return;
    };
    let at = (eye.translation().xz() / SPACING).round() * SPACING;
    for mut transform in &mut surfaces {
        transform.set_if_neq(Transform::from_xyz(at.x, SEA, at.y));
    }
}

/// The sea told where the coast about the eye now lies.
fn coast(laid: Res<shore::Laid>, mut waters: ResMut<Assets<Water>>) {
    for (_, water) in waters.iter_mut() {
        let sea = &mut water.extension;
        (sea.near_seabed, sea.near) = laid.near.clone();
        (sea.far_seabed, sea.far) = laid.far.clone();
        sea.home = laid
            .origin
            .extend(waves::steepness())
            .extend(waves::slope_variance());
    }
}

/// Rain changes smaller than this wait, so the material is not rewritten
/// every frame as the rain eases in.
const PITS_STEP: f32 = 0.02;

/// The sea pitted as hard as rain falls about the eye.
fn pitted(falling: Res<Falling>, mut told: Local<f32>, mut waters: ResMut<Assets<Water>>) {
    let rain = falling.rain.clamp(0.0, 1.0);
    if (rain - *told).abs() < PITS_STEP && (rain > 0.0 || *told == 0.0) {
        return;
    }
    *told = rain;
    for (_, water) in waters.iter_mut() {
        water.extension.rain.x = rain;
    }
}

/// The sea's patterns read from the world's origin.
impl crate::world::anchor::Patterned for Sea {
    fn anchored(&mut self, globe: &crate::world::planet::Globe) {
        let tiled = globe.tiled_origin();
        (self.sea.z, self.sea.w) = (tiled.x, tiled.y);
        for (wave, phase) in self
            .waves
            .iter_mut()
            .zip(waves::phases(globe.pattern_origin()))
        {
            wave.w = phase;
        }
    }
}

/// Metres over the water within which a ship's jets reach it, and how much of
/// it they move at full burn: a dish pressed down under the belly, a ring of
/// white round it, spray off its rim.
const DOWNWASH: f32 = 30.0;
const PRESSED: f32 = 0.9;
const CHURNED: f32 = 2.5;
const THROWN: f32 = 260.0;

/// A ship flown low over the sea blows it about: what holds it up presses a
/// dish into the water under it, and the mains cut a white streak behind.
fn downwash(
    time: Res<Time>,
    ships: Query<(
        &GlobalTransform,
        &crate::craft::ship::Ship,
        &crate::craft::jets::Thrust,
    )>,
    mut ripples: ResMut<ripples::Ripples>,
) {
    let dt = time.delta_secs();
    for (at, ship, thrust) in &ships {
        if !thrust.running {
            continue;
        }
        let under = at.translation();
        let lift = thrust.hover + thrust.push.y.max(0.0);
        let mains = ((-thrust.push.z).max(0.0) * thrust.boost.max(1.0) + thrust.idle).min(2.0);
        let aft = under - at.forward() * ship.chase * 0.2;
        for (from, burn, wide) in [(under, lift, 1.0), (aft, mains * 0.6, 0.6)] {
            blow(&mut ripples, from, burn, wide, dt);
        }
    }
}

/// The jets at `from` burning at `burn` on whatever sea lies under them.
fn blow(ripples: &mut ripples::Ripples, from: Vec3, burn: f32, wide: f32, dt: f32) {
    let up = from.y - SEA;
    if burn <= 0.0 || up >= DOWNWASH || crate::world::terrain::height(from.x, from.z) > SEA - 0.3 {
        return;
    }
    // Felt as the square of nearness: a hover at head height digs, at the
    // reach it barely ruffles.
    let near = (1.0 - up.max(0.0) / DOWNWASH).powi(2) * burn.min(2.0);
    let radius = (1.5 + up.max(0.0) * 0.3) * wide;
    let on = from.xz();
    ripples.push(on, radius, PRESSED * near * dt);
    ripples.froth(on, radius * 1.4, CHURNED * near * dt);
    let spin = (from.x * 12.9898 + from.z * 78.233 + ripples.corner().x).sin() * 43_758.547;
    let rim = Vec2::from_angle(spin.fract() * std::f32::consts::TAU) * radius * 1.2;
    ripples.splash(
        Vec3::new(on.x + rim.x, SEA + 0.15, on.y + rim.y),
        THROWN * near * dt,
    );
}

/// Whoever is in the water pushes it: a wake that grows with their speed,
/// and a little stirring standing still.
fn wake(
    time: Res<Time>,
    sea_time: Res<Time<Virtual>>,
    shore: Option<Res<shore::Shore>>,
    figures: Query<(&GlobalTransform, &crate::actors::figure::Figure)>,
    mut ripples: ResMut<ripples::Ripples>,
) {
    let dt = time.delta_secs();
    for (at, figure) in &figures {
        let feet = at.translation();
        // Where they stand, which over the water may be a deck far above it:
        // by the seabed alone, a walk through the city threw spray.
        let ground = crate::world::terrain::height(feet.x, feet.z).max(feet.y);
        let wet = (SEA - ground).clamp(0.0, 1.0);
        if wet <= 0.0 {
            continue;
        }
        // A wader's legs part the water, they do not dig a trench in it:
        // pushed half a metre a second for each metre a second run, a
        // runner's wake stood up in walls that mirrored the sky.
        let stir = (0.02 + 0.13 * figure.speed.min(4.0)) * wet * dt;
        ripples.push(feet.xz(), 0.35, stir);
        // And the water is churned white round the legs by a run through it
        // or a bore breaking against them.
        let surf = shore.as_deref().map_or(0.0, |s| {
            waves::surf(s, feet.xz(), sea_time.elapsed_secs_wrapped()).1
        });
        // A bore lays it wide round the legs; a walk, a wade or a swim leaves
        // a narrow trail of it behind, thin enough to break into flecks.
        let wetted = (wet * 6.0).min(1.0);
        ripples.froth(feet.xz(), 0.5, surf * 3.0 * wetted * dt);
        let trail = (figure.speed - 0.3).clamp(0.0, 5.0) * 1.15;
        ripples.froth(feet.xz(), 0.3, trail * wetted * dt);
        // Spray off the legs as a bore strikes them, and kicked up by a run.
        let kicked = (figure.speed - 2.0).clamp(0.0, 3.0) * 12.0 + (surf - 0.7).max(0.0) * 220.0;
        ripples.splash(
            feet + Vec3::Y * (wet.min(0.4) + 0.05),
            kicked * (wet * 6.0).min(1.0) * dt,
        );
    }
}

/// Out of the air the planet is drawn as a ball, and the sea under the eye
/// would lie over it twice; and a planet with no sea has none.
fn out_of_sight(
    space: Option<Res<crate::world::space::Space>>,
    globe: Option<Res<crate::world::planet::Globe>>,
    mut surfaces: Query<&mut Visibility, With<Surface>>,
) {
    let dry = globe.is_some_and(|globe| !globe.land.sea);
    let seen = match dry || space.is_some_and(|space| space.at.is_some()) {
        true => Visibility::Hidden,
        false => Visibility::Inherited,
    };
    for mut surface in &mut surfaces {
        surface.set_if_neq(seen);
    }
}

fn flat(positions: Vec<[f32; 3]>, indices: Vec<u32>) -> Mesh {
    let normals = vec![[0.0, 1.0, 0.0]; positions.len()];
    Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::RENDER_WORLD,
    )
    .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions)
    .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, normals)
    .with_inserted_indices(Indices::U32(indices))
}

/// The waved grid, centred on its origin.
fn grid(looks: IVec2) -> Mesh {
    let side = (2.0 * NEAR / SPACING) as u32 + 1;
    let mut positions = Vec::with_capacity((side * side) as usize);
    for j in 0..side {
        for i in 0..side {
            positions.push([i as f32 * SPACING - NEAR, 0.0, j as f32 * SPACING - NEAR]);
        }
    }
    // Its faces listed from the far side to the near for an eye looking
    // along `looks`, a row at a time.
    let rows = side - 1;
    let from_far = |step: u32| match looks.x + looks.y > 0 {
        true => rows - 1 - step,
        false => step,
    };
    let mut indices = Vec::with_capacity((rows * rows * 6) as usize);
    for outer in 0..rows {
        for inner in 0..rows {
            let (i, j) = match looks.x != 0 {
                true => (from_far(outer), inner),
                false => (inner, from_far(outer)),
            };
            let a = j * side + i;
            let (b, c, d) = (a + 1, a + side + 1, a + side);
            indices.extend([a, d, c, a, c, b]);
        }
    }
    flat(positions, indices)
}

/// The flat ring from the grid's edge out to the horizon: four faces.
/// The sea from the waved grid's edge to a quarter of the way round the
/// planet, laid out flat: a vertex's distance from the middle is how far over
/// the surface it lies.
fn far() -> Mesh {
    let quarter = (crate::world::planet::RADIUS * std::f64::consts::FRAC_PI_2) as f32;
    let mut reaches = vec![NEAR * 2.0];
    while *reaches.last().unwrap() < quarter {
        reaches.push((reaches.last().unwrap() * WIDER).min(quarter));
    }
    let mut positions = Vec::with_capacity((reaches.len() + 1) * SPOKES as usize);
    let spoke = |n: u32| {
        let (z, x) = (n as f32 / SPOKES as f32 * std::f32::consts::TAU).sin_cos();
        Vec2::new(x, z)
    };
    // The innermost is the grid's own square edge.
    positions.extend((0..SPOKES).map(|n| {
        let way = spoke(n);
        let out = way * NEAR / way.x.abs().max(way.y.abs());
        [out.x, 0.0, out.y]
    }));
    for reach in &reaches {
        positions.extend((0..SPOKES).map(|n| {
            let out = spoke(n) * reach;
            [out.x, 0.0, out.y]
        }));
    }
    let mut indices = Vec::with_capacity(reaches.len() * SPOKES as usize * 6);
    for ring in 0..reaches.len() as u32 {
        for n in 0..SPOKES {
            let (a, b) = (ring * SPOKES + n, ring * SPOKES + (n + 1) % SPOKES);
            let (c, d) = (a + SPOKES, b + SPOKES);
            indices.extend([a, b, c, b, d, c]);
        }
    }
    flat(positions, indices)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn jets_low_over_the_sea_blow_it_about_and_not_from_high_or_over_land() {
        let blown = |on: Vec2, up: f32| {
            let mut ripples = ripples::Ripples::default();
            ripples.follow(on, None);
            blow(&mut ripples, Vec3::new(on.x, SEA + up, on.y), 1.0, 1.0, 0.1);
            (ripples.height(on), ripples.splashed().len())
        };
        let open_sea = Vec2::new(900.0, 0.0);
        let (pressed, thrown) = blown(open_sea, 4.0);
        assert!(pressed < 0.0 && thrown == 1, "{pressed} {thrown}");
        assert_eq!(blown(open_sea, DOWNWASH + 5.0), (0.0, 0));
        assert_eq!(blown(Vec2::ZERO, 4.0), (0.0, 0));
        assert!(blown(open_sea, 2.0).0 < blown(open_sea, 20.0).0);
    }

    #[test]
    fn faces_look_up() {
        for mesh in [grid(IVec2::X), grid(IVec2::NEG_Y), far()] {
            let p = mesh
                .attribute(Mesh::ATTRIBUTE_POSITION)
                .unwrap()
                .as_float3()
                .unwrap();
            let Some(Indices::U32(i)) = mesh.indices() else {
                panic!("u32 indices");
            };
            for tri in i.chunks(3) {
                let [a, b, c] = [0, 1, 2].map(|k| Vec3::from(p[tri[k] as usize]));
                assert!((b - a).cross(c - a).y > 0.0, "a face looks down");
            }
        }
    }
}
