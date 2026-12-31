//! What the air does round the flown starship, and the streaks its drive
//! draws past: each one mesh moved by its shader alone (`air.wesl`,
//! `entry.wesl`), from one buffer of what the ship is doing ([`Feel`]), and
//! hidden while there is nothing of it to see.

use bevy::asset::{RenderAssetUsages, uuid_handle};
use bevy::camera::visibility::NoFrustumCulling;
use bevy::image::{ImageAddressMode, ImageFilterMode, ImageSampler, ImageSamplerDescriptor};
use bevy::light::{NotShadowCaster, NotShadowReceiver};
use bevy::mesh::{Indices, MeshVertexBufferLayoutRef, PrimitiveTopology};
use bevy::pbr::{Material, MaterialPipeline, MaterialPipelineKey, MaterialPlugin};
use bevy::prelude::*;
use bevy::render::render_resource::{
    AsBindGroup, Extent3d, RenderPipelineDescriptor, SpecializedMeshPipelineError,
    TextureDimension, TextureFormat,
};
use bevy::render::storage::ShaderBuffer;
use bevy::shader::ShaderRef;

use crate::craft::feel::{Feel, Underfoot};
use crate::craft::launch::Rig;
use crate::craft::starship::Shape;

const SHADER: Handle<Shader> = uuid_handle!("c1a7f0d4-62be-4d85-9b3f-70e8d52c14a6");
const ENTRY: Handle<Shader> = uuid_handle!("5d0c8e3f-7a21-4b96-8e4d-1f3a9c62b7e8");
const NOISE: Handle<Image> = uuid_handle!("8f35b9e2-d417-4c60-a2f8-3b96e1c7054d");
const STATE: Handle<ShaderBuffer> = uuid_handle!("e64b20c9-1f83-47da-b5e7-92a0d8f6c31b");
/// Texels a side of the noise, a random value each: read between, it is
/// smooth.
const SIDE: u32 = 32;
/// Metres over its soles the hull's middle is, and of its half-height.
const MIDDLE: f32 = 6.0;
const HALF_HIGH: f32 = 5.5;
/// How many quads each throws.
const STREAKS: u32 = 220;
const EMBERS: u32 = 90;
const PUFFS: u32 = 130;
/// Strips of vapour, and lengths along each.
const STRIPS: u32 = 4;
const LENGTHS: u32 = 40;
/// Less of it than this is not drawn.
const LEAST: f32 = 4e-3;

pub struct AirPlugin;

impl Plugin for AirPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins(MaterialPlugin::<AirMaterial>::default())
            .add_systems(Startup, compile)
            .add_systems(
                Update,
                (fit, tell, show)
                    .chain()
                    .after(crate::craft::jets::burn)
                    .in_set(crate::base::Phase::React),
            );
    }
}

#[derive(Component, Clone, Copy, PartialEq, Eq, Hash, Debug)]
enum Look {
    Vapour,
    Cone,
    Streaks,
    Embers,
    Dust,
    Plasma,
}

impl Look {
    const ALL: [Look; 6] = [
        Look::Vapour,
        Look::Cone,
        Look::Streaks,
        Look::Embers,
        Look::Dust,
        Look::Plasma,
    ];

    /// How much of it there is to see.
    fn seen(self, feel: &Feel) -> f32 {
        match self {
            Look::Vapour => feel.vapour.max(feel.frozen),
            Look::Cone => feel.cone,
            Look::Streaks => feel.drive,
            Look::Embers | Look::Plasma => feel.heat,
            Look::Dust => feel.blown,
        }
    }

    fn mesh(self) -> Mesh {
        match self {
            Look::Vapour => strips(STRIPS, LENGTHS),
            Look::Cone => sheet(48, 10),
            Look::Streaks => quads(STREAKS),
            Look::Embers => quads(EMBERS),
            Look::Dust => quads(PUFFS),
            Look::Plasma => quads(1),
        }
    }
}

/// Which of them, in `kind.x`, and where on the hull its vapour starts.
#[derive(Asset, AsBindGroup, TypePath, Clone)]
#[bind_group_data(Look)]
struct AirMaterial {
    #[uniform(0)]
    kind: Vec4,
    #[uniform(1)]
    tips: [Vec4; STRIPS as usize],
    #[storage(2, read_only)]
    state: Handle<ShaderBuffer>,
    #[texture(3, dimension = "3d")]
    #[sampler(4)]
    noise: Handle<Image>,
    look: Look,
}

