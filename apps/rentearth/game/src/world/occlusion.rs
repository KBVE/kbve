//! Ambient occlusion over the lit picture, after N8AO (CC0): worked out at
//! half size from depth and the G-buffer's normals, blurred back up by depth
//! and facing, and multiplied in after the deferred lighting and the baked
//! light, so a lamp's light is grounded as the sky's is. Its noise turns each
//! frame for TAA to settle.

use bevy::asset::uuid_handle;
use bevy::core_pipeline::FullscreenShader;
use bevy::core_pipeline::core_3d::main_opaque_pass_3d;
use bevy::core_pipeline::prepass::{DepthPrepass, NormalPrepass, ViewPrepassTextures};
use bevy::core_pipeline::schedule::{Core3d, Core3dSystems};
use bevy::ecs::entity::EntityHashMap;
use bevy::pbr::deferred::deferred_lighting;
use bevy::prelude::*;
use bevy::render::extract_component::{
    ComponentUniforms, DynamicUniformIndex, ExtractComponent, ExtractComponentPlugin,
    UniformComponentPlugin,
};
use bevy::render::render_resource::binding_types::{
    sampler, texture_2d, texture_depth_2d, uniform_buffer,
};
use bevy::render::render_resource::*;
use bevy::render::renderer::{RenderContext, RenderDevice, ViewQuery};
use bevy::render::texture::{CachedTexture, TextureCache};
use bevy::render::view::{ExtractedView, ViewTarget, ViewUniform, ViewUniformOffset, ViewUniforms};
use bevy::render::{Render, RenderApp, RenderStartup, RenderSystems};

pub struct OcclusionPlugin;

impl Plugin for OcclusionPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins((
            ExtractComponentPlugin::<Occlusion>::default(),
            UniformComponentPlugin::<Occlusion>::default(),
        ))
        .add_systems(Startup, compile)
        .add_systems(PostUpdate, turn);
        let Some(render) = app.get_sub_app_mut(RenderApp) else {
            return;
        };
        render
            .init_resource::<Halves>()
            .add_systems(RenderStartup, lay_out)
            .add_systems(
                Render,
                (prepare, halve).in_set(RenderSystems::PrepareResources),
            )
            .add_systems(
                Core3d,
                draw.after(deferred_lighting)
                    .after(crate::places::baked::Glowed)
                    .before(main_opaque_pass_3d)
                    .in_set(Core3dSystems::MainPass),
            );
    }
}

/// On an eye: how far round a point its occluders are looked for, in metres,
/// how dark they make it, and the frame its noise is turned for.
#[derive(Component, Clone, Copy, ExtractComponent, ShaderType, PartialEq, Debug)]
#[extract_app(RenderApp)]
#[require(DepthPrepass, NormalPrepass)]
pub struct Occlusion {
    pub radius: f32,
    pub intensity: f32,
    /// Metres from the eye over which it fades out.
    pub fade_from: f32,
    pub fade_to: f32,
    frame: u32,
}

impl Default for Occlusion {
    /// `RENTEARTH_AO=0` leaves it out, to see what it costs.
    fn default() -> Self {
        let off = crate::base::dev::get("RENTEARTH_AO").is_some_and(|v| v == "0");
        Self {
            radius: 0.8,
            intensity: if off { 0.0 } else { 1.6 },
            fade_from: 40.0,
            fade_to: 90.0,
            frame: 0,
        }
    }
}

fn turn(mut eyes: Query<&mut Occlusion>) {
    for mut occlusion in &mut eyes {
        occlusion.frame = occlusion.frame.wrapping_add(1);
    }
}

const SHADER: Handle<Shader> = uuid_handle!("2d8f6c13-7a94-4e0b-b5d1-93c6e0a4f71e");
const HALF: TextureFormat = TextureFormat::R16Float;

fn compile(mut shaders: ResMut<Assets<Shader>>) {
    let _ = shaders.insert(
        &SHADER,
        Shader::from_wesl(
            include_str!("occlusion.wesl"),
            "rentearth/world/occlusion.wesl".to_owned(),
        ),
    );
}

#[derive(Resource)]
struct Laid {
    occlude: BindGroupLayoutDescriptor,
    apply: BindGroupLayoutDescriptor,
    fullscreen: FullscreenShader,
    sampler: Sampler,
    halved: CachedRenderPipelineId,
    applied: Option<(TextureFormat, CachedRenderPipelineId)>,
}

fn lay_out(
    mut commands: Commands,
    device: Res<RenderDevice>,
    cache: Res<PipelineCache>,
    fullscreen: Res<FullscreenShader>,
) {
    let occlude = BindGroupLayoutDescriptor::new(
        "occlusion_layout",
        &BindGroupLayoutEntries::sequential(
            ShaderStages::FRAGMENT,
            (
                uniform_buffer::<ViewUniform>(true),
                texture_2d(TextureSampleType::Uint),
                texture_depth_2d(),
                uniform_buffer::<Occlusion>(true),
            ),
        ),
    );
    let apply = BindGroupLayoutDescriptor::new(
        "occlusion_apply_layout",
        &BindGroupLayoutEntries::sequential(
            ShaderStages::FRAGMENT,
            (
                uniform_buffer::<ViewUniform>(true),
                texture_2d(TextureSampleType::Uint),
                texture_depth_2d(),
                uniform_buffer::<Occlusion>(true),
                texture_2d(TextureSampleType::Float { filterable: true }),
                sampler(SamplerBindingType::Filtering),
            ),
        ),
    );
    let halved = cache.queue_render_pipeline(RenderPipelineDescriptor {
        label: Some("occlusion".into()),
        layout: vec![occlude.clone()],
        vertex: fullscreen.to_vertex_state(),
        fragment: Some(FragmentState {
            shader: SHADER,
            entry_point: Some("occlude".into()),
            targets: vec![Some(ColorTargetState {
                format: HALF,
                blend: None,
                write_mask: ColorWrites::ALL,
            })],
            ..default()
        }),
        ..default()
    });
    commands.insert_resource(Laid {
        occlude,
        apply,
        fullscreen: fullscreen.clone(),
        sampler: device.create_sampler(&SamplerDescriptor {
            label: Some("occlusion_sampler"),
            mag_filter: FilterMode::Linear,
            min_filter: FilterMode::Linear,
            ..default()
        }),
        halved,
        applied: None,
    });
}

