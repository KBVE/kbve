//! Ray-traced lighting (Solari) and the one place its Settings toggle is put
//! into effect: the eye's camera, every light's shadow maps, the meshes rays
//! are cast against. The rest of lighting does not branch on it.

use std::sync::atomic::{AtomicBool, Ordering};

use bevy::asset::RenderAssetUsages;
use bevy::mesh::{Indices, PrimitiveTopology, VertexAttributeValues};
use bevy::prelude::*;

static OFFERED: AtomicBool = AtomicBool::new(false);

/// Whether this build and GPU can trace rays, known once the renderer is up.
pub fn offered() -> bool {
    OFFERED.load(Ordering::Relaxed)
}

pub struct SolariPlugin;

impl Plugin for SolariPlugin {
    fn build(&self, _app: &mut App) {
        #[cfg(feature = "solari")]
        traced::build(_app);
    }
}

/// Most triangles Solari takes in one emissive mesh; past it, it panics.
const EMISSIVE_TRIANGLES: usize = 65_535;

/// A copy of `mesh` as Solari takes it: a triangle list of position, normal,
/// UV0 and tangent with `u32` indices. None where it has no normals or is not
/// triangles, or its data is not kept on the CPU.
pub fn traceable(mesh: &Mesh) -> Option<Mesh> {
    if mesh.primitive_topology() != PrimitiveTopology::TriangleList {
        return None;
    }
    let positions = mesh.try_attribute(Mesh::ATTRIBUTE_POSITION).ok()?.clone();
    let normals = mesh.try_attribute(Mesh::ATTRIBUTE_NORMAL).ok()?.clone();
    let count = positions.len();
    if normals.len() != count || count == 0 {
        return None;
    }
    let uvs = mesh.try_attribute(Mesh::ATTRIBUTE_UV_0).ok().cloned();
    let indices = match mesh.try_indices_option().ok()? {
        Some(Indices::U32(at)) => at.clone(),
        Some(Indices::U16(at)) => at.iter().map(|&i| i as u32).collect(),
        None => (0..count as u32).collect(),
    };
    if indices.len() % 3 != 0 || indices.iter().any(|&i| i as usize >= count) {
        return None;
    }
    let mut copy = Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::RENDER_WORLD | RenderAssetUsages::MAIN_WORLD,
    );
    copy.insert_attribute(Mesh::ATTRIBUTE_POSITION, positions);
    copy.insert_attribute(Mesh::ATTRIBUTE_NORMAL, normals);
    copy.insert_indices(Indices::U32(indices));
    let tangents = mesh.try_attribute(Mesh::ATTRIBUTE_TANGENT).ok().cloned();
    match uvs {
        Some(uvs @ VertexAttributeValues::Float32x2(_)) => {
            copy.insert_attribute(Mesh::ATTRIBUTE_UV_0, uvs);
            match tangents {
                Some(tangents @ VertexAttributeValues::Float32x4(_)) => {
                    copy.insert_attribute(Mesh::ATTRIBUTE_TANGENT, tangents)
                }
                _ if copy.generate_tangents().is_ok() => {}
                _ => copy.insert_attribute(Mesh::ATTRIBUTE_TANGENT, vec![[0.0f32; 4]; count]),
            }
        }
        _ => {
            copy.insert_attribute(Mesh::ATTRIBUTE_UV_0, vec![[0.0f32; 2]; count]);
            copy.insert_attribute(Mesh::ATTRIBUTE_TANGENT, vec![[0.0f32; 4]; count]);
        }
    }
    copy.asset_usage = RenderAssetUsages::RENDER_WORLD;
    copy.enable_raytracing = true;
    Some(copy)
}

/// Whether a mesh lit by `material` may be traced: blended surfaces would
/// stop the light they let through, and an emissive one past Solari's
/// triangle limit panics it.
pub fn takes(material: &StandardMaterial, triangles: usize) -> bool {
    let blended = !matches!(material.alpha_mode, AlphaMode::Opaque | AlphaMode::Mask(_));
    let glows = material.emissive != LinearRgba::BLACK;
    !blended && !(glows && triangles > EMISSIVE_TRIANGLES)
}

#[cfg(feature = "solari")]
mod traced {
    use std::sync::atomic::Ordering;

    use bevy::camera::CameraMainTextureUsages;
    use bevy::ecs::component::Mutable;
    use bevy::mesh::skinning::SkinnedMesh;
    use bevy::platform::collections::HashMap;
    use bevy::prelude::*;
    use bevy::render::render_resource::TextureUsages;
    use bevy::render::renderer::RenderDevice;
    use bevy::solari::SolariPlugins;
    use bevy::solari::prelude::{RaytracingMesh3d, SolariLighting};

