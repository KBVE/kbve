//! Shadows -- every character's and creature's -- drawn at their feet in the
//! scene with the material the game keeps on each silhouette: what the flat
//! view sheared across the screen from the feet lies on the ground here, the
//! same way round on screen.

use bevy::mesh::{MeshTag, MeshVertexBufferLayoutRef};
use bevy::pbr::{Material, MaterialPipeline, MaterialPipelineKey, MaterialPlugin};
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use bevy::render::render_resource::{
    AsBindGroup, RenderPipelineDescriptor, SpecializedMeshPipelineError,
};
use bevy::shader::ShaderRef;

use super::table::Table;
use super::{Headings, on_the_grid_heading, standing_of};
use crate::actor::shadow::{Ink, SHADER, ShadowMaterial, Shape};
use crate::world::wade::Wading;

pub struct ShadowPlugin;

impl Plugin for ShadowPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins(MaterialPlugin::<InkMaterial>::default())
            .init_resource::<Cast>()
            .init_resource::<Inks>()
            .add_systems(Startup, rehearse)
            .add_systems(PostUpdate, cast.in_set(super::Placing));
    }
}

/// Nobody stands under the menu to cast one, so the first body to arrive
/// compiled it, on the frame it arrived.
fn rehearse(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut quads: ResMut<crate::actor::shadow::ShadowQuads>,
    mut materials: ResMut<Assets<InkMaterial>>,
    rehearsing: Option<Res<crate::rehearse::Rehearsing>>,
) {
    let quad = quads.of(&mut meshes, 64, 48);
    crate::rehearse::stage(
        &mut commands,
        rehearsing.as_deref(),
        quad,
        materials.add(InkMaterial {
            sheet: Handle::default(),
            table: super::table::TABLE,
        }),
    );
}

/// Every shadow of a sheet: its cell, slant and ink are its row of
/// [`super::table`], read by its [`MeshTag`].
#[derive(Asset, TypePath, AsBindGroup, Clone)]
pub struct InkMaterial {
    #[texture(3)]
    #[sampler(4)]
    sheet: Handle<Image>,
    #[texture(5, sample_type = "u_int")]
    table: Handle<Image>,
}

impl Material for InkMaterial {
    fn vertex_shader() -> ShaderRef {
        SHADER.into()
    }

    fn fragment_shader() -> ShaderRef {
        SHADER.into()
    }

    fn alpha_mode(&self) -> AlphaMode {
        AlphaMode::Blend
    }

    fn specialize(
        _pipeline: &MaterialPipeline,
        descriptor: &mut RenderPipelineDescriptor,
        _layout: &MeshVertexBufferLayoutRef,
        _key: MaterialPipelineKey<Self>,
    ) -> Result<(), SpecializedMeshPipelineError> {
        descriptor.primitive.cull_mode = None;
        Ok(())
    }
}

/// One [`InkMaterial`] a sheet.
#[derive(Resource, Default)]
struct Inks(HashMap<AssetId<Image>, Handle<InkMaterial>>);

/// Silhouette to what draws it, and the drawn shadow's row.
#[derive(Resource, Default)]
struct Cast(HashMap<Entity, (Entity, u32)>);

/// A silhouette's ink as its row: the cell, the slant, the ink as four linear
/// bytes, and how far up its caster the water comes.
fn row(ink: &ShadowMaterial, depth: f32) -> super::table::Row {
    let [r, g, b, a] = ink
        .ink
        .to_array()
        .map(|c| (c.clamp(0.0, 1.0) * 255.0).round() as u8);
    let [cx, cy, cz, cw] = ink.cell.to_array().map(f32::to_bits);
    [
        cx,
        cy,
        cz,
        cw,
        ink.throw.x.to_bits(),
        ink.throw.y.to_bits(),
        u32::from_le_bytes([r, g, b, a]),
        depth.to_bits(),
    ]
}