fn prepare(
    laid: Option<ResMut<Laid>>,
    cache: Res<PipelineCache>,
    eyes: Query<&ExtractedView, With<Occlusion>>,
) {
    let (Some(mut laid), Some(eye)) = (laid, eyes.iter().next()) else {
        return;
    };
    let format = eye.target_format;
    if laid.applied.is_some_and(|(of, _)| of == format) {
        return;
    }
    let id = cache.queue_render_pipeline(RenderPipelineDescriptor {
        label: Some("occlusion_apply".into()),
        layout: vec![laid.apply.clone()],
        vertex: laid.fullscreen.to_vertex_state(),
        fragment: Some(FragmentState {
            shader: SHADER,
            entry_point: Some("apply".into()),
            targets: vec![Some(ColorTargetState {
                format,
                // The picture times what the fragment gives.
                blend: Some(BlendState {
                    color: BlendComponent {
                        src_factor: BlendFactor::Zero,
                        dst_factor: BlendFactor::Src,
                        operation: BlendOperation::Add,
                    },
                    alpha: BlendComponent {
                        src_factor: BlendFactor::Zero,
                        dst_factor: BlendFactor::One,
                        operation: BlendOperation::Add,
                    },
                }),
                write_mask: ColorWrites::ALL,
            })],
            ..default()
        }),
        ..default()
    });
    laid.applied = Some((format, id));
}

/// Each view's half-size occlusion, this frame.
#[derive(Resource, Default)]
struct Halves(EntityHashMap<CachedTexture>);

fn halve(
    mut halves: ResMut<Halves>,
    device: Res<RenderDevice>,
    mut textures: ResMut<TextureCache>,
    views: Query<(Entity, &ViewPrepassTextures), With<Occlusion>>,
) {
    halves.0.clear();
    for (view, prepass) in &views {
        let size = Extent3d {
            width: prepass.size.width.div_ceil(2),
            height: prepass.size.height.div_ceil(2),
            depth_or_array_layers: 1,
        };
        let half = textures.get(
            &device,
            TextureDescriptor {
                label: Some("occlusion_half"),
                size,
                mip_level_count: 1,
                sample_count: 1,
                dimension: TextureDimension::D2,
                format: HALF,
                usage: TextureUsages::RENDER_ATTACHMENT | TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            },
        );
        halves.0.insert(view, half);
    }
}

type Drawn = (
    Entity,
    &'static Occlusion,
    &'static ViewTarget,
    &'static ViewPrepassTextures,
    &'static ViewUniformOffset,
    &'static DynamicUniformIndex<Occlusion>,
);

#[allow(clippy::too_many_arguments)]
fn draw(
    view: ViewQuery<Drawn>,
    laid: Res<Laid>,
    halves: Res<Halves>,
    cache: Res<PipelineCache>,
    views: Res<ViewUniforms>,
    occlusions: Res<ComponentUniforms<Occlusion>>,
    mut ctx: RenderContext,
) {
    let (entity, occlusion, target, prepass, offset, index) = view.into_inner();
    if occlusion.intensity <= 0.0 {
        return;
    }
    let (Some(halved), Some(applied)) = (
        cache.get_render_pipeline(laid.halved),
        laid.applied
            .and_then(|(_, id)| cache.get_render_pipeline(id)),
    ) else {
        return;
    };
    let (Some(half), Some(gbuffer), Some(depths), Some(views), Some(uniforms)) = (
        halves.0.get(&entity),
        prepass.deferred_view(),
        prepass.depth_only_view(),
        views.uniforms.binding(),
        occlusions.uniforms().binding(),
    ) else {
        return;
    };
    let offsets = [offset.offset, index.index()];
    let device = ctx.render_device().clone();

    let group = device.create_bind_group(
        "occlusion",
        &cache.get_bind_group_layout(&laid.occlude),
        &BindGroupEntries::sequential((views.clone(), gbuffer, depths, uniforms.clone())),
    );
    {
        let mut pass = ctx.begin_tracked_render_pass(RenderPassDescriptor {
            label: Some("occlusion"),
            color_attachments: &[Some(RenderPassColorAttachment {
                view: &half.default_view,
                depth_slice: None,
                resolve_target: None,
                ops: Operations {
                    load: LoadOp::Clear(LinearRgba::WHITE.into()),
                    store: StoreOp::Store,
                },
            })],
            ..default()
        });
        pass.set_render_pipeline(halved);
        pass.set_bind_group(0, &group, &offsets);
        pass.draw(0..3, 0..1);
    }

    let group = device.create_bind_group(
        "occlusion_apply",
        &cache.get_bind_group_layout(&laid.apply),
        &BindGroupEntries::sequential((
            views,
            gbuffer,
            depths,
            uniforms,
            &half.default_view,
            &laid.sampler,
        )),
    );
    let mut pass = ctx.begin_tracked_render_pass(RenderPassDescriptor {
        label: Some("occlusion_apply"),
        color_attachments: &[Some(target.get_color_attachment())],
        ..default()
    });
    pass.set_render_pipeline(applied);
    pass.set_bind_group(0, &group, &offsets);
    pass.draw(0..3, 0..1);
}
