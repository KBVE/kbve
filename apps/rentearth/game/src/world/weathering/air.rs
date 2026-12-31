//! The air under rain: home's clear air and its murk are each worked out
//! once, and the air the sky is drawn through is drawn between them
//! (`air.wesl`), as far over as it rains, so it greys without a step.

use bevy::asset::uuid_handle;
use bevy::core_pipeline::FullscreenShader;
use bevy::light::atmosphere::ScatteringMedium;
use bevy::pbr::GpuScatteringMedium;
use bevy::prelude::*;
use bevy::render::extract_resource::{ExtractResource, ExtractResourcePlugin};
use bevy::render::render_asset::RenderAssets;
use bevy::render::render_resource::binding_types::{texture_2d, uniform_buffer_sized};
use bevy::render::render_resource::*;
use bevy::render::renderer::{RenderDevice, RenderQueue};
use bevy::render::{Extract, ExtractSchedule, Render, RenderApp, RenderStartup, RenderSystems};

use super::falling::Falling;

pub struct AirPlugin;

impl Plugin for AirPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins(ExtractResourcePlugin::<Airs>::default())
            .add_systems(Startup, compile);
        let Some(render) = app.get_sub_app_mut(RenderApp) else {
            return;
        };
        render
            .init_resource::<Murk>()
            .add_systems(RenderStartup, ready)
            .add_systems(ExtractSchedule, extract)
            .add_systems(Render, mix.in_set(RenderSystems::PrepareResources));
    }
}

/// Home's air clear and under rain, and the one the sky is drawn through.
#[derive(Resource, Clone, ExtractResource)]
#[extract_app(RenderApp)]
pub struct Airs {
    pub clear: Handle<ScatteringMedium>,
    pub murk: Handle<ScatteringMedium>,
    pub drawn: Handle<ScatteringMedium>,
}

/// How far the air is from clear to murk.
#[derive(Resource, Default)]
struct Murk(f32);

fn extract(falling: Extract<Option<Res<Falling>>>, mut murk: ResMut<Murk>) {
    murk.0 = falling.as_ref().map_or(0.0, |falling| falling.thick);
}

const SHADER: Handle<Shader> = uuid_handle!("2f7c90b6-41ad-4e58-a3d1-c86b05e9f714");

fn compile(mut shaders: ResMut<Assets<Shader>>) {
    let _ = shaders.insert(
        &SHADER,
        Shader::from_wesl(
            include_str!("air.wesl"),
            "rentearth/weathering/air.wesl".to_owned(),
        ),
    );
}

#[derive(Resource)]
struct Pipeline {
    layout: BindGroupLayoutDescriptor,
    id: CachedRenderPipelineId,
}

fn ready(mut commands: Commands, cache: Res<PipelineCache>, fullscreen: Res<FullscreenShader>) {
    let table = TextureSampleType::Float { filterable: false };
    let layout = BindGroupLayoutDescriptor::new(
        "weather_air_layout",
        &BindGroupLayoutEntries::sequential(
            ShaderStages::FRAGMENT,
            (
                texture_2d(table),
                texture_2d(table),
                uniform_buffer_sized(false, BufferSize::new(16)),
            ),
        ),
    );
    let id = cache.queue_render_pipeline(RenderPipelineDescriptor {
        label: Some("weather_air".into()),
        layout: vec![layout.clone()],
        vertex: fullscreen.to_vertex_state(),
        fragment: Some(FragmentState {
            shader: SHADER,
            targets: vec![Some(ColorTargetState {
                format: TextureFormat::Rgba32Float,
                blend: None,
                write_mask: ColorWrites::ALL,
            })],
            ..default()
        }),
        ..default()
    });
    commands.insert_resource(Pipeline { layout, id });
}

/// The drawn air's two tables, what each is drawn from, and how far over
/// they stand.
struct Made {
    share: Buffer,
    tables: [(TextureView, BindGroup); 2],
    stands: f32,
}

