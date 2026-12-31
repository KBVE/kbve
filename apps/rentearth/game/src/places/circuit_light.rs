//! A root's baked light by circuit: one ambient-cube volume per circuit, made
//! by `bin/ship_light`, packed into one texture and added over the lit picture,
//! each as bright as its circuit is now. `RENTEARTH_CIRCUIT_LIGHT=0` leaves
//! it out, to see what it costs.

use std::path::{Path, PathBuf};

use bevy::asset::{RenderAssetUsages, uuid_handle};
use bevy::core_pipeline::FullscreenShader;
use bevy::core_pipeline::core_3d::main_opaque_pass_3d;
use bevy::core_pipeline::prepass::ViewPrepassTextures;
use bevy::core_pipeline::schedule::{Core3d, Core3dSystems};
use bevy::image::ImageSampler;
use bevy::pbr::deferred::deferred_lighting;
use bevy::prelude::*;
use bevy::render::extract_component::{
    ComponentUniforms, DynamicUniformIndex, ExtractComponent, ExtractComponentPlugin,
    UniformComponentPlugin,
};
use bevy::render::extract_resource::{ExtractResource, ExtractResourcePlugin};
use bevy::render::render_asset::RenderAssets;
use bevy::render::render_resource::binding_types::{
    sampler, texture_2d, texture_3d, texture_depth_2d, uniform_buffer,
};
use bevy::render::render_resource::*;
use bevy::render::renderer::{RenderContext, ViewQuery};
use bevy::render::texture::GpuImage;
use bevy::render::view::{ExtractedView, ViewTarget, ViewUniform, ViewUniformOffset, ViewUniforms};
use bevy::render::{Render, RenderApp, RenderStartup, RenderSystems};
use bevy::tasks::{AsyncComputeTaskPool, Task, block_on, poll_once};

use super::baked::{Volume, hashed};
use super::circuit::{Circuits, LIVE};
use crate::actors::camera::Eye;
use crate::world::sky::{Day, Roofed};

pub struct CircuitLightPlugin;

impl Plugin for CircuitLightPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins((
            ExtractComponentPlugin::<Housing>::default(),
            UniformComponentPlugin::<Housing>::default(),
            ExtractResourcePlugin::<Atlas>::default(),
        ))
        .add_systems(Startup, compile)
        .add_systems(Update, (load, arrive, follow).chain());
        let Some(render) = app.get_sub_app_mut(RenderApp) else {
            return;
        };
        render
            .add_systems(RenderStartup, lay_out)
            .add_systems(Render, prepare.in_set(RenderSystems::Prepare))
            .add_systems(
                Core3d,
                draw.after(deferred_lighting)
                    .before(main_opaque_pass_3d)
                    .in_set(Core3dSystems::MainPass)
                    .in_set(super::baked::Glowed),
            );
    }
}

/// Metres a cell is across, and how far past its circuit's box a volume
/// reaches, for what its lamps throw through a door.
pub const CELL: f32 = 0.25;
pub const MARGIN: f32 = 1.0;
/// What a surface throws back of the light on it, and the rays a cell's side
/// gathers that from.
pub const ALBEDO: f32 = 0.35;
pub const BOUNCE_RAYS: usize = 8;
/// The most circuits one root's bake is drawn for.
const MOST: usize = 8;

/// A hash of what a root's bake was made from: its scene's folder, its
/// circuits, its lamps' balance and how it was baked.
pub fn inputs(folder: &Path, circuits: &Circuits, balance: f32) -> Result<[u8; 32], String> {
    let boxes: Vec<String> = circuits
        .boxes()
        .map(|(id, low, high)| format!("{id} {low} {high}"))
        .collect();
    let how = format!(
        "{CELL} {MARGIN} {LIVE} {ALBEDO} {BOUNCE_RAYS} {balance} {}",
        boxes.join(";")
    );
    hashed(folder, &how)
}

/// A circuit's volume file under its root's light folder.
pub fn file(folder: &Path, circuit: &str) -> PathBuf {
    folder.join(format!("{circuit}.light.bin"))
}

