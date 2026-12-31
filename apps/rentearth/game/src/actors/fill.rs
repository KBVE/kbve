//! People kept readable in shade, against the sun and by night: a soft light
//! from the eye on them alone, in one pass after the deferred lighting.
//! Their materials are marked by being out of the fog, which the game has
//! none of and the G-buffer keeps a bit for.

use bevy::asset::uuid_handle;
use bevy::core_pipeline::FullscreenShader;
use bevy::core_pipeline::core_3d::main_opaque_pass_3d;
use bevy::core_pipeline::prepass::ViewPrepassTextures;
use bevy::core_pipeline::schedule::{Core3d, Core3dSystems};
use bevy::mesh::skinning::SkinnedMesh;
use bevy::pbr::deferred::deferred_lighting;
use bevy::pbr::{ExtendedMaterial, MaterialExtension};
use bevy::prelude::*;
use bevy::render::extract_component::{
    ComponentUniforms, DynamicUniformIndex, ExtractComponent, ExtractComponentPlugin,
    UniformComponentPlugin,
};
use bevy::render::render_resource::binding_types::{texture_2d, texture_depth_2d, uniform_buffer};
use bevy::render::render_resource::*;
use bevy::render::renderer::{RenderContext, ViewQuery};
use bevy::render::view::{ExtractedView, ViewTarget, ViewUniform, ViewUniformOffset, ViewUniforms};
use bevy::render::{Render, RenderApp, RenderStartup, RenderSystems};

use crate::actors::camera::Eye;
use crate::actors::people::baked::Bones;
use crate::actors::vat::Vat;
use crate::world::planet::Globe;
use crate::world::sky::{Day, Roofed};

pub struct FillPlugin;

impl Plugin for FillPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins((
            ExtractComponentPlugin::<Fill>::default(),
            UniformComponentPlugin::<Fill>::default(),
        ))
        .add_systems(Startup, compile)
        .add_systems(Update, follow)
        .add_systems(PostUpdate, (mark_posed, mark::<Bones>, mark::<Vat>));
        let Some(render) = app.get_sub_app_mut(RenderApp) else {
            return;
        };
        render
            .add_systems(RenderStartup, lay_out)
            .add_systems(Render, prepare.in_set(RenderSystems::Prepare))
            .add_systems(
                Core3d,
                draw.after(deferred_lighting)
                    .after(crate::places::baked::Glowed)
                    .before(main_opaque_pass_3d)
                    .in_set(Core3dSystems::MainPass),
            );
    }
}

const SHADER: Handle<Shader> = uuid_handle!("4d0b9e27-7c15-4fa8-b6d1-93e8f2a05c7b");

fn compile(mut shaders: ResMut<Assets<Shader>>) {
    let _ = shaders.insert(
        &SHADER,
        Shader::from_wesl(include_str!("fill.wesl"), "rentearth/fill.wesl".to_owned()),
    );
}

#[allow(clippy::type_complexity)]
fn mark_posed(
    posed: Query<
        &MeshMaterial3d<StandardMaterial>,
        (With<SkinnedMesh>, Changed<MeshMaterial3d<StandardMaterial>>),
    >,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    for material in &posed {
        if materials.get(material).is_some_and(|m| m.fog_enabled)
            && let Some(mut material) = materials.get_mut(material)
        {
            material.fog_enabled = false;
        }
    }
}

type Extended<E> = ExtendedMaterial<StandardMaterial, E>;

fn mark<E: MaterialExtension>(
    drawn: Query<&MeshMaterial3d<Extended<E>>, Changed<MeshMaterial3d<Extended<E>>>>,
    materials: Option<ResMut<Assets<Extended<E>>>>,
) {
    let Some(mut materials) = materials else {
        return;
    };
    for material in &drawn {
        if materials.get(material).is_some_and(|m| m.base.fog_enabled)
            && let Some(mut material) = materials.get_mut(material)
        {
            material.base.fog_enabled = false;
        }
    }
}

/// What `fill.wesl` reads: the light laid on them, as it is seen.
#[derive(Component, ExtractComponent, ShaderType, Clone, Copy, Default, PartialEq, Debug)]
#[extract_app(RenderApp)]
struct Fill {
    soft: Vec4,
    rim: Vec4,
}

const BY_DAY: Fill = Fill {
    soft: Vec4::new(0.36, 0.38, 0.42, 0.0),
    rim: Vec4::new(0.05, 0.055, 0.065, 0.0),
};
const BY_NIGHT: Fill = Fill {
    soft: Vec4::new(0.24, 0.27, 0.33, 0.0),
    rim: Vec4::new(0.03, 0.036, 0.05, 0.0),
};
const ON_OCHRE: Vec4 = Vec4::new(1.15, 1.0, 0.8, 0.0);