#[allow(clippy::too_many_arguments)]
fn cast(
    mut commands: Commands,
    mut cast: ResMut<Cast>,
    mut table: ResMut<Table>,
    (shadows, mut sheets, mut materials): (
        Res<Assets<ShadowMaterial>>,
        ResMut<Inks>,
        ResMut<Assets<InkMaterial>>,
    ),
    inks: Query<(Entity, &Ink, &Shape, &GlobalTransform, &InheritedVisibility)>,
    parents: Query<&ChildOf>,
    places: Query<&GlobalTransform>,
    storeys: Query<&rareicon_world::structures::Storey>,
    headings: Res<Headings>,
    wading: Query<&Wading>,
    looking: Query<&crate::actor::camera::CameraAnchor>,
    mut placed: Query<
        (
            &mut Transform,
            &mut Visibility,
            &mut Mesh3d,
            &mut MeshMaterial3d<InkMaterial>,
        ),
        Without<Ink>,
    >,
) {
    cast.0.retain(|ink, (drawn, slot)| {
        let keep = inks.contains(*ink);
        if !keep {
            table.give(*slot);
            commands.entity(*drawn).despawn();
        }
        keep
    });
    let looking = looking.iter().next().map(|anchor| anchor.0);
    let far = super::cards::FAR * super::cards::FAR;
    for (ink, material, shape, at, seen) in &inks {
        let off = !seen.get()
            || looking
                .is_some_and(|looking| looking.distance_squared(at.translation().truncate()) > far);
        if off {
            if let Some((drawn, _)) = cast.0.get(&ink)
                && let Ok((_, mut visibility, ..)) = placed.get_mut(*drawn)
            {
                visibility.set_if_neq(Visibility::Hidden);
            }
            continue;
        }
        let Some(shadow) = shadows.get(&material.0) else {
            continue;
        };
        let material = sheets
            .0
            .entry(shadow.sheet.id())
            .or_insert_with(|| {
                materials.add(InkMaterial {
                    sheet: shadow.sheet.clone(),
                    table: super::table::TABLE,
                })
            })
            .clone();
        // At the feet: the flat view lifts its ink to where the feet are
        // drawn up the cell, and here they are drawn on the ground.
        let feet = super::cards::foot_of(ink, &parents, &places)
            .map_or(at.translation(), |foot| foot.translation());
        let wanted = Transform::from_translation(on_the_grid_heading(
            standing_of(feet.truncate(), ink, &parents, &storeys),
            super::cards::heading_of(ink, &parents, &headings),
        ));
        let depth = wading_of(ink, &parents, &wading);
        let visible = Visibility::Inherited;
        match cast
            .0
            .get(&ink)
            .and_then(|(drawn, slot)| Some((*slot, placed.get_mut(*drawn).ok()?)))
        {
            Some((slot, (mut transform, mut visibility, mut mesh, mut drawn_with))) => {
                table.write(slot, row(shadow, depth));
                if *transform != wanted {
                    *transform = wanted;
                }
                if *visibility != visible {
                    *visibility = visible;
                }
                if mesh.0 != shape.0 {
                    mesh.0 = shape.0.clone();
                }
                if drawn_with.0 != material {
                    drawn_with.0 = material;
                }
            }
            None => {
                let Some(slot) = table.take() else {
                    continue;
                };
                table.write(slot, row(shadow, depth));
                let drawn = commands
                    .spawn((
                        Mesh3d(shape.0.clone()),
                        MeshMaterial3d(material),
                        MeshTag::new(slot),
                        wanted,
                        visible,
                    ))
                    .id();
                cast.0.insert(ink, (drawn, slot));
            }
        }
    }
}

/// How far up a silhouette's caster the water comes: the caster wades, not
/// the silhouette.
fn wading_of(mut at: Entity, parents: &Query<&ChildOf>, wading: &Query<&Wading>) -> f32 {
    loop {
        if let Ok(wading) = wading.get(at) {
            return wading.depth;
        }
        match parents.get(at) {
            Ok(parent) => at = parent.parent(),
            Err(_) => return 0.0,
        }
    }
}
