//! Every material drawn once under the loading cover, so a browser compiles
//! its pipeline there rather than stalling on the frame the thing is first seen.

use bevy::camera::visibility::NoFrustumCulling;
use bevy::prelude::*;

/// A material staged under the cover, and the frame it was staged on.
#[derive(Component)]
pub struct Rehearsal {
    staged: u32,
    shown: Option<u32>,
}

/// Far under the ground, past the camera's far plane: queued and compiled for
/// like anything in sight, and clipped before a pixel of it is drawn. Not a
/// speck of a scale, which a shader placing its vertices by hand ignores.
const OUT_OF_SIGHT: Vec3 = Vec3::new(0.0, -10_000.0, 0.0);

/// Frames hidden before showing. Bevy skips specialising an entity whose mesh
/// is not prepared yet and does not come back to it, and a rehearsal is spawned
/// on the frame its mesh is made; turning visible is what makes it ask again.
const RAISE_AT: u32 = 10;

/// Frames shown before the cover may lift: compiling falls on the frame after
/// the one that asks.
const SHOWN_FOR: u32 = 3;

/// Frames counted, and how many rehearsals are still to be shown long enough.
#[derive(Resource, Default)]
pub struct Rehearsing {
    frames: u32,
    waiting: usize,
}

impl Rehearsing {
    /// Every rehearsal staged so far shown long enough to have compiled: one
    /// staged late, once its material had loaded, holds the cover until it
    /// has, rather than being left hidden and compiled on first sight.
    pub fn done(&self) -> bool {
        self.frames >= RAISE_AT + SHOWN_FOR && self.waiting == 0
    }
}

pub struct RehearsePlugin;

impl Plugin for RehearsePlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Rehearsing>().add_systems(Update, raise);
    }
}

/// The mesh and material must be the ones play draws with: a pipeline is
/// keyed on the vertex layout and alpha mode, so a stand-in compiles another.
pub fn stage<M: Material>(
    commands: &mut Commands,
    rehearsing: Option<&Rehearsing>,
    mesh: Handle<Mesh>,
    material: Handle<M>,
) {
    commands.spawn((
        Rehearsal {
            staged: rehearsing.map_or(0, |rehearsing| rehearsing.frames),
            shown: None,
        },
        Mesh3d(mesh),
        MeshMaterial3d(material),
        Transform::from_translation(OUT_OF_SIGHT),
        Visibility::Hidden,
        NoFrustumCulling,
    ));
}

/// What makes an entity a rehearsal staged now, hidden: for a stage that is
/// more than a mesh and a material, a model and the camera that draws it.
pub fn rehearsal(rehearsing: Option<&Rehearsing>) -> (Rehearsal, Visibility) {
    (
        Rehearsal {
            staged: rehearsing.map_or(0, |rehearsing| rehearsing.frames),
            shown: None,
        },
        Visibility::Hidden,
    )
}

fn raise(mut rehearsing: ResMut<Rehearsing>, mut staged: Query<(&mut Rehearsal, &mut Visibility)>) {
    rehearsing.frames += 1;
    let now = rehearsing.frames;
    let mut waiting = 0;
    for (mut rehearsal, mut visibility) in &mut staged {
        match rehearsal.shown {
            None if now >= rehearsal.staged + RAISE_AT => {
                *visibility = Visibility::Inherited;
                rehearsal.shown = Some(now);
                waiting += 1;
            }
            None => waiting += 1,
            Some(shown) if now < shown + SHOWN_FOR => waiting += 1,
            Some(_) => {}
        }
    }
    rehearsing.waiting = waiting;
}
