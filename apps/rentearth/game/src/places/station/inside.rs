//! The cantina's inside: its sliding door, which opens as someone comes to
//! it, and a fill of lamps over its floors, as the level's own few rect
//! lights left it dark in Bevy's low ambient.

use avian3d::prelude::ColliderDisabled;
use bevy::prelude::*;

use super::Station;
use crate::actors::figure::Figure;
use crate::places::scene::{Balanced, Part, Placed, Placement};

/// The door's leaf, and how `BP_door_sliding` moves it (sequence 09's keys):
/// its own width along its x, over 1.13 s.
pub(super) const LEAF: &str = "door__sm_door";
const SLIDE: f32 = 1.735;
const SLIDE_TIME: f32 = 1.13;
/// Someone, or a drone, this near the leaf opens it.
const NEAR: f32 = 3.5;
/// The floors the lamps hang over, a lamp every this far, this high over
/// the floor, this bright, reaching this far.
const FLOOR: &str = "interior_floor__";
const LAMP_STEP: f32 = 7.0;
const LAMP_ABOVE: f32 = 3.0;
const LAMP_LUMENS: f32 = 3_000_000.0;
const LAMP_RANGE: f32 = 14.0;
const LAMP_COLOUR: Color = Color::srgb(1.0, 0.86, 0.7);

/// A door leaf: where it stands shut, in its parent's frame, and how far
/// open it is.
#[derive(Component, Debug)]
pub struct Sliding {
    shut: Vec3,
    by: Vec3,
    open: f32,
}

impl Sliding {
    /// Its doorway in the world, for a leaf whose parent stands at
    /// `parent`: the middle of its sill, and the level way through it.
    pub fn doorway(&self, parent: &GlobalTransform) -> (Vec3, Vec3) {
        let across = parent.affine().transform_vector3(self.by);
        let through = Vec3::Y.cross(across).normalize_or(Vec3::Z);
        (parent.transform_point(self.shut), through)
    }
}

pub struct InsidePlugin;

impl Plugin for InsidePlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Update, (fit, slide).chain());
    }
}

/// Where the lamps hang, in the station's frame: a grid over the floors'
/// pivots, the tiles running a few metres past them.
pub fn lamps(placements: &[Placement]) -> Vec<Vec3> {
    let floors: Vec<Vec3> = placements
        .iter()
        .filter(|p| p.piece.starts_with(FLOOR))
        .map(|p| p.at.translation)
        .collect();
    let Some(first) = floors.first() else {
        return Vec::new();
    };
    let (lo, hi) = floors
        .iter()
        .fold((*first, *first), |(lo, hi), at| (lo.min(*at), hi.max(*at)));
    let margin = Vec3::new(2.0, 0.0, 2.0);
    let (lo, hi) = (lo - margin, hi + margin);
    let across = ((hi - lo).xz() / LAMP_STEP)
        .ceil()
        .as_ivec2()
        .max(IVec2::ONE);
    let step = (hi - lo).xz() / across.as_vec2();
    let mut out = Vec::new();
    for i in 0..=across.x {
        for j in 0..=across.y {
            out.push(Vec3::new(
                lo.x + step.x * i as f32,
                hi.y + LAMP_ABOVE,
                lo.z + step.y * j as f32,
            ));
        }
    }
    out
}

/// The lamps under the station's root.
pub fn light(commands: &mut Commands, root: Entity, placements: &[Placement]) -> usize {
    let at = lamps(placements);
    for spot in &at {
        commands.spawn((
            Name::new("cantina lamp"),
            PointLight {
                color: LAMP_COLOUR,
                intensity: LAMP_LUMENS,
                range: LAMP_RANGE,
                shadow_maps_enabled: false,
                ..default()
            },
            Balanced(LAMP_LUMENS),
            Transform::from_translation(*spot),
            ChildOf(root),
        ));
    }
    at.len()
}

/// The station's door leaves, once placed, told how they slide.
fn fit(
    mut commands: Commands,
    station: Query<Entity, With<Station>>,
    leaves: Query<(Entity, &Placed, &Transform, &ChildOf), Without<Sliding>>,
) {
    let Ok(root) = station.single() else {
        return;
    };
    for (entity, placed, at, parent) in &leaves {
        if placed.piece == LEAF && parent.parent() == root {
            commands.entity(entity).insert(Sliding {
                shut: at.translation,
                by: at.rotation * Vec3::X * SLIDE,
                open: 0.0,
            });
        }
    }
}

/// What opens a door coming near it.
type Opens = Or<(With<Figure>, With<crate::craft::drone::Drone>)>;

/// Each leaf drawn back as someone, or a drone, comes near and shut once
/// they are gone, let through as it is more than half open.
fn slide(
    mut commands: Commands,
    time: Res<Time>,
    figures: Query<&GlobalTransform, Opens>,
    mut leaves: Query<(Entity, &mut Sliding, &mut Transform, &GlobalTransform)>,
    parts: Query<(Entity, &Part, Has<ColliderDisabled>)>,
) {
    let step = time.delta_secs() / SLIDE_TIME;
    for (entity, mut leaf, mut at, seen) in &mut leaves {
        let near = figures
            .iter()
            .any(|figure| figure.translation().distance(seen.translation()) < NEAR);
        let open = match near {
            true => (leaf.open + step).min(1.0),
            false => (leaf.open - step).max(0.0),
        };
        if open == leaf.open {
            continue;
        }
        leaf.open = open;
        let eased = open * open * (3.0 - 2.0 * open);
        at.translation = leaf.shut + leaf.by * eased;
        for (shape, part, off) in &parts {
            if part.0 != entity {
                continue;
            }
            match (open > 0.5, off) {
                (true, false) => {
                    commands.entity(shape).insert(ColliderDisabled);
                }
                (false, true) => {
                    commands.entity(shape).remove::<ColliderDisabled>();
                }
                _ => {}
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn floor(x: f32, z: f32) -> Placement {
        Placement {
            piece: "interior_floor__sm_interior_floor_02".into(),
            at: Transform::from_xyz(x, 1.7, z),
            tags: Vec::new(),
            visible: true,
            shadow: true,
            collides: true,
        }
    }

    #[test]
    fn lamps_hang_over_every_floor_and_no_further_apart_than_a_step() {
        let floors = [floor(0.0, 0.0), floor(20.0, 0.0), floor(0.0, -15.0)];
        let lamps = lamps(&floors);
        for tile in &floors {
            let nearest = lamps
                .iter()
                .map(|lamp| lamp.xz().distance(tile.at.translation.xz()))
                .fold(f32::MAX, f32::min);
            assert!(nearest <= LAMP_STEP, "a floor {nearest} m from its lamp");
        }
        assert!(
            lamps
                .iter()
                .all(|lamp| (lamp.y - 1.7 - LAMP_ABOVE).abs() < 1e-4)
        );
        assert!(lamps.len() < 30);
    }

    #[test]
    fn no_floors_no_lamps() {
        assert!(lamps(&[]).is_empty());
    }
}