    use crate::actors::camera::Eye;
    use crate::places::circuit::Circuits;
    use crate::ui::settings::Settings;

    pub(super) fn build(app: &mut App) {
        app.add_plugins(SolariPlugins)
            .init_resource::<Traced>()
            .init_resource::<Copies>()
            .add_systems(Startup, offer)
            .add_systems(
                PostUpdate,
                (
                    switch,
                    (
                        eye,
                        unshadow::<PointLight>,
                        unshadow::<SpotLight>,
                        unshadow::<DirectionalLight>,
                        meshes,
                    ),
                )
                    .chain()
                    .before(bevy::camera::CameraUpdateSystems),
            );
    }

    /// Whether the frame is ray-traced: set, and offered.
    #[derive(Resource, Default, PartialEq)]
    struct Traced(bool);

    /// Each mesh's traceable copy and its triangles, or none where it has none.
    #[derive(Resource, Default)]
    struct Copies(HashMap<AssetId<Mesh>, Option<(Handle<Mesh>, usize)>>);

    /// A light whose shadow maps are off while rays stand in for them.
    #[derive(Component)]
    struct Unshadowed;

    /// A mesh rays are never cast against. Only places wired in circuits are
    /// traced: the whole city was 2.5 s a frame on an M4 Max.
    #[derive(Component)]
    struct Untraced;

    fn offer(device: Res<RenderDevice>) {
        let has = device
            .features()
            .contains(SolariPlugins::required_wgpu_features());
        super::OFFERED.store(has, Ordering::Relaxed);
        info!(
            "solari: ray-traced lighting {}",
            if has { "offered" } else { "not offered" }
        );
    }

    fn switch(set: Option<Res<Settings>>, mut traced: ResMut<Traced>) {
        let on = super::offered() && set.is_some_and(|set| set.ray_tracing);
        if traced.0 != on {
            info!(
                "solari: ray-traced lighting {}",
                if on { "on" } else { "off" }
            );
        }
        traced.set_if_neq(Traced(on));
    }

    fn eye(
        traced: Res<Traced>,
        mut commands: Commands,
        eyes: Query<(Entity, Has<SolariLighting>), With<Eye>>,
    ) {
        for (entity, lit) in &eyes {
            match (traced.0, lit) {
                (true, false) => {
                    commands.entity(entity).insert((
                        SolariLighting::default(),
                        CameraMainTextureUsages::default().with(TextureUsages::STORAGE_BINDING),
                    ));
                }
                (false, true) => {
                    commands
                        .entity(entity)
                        .remove::<SolariLighting>()
                        .insert(CameraMainTextureUsages::default());
                }
                _ => {}
            }
        }
    }

    trait Shadowed {
        fn maps(&mut self) -> &mut bool;
    }

    impl Shadowed for PointLight {
        fn maps(&mut self) -> &mut bool {
            &mut self.shadow_maps_enabled
        }
    }

    impl Shadowed for SpotLight {
        fn maps(&mut self) -> &mut bool {
            &mut self.shadow_maps_enabled
        }
    }

    impl Shadowed for DirectionalLight {
        fn maps(&mut self) -> &mut bool {
            &mut self.shadow_maps_enabled
        }
    }

    /// Shadow maps off while traced, whatever turns them on; back on after
    /// for the lights that had them.
    fn unshadow<L: Component<Mutability = Mutable> + Shadowed>(
        traced: Res<Traced>,
        mut commands: Commands,
        mut lights: Query<(Entity, &mut L, Has<Unshadowed>)>,
    ) {
        if !traced.0 && !traced.is_changed() {
            return;
        }
        for (entity, mut light, had) in &mut lights {
            let maps = *light.bypass_change_detection().maps();
            match (traced.0, maps, had) {
                (true, true, _) => {
                    *light.maps() = false;
                    if !had {
                        commands.entity(entity).insert(Unshadowed);
                    }
                }
                (false, _, true) => {
                    *light.maps() = true;
                    commands.entity(entity).remove::<Unshadowed>();
                }
                _ => {}
            }
        }
    }

