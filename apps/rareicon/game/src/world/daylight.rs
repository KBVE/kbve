//! Time of day as one multiplier over the picture, which `iso::light` tints
//! the canvas with; UI renders in its own pass so menus don't darken. Not
//! `ColorGrading`: it needs a tonemapper, which would reshape every exact
//! palette colour. Only colour changes; shadow direction is baked into the
//! tilesets (`tileset::LIGHT`).

use bevy::prelude::*;

use crate::GameSet;

/// The world's day, as the server keeps it; see `rareicon_world::clock`.
pub const DAY_SECONDS: f32 = rareicon_world::clock::DAY_SECONDS as f32;

/// Named so a test can keep them out of [`crate::input::Bindings`].
pub const STEP_KEY: KeyCode = KeyCode::KeyT;
pub const FREEZE_KEY: KeyCode = KeyCode::KeyY;

/// One hour; a full day is 24 presses.
const SCRUB: f32 = 1.0 / 24.0;

/// Per-channel multiplier by clock fraction; all ones is untouched art.
/// Dawn and dusk are kept narrow so they read as an evening, not a filter.
#[rustfmt::skip]
const HOURS: [(f32, [f32; 3]); 8] = [
    // Blue, not grey: coloured shadows read as moonlight, grey as a fault.
    (0.00, [0.30, 0.36, 0.62]),
    (0.20, [0.34, 0.38, 0.62]),
    (0.25, [0.62, 0.58, 0.68]),
    (0.29, [1.00, 0.82, 0.68]),
    (0.40, [1.00, 1.00, 1.00]),
    (0.66, [1.00, 1.00, 1.00]),
    (0.76, [1.00, 0.80, 0.58]),
    (0.84, [0.52, 0.44, 0.66]),
];

/// Fraction of a day; zero is midnight, a half is noon.
///
/// A view of [`crate::world::clock::Clock`], written once a frame. It is kept
/// as its own resource because half the game reads the hour and has no use for
/// the day, the year or the growing season.
#[derive(Resource, Debug)]
pub struct TimeOfDay {
    pub clock: f32,
    pub frozen: bool,
}

impl Default for TimeOfDay {
    fn default() -> Self {
        // Mid-morning, so the first frame shows the art unfiltered.
        Self {
            clock: 0.42,
            frozen: false,
        }
    }
}

impl TimeOfDay {
    pub fn hour(&self) -> f32 {
        self.clock * 24.0
    }
}

pub struct DaylightPlugin;

impl Plugin for DaylightPlugin {
    fn build(&self, app: &mut App) {
        // Both are views of the one clock, so all three come together.
        app.add_plugins(crate::world::calendar::CalendarPlugin)
            .add_plugins(crate::world::clock::ClockPlugin)
            .init_resource::<TimeOfDay>()
            .add_systems(Update, scrub.in_set(GameSet::Input).run_if(scrubbing));
    }
}

/// The table wraps, so the small hours interpolate from dusk to midnight.
pub fn light_at(clock: f32) -> Vec3 {
    let clock = clock.rem_euclid(1.0);
    let colour = |rgb: [f32; 3]| Vec3::from_array(rgb);

    for pair in HOURS.windows(2) {
        let (from, early) = pair[0];
        let (to, late) = pair[1];
        if (from..to).contains(&clock) {
            let t = (clock - from) / (to - from);
            return colour(early).lerp(colour(late), t);
        }
    }

    // The stretch across midnight, which the windows can't see.
    let (last, dusk) = HOURS[HOURS.len() - 1];
    let (first, midnight) = HOURS[0];
    let span = 1.0 - last + first;
    let t = if clock >= last {
        (clock - last) / span
    } else {
        (clock + 1.0 - last) / span
    };
    colour(dusk).lerp(colour(midnight), t)
}

/// [`sun_strength`] in the steps everything that throws a shadow reads it
/// in, so a tree and whoever stands under it lean alike. Unstepped, the sun
/// moved every frame outside the middle of the day, and every figure's own
/// shadow material was prepared again each frame.
pub fn sun_stepped(clock: f32) -> f32 {
    (sun_strength(clock) * SUN_STEPS).floor() / SUN_STEPS
}

/// Shade alpha peaks at 104/255, so a 1/256 step of sun moves it by under
/// half an 8-bit level.
const SUN_STEPS: f32 = 256.0;

