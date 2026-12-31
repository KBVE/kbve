//! How the eye's picture is finished: one look for each place and hour,
//! mixed as the eye goes between them and laid on in one pass ahead of the
//! tonemap (`grade.wesl`); the shade in corners and where things touch; and
//! the world out of focus behind a story's scene.

use bevy::asset::uuid_handle;
use bevy::core_pipeline::fullscreen_material::{FullscreenMaterial, FullscreenMaterialPlugin};
use bevy::core_pipeline::schedule::Core3dSystems;
use bevy::core_pipeline::tonemapping::tonemapping;
use bevy::ecs::schedule::ScheduleConfigs;
use bevy::ecs::system::BoxedSystem;
use bevy::pbr::ContactShadows;
use bevy::post_process::bloom::{Bloom, bloom};
use bevy::post_process::dof::{DepthOfField, DepthOfFieldMode};
use bevy::prelude::*;
use bevy::render::RenderApp;
use bevy::render::extract_component::ExtractComponent;
use bevy::render::render_resource::ShaderType;
use bevy::shader::ShaderRef;

use crate::actors::camera::{Eye, Followed};
use crate::world::planet::Globe;
use crate::world::sky::{self, Day};
use crate::world::space::{SPACE_AT, Space};

pub struct GradePlugin;

impl Plugin for GradePlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins(FullscreenMaterialPlugin::<Grade>::default())
            .add_systems(Startup, compile)
            .add_systems(Update, (dress, touch, grade, focus));
    }
}

const SHADER: Handle<Shader> = uuid_handle!("8b1f6a39-c5d2-47e0-9f74-2e60d8a3b51c");

fn compile(mut shaders: ResMut<Assets<Shader>>) {
    let _ = shaders.insert(
        &SHADER,
        Shader::from_wesl(
            include_str!("grade.wesl"),
            "rentearth/grade.wesl".to_owned(),
        ),
    );
}

/// What `grade.wesl` reads.
#[derive(Component, ExtractComponent, ShaderType, Clone, Copy, Default, PartialEq, Debug)]
#[extract_app(RenderApp)]
struct Grade {
    /// The dark parts' tint, and their contrast.
    shade: Vec4,
    /// The bright parts' tint, and the saturation.
    shine: Vec4,
    /// x exposure, y vignette, z sharpening, w the bright parts' contrast.
    lens: Vec4,
}

impl FullscreenMaterial for Grade {
    fn fragment_shader() -> ShaderRef {
        SHADER.into()
    }

    fn schedule_configs(system: ScheduleConfigs<BoxedSystem>) -> ScheduleConfigs<BoxedSystem> {
        system
            .in_set(Core3dSystems::PostProcess)
            .after(bloom)
            .before(tonemapping)
    }
}

/// How one place at one hour is finished.
#[derive(Clone, Copy, PartialEq, Debug)]
struct Look {
    shade: Vec3,
    shine: Vec3,
    /// Stops brighter than the exposure left it.
    stops: f32,
    /// Of what is darker than middle grey, and of what is brighter: under one
    /// lifts the dark.
    dark: f32,
    bright: f32,
    saturation: f32,
    vignette: f32,
    bloom: f32,
}

const DAY: Look = Look {
    shade: Vec3::new(0.98, 1.0, 1.03),
    shine: Vec3::new(1.03, 1.0, 0.96),
    stops: 0.9,
    dark: 0.9,
    bright: 1.1,
    saturation: 1.12,
    vignette: 0.2,
    bloom: 0.09,
};
const GOLDEN: Look = Look {
    shade: Vec3::new(0.95, 0.97, 1.14),
    shine: Vec3::new(1.1, 0.99, 0.86),
    stops: 0.4,
    dark: 0.95,
    bright: 1.06,
    saturation: 1.14,
    vignette: 0.26,
    bloom: 0.15,
};
const NIGHT: Look = Look {
    shade: Vec3::new(0.84, 0.98, 1.22),
    shine: Vec3::new(1.0, 1.0, 1.02),
    stops: 0.4,
    dark: 0.94,
    bright: 1.06,
    saturation: 0.95,
    vignette: 0.28,
    bloom: 0.13,
};
const CITY_NIGHT: Look = Look {
    shade: Vec3::new(0.91, 0.98, 1.14),
    shine: Vec3::new(1.06, 1.0, 0.93),
    stops: 0.7,
    dark: 1.03,
    bright: 1.08,
    saturation: 1.15,
    vignette: 0.28,
    bloom: 0.17,
};
const OCHRE: Look = Look {
    shade: Vec3::new(0.95, 1.0, 1.07),
    shine: Vec3::new(1.06, 0.99, 0.92),
    stops: 0.7,
    dark: 1.0,
    bright: 1.12,
    saturation: 1.04,
    vignette: 0.26,
    bloom: 0.1,
};
/// Ochre's low sun, cold and blue over violet ground, and its night.
const OCHRE_DUSK: Look = Look {
    shade: Vec3::new(1.04, 0.94, 1.16),
    shine: Vec3::new(0.97, 1.0, 1.06),
    stops: 0.5,
    dark: 0.96,
    bright: 1.08,
    saturation: 1.22,
    vignette: 0.3,
    bloom: 0.16,
};
const OCHRE_NIGHT: Look = Look {
    shade: Vec3::new(0.96, 0.94, 1.2),
    shine: Vec3::new(1.05, 0.98, 1.0),
    stops: 0.5,
    dark: 0.94,
    bright: 1.08,
    saturation: 1.1,
    vignette: 0.3,
    bloom: 0.13,
};
const SPACE: Look = Look {
    shade: Vec3::new(0.96, 0.99, 1.08),
    shine: Vec3::ONE,
    stops: 0.6,
    dark: 1.08,
    bright: 1.08,
    saturation: 1.08,
    vignette: 0.28,
    bloom: 0.1,
};

