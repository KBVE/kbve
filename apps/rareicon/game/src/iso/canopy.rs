//! Trees, stood up at their feet in the scene with the mesh and material the
//! game keeps on each: the crown stands on a card facing the camera, and what
//! lies on the ground -- the pool and the thrown shade -- lies on the ground.
//! Seasons, leaves, wood, wind and felling are `scenery::canopy`'s.

use bevy::platform::collections::HashMap;
use bevy::prelude::*;

use super::{on_the_grid, standing};
use crate::scenery::canopy::{CanopyMaterial, Form, Paint};

pub struct CanopyPlugin;

impl Plugin for CanopyPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Stood>()
            .add_systems(PostUpdate, stand.in_set(super::Placing));
    }
}

/// Tree to what draws it.
#[derive(Resource, Default)]
struct Stood(HashMap<Entity, Entity>);

/// What has changed how a tree is drawn: it was every tree every frame.
type Redrawn = Or<(
    Changed<Form>,
    Changed<Paint>,
    Changed<GlobalTransform>,
    Changed<InheritedVisibility>,
)>;

#[allow(clippy::too_many_arguments)]
fn stand(
    mut commands: Commands,
    mut stood: ResMut<Stood>,
    trees: Query<(
        Entity,
        &Form,
        &Paint,
        &GlobalTransform,
        &InheritedVisibility,
    )>,
    redrawn: Query<Entity, (With<Form>, Redrawn)>,
    (mut forms, mut paints): (RemovedComponents<Form>, RemovedComponents<Paint>),
    (mut grid, mut due): (Local<Option<f32>>, Local<Vec<Entity>>),
    mut placed: Query<
        (
            &mut Transform,
            &mut Mesh3d,
            &mut MeshMaterial3d<CanopyMaterial>,
            &mut Visibility,
        ),
        Without<Form>,
    >,
) {
    for tree in forms.read().chain(paints.read()) {
        if !trees.contains(tree)
            && let Some(drawn) = stood.0.remove(&tree)
        {
            commands.entity(drawn).despawn();
        }
    }
    // Every tree again when the zoom moves the grid they are snapped to.
    let fine = super::fine();
    let all = grid.replace(fine) != Some(fine);
    due.clear();
    match all {
        true => due.extend(trees.iter().map(|(tree, ..)| tree)),
        false => due.extend(redrawn.iter()),
    }
    for (tree, form, paint, at, seen) in due.iter().filter_map(|tree| trees.get(*tree).ok()) {
        let wanted =
            Transform::from_translation(on_the_grid(standing(at.translation().truncate())));
        let shown = if seen.get() {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        };
        match stood
            .0
            .get(&tree)
            .and_then(|drawn| placed.get_mut(*drawn).ok())
        {
            Some((mut transform, mut mesh, mut material, mut visible)) => {
                if *transform != wanted {
                    *transform = wanted;
                }
                if mesh.0 != form.0 {
                    mesh.0 = form.0.clone();
                }
                if material.0 != paint.0 {
                    material.0 = paint.0.clone();
                }
                if *visible != shown {
                    *visible = shown;
                }
            }
            None => {
                let drawn = commands
                    .spawn((
                        Mesh3d(form.0.clone()),
                        MeshMaterial3d(paint.0.clone()),
                        wanted,
                        shown,
                    ))
                    .id();
                stood.0.insert(tree, drawn);
            }
        }
    }
}