/// The root's volumes in one texture: each a block of `size` cells at `depth`
/// slices in, laid out as a volume is.
#[derive(Resource, Clone, ExtractResource)]
#[extract_app(RenderApp)]
struct Atlas(Handle<Image>);

struct Block {
    size: UVec3,
    depth: u32,
    low: Vec3,
    cell: f32,
}

/// The atlas's blocks, in circuit order, and the root it lights.
#[derive(Resource)]
struct Blocks {
    root: Entity,
    blocks: Vec<Block>,
}

#[derive(Component)]
struct Loading(Task<Option<Packed>>);

type Packed = (Image, Vec<Block>);

fn load(mut commands: Commands, roots: Query<(Entity, &Circuits), Added<Circuits>>) {
    if crate::base::dev::get("RENTEARTH_CIRCUIT_LIGHT").is_some_and(|v| v == "0") {
        return;
    }
    for (root, circuits) in &roots {
        let Some((folder, _)) = circuits.baked.clone() else {
            continue;
        };
        let ids: Vec<String> = circuits.boxes().map(|(id, ..)| id.to_string()).collect();
        if ids.is_empty() || ids.len() > MOST {
            continue;
        }
        let task = AsyncComputeTaskPool::get().spawn(async move {
            let volumes: Result<Vec<Volume>, String> = ids
                .iter()
                .map(|id| {
                    let path = file(&folder, id);
                    Volume::read(&path).map_err(|e| format!("{}: {e}", path.display()))
                })
                .collect();
            volumes
                .map(|volumes| packed(&volumes))
                .map_err(|error| warn!("circuit light: {error}"))
                .ok()
        });
        commands.entity(root).insert(Loading(task));
    }
}

/// Volumes stacked in depth, each in a block as wide and high as the widest
/// and highest.
fn packed(volumes: &[Volume]) -> Packed {
    let wide = volumes.iter().map(|v| v.size.x).max().unwrap_or(1);
    let high = volumes.iter().map(|v| v.size.y).max().unwrap_or(1);
    let deep: u32 = volumes.iter().map(|v| v.size.z * 3).sum();
    let mut texels = vec![0u32; (wide * high * 2 * deep) as usize];
    let mut blocks = Vec::new();
    let mut depth = 0;
    for volume in volumes {
        let size = volume.size;
        for z in 0..size.z {
            for y in 0..size.y {
                for x in 0..size.x {
                    let at = UVec3::new(x, y, z);
                    for side in 0..6 {
                        let (axis, positive) = (side as u32 / 2, side % 2 == 1);
                        let row = y + if positive { high } else { 0 };
                        let slice = depth + z + axis * size.z;
                        let to = ((slice * high * 2 + row) * wide + x) as usize;
                        texels[to] = volume.texels[volume.index(at, side)];
                    }
                }
            }
        }
        blocks.push(Block {
            size,
            depth,
            low: volume.bounds().0,
            cell: volume.cell.x,
        });
        depth += size.z * 3;
    }
    let mut image = Image::new(
        Extent3d {
            width: wide,
            height: high * 2,
            depth_or_array_layers: deep,
        },
        TextureDimension::D3,
        texels.iter().flat_map(|t| t.to_le_bytes()).collect(),
        TextureFormat::Rgb9e5Ufloat,
        RenderAssetUsages::RENDER_WORLD,
    );
    image.sampler = ImageSampler::linear();
    (image, blocks)
}

fn arrive(
    mut commands: Commands,
    mut roots: Query<(Entity, &mut Loading, &mut Circuits)>,
    mut images: ResMut<Assets<Image>>,
) {
    for (root, mut loading, mut circuits) in &mut roots {
        let Some(read) = block_on(poll_once(&mut loading.0)) else {
            continue;
        };
        commands.entity(root).remove::<Loading>();
        let Some((image, blocks)) = read else {
            continue;
        };
        info!(
            "circuit light: {} volumes, {} cells",
            blocks.len(),
            blocks.iter().map(|b| b.size.element_product()).sum::<u32>()
        );
        circuits.baked_in = true;
        commands.insert_resource(Atlas(images.add(image)));
        commands.insert_resource(Blocks { root, blocks });
    }
}