impl From<&AirMaterial> for Look {
    fn from(material: &AirMaterial) -> Self {
        material.look
    }
}

impl Material for AirMaterial {
    fn vertex_shader() -> ShaderRef {
        SHADER.into()
    }

    fn fragment_shader() -> ShaderRef {
        SHADER.into()
    }

    fn alpha_mode(&self) -> AlphaMode {
        match self.look {
            Look::Streaks | Look::Embers | Look::Plasma => AlphaMode::Add,
            _ => AlphaMode::Premultiplied,
        }
    }

    fn specialize(
        _: &MaterialPipeline,
        descriptor: &mut RenderPipelineDescriptor,
        _: &MeshVertexBufferLayoutRef,
        key: MaterialPipelineKey<Self>,
    ) -> Result<(), SpecializedMeshPipelineError> {
        descriptor.primitive.cull_mode = None;
        if key.bind_group_data == Look::Plasma {
            descriptor.vertex.shader = ENTRY;
            if let Some(fragment) = descriptor.fragment.as_mut() {
                fragment.shader = ENTRY;
            }
        }
        Ok(())
    }
}

fn compile(
    mut shaders: ResMut<Assets<Shader>>,
    mut images: ResMut<Assets<Image>>,
    mut buffers: ResMut<Assets<ShaderBuffer>>,
) {
    for (handle, source, path) in [
        (&SHADER, include_str!("air.wesl"), "air"),
        (&ENTRY, include_str!("entry.wesl"), "entry"),
    ] {
        let _ = shaders.insert(
            handle,
            Shader::from_wesl(source, format!("rentearth/{path}.wesl")),
        );
    }
    let _ = images.insert(&NOISE, noise());
    crate::base::held::put_all(&mut buffers, &STATE, &[Vec4::ZERO; 6]);
}

fn hash(n: u32) -> u32 {
    let n = (n ^ (n >> 16)).wrapping_mul(0x45d9_f3b5);
    let n = (n ^ (n >> 15)).wrapping_mul(0x2c1b_3c6d);
    n ^ (n >> 13)
}

/// A share of one, the same each time for the same `n`.
fn dice(n: u32) -> f32 {
    (hash(n.wrapping_add(0x9e37_79b9)) & 0xffff) as f32 / 65_535.0
}

fn noise() -> Image {
    let data = (0..SIDE.pow(3)).map(|n| (hash(n + 1) >> 8) as u8).collect();
    let mut image = Image::new(
        Extent3d {
            width: SIDE,
            height: SIDE,
            depth_or_array_layers: SIDE,
        },
        TextureDimension::D3,
        data,
        TextureFormat::R8Unorm,
        RenderAssetUsages::RENDER_WORLD,
    );
    image.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor {
        mag_filter: ImageFilterMode::Linear,
        min_filter: ImageFilterMode::Linear,
        address_mode_u: ImageAddressMode::Repeat,
        address_mode_v: ImageAddressMode::Repeat,
        address_mode_w: ImageAddressMode::Repeat,
        ..default()
    });
    image
}

fn mesh(positions: Vec<[f32; 3]>, uv: Vec<[f32; 2]>, indices: Vec<u32>) -> Mesh {
    Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::RENDER_WORLD,
    )
    .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions)
    .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, uv)
    .with_inserted_indices(Indices::U32(indices))
}

/// `n` quads: each its own three numbers for a place, its corners in its uv.
fn quads(n: u32) -> Mesh {
    let (mut positions, mut uv, mut indices) = (Vec::new(), Vec::new(), Vec::new());
    for k in 0..n {
        let own = [dice(k * 3), dice(k * 3 + 1), dice(k * 3 + 2)];
        let first = k * 4;
        for corner in [[-1.0, -1.0], [1.0, -1.0], [1.0, 1.0], [-1.0, 1.0]] {
            positions.push(own);
            uv.push(corner);
        }
        indices.extend([0, 1, 2, 0, 2, 3].map(|i| first + i));
    }
    mesh(positions, uv, indices)
}

/// `n` strips of `lengths`: which, and how far along, in its place.
fn strips(n: u32, lengths: u32) -> Mesh {
    let (mut positions, mut uv, mut indices) = (Vec::new(), Vec::new(), Vec::new());
    for strip in 0..n {
        let first = positions.len() as u32;
        for k in 0..=lengths {
            let along = k as f32 / lengths as f32;
            for side in [-1.0, 1.0] {
                positions.push([strip as f32, along * along, 0.0]);
                uv.push([side, along * along]);
            }
        }
        for k in 0..lengths {
            let a = first + k * 2;
            indices.extend([a, a + 1, a + 2, a + 1, a + 3, a + 2]);
        }
    }
    mesh(positions, uv, indices)
}