const SHARPNESS: f32 = 0.3;

impl Look {
    fn mix(self, to: Self, share: f32) -> Self {
        let share = share.clamp(0.0, 1.0);
        Self {
            shade: self.shade.lerp(to.shade, share),
            shine: self.shine.lerp(to.shine, share),
            stops: self.stops.lerp(to.stops, share),
            dark: self.dark.lerp(to.dark, share),
            bright: self.bright.lerp(to.bright, share),
            saturation: self.saturation.lerp(to.saturation, share),
            vignette: self.vignette.lerp(to.vignette, share),
            bloom: self.bloom.lerp(to.bloom, share),
        }
    }

    /// As it is with the sky closed over by rain, by `murk`.
    fn rained(self, murk: f32) -> Self {
        Self {
            saturation: self.saturation * (1.0 - 0.2 * murk),
            bright: self.bright.lerp(1.0, murk),
            ..self
        }
    }

    fn near(&self, to: &Self) -> bool {
        const STEP: f32 = 0.001;
        self.shade.abs_diff_eq(to.shade, STEP)
            && self.shine.abs_diff_eq(to.shine, STEP)
            && (self.stops - to.stops).abs() < STEP
            && (self.dark - to.dark).abs() < STEP
            && (self.bright - to.bright).abs() < STEP
            && (self.saturation - to.saturation).abs() < STEP
            && (self.vignette - to.vignette).abs() < STEP
            && (self.bloom - to.bloom).abs() < STEP
    }

    fn slots(&self) -> Grade {
        Grade {
            shade: level(self.shade).extend(self.dark),
            shine: level(self.shine).extend(self.saturation),
            lens: Vec4::new(self.stops.exp2(), self.vignette, SHARPNESS, self.bright),
        }
    }
}

/// A tint that neither brightens nor darkens.
fn level(tint: Vec3) -> Vec3 {
    tint / tint.dot(Vec3::new(0.2126, 0.7152, 0.0722))
}