/// The least the murk moves by that the tables are drawn again.
const STEP: f32 = 0.0005;

#[allow(clippy::too_many_arguments)]
fn mix(
    airs: Option<Res<Airs>>,
    murk: Res<Murk>,
    mut media: ResMut<RenderAssets<GpuScatteringMedium>>,
    pipeline: Option<Res<Pipeline>>,
    cache: Res<PipelineCache>,
    device: Res<RenderDevice>,
    queue: Res<RenderQueue>,
    mut made: Local<Option<Made>>,
) {
    let (Some(airs), Some(pipeline)) = (airs, pipeline) else {
        return;
    };
    let Some(drawing) = cache.get_render_pipeline(pipeline.id) else {
        return;
    };
    if made.is_none() {
        let layout = cache.get_bind_group_layout(&pipeline.layout);
        let Some(fresh) = make(&airs, &mut media, &layout, &device) else {
            return;
        };
        *made = Some(fresh);
    }
    let Some(made) = made.as_mut() else {
        return;
    };
    if (made.stands - murk.0).abs() < STEP {
        return;
    }
    made.stands = murk.0;
    let mut told = [0; 16];
    told[..4].copy_from_slice(&murk.0.to_le_bytes());
    queue.write_buffer(&made.share, 0, &told);
    let mut encoder = device.create_command_encoder(&CommandEncoderDescriptor {
        label: Some("weather_air"),
    });
    for (view, group) in &made.tables {
        let mut pass = encoder.begin_render_pass(&RenderPassDescriptor {
            label: Some("weather_air"),
            color_attachments: &[Some(RenderPassColorAttachment {
                view,
                depth_slice: None,
                resolve_target: None,
                ops: Operations {
                    load: LoadOp::Clear(default()),
                    store: StoreOp::Store,
                },
            })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        pass.set_pipeline(drawing);
        pass.set_bind_group(0, group, &[]);
        pass.draw(0..3, 0..1);
    }
    queue.submit([encoder.finish()]);
}

/// The drawn air's tables made anew, to be drawn into, and given to it.
fn make(
    airs: &Airs,
    media: &mut RenderAssets<GpuScatteringMedium>,
    layout: &BindGroupLayout,
    device: &RenderDevice,
) -> Option<Made> {
    media.get(&airs.drawn)?;
    let (clear, murk) = (media.get(&airs.clear)?, media.get(&airs.murk)?);
    let share = device.create_buffer(&BufferDescriptor {
        label: Some("weather_air_share"),
        size: 16,
        usage: BufferUsages::UNIFORM | BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    let table = |from: &Texture, clear: &TextureView, murk: &TextureView| {
        let texture = device.create_texture(&TextureDescriptor {
            label: Some("weather_air"),
            size: from.size(),
            mip_level_count: 1,
            sample_count: 1,
            dimension: TextureDimension::D2,
            format: TextureFormat::Rgba32Float,
            usage: TextureUsages::RENDER_ATTACHMENT | TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        let view = texture.create_view(&TextureViewDescriptor::default());
        let group = device.create_bind_group(
            "weather_air",
            layout,
            &BindGroupEntries::sequential((clear, murk, share.as_entire_binding())),
        );
        (texture, view, group)
    };
    let (density, density_view, by_density) = table(
        &clear.density_lut,
        &clear.density_lut_view,
        &murk.density_lut_view,
    );
    let (scattering, scattering_view, by_scattering) = table(
        &clear.scattering_lut,
        &clear.scattering_lut_view,
        &murk.scattering_lut_view,
    );
    let drawn = media.get_mut(&airs.drawn)?;
    drawn.density_lut = density;
    drawn.density_lut_view = density_view.clone();
    drawn.scattering_lut = scattering;
    drawn.scattering_lut_view = scattering_view.clone();
    Some(Made {
        share,
        tables: [(density_view, by_density), (scattering_view, by_scattering)],
        stands: -1.0,
    })
}
