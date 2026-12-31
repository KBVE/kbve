//! Bevy's forward decal, but depth tested: Bevy's draws over all within its
//! fade of the quad, the feet standing on it too.

use bevy::mesh::MeshVertexBufferLayoutRef;
use bevy::pbr::decal::ForwardDecalMaterialExtUniform;
use bevy::pbr::{
    ExtendedMaterial, MaterialExtension, MaterialExtensionKey, MaterialExtensionPipeline,
    MaterialPlugin,
};
use bevy::prelude::*;
use bevy::render::render_asset::RenderAssets;
use bevy::render::render_resource::{
    AsBindGroup, AsBindGroupShaderType, RenderPipelineDescriptor, SpecializedMeshPipelineError,
};
use bevy::render::texture::GpuImage;

pub struct DecalPlugin;

impl Plugin for DecalPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins(MaterialPlugin::<DecalMaterial>::default());
    }
}

pub type DecalMaterial = ExtendedMaterial<StandardMaterial, Laid>;

/// Fades over `fade` metres into what is under it, as Bevy's does.
#[derive(Asset, AsBindGroup, TypePath, Clone, Debug)]
#[uniform(200, ForwardDecalMaterialExtUniform)]
pub struct Laid {
    pub fade: f32,
}

impl AsBindGroupShaderType<ForwardDecalMaterialExtUniform> for Laid {
    fn as_bind_group_shader_type(
        &self,
        _images: &RenderAssets<GpuImage>,
    ) -> ForwardDecalMaterialExtUniform {
        ForwardDecalMaterialExtUniform {
            inv_depth_fade_factor: 1.0 / self.fade.max(0.001),
        }
    }
}

impl MaterialExtension for Laid {
    fn enable_oit() -> bool {
        false
    }

    fn enable_prepass() -> bool {
        false
    }

    fn enable_shadows() -> bool {
        false
    }

    fn specialize(
        _pipeline: &MaterialExtensionPipeline,
        descriptor: &mut RenderPipelineDescriptor,
        _layout: &MeshVertexBufferLayoutRef,
        _key: MaterialExtensionKey<Self>,
    ) -> Result<(), SpecializedMeshPipelineError> {
        descriptor.vertex.shader_defs.push("FORWARD_DECAL".into());
        if let Some(fragment) = &mut descriptor.fragment {
            fragment.shader_defs.push("FORWARD_DECAL".into());
        }
        Ok(())
    }
}
