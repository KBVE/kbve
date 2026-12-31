//! The sky closed over while it rains or snows, and the far view lost in it
//! (`overcast.wesl`): drawn over the sky, the sea and all that is solid, and
//! under what lets light through. In fair weather it is not drawn.

use bevy::asset::{RenderAssetUsages, uuid_handle};
use bevy::camera::visibility::NoFrustumCulling;
use bevy::light::{NotShadowCaster, NotShadowReceiver};
use bevy::mesh::{MeshVertexBufferLayoutRef, PrimitiveTopology};
use bevy::pbr::{Material, MaterialPipeline, MaterialPipelineKey, MaterialPlugin};
use bevy::prelude::*;
use bevy::render::render_resource::{
    AsBindGroup, CompareFunction, RenderPipelineDescriptor, SpecializedMeshPipelineError,
};
use bevy::render::storage::ShaderBuffer;
use bevy::shader::ShaderRef;

use super::falling::{FALLING, Falling};

pub struct OvercastPlugin;

impl Plugin for OvercastPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins(MaterialPlugin::<Overcast>::default())
            .add_systems(Startup, (compile, spawn))
            .add_systems(PostUpdate, show);
    }
}

const SHADER: Handle<Shader> = uuid_handle!("d4a81e57-06cb-4f92-b7e3-19f5c2780a6d");

#[derive(Asset, AsBindGroup, TypePath, Clone)]
struct Overcast {
    #[storage(0, read_only)]
    falling: Handle<ShaderBuffer>,
}

impl Material for Overcast {
    fn vertex_shader() -> ShaderRef {
        SHADER.into()
    }

    fn fragment_shader() -> ShaderRef {
        SHADER.into()
    }

    fn alpha_mode(&self) -> AlphaMode {
        AlphaMode::Premultiplied
    }

    /// After the planet's ball, the cloud dome and the sea, and before all
    /// else that lets light through.
    fn depth_bias(&self) -> f32 {
        -1.0e6
    }

    fn enable_prepass() -> bool {
        false
    }

    fn enable_shadows() -> bool {
        false
    }

    fn specialize(
        _: &MaterialPipeline,
        descriptor: &mut RenderPipelineDescriptor,
        layout: &MeshVertexBufferLayoutRef,
        _: MaterialPipelineKey<Self>,
    ) -> Result<(), SpecializedMeshPipelineError> {
        descriptor.primitive.cull_mode = None;
        descriptor.vertex.buffers = vec![
            layout
                .0
                .get_layout(&[Mesh::ATTRIBUTE_POSITION.at_shader_location(0)])?,
        ];
        if let Some(depth) = descriptor.depth_stencil.as_mut() {
            depth.depth_compare = Some(CompareFunction::Always);
        }
        Ok(())
    }
}

#[derive(Component)]
struct Lid;

fn compile(mut shaders: ResMut<Assets<Shader>>) {
    let _ = shaders.insert(
        &SHADER,
        Shader::from_wesl(
            include_str!("overcast.wesl"),
            "rentearth/weathering/overcast.wesl".to_owned(),
        ),
    );
}

fn spawn(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<Overcast>>,
) {
    let screen = Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::RENDER_WORLD,
    )
    .with_inserted_attribute(
        Mesh::ATTRIBUTE_POSITION,
        vec![[-1.0, -1.0, 0.5], [3.0, -1.0, 0.5], [-1.0, 3.0, 0.5]],
    );
    commands.spawn((
        Lid,
        Mesh3d(meshes.add(screen)),
        MeshMaterial3d(materials.add(Overcast { falling: FALLING })),
        Visibility::Hidden,
        NoFrustumCulling,
        NotShadowCaster,
        NotShadowReceiver,
    ));
}

fn show(falling: Res<Falling>, mut lids: Query<&mut Visibility, With<Lid>>) {
    for mut seen in &mut lids {
        seen.set_if_neq(match falling.murk > 0.0 {
            true => Visibility::Visible,
            false => Visibility::Hidden,
        });
    }
}