    #[allow(clippy::too_many_arguments, clippy::type_complexity)]
    fn meshes(
        traced: Res<Traced>,
        mut commands: Commands,
        mut copies: ResMut<Copies>,
        mut assets: ResMut<Assets<Mesh>>,
        materials: Res<Assets<StandardMaterial>>,
        untraced: Query<
            (
                Entity,
                &Mesh3d,
                &MeshMaterial3d<StandardMaterial>,
                Has<SkinnedMesh>,
            ),
            (Without<RaytracingMesh3d>, Without<Untraced>),
        >,
        traced_ones: Query<Entity, Or<(With<RaytracingMesh3d>, With<Untraced>)>>,
        parents: Query<&ChildOf>,
        wired: Query<(), With<Circuits>>,
    ) {
        if !traced.0 {
            if traced.is_changed() {
                for entity in &traced_ones {
                    commands
                        .entity(entity)
                        .remove::<(RaytracingMesh3d, Untraced)>();
                }
                copies.0.clear();
            }
            return;
        }
        for (entity, mesh, material, skinned) in &untraced {
            if !parents.iter_ancestors(entity).any(|up| wired.contains(up)) {
                commands.entity(entity).insert(Untraced);
                continue;
            }
            let Some(material) = materials.get(&material.0) else {
                continue;
            };
            let copy = match copies.0.get(&mesh.id()) {
                Some(copy) => copy.clone(),
                None => {
                    let Some(source) = assets.get(&mesh.0) else {
                        continue;
                    };
                    let copy = super::traceable(source).map(|copy| {
                        let triangles = copy.indices().map_or(0, |at| at.len() / 3);
                        (assets.add(copy), triangles)
                    });
                    copies.0.insert(mesh.id(), copy.clone());
                    copy
                }
            };
            match copy {
                Some((copy, triangles)) if !skinned && super::takes(material, triangles) => {
                    commands.entity(entity).insert(RaytracingMesh3d(copy));
                }
                _ => {
                    commands.entity(entity).insert(Untraced);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn quad(indices: Option<Indices>) -> Mesh {
        let mut mesh = Mesh::new(
            PrimitiveTopology::TriangleList,
            RenderAssetUsages::default(),
        );
        mesh.insert_attribute(
            Mesh::ATTRIBUTE_POSITION,
            vec![
                [0.0f32, 0.0, 0.0],
                [1.0, 0.0, 0.0],
                [1.0, 1.0, 0.0],
                [0.0, 1.0, 0.0],
            ],
        );
        mesh.insert_attribute(Mesh::ATTRIBUTE_NORMAL, vec![[0.0f32, 0.0, 1.0]; 4]);
        mesh.insert_attribute(Mesh::ATTRIBUTE_COLOR, vec![[1.0f32; 4]; 4]);
        if let Some(indices) = indices {
            mesh.insert_indices(indices);
        }
        mesh
    }

    #[test]
    fn a_mesh_is_copied_as_solari_takes_it() {
        for indices in [
            Indices::U16(vec![0, 1, 2, 0, 2, 3]),
            Indices::U32(vec![0, 1, 2, 0, 2, 3]),
        ] {
            let copy = traceable(&quad(Some(indices))).unwrap();
            for wanted in [
                Mesh::ATTRIBUTE_POSITION,
                Mesh::ATTRIBUTE_NORMAL,
                Mesh::ATTRIBUTE_UV_0,
                Mesh::ATTRIBUTE_TANGENT,
            ] {
                assert!(copy.contains_attribute(wanted));
            }
            assert!(!copy.contains_attribute(Mesh::ATTRIBUTE_COLOR));
            assert!(matches!(copy.try_indices(), Ok(Indices::U32(at)) if at.len() == 6));
            assert!(copy.enable_raytracing);
        }
    }

    #[test]
    fn lines_and_meshes_without_normals_are_not_traced() {
        let mut lines = Mesh::new(PrimitiveTopology::LineList, RenderAssetUsages::default());
        lines.insert_attribute(Mesh::ATTRIBUTE_POSITION, vec![[0.0f32; 3]; 2]);
        lines.insert_attribute(Mesh::ATTRIBUTE_NORMAL, vec![[0.0f32, 1.0, 0.0]; 2]);
        assert!(traceable(&lines).is_none());
        let mut bare = quad(None);
        bare.remove_attribute(Mesh::ATTRIBUTE_NORMAL);
        assert!(traceable(&bare).is_none());
        assert!(traceable(&quad(Some(Indices::U32(vec![0, 1, 9])))).is_none());
        assert!(traceable(&quad(None)).is_none());
    }

    #[test]
    fn glass_and_great_glowing_meshes_are_left_out() {
        let solid = StandardMaterial::default();
        assert!(takes(&solid, 1_000_000));
        let glass = StandardMaterial {
            alpha_mode: AlphaMode::Blend,
            ..default()
        };
        assert!(!takes(&glass, 2));
        let lamp = StandardMaterial {
            emissive: LinearRgba::rgb(4.0, 3.0, 2.0),
            ..default()
        };
        assert!(takes(&lamp, EMISSIVE_TRIANGLES));
        assert!(!takes(&lamp, EMISSIVE_TRIANGLES + 1));
    }
}
