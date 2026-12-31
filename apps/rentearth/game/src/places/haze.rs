//! What hangs in Cirrus's air: steam off the grates in its decks, and by
//! night searchlights from its roofs.

use bevy::asset::{RenderAssetUsages, uuid_handle};
use bevy::light::{NotShadowCaster, NotShadowReceiver};
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::pbr::{Material, MaterialPipeline, MaterialPipelineKey, MaterialPlugin};
use bevy::prelude::*;
use bevy::render::render_resource::{
    AsBindGroup, RenderPipelineDescriptor, SpecializedMeshPipelineError,
};
use bevy::render::storage::ShaderBuffer;
use bevy::shader::ShaderRef;

use super::night::{NIGHT, Night};
use super::scene::{CityRoot, data};

pub struct HazePlugin;

impl Plugin for HazePlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins((
            MaterialPlugin::<SteamMaterial>::default(),
            MaterialPlugin::<BeamMaterial>::default(),
        ))
        .add_systems(Startup, compile)
        .add_systems(PostStartup, spawn)
        .add_systems(Update, shine.run_if(resource_changed::<Night>));
    }
}

#[derive(Asset, AsBindGroup, Reflect, Clone)]
struct SteamMaterial {
    #[storage(0, read_only)]
    night: Handle<ShaderBuffer>,
}

#[derive(Asset, AsBindGroup, Reflect, Clone)]
struct BeamMaterial {
    #[storage(0, read_only)]
    night: Handle<ShaderBuffer>,
}

const STEAM: Handle<Shader> = uuid_handle!("e2740b9d-5c16-4831-8fd3-7a91c0e4b625");
const BEAM: Handle<Shader> = uuid_handle!("0b96d3f8-a42e-4e57-b16c-c85d17f2e940");

impl Material for SteamMaterial {
    fn vertex_shader() -> ShaderRef {
        STEAM.into()
    }

    fn fragment_shader() -> ShaderRef {
        STEAM.into()
    }

    fn alpha_mode(&self) -> AlphaMode {
        AlphaMode::Premultiplied
    }
}

impl Material for BeamMaterial {
    fn vertex_shader() -> ShaderRef {
        BEAM.into()
    }

    fn fragment_shader() -> ShaderRef {
        BEAM.into()
    }

    fn alpha_mode(&self) -> AlphaMode {
        AlphaMode::Add
    }

    fn specialize(
        _: &MaterialPipeline,
        descriptor: &mut RenderPipelineDescriptor,
        _: &bevy::mesh::MeshVertexBufferLayoutRef,
        _: MaterialPipelineKey<Self>,
    ) -> Result<(), SpecializedMeshPipelineError> {
        descriptor.primitive.cull_mode = None;
        Ok(())
    }
}

fn compile(mut shaders: ResMut<Assets<Shader>>) {
    for (handle, source, path) in [
        (
            &STEAM,
            include_str!("steam.wesl"),
            "rentearth/places/steam.wesl",
        ),
        (
            &BEAM,
            include_str!("beam.wesl"),
            "rentearth/places/beam.wesl",
        ),
    ] {
        let _ = shaders.insert(handle, Shader::from_wesl(source, path.to_owned()));
    }
}

/// The piece steam comes up through, one in so many of them, and puffs to a
/// plume.
const GRATE: &str = "floor__sm_floor_decoration_01";
const STEAMS: usize = 3;
const PUFFS: u32 = 9;

/// Where the searchlights stand, in the city's frame, and how far round one
/// is and how far it reaches.
const LIGHTS: [Vec3; 5] = [
    Vec3::new(296.0, 93.0, -204.0),
    Vec3::new(545.0, 89.0, -400.0),
    Vec3::new(282.0, 93.0, -325.0),
    Vec3::new(8.0, 237.0, -430.0),
    Vec3::new(760.0, 866.0, -105.0),
];
const ROUND: u32 = 24;
const REACH: f32 = 620.0;

