//! The canvas as the window shows it: the time of day multiplied over the
//! picture, a cloud's shadow over everything standing under it, figures and
//! scenery as much as the ground, and in a war the dark over what the
//! commander's side cannot see.
//!
//! The cloud field is asked for its height once every [`SKY_STEP`] art pixels
//! by a pass of its own before the shown quad, which filters that and dithers
//! its rim per world pixel. Asked at every pixel of the window, the field was
//! 4ms of the GPU's frame.

use bevy::asset::uuid_handle;
use bevy::core_pipeline::FullscreenShader;
use bevy::core_pipeline::schedule::{Core3d, Core3dSystems};
use bevy::image::ImageSampler;
use bevy::pbr::{Material, MaterialPlugin};
use bevy::prelude::*;
use bevy::render::extract_component::{ExtractComponent, ExtractComponentPlugin};
use bevy::render::render_asset::RenderAssets;
use bevy::render::render_resource::binding_types::uniform_buffer;
use bevy::render::render_resource::{
    AsBindGroup, BindGroup, BindGroupEntries, BindGroupLayoutDescriptor, BindGroupLayoutEntries,
    CachedRenderPipelineId, ColorTargetState, ColorWrites, FragmentState, LoadOp, Operations,
    PipelineCache, RenderPassColorAttachment, RenderPassDescriptor, RenderPipelineDescriptor,
    ShaderStages, ShaderType, StoreOp, TextureFormat, UniformBuffer,
};
use bevy::render::renderer::{RenderContext, RenderDevice, RenderQueue, ViewQuery};
use bevy::render::texture::GpuImage;
use bevy::render::{Extract, ExtractSchedule, Render, RenderApp, RenderStartup, RenderSystems};
use bevy::shader::ShaderRef;

/// World pixels to a texel of the [`Fog`] grid.
pub const FOG_CELL: f32 = 32.0;

/// What is left of a colour under the fog.
const FOG_DIM: f32 = 0.45;

/// What a war's commander can see, as a grid of how lit each cell is, laid from
/// `origin` in world pixels a [`FOG_CELL`] a texel. Out of a war it is one lit
/// texel, and the edge clamps to it, so nothing is darkened. Its origin rides in
/// the shown material's `size`, which had two lanes spare: the material is at
/// the four uniforms WebGL2 on Safari allows it.
#[derive(Resource)]
pub struct Fog {
    pub image: Handle<Image>,
    pub origin: Vec2,
}

/// A fog grid `width` by `height` texels of `lit`, a byte a texel.
pub fn fog_image(width: u32, height: u32, lit: Vec<u8>) -> Image {
    let mut image = Image::new(
        bevy::render::render_resource::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        bevy::render::render_resource::TextureDimension::D2,
        lit,
        TextureFormat::R8Unorm,
        bevy::asset::RenderAssetUsages::default(),
    );
    image.sampler = ImageSampler::linear();
    image
}

fn open_fog(mut images: ResMut<Assets<Image>>, mut commands: Commands) {
    commands.insert_resource(Fog {
        image: images.add(fog_image(1, 1, vec![u8::MAX])),
        origin: Vec2::ZERO,
    });
}

fn fog(
    fog: Option<Res<Fog>>,
    canvas: Option<Res<super::Canvas>>,
    mut materials: ResMut<Assets<ShownMaterial>>,
) {
    let (Some(fog), Some(canvas)) = (fog, canvas) else {
        return;
    };
    if let Some(shows) = materials.get(&canvas.shows)
        && (shows.fog != fog.image || shows.size.zw() != fog.origin)
        && let Some(mut shows) = materials.get_mut(&canvas.shows)
    {
        shows.fog = fog.image.clone();
        shows.size.z = fog.origin.x;
        shows.size.w = fog.origin.y;
    }
}

/// Art pixels to a texel of the cloud height grid. The rim is still dithered
/// per world pixel; only the height under it is filtered between texels.
pub const SKY_STEP: f32 = 2.0;

pub struct ShownPlugin;

impl Plugin for ShownPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins(MaterialPlugin::<ShownMaterial>::default())
            .add_plugins(ExtractComponentPlugin::<SkyView>::default())
            .init_resource::<Overhead>()
            .add_systems(Startup, (compile, open_fog))
            .add_systems(PostUpdate, (overhead, fog, size_sky));
        if let Some(render_app) = app.get_sub_app_mut(RenderApp) {
            render_app
                .add_systems(RenderStartup, init_sky)
                .add_systems(ExtractSchedule, extract_sky)
                .add_systems(Render, prepare_sky.in_set(RenderSystems::PrepareBindGroups))
                .add_systems(Core3d, draw_sky.in_set(Core3dSystems::Prepass));
        }
    }
}