/// What `circuit_light.wesl` reads: for each volume, the world to its cells,
/// its block in the atlas, and how bright it is now.
#[derive(Component, Clone, Copy, ExtractComponent, ShaderType, PartialEq)]
#[extract_app(RenderApp)]
struct Housing {
    from_world: [Mat4; MOST],
    block: [Vec4; MOST],
    share: [Vec4; MOST],
    count: UVec4,
}

fn follow(
    mut commands: Commands,
    blocks: Option<Res<Blocks>>,
    day: Option<Res<Day>>,
    roofed: Res<Roofed>,
    roots: Query<&Circuits>,
    mut eyes: Query<(Entity, Option<&mut Housing>), With<Eye>>,
) {
    let wanted = blocks.zip(day).and_then(|(blocks, day)| {
        let circuits = roots.get(blocks.root).ok()?;
        let into = Mat4::from(circuits.frame()?.inverse());
        let scale = circuits.baked.as_ref().map_or(1.0, |(_, scale)| *scale);
        let share = super::city::lamp_share(&day, roofed.0) * scale / std::f32::consts::PI;
        let mut housing = Housing {
            from_world: [Mat4::ZERO; MOST],
            block: [Vec4::ZERO; MOST],
            share: [Vec4::ZERO; MOST],
            count: UVec4::new(blocks.blocks.len() as u32, 0, 0, 0),
        };
        for (n, (block, now)) in blocks.blocks.iter().zip(circuits.now()).enumerate() {
            housing.from_world[n] = Mat4::from_scale(Vec3::splat(1.0 / block.cell))
                * Mat4::from_translation(-block.low)
                * into;
            housing.block[n] = block.size.as_vec3().extend(block.depth as f32);
            housing.share[n] = Vec4::new(now * share, block.cell, 0.0, 0.0);
        }
        Some(housing)
    });
    for (eye, held) in &mut eyes {
        match (held, wanted) {
            (Some(mut held), Some(wanted)) => {
                held.set_if_neq(wanted);
            }
            (None, Some(wanted)) => {
                commands.entity(eye).insert(wanted);
            }
            (Some(_), None) => {
                commands.entity(eye).remove::<Housing>();
            }
            (None, None) => {}
        }
    }
}

const SHADER: Handle<Shader> = uuid_handle!("b3e9d0a7-5c41-4f28-9e6a-1d7c84f2a593");

fn compile(mut shaders: ResMut<Assets<Shader>>) {
    let _ = shaders.insert(
        &SHADER,
        Shader::from_wesl(
            include_str!("circuit_light.wesl"),
            "rentearth/places/circuit_light.wesl".to_owned(),
        ),
    );
}

#[derive(Resource)]
struct Laid {
    layout: BindGroupLayoutDescriptor,
    fullscreen: FullscreenShader,
    pipeline: Option<(TextureFormat, CachedRenderPipelineId)>,
}

fn lay_out(mut commands: Commands, fullscreen: Res<FullscreenShader>) {
    commands.insert_resource(Laid {
        layout: BindGroupLayoutDescriptor::new(
            "circuit_light_layout",
            &BindGroupLayoutEntries::sequential(
                ShaderStages::FRAGMENT,
                (
                    uniform_buffer::<ViewUniform>(true),
                    texture_2d(TextureSampleType::Uint),
                    texture_depth_2d(),
                    uniform_buffer::<Housing>(true),
                    texture_3d(TextureSampleType::Float { filterable: true }),
                    sampler(SamplerBindingType::Filtering),
                ),
            ),
        ),
        fullscreen: fullscreen.clone(),
        pipeline: None,
    });
}

fn prepare(
    laid: Option<ResMut<Laid>>,
    cache: Res<PipelineCache>,
    eyes: Query<&ExtractedView, With<Housing>>,
) {
    let (Some(mut laid), Ok(eye)) = (laid, eyes.single()) else {
        return;
    };
    let format = eye.target_format;
    if laid.pipeline.is_some_and(|(of, _)| of == format) {
        return;
    }
    let id = cache.queue_render_pipeline(RenderPipelineDescriptor {
        label: Some("circuit_light".into()),
        layout: vec![laid.layout.clone()],
        vertex: laid.fullscreen.to_vertex_state(),
        fragment: Some(FragmentState {
            shader: SHADER,
            targets: vec![Some(ColorTargetState {
                format,
                blend: Some(BlendState {
                    color: BlendComponent {
                        src_factor: BlendFactor::One,
                        dst_factor: BlendFactor::One,
                        operation: BlendOperation::Add,
                    },
                    alpha: BlendComponent::OVER,
                }),
                write_mask: ColorWrites::COLOR,
            })],
            ..default()
        }),
        ..default()
    });
    laid.pipeline = Some((format, id));
}