/// On the searchlights, lit by night.
#[derive(Component)]
struct Beams;

fn spawn(
    mut commands: Commands,
    root: Query<Entity, With<CityRoot>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut steams: ResMut<Assets<SteamMaterial>>,
    mut beams: ResMut<Assets<BeamMaterial>>,
) {
    let (Some(data), Ok(root)) = (data(), root.single()) else {
        return;
    };
    let vents: Vec<Vec3> = data
        .placements
        .iter()
        .filter(|p| p.piece == GRATE && p.at.translation.y > -5.0)
        .step_by(STEAMS)
        .map(|p| p.at.translation)
        .collect();
    info!(
        "haze: {} plumes, {} searchlights",
        vents.len(),
        LIGHTS.len()
    );
    commands.spawn((
        Name::new("steam"),
        Mesh3d(meshes.add(plumes(&vents))),
        MeshMaterial3d(steams.add(SteamMaterial { night: NIGHT })),
        NotShadowCaster,
        NotShadowReceiver,
        ChildOf(root),
    ));
    commands.spawn((
        Name::new("searchlights"),
        Beams,
        Mesh3d(meshes.add(cones())),
        MeshMaterial3d(beams.add(BeamMaterial { night: NIGHT })),
        // Swept in the shader, out of the bounds its mesh has.
        bevy::camera::visibility::NoFrustumCulling,
        Visibility::Hidden,
        NotShadowCaster,
        NotShadowReceiver,
        ChildOf(root),
    ));
}

fn shine(night: Res<Night>, mut beams: Query<&mut Visibility, With<Beams>>) {
    for mut seen in &mut beams {
        seen.set_if_neq(match night.0 > 0.3 {
            true => Visibility::Inherited,
            false => Visibility::Hidden,
        });
    }
}

/// `steam.wesl`'s mesh: a quad a puff, its corners all at the vent; uv its
/// corner, uv_b how far on it is and its seed.
fn plumes(vents: &[Vec3]) -> Mesh {
    let (mut places, mut corners, mut ages) = (Vec::new(), Vec::new(), Vec::new());
    let mut order = Vec::new();
    for (n, vent) in vents.iter().enumerate() {
        for puff in 0..PUFFS {
            let first = places.len() as u32;
            for corner in [[-1.0, -1.0], [1.0, -1.0], [1.0, 1.0], [-1.0, 1.0f32]] {
                places.push(vent.to_array());
                corners.push(corner);
                ages.push([
                    puff as f32 / PUFFS as f32,
                    (n as f32 * 0.381 + puff as f32 * 0.137).fract(),
                ]);
            }
            order.extend([0, 1, 2, 0, 2, 3].map(|k| first + k));
        }
    }
    Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::default(),
    )
    .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, places)
    .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, corners)
    .with_inserted_attribute(Mesh::ATTRIBUTE_UV_1, ages)
    .with_inserted_indices(Indices::U32(order))
}

/// `beam.wesl`'s mesh: each light's cone, its foot its place, uv round it
/// and along it, uv_b.x which light it is.
fn cones() -> Mesh {
    let (mut places, mut uvs, mut which) = (Vec::new(), Vec::new(), Vec::new());
    let mut order = Vec::new();
    for (n, at) in LIGHTS.iter().enumerate() {
        let first = places.len() as u32;
        for k in 0..=ROUND {
            for along in [0.0, 1.0f32] {
                places.push(at.to_array());
                uvs.push([k as f32 / ROUND as f32, along]);
                which.push([n as f32, REACH]);
            }
        }
        for k in 0..ROUND {
            let a = first + k * 2;
            order.extend([a, a + 2, a + 1, a + 1, a + 2, a + 3]);
        }
    }
    Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::default(),
    )
    .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, places)
    .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, uvs)
    .with_inserted_attribute(Mesh::ATTRIBUTE_UV_1, which)
    .with_inserted_indices(Indices::U32(order))
}