/// On the camera that draws the shown quad, whose views draw the grid first.
#[derive(Component, Clone, ExtractComponent)]
#[extract_app(RenderApp)]
pub struct SkyView;

#[derive(Asset, TypePath, AsBindGroup, Clone)]
pub struct ShownMaterial {
    #[uniform(0)]
    pub tint: LinearRgba,
    /// The iso camera's place in the scene, and canvas texels to an art pixel.
    #[uniform(1)]
    pub eye: Vec4,
    /// The canvas in texels.
    #[uniform(2)]
    pub size: Vec4,
    #[texture(3)]
    #[sampler(4)]
    pub canvas: Handle<Image>,
    /// What flies over the ground: where, in world pixels, which way in
    /// radians, and whether it is there at all.
    #[uniform(5)]
    pub craft: Vec4,
    /// The cloud's height over the view, from [`draw_sky`].
    #[texture(6)]
    #[sampler(7)]
    pub sky: Handle<Image>,
    /// The [`Fog`] grid.
    #[texture(8)]
    #[sampler(9)]
    pub fog: Handle<Image>,
}

/// Whatever is in the air big enough to shade the ground, shaded here with
/// the clouds rather than by a card lying on the ground: a card that size
/// sinks into every rise it crosses and fights everything else drawn flat.
#[derive(Resource, Default)]
pub struct Overhead(pub Option<(Vec2, f32)>);

impl Overhead {
    /// Where, in world pixels, which way in radians, and one where it is there
    /// at all, as the shaders read it.
    pub fn craft(&self) -> Vec4 {
        self.0
            .map_or(Vec4::ZERO, |(at, heading)| at.extend(heading).extend(1.0))
    }
}

fn overhead(
    overhead: Res<Overhead>,
    canvas: Option<Res<super::Canvas>>,
    mut materials: ResMut<Assets<ShownMaterial>>,
) {
    let Some(canvas) = canvas else { return };
    let craft = overhead.craft();
    if let Some(shows) = materials.get(&canvas.shows)
        && shows.craft != craft
        && let Some(mut shows) = materials.get_mut(&canvas.shows)
    {
        shows.craft = craft;
    }
}

impl Material for ShownMaterial {
    fn fragment_shader() -> ShaderRef {
        SHADER.into()
    }
}

const SHADER: Handle<Shader> = uuid_handle!("2f8a6c41-d93e-4b07-a5c2-7e1b0d94f368");

const SKY_SHADER: Handle<Shader> = uuid_handle!("8d41b0e6-3c72-4f95-a1d8-5b6e2f07c9a3");

fn compile(mut shaders: ResMut<Assets<Shader>>) {
    let _ = shaders.insert(
        &SHADER,
        crate::iso::wesl(
            format!(
                "{}const SKY_STEP: f32 = {SKY_STEP:?};\nconst FOG_CELL: f32 = {FOG_CELL:?};\nconst FOG_DIM: f32 = {FOG_DIM:?};\n{}",
                super::shader_constants(),
                include_str!("shown.wesl")
            ),
            "rareicon/iso/shown.wesl",
        ),
    );
    let _ = shaders.insert(
        &SKY_SHADER,
        crate::iso::wesl(
            format!("{}{}", super::shader_constants(), include_str!("sky.wesl")),
            "rareicon/iso/sky.wesl",
        ),
    );
}

/// Enough texels to cover the canvas, and one over at each edge for a texel
/// filtered against its neighbour.
fn cells(size: Vec4, fine: f32) -> UVec2 {
    let texels = SKY_STEP * fine.max(1.0);
    UVec2::new(
        (size.x / texels).ceil() as u32 + 2,
        (size.y / texels).ceil() as u32 + 2,
    )
}

/// A new image when the canvas or the zoom changes the grid, as the canvas is
/// replaced rather than resized.
fn size_sky(
    canvas: Option<Res<super::Canvas>>,
    mut images: ResMut<Assets<Image>>,
    mut materials: ResMut<Assets<ShownMaterial>>,
) {
    let Some(canvas) = canvas else { return };
    let Some(shows) = materials.get(&canvas.shows) else {
        return;
    };
    let wanted = cells(shows.size, shows.eye.w);
    let had = images
        .get(&shows.sky)
        .map(|image| UVec2::new(image.width(), image.height()));
    if had == Some(wanted) {
        return;
    }
    let old = shows.sky.clone();
    let mut image = Image::new_target_texture(wanted.x, wanted.y, TextureFormat::Rgba8Unorm, None);
    image.sampler = ImageSampler::linear();
    let fresh = images.add(image);
    if let Some(mut shows) = materials.get_mut(&canvas.shows) {
        shows.sky = fresh;
    }
    // Not the default image the material starts with, which is everyone's.
    if old != Handle::default() {
        images.remove(&old);
    }
}

