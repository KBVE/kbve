//! All that is drawn under the open sky made as wet and as snowed on as the
//! weather has left it (`soak.wesl`): the deferred picture drawn through once
//! between its surfaces being laid and lit, so nothing's material knows of it.
//! Dry, the pass is not run.

use bevy::asset::uuid_handle;
use bevy::core_pipeline::prepass::ViewPrepassTextures;
use bevy::core_pipeline::{Core3d, Core3dSystems, FullscreenShader};
use bevy::ecs::entity::EntityHashMap;
use bevy::pbr::prepare_mesh_view_bind_groups;
use bevy::prelude::*;
use bevy::render::render_asset::RenderAssets;
use bevy::render::render_resource::binding_types::{
    storage_buffer_read_only_sized, texture_2d, texture_depth_2d, uniform_buffer,
};
use bevy::render::render_resource::*;
use bevy::render::renderer::{RenderContext, RenderDevice, ViewQuery};
use bevy::render::storage::GpuShaderBuffer;
use bevy::render::texture::{CachedTexture, TextureCache};
use bevy::render::view::{ViewUniform, ViewUniformOffset, ViewUniforms};
use bevy::render::{Extract, ExtractSchedule, Render, RenderApp, RenderStartup, RenderSystems};

use super::Fallen;
use super::cover::COVER;
use super::falling::FALLING;

pub struct SoakPlugin;

impl Plugin for SoakPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Startup, compile);
        let Some(render) = app.get_sub_app_mut(RenderApp) else {
            return;
        };
        render
            .init_resource::<Soaks>()
            .add_systems(RenderStartup, ready)
            .add_systems(ExtractSchedule, extract)
            .add_systems(
                Render,
                (
                    lend.before(prepare_mesh_view_bind_groups),
                    give_back.after(prepare_mesh_view_bind_groups),
                )
                    .in_set(RenderSystems::PrepareBindGroups),
            )
            .add_systems(
                Core3d,
                soak.after(Core3dSystems::Prepass)
                    .before(Core3dSystems::MainPass),
            );
    }
}

const SHADER: Handle<Shader> = uuid_handle!("60e1b9d7-5f2a-4c83-8d14-e7a92c3b05f6");
const FORMAT: TextureFormat = bevy::core_pipeline::deferred::DEFERRED_PREPASS_FORMAT;

fn compile(mut shaders: ResMut<Assets<Shader>>) {
    let _ = shaders.insert(
        &SHADER,
        Shader::from_wesl(
            include_str!("soak.wesl"),
            "rentearth/weathering/soak.wesl".to_owned(),
        ),
    );
}

/// Whether anything is wet or snowed on, and what each view is then drawn
/// into.
#[derive(Resource, Default)]
struct Soaks {
    on: bool,
    into: EntityHashMap<CachedTexture>,
}

fn extract(fallen: Extract<Option<Res<Fallen>>>, mut soaks: ResMut<Soaks>) {
    soaks.on = fallen.as_ref().is_some_and(|fallen| fallen.any());
}

#[derive(Resource)]
struct Pipeline {
    layout: BindGroupLayoutDescriptor,
    id: CachedRenderPipelineId,
}

fn ready(mut commands: Commands, cache: Res<PipelineCache>, fullscreen: Res<FullscreenShader>) {
    let layout = BindGroupLayoutDescriptor::new(
        "weather_soak_layout",
        &BindGroupLayoutEntries::sequential(
            ShaderStages::FRAGMENT,
            (
                texture_2d(TextureSampleType::Uint),
                texture_depth_2d(),
                uniform_buffer::<ViewUniform>(true),
                storage_buffer_read_only_sized(false, None),
                storage_buffer_read_only_sized(false, None),
            ),
        ),
    );
    let id = cache.queue_render_pipeline(RenderPipelineDescriptor {
        label: Some("weather_soak".into()),
        layout: vec![layout.clone()],
        vertex: fullscreen.to_vertex_state(),
        fragment: Some(FragmentState {
            shader: SHADER,
            targets: vec![Some(ColorTargetState {
                format: FORMAT,
                blend: None,
                write_mask: ColorWrites::ALL,
            })],
            ..default()
        }),
        ..default()
    });
    commands.insert_resource(Pipeline { layout, id });
}