/// The share of it left under a roof, where all else is dimmer too.
const UNDER_ROOF: f32 = 0.5;

fn fill(light: f32, roofed: f32, ochre: bool) -> Fill {
    let share = 1.0 - (1.0 - UNDER_ROOF) * roofed;
    let tint = match ochre {
        true => ON_OCHRE,
        false => Vec4::ONE,
    } * share;
    Fill {
        soft: BY_NIGHT.soft.lerp(BY_DAY.soft, light) * tint,
        rim: BY_NIGHT.rim.lerp(BY_DAY.rim, light) * tint,
    }
}

fn follow(
    mut commands: Commands,
    day: Res<Day>,
    roofed: Res<Roofed>,
    globe: Option<Res<Globe>>,
    mut eyes: Query<(Entity, Option<&mut Fill>), With<Eye>>,
) {
    // In steps, so it is not written each frame.
    let step = |of: f32| (of * 64.0).round() / 64.0;
    let wanted = fill(
        step(day.light()),
        step(roofed.0),
        globe.is_some_and(|globe| globe.body != 0),
    );
    for (eye, held) in &mut eyes {
        match held {
            Some(mut held) => {
                held.set_if_neq(wanted);
            }
            None => {
                commands.entity(eye).insert(wanted);
            }
        }
    }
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
            "fill_layout",
            &BindGroupLayoutEntries::sequential(
                ShaderStages::FRAGMENT,
                (
                    uniform_buffer::<ViewUniform>(true),
                    texture_2d(TextureSampleType::Uint),
                    texture_depth_2d(),
                    uniform_buffer::<Fill>(true),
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
    eyes: Query<&ExtractedView, With<Fill>>,
) {
    let (Some(mut laid), Ok(eye)) = (laid, eyes.single()) else {
        return;
    };
    let format = eye.target_format;
    if laid.pipeline.is_some_and(|(of, _)| of == format) {
        return;
    }
    let id = cache.queue_render_pipeline(RenderPipelineDescriptor {
        label: Some("fill".into()),
        layout: vec![laid.layout.clone()],
        vertex: laid.fullscreen.to_vertex_state(),
        fragment: Some(FragmentState {
            shader: SHADER,
            targets: vec![Some(ColorTargetState {
                format,
                // Less of it where they are lit already.
                blend: Some(BlendState {
                    color: BlendComponent {
                        src_factor: BlendFactor::OneMinusDst,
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

fn draw(
    view: ViewQuery<(
        &ViewTarget,
        &ViewPrepassTextures,
        &ViewUniformOffset,
        &DynamicUniformIndex<Fill>,
    )>,
    laid: Res<Laid>,
    cache: Res<PipelineCache>,
    views: Res<ViewUniforms>,
    fills: Res<ComponentUniforms<Fill>>,
    mut ctx: RenderContext,
) {
    let (target, textures, offset, index) = view.into_inner();
    let Some(pipeline) = laid
        .pipeline
        .and_then(|(_, id)| cache.get_render_pipeline(id))
    else {
        return;
    };
    let (Some(gbuffer), Some(depths), Some(views), Some(fills)) = (
        textures.deferred_view(),
        textures.depth_only_view(),
        views.uniforms.binding(),
        fills.uniforms().binding(),
    ) else {
        return;
    };
    let group = ctx.render_device().create_bind_group(
        "fill",
        &cache.get_bind_group_layout(&laid.layout),
        &BindGroupEntries::sequential((views, gbuffer, depths, fills)),
    );
    let mut pass = ctx.begin_tracked_render_pass(RenderPassDescriptor {
        label: Some("fill"),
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

    #[test]
    fn only_those_posed_are_marked() {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default()))
            .init_asset::<StandardMaterial>()
            .add_systems(Update, mark_posed);
        let mut made = app.world_mut().resource_mut::<Assets<StandardMaterial>>();
        let (person, wall) = (made.add(Color::BLACK), made.add(Color::BLACK));
        app.world_mut()
            .spawn((SkinnedMesh::default(), MeshMaterial3d(person.clone())));
        app.world_mut().spawn(MeshMaterial3d(wall.clone()));
        app.update();
        let made = app.world().resource::<Assets<StandardMaterial>>();
        assert!(!made.get(&person).unwrap().fog_enabled);
        assert!(made.get(&wall).unwrap().fog_enabled);
    }

    #[test]
    fn there_is_less_of_it_by_night_and_under_a_roof() {
        assert_eq!(fill(1.0, 0.0, false), BY_DAY);
        assert!(fill(0.0, 0.0, false).soft.x < fill(0.5, 0.0, true).soft.x);
        assert!(fill(1.0, 1.0, false).soft.x < BY_DAY.soft.x);
    }
}