#[derive(ShaderType, Clone, Copy, Default)]
struct Grid {
    eye: Vec4,
    size: Vec4,
}

/// What the grid pass draws this frame, read off the shown quad's material
/// as the main world left it, so the grid and the quad agree on the view.
#[derive(Resource, Default)]
struct SkyFrame {
    image: Option<AssetId<Image>>,
    eye: Vec4,
}

fn extract_sky(
    mut frame: ResMut<SkyFrame>,
    canvas: Extract<Option<Res<super::Canvas>>>,
    materials: Extract<Res<Assets<ShownMaterial>>>,
) {
    let shows = canvas
        .as_ref()
        .and_then(|canvas| materials.get(&canvas.shows));
    *frame = match shows {
        Some(shows) => SkyFrame {
            image: Some(shows.sky.id()),
            eye: shows.eye,
        },
        None => SkyFrame::default(),
    };
}

#[derive(Resource)]
struct SkyPipeline {
    layout: BindGroupLayoutDescriptor,
    pipeline: CachedRenderPipelineId,
    grid: UniformBuffer<Grid>,
    bind_group: Option<BindGroup>,
}

fn init_sky(
    mut commands: Commands,
    pipeline_cache: Res<PipelineCache>,
    fullscreen: Res<FullscreenShader>,
) {
    let layout = BindGroupLayoutDescriptor::new(
        "rareicon sky grid",
        &BindGroupLayoutEntries::single(ShaderStages::FRAGMENT, uniform_buffer::<Grid>(false)),
    );
    let pipeline = pipeline_cache.queue_render_pipeline(RenderPipelineDescriptor {
        label: Some("rareicon sky grid".into()),
        layout: vec![layout.clone()],
        vertex: fullscreen.to_vertex_state(),
        fragment: Some(FragmentState {
            shader: SKY_SHADER,
            targets: vec![Some(ColorTargetState {
                format: TextureFormat::Rgba8Unorm,
                blend: None,
                write_mask: ColorWrites::ALL,
            })],
            ..default()
        }),
        ..default()
    });
    commands.init_resource::<SkyFrame>();
    commands.insert_resource(SkyPipeline {
        layout,
        pipeline,
        grid: UniformBuffer::default(),
        bind_group: None,
    });
}

fn prepare_sky(
    frame: Res<SkyFrame>,
    images: Res<RenderAssets<GpuImage>>,
    time: Res<Time>,
    device: Res<RenderDevice>,
    queue: Res<RenderQueue>,
    pipeline_cache: Res<PipelineCache>,
    mut sky: ResMut<SkyPipeline>,
) {
    let Some(image) = frame.image.and_then(|id| images.get(id)) else {
        return;
    };
    // The time `globals.time` carries, so the shadow and the water's
    // reflection of the same cloud drift as one.
    sky.grid.set(Grid {
        eye: frame.eye,
        size: Vec4::new(
            image.texture_descriptor.size.width as f32,
            image.texture_descriptor.size.height as f32,
            SKY_STEP,
            time.elapsed_secs_wrapped(),
        ),
    });
    sky.grid.write_buffer(&device, &queue);
    if sky.bind_group.is_none() {
        let Some(binding) = sky.grid.binding() else {
            return;
        };
        sky.bind_group = Some(device.create_bind_group(
            "rareicon sky grid",
            &pipeline_cache.get_bind_group_layout(&sky.layout),
            &BindGroupEntries::single(binding),
        ));
    }
}

fn draw_sky(
    _view: ViewQuery<&SkyView>,
    frame: Res<SkyFrame>,
    sky: Res<SkyPipeline>,
    images: Res<RenderAssets<GpuImage>>,
    pipeline_cache: Res<PipelineCache>,
    mut ctx: RenderContext,
) {
    let (Some(image), Some(bind_group), Some(pipeline)) = (
        frame.image.and_then(|id| images.get(id)),
        sky.bind_group.as_ref(),
        pipeline_cache.get_render_pipeline(sky.pipeline),
    ) else {
        return;
    };
    let mut pass = ctx
        .command_encoder()
        .begin_render_pass(&RenderPassDescriptor {
            label: Some("rareicon sky grid"),
            color_attachments: &[Some(RenderPassColorAttachment {
                view: &image.texture_view,
                depth_slice: None,
                resolve_target: None,
                ops: Operations {
                    load: LoadOp::Clear(Default::default()),
                    store: StoreOp::Store,
                },
            })],
            ..default()
        });
    pass.set_pipeline(pipeline);
    pass.set_bind_group(0, bind_group, &[]);
    pass.draw(0..3, 0..1);
}