/// While it is wet, the light is worked out from the soaked picture: bound
/// to the view in the drawn one's place, which is put back for the surfaces
/// to be drawn into.
#[allow(clippy::too_many_arguments)]
fn lend(
    mut soaks: ResMut<Soaks>,
    pipeline: Option<Res<Pipeline>>,
    cache: Res<PipelineCache>,
    buffers: Res<RenderAssets<GpuShaderBuffer>>,
    device: Res<RenderDevice>,
    mut textures: ResMut<TextureCache>,
    mut views: Query<(Entity, &mut ViewPrepassTextures)>,
) {
    soaks.into.clear();
    let made = pipeline.is_some_and(|p| cache.get_render_pipeline(p.id).is_some());
    let told = buffers.get(&FALLING).is_some() && buffers.get(&COVER).is_some();
    if !soaks.on || !made || !told {
        return;
    }
    for (view, mut prepass) in &mut views {
        let size = prepass.size;
        if prepass.depth.is_none() {
            continue;
        }
        let Some(drawn) = prepass.deferred.as_mut() else {
            continue;
        };
        let into = textures.get(
            &device,
            TextureDescriptor {
                label: Some("weather_soaked"),
                size,
                mip_level_count: 1,
                sample_count: 1,
                dimension: TextureDimension::D2,
                format: FORMAT,
                usage: TextureUsages::RENDER_ATTACHMENT | TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            },
        );
        let kept = std::mem::replace(&mut drawn.texture, into);
        soaks.into.insert(view, kept);
    }
}

fn give_back(mut soaks: ResMut<Soaks>, mut views: Query<&mut ViewPrepassTextures>) {
    for (view, held) in soaks.into.iter_mut() {
        if let Ok(mut prepass) = views.get_mut(*view)
            && let Some(drawn) = prepass.deferred.as_mut()
        {
            std::mem::swap(&mut drawn.texture, held);
        }
    }
}

fn soak(
    view: ViewQuery<(Entity, &ViewPrepassTextures, &ViewUniformOffset)>,
    soaks: Res<Soaks>,
    uniforms: Res<ViewUniforms>,
    pipeline: Res<Pipeline>,
    cache: Res<PipelineCache>,
    buffers: Res<RenderAssets<GpuShaderBuffer>>,
    mut ctx: RenderContext,
) {
    let (entity, prepass, offset) = view.into_inner();
    let Some(into) = soaks.into.get(&entity) else {
        return;
    };
    let (Some(drawn), Some(depth), Some(uniform), Some(falling), Some(cover), Some(made)) = (
        prepass.deferred_view(),
        prepass.depth_only_view(),
        uniforms.uniforms.binding(),
        buffers.get(&FALLING),
        buffers.get(&COVER),
        cache.get_render_pipeline(pipeline.id),
    ) else {
        return;
    };
    let group = ctx.render_device().create_bind_group(
        "weather_soak",
        &cache.get_bind_group_layout(&pipeline.layout),
        &BindGroupEntries::sequential((
            drawn,
            depth,
            uniform,
            falling.buffer.as_entire_binding(),
            cover.buffer.as_entire_binding(),
        )),
    );
    let mut pass = ctx.begin_tracked_render_pass(RenderPassDescriptor {
        label: Some("weather_soak"),
        color_attachments: &[Some(RenderPassColorAttachment {
            view: &into.default_view,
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
    pass.set_render_pipeline(made);
    pass.set_bind_group(0, &group, &[offset.offset]);
    pass.draw(0..3, 0..1);
}