fn smooth(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Where the eye is, as its look is picked: each from nought to one.
#[derive(Clone, Copy, Default, Debug)]
struct Whereabouts {
    /// How high the sun is, of a unit vector toward it.
    sun: f32,
    /// How much of the day's light there is.
    light: f32,
    city: f32,
    ochre: bool,
    space: f32,
}

fn look(at: Whereabouts) -> Look {
    let golden = smooth((0.42 - at.sun) / 0.32) * smooth((at.sun + 0.14) / 0.12);
    let night = NIGHT.mix(CITY_NIGHT, at.city);
    let ground = match at.ochre {
        true => OCHRE
            .mix(OCHRE_DUSK, golden)
            .mix(OCHRE_NIGHT, 1.0 - at.light),
        false => DAY.mix(GOLDEN, golden).mix(night, 1.0 - at.light),
    };
    ground.mix(SPACE, at.space)
}

/// Metres from the city's middle within which its nights are its own, and
/// past which they are the country's.
const IN_CITY: f32 = 500.0;
const OUT_OF_CITY: f32 = 1_600.0;
/// Metres up at which the look starts to be space's.
const THIN: f32 = 8_000.0;
/// How fast a look gives way to the next, as a rate.
const EASE: f32 = 1.2;

#[allow(clippy::type_complexity)]
fn grade(
    time: Res<Time>,
    day: Res<Day>,
    (globe, space): (Option<Res<Globe>>, Option<Res<Space>>),
    falling: Option<Res<crate::world::weathering::falling::Falling>>,
    mut eye: Query<(&GlobalTransform, &mut Grade, Option<&mut Bloom>), With<Eye>>,
    mut eased: Local<Option<Look>>,
    mut laid: Local<Option<Look>>,
) {
    let Ok((at, mut grade, bloom)) = eye.single_mut() else {
        return;
    };
    let ochre = globe.as_ref().is_some_and(|globe| globe.body != 0);
    let out = space.as_ref().is_some_and(|space| space.at.is_some());
    let off = match ochre || out {
        true => f32::MAX,
        false => {
            let city = crate::places::scene::city_frame().translation;
            (at.translation() - city).length()
        }
    };
    let sun = match globe.as_ref() {
        Some(globe) => sky::seen(&day, at.translation(), globe),
        None => day.sun(),
    };
    let wanted = look(Whereabouts {
        sun: sun.y,
        light: sky::daylight(sun),
        city: smooth((OUT_OF_CITY - off) / (OUT_OF_CITY - IN_CITY)),
        ochre,
        space: match out {
            true => 1.0,
            false => smooth((at.translation().y - THIN) / (SPACE_AT - THIN)),
        },
    })
    .rained(falling.map_or(0.0, |falling| falling.murk));
    let share = 1.0 - (-EASE * time.delta_secs()).exp();
    let now = eased.map_or(wanted, |eased| eased.mix(wanted, share));
    *eased = Some(now);
    let Some(mut bloom) = bloom else {
        return;
    };
    if laid.is_some_and(|laid| laid.near(&now)) {
        return;
    }
    *laid = Some(now);
    *grade = now.slots();
    bloom.intensity = now.bloom;
    bloom.low_frequency_boost = LOW_BLOOM;
}

/// Less of the widest glow than bevy's own 0.7, which veiled the picture.
const LOW_BLOOM: f32 = 0.5;

fn dress(mut commands: Commands, eyes: Query<Entity, (With<Eye>, Without<Grade>)>) {
    for eye in &eyes {
        commands.entity(eye).insert((
            DAY.slots(),
            super::occlusion::Occlusion::default(),
            ContactShadows {
                linear_steps: 10,
                thickness: 0.12,
                length: 0.35,
            },
        ));
    }
}

fn touch(mut lights: Query<&mut DirectionalLight, Added<DirectionalLight>>) {
    for mut light in &mut lights {
        light.contact_shadows_enabled = true;
    }
}

/// The lens's stop as a scene has it, and as it starts from and goes back to.
const WIDE: f32 = 0.9;
const NARROW: f32 = 32.0;
const FOCUS_SECONDS: f32 = 0.6;

fn focus(
    mut commands: Commands,
    time: Res<Time<Real>>,
    story: Option<Res<crate::ui::story::Story>>,
    mut eye: Query<(Entity, &GlobalTransform, Option<&mut DepthOfField>), With<Eye>>,
    followed: Query<&GlobalTransform, With<Followed>>,
    mut share: Local<f32>,
) {
    let telling = story.is_some_and(|story| story.0.is_some());
    if !telling && *share == 0.0 {
        return;
    }
    let Ok((entity, at, lens)) = eye.single_mut() else {
        return;
    };
    let step = time.delta_secs() / FOCUS_SECONDS;
    *share = (*share + if telling { step } else { -step }).clamp(0.0, 1.0);
    if *share == 0.0 {
        commands.entity(entity).remove::<DepthOfField>();
        return;
    }
    let focal_distance = followed.single().map_or(6.0, |followed| {
        (followed.translation() + Vec3::Y - at.translation()).length()
    });
    let wanted = DepthOfField {
        mode: DepthOfFieldMode::Gaussian,
        focal_distance,
        aperture_f_stops: NARROW * (WIDE / NARROW).powf(smooth(*share)),
        max_circle_of_confusion_diameter: 24.0,
        ..default()
    };
    match lens {
        Some(mut lens) => {
            let same = (lens.focal_distance - wanted.focal_distance).abs() < 0.02
                && (lens.aperture_f_stops - wanted.aperture_f_stops).abs() < 0.001;
            if !same {
                *lens = wanted;
            }
        }
        None => {
            commands.entity(entity).insert(wanted);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn noon() -> Whereabouts {
        Whereabouts {
            sun: 0.8,
            light: 1.0,
            ..default()
        }
    }

    #[test]
    fn each_place_and_hour_has_its_own_look() {
        assert_eq!(look(noon()), DAY);
        assert_eq!(
            look(Whereabouts {
                space: 1.0,
                ..noon()
            }),
            SPACE
        );
        assert_eq!(
            look(Whereabouts {
                ochre: true,
                ..noon()
            }),
            OCHRE
        );
        let midnight = Whereabouts {
            sun: -0.8,
            ..default()
        };
        assert!(look(midnight).near(&NIGHT));
        assert!(
            look(Whereabouts {
                city: 1.0,
                ..midnight
            })
            .near(&CITY_NIGHT)
        );
        let dusk = look(Whereabouts {
            sun: 0.05,
            light: 1.0,
            ..default()
        });
        assert!(dusk.near(&GOLDEN), "{dusk:?}");
    }

    #[test]
    fn a_tint_leaves_grey_as_bright_as_it_was() {
        for look in [
            DAY,
            GOLDEN,
            NIGHT,
            CITY_NIGHT,
            OCHRE,
            OCHRE_DUSK,
            OCHRE_NIGHT,
            SPACE,
        ] {
            let slots = look.slots();
            for tint in [slots.shade.truncate(), slots.shine.truncate()] {
                let luma = tint.dot(Vec3::new(0.2126, 0.7152, 0.0722));
                assert!((luma - 1.0).abs() < 1.0e-5);
            }
        }
    }

    #[test]
    fn looks_change_evenly() {
        let half = DAY.mix(SPACE, 0.5);
        assert!((half.dark - (DAY.dark + SPACE.dark) / 2.0).abs() < 1.0e-6);
        assert_eq!(DAY.mix(SPACE, 2.0), SPACE);
    }
}
