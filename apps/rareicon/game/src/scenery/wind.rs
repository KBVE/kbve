//! Shared wind strength and heading. Speed and wavelength stay with each
//! swaying thing, so a tree can meet a gust a beat after the grass.

use bevy::prelude::*;
use bevy::shader::load_shader_library;

use crate::GameSet;

#[derive(Resource, Debug, Clone, Copy)]
pub struct Wind {
    /// `0` dead still, `1` the hardest it gets.
    pub strength: f32,
    /// Unit vector in world space; only things the wind carries use it.
    pub heading: Vec2,
}

impl Default for Wind {
    fn default() -> Self {
        Self {
            strength: MIDDLING,
            heading: Vec2::from_angle(PREVAILING),
        }
    }
}

/// Radians. Blows south-east, with the light; leaves blowing into the light
/// read as blowing the wrong way.
pub(crate) const PREVAILING: f32 = -0.62;

/// Veer in radians, and its period in seconds. Kept small and slow, or fallen
/// leaves get swept back and forth over the same yard.
const VEER: f32 = 0.55;
const VEERING: f32 = 83.0;

const MIDDLING: f32 = 0.55;

const WANDER: f32 = 0.45;

/// Seconds. Much shorter reads as a switch being thrown, not weather.
const SETTLED: f32 = 47.0;

/// Seconds; the second swing keeps the wind from being a plain sine.
const GUSTING: f32 = 11.0;

const SETTLED_SHARE: f32 = 0.67;
const GUSTING_SHARE: f32 = 0.33;

pub struct WindPlugin;

impl Plugin for WindPlugin {
    fn build(&self, app: &mut App) {
        load_shader_library!(app, "weather.wesl");
        app.init_resource::<Wind>()
            .add_systems(Update, blow.in_set(GameSet::Present));
    }
}

/// Twin of `weather.wesl`'s `heading`. On the shaders' wrapped clock, as
/// [`strength_at`] is, so a banner leans the way the leaves are carried.
pub fn heading_at(clock: f32) -> Vec2 {
    let veer = (clock * std::f32::consts::TAU / VEERING).sin() * VEER;
    Vec2::from_angle(PREVAILING + veer)
}

/// Twin of `weather.wesl`, which rebuilds it from `globals.time` so no
/// material is rewritten as the wind rises and falls.
pub fn strength_at(clock: f32) -> f32 {
    let slow = (clock * std::f32::consts::TAU / SETTLED).sin();
    let quick = (clock * std::f32::consts::TAU / GUSTING).sin();
    let swing = slow * SETTLED_SHARE + quick * GUSTING_SHARE;
    (MIDDLING + swing * WANDER).clamp(0.0, 1.0)
}

fn blow(time: Res<Time>, mut wind: ResMut<Wind>) {
    // Wrapped because `globals.time` is: the shaders' gust and the carried
    // leaves' gust are then one gust, hourly wrap included.
    wind.strength = strength_at(time.elapsed_secs_wrapped());
    // Veer on its own clock: tied to strength, every lull would also turn it.
    wind.heading = heading_at(time.elapsed_secs_wrapped());
}

#[cfg(test)]
mod tests {
    use super::*;

    const SHADER_SOURCE: &str = include_str!("weather.wesl");

    fn constant(named: &str) -> f32 {
        let from = SHADER_SOURCE
            .find(&format!("const {named}: f32 = "))
            .unwrap_or_else(|| panic!("the shader has no constant called {named}"));
        let rest = &SHADER_SOURCE[from + format!("const {named}: f32 = ").len()..];
        rest[..rest.find(';').expect("a constant never ends")]
            .trim()
            .parse()
            .expect("a constant is a number")
    }

    /// The shaders sway to their own copy of the wind; this keeps it the
    /// wind the leaves are carried on.
    #[test]
    fn the_shader_blows_the_same_wind() {
        for (named, ours) in [
            ("MIDDLING", MIDDLING),
            ("WANDER", WANDER),
            ("SETTLED", SETTLED),
            ("GUSTING", GUSTING),
            ("SETTLED_SHARE", SETTLED_SHARE),
            ("GUSTING_SHARE", GUSTING_SHARE),
            ("TAU", std::f32::consts::TAU),
            ("PREVAILING", PREVAILING),
            ("VEER", VEER),
            ("VEERING", VEERING),
        ] {
            assert_eq!(constant(named), ours, "the shader's {named} has drifted");
        }
        let body = &SHADER_SOURCE[SHADER_SOURCE
            .find("fn strength(")
            .expect("the shader has no strength")..];
        for line in [
            "let slow = sin(clock * TAU / SETTLED);",
            "let quick = sin(clock * TAU / GUSTING);",
            "let swing = slow * SETTLED_SHARE + quick * GUSTING_SHARE;",
            "return clamp(MIDDLING + swing * WANDER, 0.0, 1.0);",
        ] {
            assert!(body.contains(line), "the shader no longer reads {line:?}");
        }
        for line in [
            "let veer = sin(clock * TAU / VEERING) * VEER;",
            "let angle = PREVAILING + veer;",
            "return vec2<f32>(cos(angle), sin(angle));",
        ] {
            assert!(
                SHADER_SOURCE.contains(line),
                "the shader's heading no longer reads {line:?}"
            );
        }
    }

    #[test]
    fn it_never_blows_backwards_or_through_the_roof() {
        let hardest = MIDDLING + WANDER;
        let softest = MIDDLING - WANDER;
        assert!(hardest <= 1.0, "the wind blows harder than it can");
        assert!(softest >= 0.0, "the wind blows backwards");
    }

    /// Carried things multiply by the heading, so a slack one would stop them.
    #[test]
    fn it_always_blows_from_somewhere() {
        let mut wind = Wind::default();
        for step in 0..400 {
            let clock = step as f32 * 0.9;
            let veer = (clock * std::f32::consts::TAU / VEERING).sin() * VEER;
            wind.heading = Vec2::from_angle(PREVAILING + veer);
            assert!(
                (wind.heading.length() - 1.0).abs() < 1e-4,
                "the wind blows {} of a heading",
                wind.heading.length()
            );
            assert!(
                wind.heading.angle_to(Vec2::from_angle(PREVAILING)).abs() <= VEER + 1e-4,
                "the wind veered right round"
            );
        }
    }
}