/// A sheet `round` by `along`, each in its uv.
fn sheet(round: u32, along: u32) -> Mesh {
    let (mut positions, mut uv, mut indices) = (Vec::new(), Vec::new(), Vec::new());
    for k in 0..=along {
        for s in 0..=round {
            let at = [s as f32 / round as f32, k as f32 / along as f32];
            positions.push([at[0], at[1], 0.0]);
            uv.push(at);
        }
    }
    for k in 0..along {
        for s in 0..round {
            let a = k * (round + 1) + s;
            let b = a + round + 1;
            indices.extend([a, b, a + 1, a + 1, b, b + 1]);
        }
    }
    mesh(positions, uv, indices)
}

/// The hull's middle, in the frame it is laid out in.
pub fn middle(shape: &Shape) -> Vec3 {
    Vec3::new(shape.middle.x, shape.sole + MIDDLE, shape.middle.y)
}

/// One of each under the hull, once it is rigged.
fn fit(
    mut commands: Commands,
    rig: Option<Res<Rig>>,
    fitted: Query<&ChildOf, With<Look>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<AirMaterial>>,
) {
    let (Some(rig), Some(shape)) = (rig, crate::craft::starship::laid_out()) else {
        return;
    };
    if fitted.iter().any(|of| of.parent() == rig.hull) {
        return;
    }
    let (x, z) = (shape.half.x, shape.half.y);
    let tips = [
        Vec4::new(-x * 0.96, 0.5, -z * 0.55, 0.0),
        Vec4::new(x * 0.96, 0.5, -z * 0.55, 0.0),
        Vec4::new(-11.5, 0.5, -z * 0.95, 1.0),
        Vec4::new(11.5, 0.5, -z * 0.95, 1.0),
    ];
    for look in Look::ALL {
        commands.spawn((
            Name::new(format!("air: {look:?}")),
            look,
            Mesh3d(meshes.add(look.mesh())),
            MeshMaterial3d(materials.add(AirMaterial {
                kind: Vec4::new(look as u32 as f32, x, HALF_HIGH, z),
                tips,
                state: STATE,
                noise: NOISE,
                look,
            })),
            Transform::from_translation(middle(shape)),
            Visibility::Hidden,
            NoFrustumCulling,
            NotShadowCaster,
            NotShadowReceiver,
            ChildOf(rig.hull),
        ));
    }
}

/// The buffer they are all drawn from: the way it goes and its heat; how its
/// way turns and its speed; vapour, cone, frozen exhaust and drive; how hard
/// the ground is blown, what it is, the day's light, the air; and where that
/// is, with the ship's heading; its power, and the sun's light.
fn tell(
    feel: Res<Feel>,
    day: Option<Res<crate::world::sky::Day>>,
    mut buffers: ResMut<Assets<ShaderBuffer>>,
) {
    if Look::ALL.iter().all(|look| look.seen(&feel) < LEAST) {
        return;
    }
    let underfoot = match feel.underfoot {
        Underfoot::Dirt => 0.0,
        Underfoot::Deck => 1.0,
        Underfoot::Sea => 2.0,
    };
    let light = day.as_ref().map_or(1.0, |day| day.light());
    let sun = day.map_or(Vec3::ZERO, |day| crate::world::clouds::lamp(&day).1);
    let values = [
        feel.way.extend(feel.heat),
        feel.turning.extend(feel.speed),
        Vec4::new(feel.vapour, feel.cone, feel.frozen, feel.drive),
        Vec4::new(feel.blown, underfoot, light, feel.air),
        feel.ground.extend(feel.heading),
        Vec4::new(feel.power, sun.x, sun.y, sun.z),
    ];
    crate::base::held::put_all(&mut buffers, &STATE, &values);
}

fn show(feel: Res<Feel>, mut looks: Query<(&Look, &mut Visibility)>) {
    for (look, mut seen) in &mut looks {
        seen.set_if_neq(match look.seen(&feel) >= LEAST {
            true => Visibility::Inherited,
            false => Visibility::Hidden,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn at_rest_there_is_nothing_in_the_air() {
        let feel = Feel::default();
        assert!(Look::ALL.iter().all(|look| look.seen(&feel) < LEAST));
    }
}