/// 0 at the darkest hour, 1 at noon, derived from the light table's luma so
/// shadows don't need a second curve kept in step.
pub fn sun_strength(clock: f32) -> f32 {
    // Rec. 709 luma weights.
    const LUMA: Vec3 = Vec3::new(0.2126, 0.7152, 0.0722);

    let brightness = |at: f32| light_at(at).dot(LUMA);
    let darkest = brightness(0.0);
    let brightest = brightness(0.5);
    ((brightness(clock) - darkest) / (brightest - darkest)).clamp(0.0, 1.0)
}

/// `T`/`Y` aren't in [`crate::input::Bindings`], so they're off unless asked
/// for: a player pressing `T` for chat got the afternoon. `var_os` is always
/// `None` in a browser.
fn scrubbing() -> bool {
    std::env::var_os("RAREICON_SCRUB").is_some()
}

/// Steps the world's clock, not a clock of its own.
///
/// Forwards only. The hour is a view of the same counter a tree's age is read
/// off, so winding the day back would shrink every tree in sight.
///
/// Offline only. Online the hour is the server's, and a client that stepped
/// it would draw its grove a stage ahead of everybody else's.
fn scrub(
    keys: Res<ButtonInput<KeyCode>>,
    server: Res<crate::world::clock::ServerHour>,
    mut world: ResMut<crate::world::clock::Clock>,
    mut clock: ResMut<TimeOfDay>,
) {
    if server.0.is_some() {
        return;
    }
    if keys.just_pressed(STEP_KEY) {
        world.0.advance(SCRUB as f64 * DAY_SECONDS as f64);
    }
    if keys.just_pressed(FREEZE_KEY) {
        clock.frozen = !clock.frozen;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every palette was chosen against an unfiltered frame.
    #[test]
    fn the_middle_of_the_day_changes_nothing() {
        let noon = light_at(0.5);
        assert_eq!(noon, Vec3::ONE, "noon multiplied by {noon}");
    }

    #[test]
    fn the_day_closes_on_itself() {
        let before = light_at(-0.001);
        let after = light_at(0.001);
        assert!(
            (before - after).length() < 0.02,
            "midnight jumped from {before} to {after}"
        );
    }

    #[test]
    fn no_hour_lurches_into_the_next() {
        let steps = 2000;
        let mut worst = 0.0f32;
        let mut previous = light_at(0.0);
        for step in 1..=steps {
            let now = light_at(step as f32 / steps as f32);
            worst = worst.max((now - previous).length());
            previous = now;
        }
        // One step is about forty seconds of a twenty-minute day.
        assert!(worst < 0.02, "the light jumped by {worst} in one step");
    }

    #[test]
    fn the_day_never_adds_light() {
        for step in 0..1000 {
            let light = light_at(step as f32 / 1000.0);
            assert!(
                light.cmple(Vec3::ONE).all() && light.cmpge(Vec3::ZERO).all(),
                "at {step} the light was {light}"
            );
        }
    }

    /// Colour drained out of night reads as a bug.
    #[test]
    fn night_is_dark_and_blue() {
        let night = light_at(0.0);
        assert!(night.length() < light_at(0.5).length());
        assert!(night.z > night.x, "midnight came out {night}");
    }

    #[test]
    fn the_sun_is_out_by_day_and_gone_by_night() {
        assert_eq!(sun_strength(0.0), 0.0, "midnight was still lit");
        assert_eq!(sun_strength(0.5), 1.0, "noon was not full");
    }

    #[test]
    fn the_sun_rises_rather_than_switching_on() {
        let steps = 2000;
        let mut worst = 0.0f32;
        let mut previous = sun_strength(0.0);
        for step in 1..=steps {
            let now = sun_strength(step as f32 / steps as f32);
            worst = worst.max((now - previous).abs());
            previous = now;
        }
        assert!(worst < 0.02, "the sun jumped by {worst} in one step");
    }

    /// Scrub keys bypass `Bindings`, so nothing else stops a collision; a
    /// shared key once opened a gate on the rage swing.
    #[test]
    fn the_scrub_keys_are_nobody_else_s() {
        let bound = crate::input::Bindings::default();
        for key in [STEP_KEY, FREEZE_KEY] {
            assert!(
                !bound.is_bound(key),
                "{key:?} drives the clock and an action at once"
            );
        }
    }

    #[test]
    fn scrubbing_closes_the_loop() {
        let mut clock = 0.0f32;
        for _ in 0..24 {
            clock = (clock + SCRUB).rem_euclid(1.0);
        }
        assert!(clock.abs() < 1e-5, "a day of presses landed on {clock}");
    }
}
