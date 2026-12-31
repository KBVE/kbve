//! Coming in from space: the air the ship falls through fast burns round its
//! hull (`air.rs` draws it, by `entry.wesl`) and lights it from the side it
//! falls toward.

use bevy::prelude::*;

use crate::craft::feel::Feel;
use crate::craft::launch::Rig;
use crate::world::space::air_at;

/// Metres a second over which the air starts to glow and is fully alight,
/// and the thickness of air, of the ground's, it is fully alight in.
const GLOWS: (f32, f32) = (1_200.0, 3_000.0);
const THICK: f32 = 0.15;
/// Metres up under which it is let cool, gone by the first: low down, braked
/// from orbit, it is still fast but long past its burning.
const LOW: (f32, f32) = (3_000.0, 8_000.0);
/// Lumens of its light at full, how far it reaches and how far ahead of the
/// hull it stands, of its half-size.
const LUMENS: f32 = 4.0e8;
const REACH: f32 = 200.0;
const AHEAD: f32 = 0.9;
const HIGH: f32 = 9.0;
const LIGHT: Color = Color::srgb(1.0, 0.55, 0.25);

pub struct EntryPlugin;

impl Plugin for EntryPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(
            Update,
            (dress, light)
                .chain()
                .after(crate::craft::jets::burn)
                .in_set(crate::base::Phase::React),
        );
    }
}

/// On the fire's light.
#[derive(Component)]
struct Lit;

/// How hot the air falling past at `speed` makes the hull, where it is
/// `air` as thick as the ground's: nought slow or out of the air, one fast
/// in it.
fn heat_of(speed: f32, air: f32) -> f32 {
    let fast = ((speed - GLOWS.0) / (GLOWS.1 - GLOWS.0)).clamp(0.0, 1.0);
    let thick = (air / THICK).clamp(0.0, 1.0);
    let s = |x: f32| x * x * (3.0 - 2.0 * x);
    s(fast) * s(thick)
}

/// As [`heat_of`], `up` metres over the ground.
pub fn heat_at(speed: f32, up: f32) -> f32 {
    heat_of(speed, air_at(f64::from(up))) * ((up - LOW.0) / (LOW.1 - LOW.0)).clamp(0.0, 1.0)
}

/// The hull given its light once it is rigged.
fn dress(mut commands: Commands, rig: Option<Res<Rig>>, lit: Query<&ChildOf, With<Lit>>) {
    let Some(rig) = rig else {
        return;
    };
    if lit.iter().any(|of| of.parent() == rig.hull) {
        return;
    }
    commands.spawn((
        Name::new("entry light"),
        Lit,
        PointLight {
            color: LIGHT,
            intensity: 0.0,
            range: REACH,
            shadow_maps_enabled: false,
            ..default()
        },
        ChildOf(rig.hull),
    ));
}

/// The light put out ahead of the hull the way it falls, as hot as it is.
fn light(
    rig: Option<Res<Rig>>,
    feel: Res<Feel>,
    hulls: Query<&GlobalTransform>,
    mut lights: Query<(&mut PointLight, &mut Transform), With<Lit>>,
) {
    let (Some(rig), Some(shape)) = (rig, crate::craft::starship::laid_out()) else {
        return;
    };
    let Ok(hull) = hulls.get(rig.hull) else {
        return;
    };
    for (mut light, mut at) in &mut lights {
        let lumens = LUMENS * feel.heat;
        if light.intensity == 0.0 && lumens == 0.0 {
            continue;
        }
        light.intensity = lumens;
        let toward = hull.affine().inverse().transform_vector3(feel.way);
        let half = Vec3::new(shape.half.x, HIGH, shape.half.y);
        at.translation = crate::craft::air::middle(shape) + toward * half * AHEAD;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_air_glows_only_fast_and_in_it() {
        assert_eq!(heat_of(4_000.0, 0.0), 0.0);
        assert_eq!(heat_of(500.0, 1.0), 0.0);
        assert!((heat_of(4_000.0, 0.5) - 1.0).abs() < 1e-6);
        assert!(heat_of(2_000.0, 0.5) > 0.0 && heat_of(2_000.0, 0.5) < 1.0);
    }

    #[test]
    fn low_down_it_has_cooled() {
        assert_eq!(heat_at(4_000.0, LOW.0), 0.0);
        assert!(heat_at(4_000.0, 10_000.0) > 0.5);
    }
}
