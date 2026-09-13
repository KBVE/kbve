//! Art direction, in one place.
//!
//! Nothing here is a shader: it is the pipeline bevy already runs, told to stop
//! being neutral. Four levers, and two sets of values for them -- see [`Look`].
//! Switch with `MMORPG_LOOK=painted|naturalistic`, or turn the whole thing off
//! with `MMORPG_STYLE=0` to see what the renderer does unaided.
//!
//! Measured on the clearing, the two sit either side of that unaided baseline
//! rather than being two shades of the same idea:
//!
//! | | saturation | contrast | shadow floor |
//! | --- | --- | --- | --- |
//! | off | 0.323 | 0.081 | 0.381 |
//! | naturalistic | 0.170 | 0.067 | 0.387 |
//! | painted | 0.477 | 0.090 | 0.367 |
//!
//! **Tonemapping.** Every curve was measured against this scene rather than
//! chosen by reputation, and the reputations were wrong. Reinhard over
//! luminance is described as saturation-preserving and was the first pick; it
//! came out *darker and flatter in colour* than the default, dropping mean
//! saturation from 0.322 to 0.305 and the shadow floor from 0.382 to 0.322.
//! ACES holds colour best (0.380) but crushes the shadows to 0.233. AgX is the
//! only curve that keeps the shadow floor where the ungraded renderer had it
//! (0.384 against 0.382) and stays brightest, and it pays for that by
//! desaturating hardest of all, to 0.216.
//!
//! That is the trade worth taking, because the two halves are not equally
//! recoverable: saturation is one multiply in the grade below, while a crushed
//! shadow floor is gone. So the curve is chosen for its tone and the colour is
//! put back afterwards. Re-measure with `MMORPG_TONEMAP` before changing it.
//!
//! **Grading.** Where the saturation is restored, and where the shadows are
//! lifted off true black and tinted toward the sky -- which is where an
//! outdoor shadow's fill light actually comes from. How far in either
//! direction is what separates the two looks.
//!
//! **Fog.** The cheapest depth cue there is. It puts air between the hills,
//! says how far away something is without a single texture, and hides where
//! terrain LODs change.
//!
//! **Light ratio.** The world spawns a 12,000 lux key against 260 lux ambient,
//! which is a bright day with hard shadows. Softening the key and raising the
//! sky term is what keeps a slope facing away from the sun showing its own
//! colour rather than going to mud; how far depends on the look.

use bevy::camera::Camera3d;
use bevy::core_pipeline::tonemapping::Tonemapping;
use bevy::light::{AmbientLight, DirectionalLight};
use bevy::pbr::{DistanceFog, FogFalloff};
use bevy::prelude::*;
use bevy::render::view::{ColorGrading, ColorGradingGlobal, ColorGradingSection};

use super::theme::ACTIVE;

/// One art direction, as the numbers that produce it.
///
/// Two of these rather than one set of constants because the target moved:
/// the first pass aimed at a painted, high-chroma look and the second at the
/// muted naturalism of the Elder Scrolls games. They differ only in values, so
/// keeping both costs a struct and settles the question by looking instead of
/// by arguing.
#[derive(Clone, Copy)]
pub struct Look {
    /// The colour of the air, and of anything far enough away to be only air.
    pub sky: Color,
    /// How far you can see before the fog has taken everything, in metres.
    pub visibility: f32,
    /// Key light, in lux.
    pub key: f32,
    /// Sky fill, in lux. The ratio against `key` is what sets how dead a
    /// shaded slope goes.
    pub fill: f32,
    /// Saturation the grade restores after tonemapping.
    pub saturation: f32,
    /// How far the shadows are lifted off true black.
    pub shadow_lift: f32,
    /// How far the sampled ground normals tilt the surface.
    pub normal_strength: f32,
}

/// Painted and high-chroma.
///
/// Measured on the clearing: AgX alone leaves saturation at 0.216 against the
/// 0.322 an ungraded renderer showed, and 2.2 brings it to 0.434 -- above the
/// baseline by about the margin that stops reading as a photograph. The shadow
/// floor does not move across that range, which is what makes the saturation
/// safe to push that far.
pub const PAINTED: Look = Look {
    sky: Color::srgb(0.62, 0.74, 0.88),
    visibility: 340.0,
    key: 7_600.0,
    fill: 900.0,
    saturation: 2.2,
    shadow_lift: 0.055,
    // Low, because painted art has its lighting in the albedo already and
    // lighting it again physically is what makes it read as photographed.
    normal_strength: 0.35,
};

/// Muted, cool and hazy.
///
/// The opposite of [`PAINTED`] on every axis that matters, and the one the
/// existing photoscanned ground was always right for: colour pulled *under*
/// neutral rather than over it, a colder sky, closer fog, and the normal
/// strength put back because relief is the point rather than the problem.
pub const NATURALISTIC: Look = Look {
    sky: Color::srgb(0.60, 0.65, 0.70),
    visibility: 240.0,
    key: 9_200.0,
    fill: 520.0,
    saturation: 0.85,
    shadow_lift: 0.02,
    normal_strength: 1.0,
};

