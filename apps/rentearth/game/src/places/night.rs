//! How far on the night is, for everything in the city that comes on at dusk:
//! nought by day and one by night, in a buffer the city's shaders read.

use bevy::asset::uuid_handle;
use bevy::prelude::*;
use bevy::render::storage::ShaderBuffer;

pub const NIGHT: Handle<ShaderBuffer> = uuid_handle!("41f6b0d7-2c9e-4a83-b5e1-6d70c8a9f312");

/// The sun's height, of a unit vector toward it, at which the first light
/// comes on and by which the last has.
const FIRST: f32 = 0.2;
const LAST: f32 = -0.08;
/// The least change that is told: a lamp's brightness steps unseen.
const STEPS: f32 = 64.0;

#[derive(Resource, Default, PartialEq, Debug)]
pub struct Night(pub f32);

pub struct NightPlugin;

impl Plugin for NightPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Night>()
            .add_systems(PreStartup, tell)
            .add_systems(
                Update,
                (fall, tell.run_if(resource_changed::<Night>)).chain(),
            );
    }
}

fn dark(sun: f32) -> f32 {
    let share = ((FIRST - sun) / (FIRST - LAST)).clamp(0.0, 1.0);
    (share * STEPS).round() / STEPS
}

fn fall(day: Option<Res<crate::world::sky::Day>>, mut night: ResMut<Night>) {
    if let Some(day) = day {
        night.set_if_neq(Night(dark(day.sun().y)));
    }
}

fn tell(night: Res<Night>, mut buffers: ResMut<Assets<ShaderBuffer>>) {
    crate::base::held::put(&mut buffers, &NIGHT, Vec4::new(night.0, 0.0, 0.0, 0.0));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_is_dark_once_the_sun_is_down_and_not_at_noon() {
        assert_eq!(dark(0.8), 0.0);
        assert_eq!(dark(-0.5), 1.0);
        let dusk = dark(0.05);
        assert!(dusk > 0.2 && dusk < 0.8, "{dusk}");
    }
}