#[allow(clippy::too_many_arguments)]
fn draw(
    view: ViewQuery<(
        &ViewTarget,
        &ViewPrepassTextures,
        &ViewUniformOffset,
        &DynamicUniformIndex<Housing>,
    )>,
    laid: Res<Laid>,
    cache: Res<PipelineCache>,
    views: Res<ViewUniforms>,
    housing: Res<ComponentUniforms<Housing>>,
    atlas: Option<Res<Atlas>>,
    images: Res<RenderAssets<GpuImage>>,
    mut ctx: RenderContext,
) {
    let (target, textures, offset, index) = view.into_inner();
    let Some(pipeline) = laid
        .pipeline
        .and_then(|(_, id)| cache.get_render_pipeline(id))
    else {
        return;
    };
    let (Some(gbuffer), Some(depths), Some(views), Some(uniforms), Some(volume)) = (
        textures.deferred_view(),
        textures.depth_only_view(),
        views.uniforms.binding(),
        housing.uniforms().binding(),
        atlas.and_then(|atlas| images.get(&atlas.0)),
    ) else {
        return;
    };
    let group = ctx.render_device().create_bind_group(
        "circuit_light",
        &cache.get_bind_group_layout(&laid.layout),
        &BindGroupEntries::sequential((
            views,
            gbuffer,
            depths,
            uniforms,
            &volume.texture_view,
            &volume.sampler,
        )),
    );
    let mut pass = ctx.begin_tracked_render_pass(RenderPassDescriptor {
        label: Some("circuit_light"),
        color_attachments: &[Some(target.get_color_attachment())],
        ..default()
    });
    pass.set_render_pipeline(pipeline);
    pass.set_bind_group(0, &group, &[offset.offset, index.index()]);
    pass.draw(0..3, 0..1);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::places::baked::{from_rgb9e5, rgb9e5};

    /// Two volumes of different sizes packed together keep every side of
    /// every cell where the shader looks for it.
    #[test]
    fn each_volume_is_read_back_from_its_block() {
        let mut volumes = vec![
            Volume::new(UVec3::new(3, 2, 4), Vec3::ZERO, Vec3::ONE, [0; 32]),
            Volume::new(UVec3::new(2, 5, 1), Vec3::ONE, Vec3::ONE, [0; 32]),
        ];
        for (n, volume) in volumes.iter_mut().enumerate() {
            for (k, t) in volume.texels.iter_mut().enumerate() {
                *t = rgb9e5(Vec3::new(n as f32 + 1.0, k as f32, 0.5));
            }
        }
        let (image, blocks) = packed(&volumes);
        let size = image.texture_descriptor.size;
        let (wide, rows) = (size.width, size.height);
        let data = image.data.as_ref().expect("packed texels");
        let texel = |x: u32, row: u32, slice: u32| {
            let at = ((slice * rows + row) * wide + x) as usize * 4;
            from_rgb9e5(u32::from_le_bytes(data[at..at + 4].try_into().unwrap()))
        };
        for (volume, block) in volumes.iter().zip(&blocks) {
            for z in 0..volume.size.z {
                for y in 0..volume.size.y {
                    for x in 0..volume.size.x {
                        for side in 0..6 {
                            let (axis, positive) = (side as u32 / 2, side % 2 == 1);
                            let row = y + if positive { rows / 2 } else { 0 };
                            let slice = block.depth + z + axis * block.size.z;
                            let want =
                                from_rgb9e5(volume.texels[volume.index(UVec3::new(x, y, z), side)]);
                            assert_eq!(texel(x, row, slice), want);
                        }
                    }
                }
            }
        }
        assert_eq!(blocks[1].depth, 12);
    }
}