/// The look this build renders, from `MMORPG_LOOK=painted|naturalistic`.
pub fn active() -> Look {
    match std::env::var("MMORPG_LOOK").as_deref() {
        Ok("painted") => PAINTED,
        _ => NATURALISTIC,
    }
}

pub struct StylePlugin;

impl Plugin for StylePlugin {
    fn build(&self, app: &mut App) {
        // `MMORPG_STYLE=0` leaves the renderer neutral: default tonemapping, no
        // grade, no fog, the world's own light ratio. The point is being able to
        // see what the art direction is actually doing rather than arguing about
        // it from memory.
        if std::env::var("MMORPG_STYLE").as_deref() == Ok("0") {
            return;
        }

        app.insert_resource(ClearColor(active().sky))
            // PostStartup, because the light this retunes is spawned by the
            // world's own Startup system and a plugin is not a set to order
            // against.
            .add_systems(PostStartup, soften_the_key_light)
            .add_systems(Update, stylize_camera);
    }
}

/// A palette entry as a rendering colour.
///
/// The palette is authored in sRGB, which is what `Color32` holds and what
/// `Color::srgb_u8` expects, so no conversion happens here beyond naming.
fn palette(color: bevy_egui::egui::Color32) -> Color {
    let [r, g, b, _] = color.to_array();
    Color::srgb_u8(r, g, b)
}

/// Saturation restored after tonemapping, overridable while tuning.
///
/// `MMORPG_SATURATION=1.5`.
fn post_saturation(look: Look) -> f32 {
    std::env::var("MMORPG_SATURATION")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(look.saturation)
}

/// The tonemapping curve, overridable for comparing them.
///
/// `MMORPG_TONEMAP=agx|aces|tony|reinhard|reinhard_luminance|boring|blender|none`.
/// Which curve suits painted art is a question about this scene's actual
/// pixels, not one to settle from the names, so it is measurable from outside.
fn tonemapping() -> Tonemapping {
    match std::env::var("MMORPG_TONEMAP").as_deref() {
        Ok("aces") => Tonemapping::AcesFitted,
        Ok("tony") => Tonemapping::TonyMcMapface,
        Ok("reinhard") => Tonemapping::Reinhard,
        Ok("reinhard_luminance") => Tonemapping::ReinhardLuminance,
        Ok("boring") => Tonemapping::SomewhatBoringDisplayTransform,
        Ok("blender") => Tonemapping::BlenderFilmic,
        Ok("none") => Tonemapping::None,
        _ => Tonemapping::AgX,
    }
}

/// Flattens the key light and raises the sky term.
///
/// Runs against whatever the world spawned rather than replacing it, so the
/// light's direction and its shadow settings stay where the world put them and
/// only the ratio is art direction.
fn soften_the_key_light(
    mut key: Query<&mut DirectionalLight>,
    mut ambient: Query<&mut AmbientLight>,
) {
    let look = active();

    for mut light in &mut key {
        light.illuminance = look.key;
    }

    for mut fill in &mut ambient {
        fill.color = look.sky;
        fill.brightness = look.fill;
    }
}

/// Puts the grade and the fog on the camera once it exists.
///
/// `Added` rather than a startup system: the camera is spawned by its own
/// plugin and there is no ordering between the two worth asserting for
/// something that costs one query on a world with one camera in it.
fn stylize_camera(mut commands: Commands, cameras: Query<Entity, Added<Camera3d>>) {
    let look = active();

    for camera in &cameras {
        commands.entity(camera).insert((
            tonemapping(),
            ColorGrading {
                global: ColorGradingGlobal {
                    post_saturation: post_saturation(look),
                    ..default()
                },
                shadows: ColorGradingSection {
                    lift: look.shadow_lift,
                    // Shadows take the sky's colour because that is what fills
                    // them outdoors. Pulling saturation up here rather than
                    // globally keeps the lit side from going lurid.
                    saturation: 1.1,
                    ..default()
                },
                midtones: ColorGradingSection::default(),
                highlights: ColorGradingSection {
                    // Painted highlights are flat. Holding gain at one stops the
                    // grade inventing a bloom the artist did not paint.
                    gain: 1.0,
                    ..default()
                },
            },
            DistanceFog {
                color: look.sky,
                // The sun's disc through haze. Kept close to the sky colour so
                // it reads as brightness rather than as a second light.
                directional_light_color: palette(ACTIVE.yellow).mix(&Color::WHITE, 0.5),
                directional_light_exponent: 24.0,
                // Squared falloff holds the near field clear and then closes
                // quickly, which is what keeps a clearing legible while the
                // hills behind it go to air.
                falloff: FogFalloff::from_visibility_squared(look.visibility),
            },
        ));
    }
}
