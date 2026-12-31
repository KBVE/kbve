//! Every pipeline the renderer is asked to compile, with when, off unless
//! `RAREICON_PIPELINES` is set. A pipeline first asked for in play compiles
//! on the render thread -- macOS has no asynchronous compilation -- and the
//! frame waits seconds for it; this names what the loading cover missed.

use bevy::prelude::*;
use bevy::render::render_resource::{PipelineCache, PipelineDescriptor};
use bevy::render::{Render, RenderApp, RenderSystems};
use bevy::shader::ShaderDefVal;

pub struct PipelinesPlugin;

impl Plugin for PipelinesPlugin {
    fn build(&self, app: &mut App) {
        if super::asked("pipelines").is_none() {
            return;
        }
        if let Some(render_app) = app.get_sub_app_mut(RenderApp) {
            render_app.add_systems(Render, name.in_set(RenderSystems::Cleanup));
        }
    }
}

fn name(
    cache: Res<PipelineCache>,
    mut seen: Local<usize>,
    mut began: Local<Option<std::time::Instant>>,
) {
    let began = *began.get_or_insert_with(std::time::Instant::now);
    let pipelines: Vec<_> = cache.pipelines().collect();
    for pipeline in &pipelines[(*seen).min(pipelines.len())..] {
        // The fragment's, as the vertex shader is often bevy's own for any
        // material, and its defs, as those are what tell one variant from
        // another of the same material.
        let (label, shader, defs) = match &pipeline.descriptor {
            PipelineDescriptor::RenderPipelineDescriptor(render) => {
                let (shader, defs) = render.fragment.as_ref().map_or(
                    (&render.vertex.shader, &render.vertex.shader_defs),
                    |fragment| (&fragment.shader, &fragment.shader_defs),
                );
                (render.label.clone().unwrap_or_default(), shader, defs)
            }
            PipelineDescriptor::ComputePipelineDescriptor(compute) => (
                compute.label.clone().unwrap_or_default(),
                &compute.shader,
                &compute.shader_defs,
            ),
            PipelineDescriptor::MeshPipelineDescriptor(mesh) => {
                let (shader, defs) = mesh
                    .fragment
                    .as_ref()
                    .map_or((&mesh.mesh.shader, &mesh.mesh.shader_defs), |fragment| {
                        (&fragment.shader, &fragment.shader_defs)
                    });
                (mesh.label.clone().unwrap_or_default(), shader, defs)
            }
        };
        let defs: Vec<_> = defs
            .iter()
            .map(|def| match def {
                ShaderDefVal::Bool(name, true) => name.to_string(),
                ShaderDefVal::Bool(name, false) => format!("!{name}"),
                ShaderDefVal::Int(name, value) => format!("{name}={value}"),
                ShaderDefVal::UInt(name, value) => format!("{name}={value}"),
            })
            .collect();
        let shader = shader
            .path()
            .map_or_else(|| shader.id().to_string(), ToString::to_string);
        info!(
            "pipeline {:.1}s: {label} ({shader}) [{}]",
            began.elapsed().as_secs_f32(),
            defs.join(" ")
        );
    }
    *seen = pipelines.len();
}
