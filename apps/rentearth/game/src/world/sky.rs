//! The day: a clock that carries the sun up in the east, over the south and
//! down in the west, and the moon opposite. Only one is ever up, so there is
//! one light, the sun's by day and the moon's by night. The sky is bevy's
//! physically scattered atmosphere, so dawn, noon, dusk and night colour themselves from
//! where the lights stand, and it lights the ground as the sky would.
//!
//! The eye's exposure follows the light, as an eye's does: a night lit by the
//! moon is hundreds of times darker than noon and would read as black at a
//! noon exposure.

use bevy::camera::Exposure;
use bevy::light::atmosphere::{Falloff, PhaseFunction, ScatteringMedium, ScatteringTerm};
use bevy::light::{Atmosphere, AtmosphereEnvironmentMapLight, CascadeShadowConfigBuilder, SunDisk};
use bevy::pbr::generate::{
    GeneratorBindGroups, GeneratorPipelines, IntermediateTextures, RenderEnvironmentMap,
    downsampling_system,
};
use bevy::pbr::{AtmosphereMode, AtmosphereSettings};
use bevy::post_process::bloom::Bloom;
use bevy::prelude::*;
use bevy::render::render_resource::{
    BindGroup, CachedComputePipelineId, ComputePassDescriptor, PipelineCache,
};
use bevy::render::renderer::RenderContext;
use bevy::render::{Render, RenderApp, RenderSystems};

use crate::actors::camera::Eye;

pub struct SkyPlugin;

impl Plugin for SkyPlugin {
    fn build(&self, app: &mut App) {
        let kept = crate::world::kept::loaded();
        app.insert_resource(Day {
            hour: kept.hour.map_or(10.0, |hour| hour.rem_euclid(24.0) as f32),
            // A new game's moon is full, as the night was lit before it had
            // phases.
            month: kept.moon.map_or(0.5, |moon| moon.rem_euclid(1.0) as f32),
            // A shot is one moment, not a moment the clock has run on from.
            running: !crate::base::dev::set("RENTEARTH_SHOT"),
            aloft: None,
            moon_seen: None,
            turned: Quat::IDENTITY,
        })
        .insert_resource(bevy::light::DirectionalLightShadowMap {
            size: tuned("RENTEARTH_SHADOW_MAP", SHADOW_MAP as f32) as usize,
        })
        // Behind the sky there is nothing: out of the air, past the planet,
        // the default grey showed as the colour of space.
        .insert_resource(ClearColor(Color::BLACK))
        // The atmosphere's light stands in for the flat ambient, but by
        // night (`NIGHT`).
        .insert_resource(GlobalAmbientLight {
            color: NIGHT_TINT,
            brightness: 0.0,
            ..GlobalAmbientLight::NONE
        })
        .add_systems(Startup, spawn)
        .init_resource::<Roofed>()
        .add_systems(
            Update,
            (
                (dress_eye, tick, rise, roofed, place).chain(),
                centre,
                thicken,
            ),
        );
        if let Some(render) = app.get_sub_app_mut(RenderApp) {
            render.add_systems(
                Render,
                (
                    hold_sky
                        .after(RenderSystems::PrepareResources)
                        .before(RenderSystems::PrepareBindGroups),
                    filter_sky
                        .after(RenderSystems::PrepareBindGroups)
                        .before(downsampling_system),
                ),
            );
        }
    }
}

/// Frames from one part of the sky's light being filtered to the next, of
/// four: it changes over minutes, and the whole at once costs the GPU
/// milliseconds.
const SKY_HELD: u32 = 4;

/// Bevy readies a sky's filtering only where it has these textures.
fn hold_sky(
    mut commands: Commands,
    maps: Query<Entity, With<IntermediateTextures>>,
    mut frame: Local<u32>,
) {
    *frame = (*frame + 1) % SKY_HELD;
    if *frame != 0 {
        for map in &maps {
            commands.entity(map).remove::<IntermediateTextures>();
        }
    }
}

/// Bevy's own filtering of the sky's map, a part of it a frame: the bind
/// groups are taken from it before it would do the whole.
fn filter_sky(
    mut commands: Commands,
    maps: Query<(Entity, &GeneratorBindGroups, &RenderEnvironmentMap)>,
    cache: Res<PipelineCache>,
    pipelines: Option<Res<GeneratorPipelines>>,
    mut context: RenderContext,
    mut part: Local<usize>,
) {
    for (map, groups, sky) in &maps {
        commands.entity(map).remove::<GeneratorBindGroups>();
        let Some(pipelines) = &pipelines else {
            continue;
        };
        let size = sky.environment_map.texture_descriptor.size.width;
        let mip = |n: usize| {
            (
                pipelines.radiance,
                &groups.radiance[n],
                (size >> n).div_ceil(8),
            )
        };
        let mips = groups.radiance.len();
        let passes: Vec<(CachedComputePipelineId, &BindGroup, u32)> = match *part {
            0 => vec![
                (pipelines.copy, &groups.copy, size.div_ceil(8)),
                (
                    pipelines.downsample_first,
                    &groups.downsampling_first,
                    size.div_ceil(64),
                ),
                (
                    pipelines.downsample_second,
                    &groups.downsampling_second,
                    size.div_ceil(256),
                ),
            ],
            1 => vec![mip(0)],
            2 => (1..mips).map(mip).collect(),
            _ => vec![(pipelines.irradiance, &groups.irradiance, 4)],
        };
        *part = (*part + 1) % 4;
        for (pipeline, group, across) in passes {
            let Some(pipeline) = cache.get_compute_pipeline(pipeline) else {
                continue;
            };
            let mut pass = context
                .command_encoder()
                .begin_compute_pass(&ComputePassDescriptor {
                    label: Some("sky_filter"),
                    timestamp_writes: None,
                });
            pass.set_pipeline(pipeline);
            pass.set_bind_group(0, group, &[]);
            pass.dispatch_workgroups(across, across, 6);
        }
    }
}

/// Metres of air over the ground, as Earth's is taken to have.
const AIR: f32 = 100_000.0;
/// Real seconds a whole day takes, as home's row turns it.
fn day_seconds() -> f32 {
    crate::world::space::home()
        .spin
        .expect("the reader holds home to a spin")
        .day_seconds as f32
}

/// The Sun's light before the air takes its share.
pub fn sunlight() -> f32 {
    crate::world::space::star()
        .light
        .expect("the reader holds the star to a light")
        .lux_at_au
}
/// Hours a second `[` and `]` wind the clock back and on.
const WIND: f32 = 3.0;
/// How far south of overhead the noon sun stands.
pub const TILT: f32 = 35.0;
/// Full moonlight, far brighter than the real ~0.3 lux: a game's night is
/// seen, a real one hardly.
const MOONLIGHT: f32 = 600.0;
/// The eye's exposure by day and by moonlight, as EV100.
const EV_DAY: f32 = Exposure::EV100_SUNLIGHT;
const EV_NIGHT: f32 = 9.0;

#[derive(Resource)]
pub struct Day {
    /// Nought to twenty-four.
    pub hour: f32,
    /// How far round its month the moon is: nought new, a half full.
    pub month: f32,
    pub running: bool,
    /// The day as it is from as high as the eye is.
    pub aloft: Option<Aloft>,
    /// Toward the Moon from the eye, in the world's axes; from home's middle
    /// until the eye is placed.
    pub moon_seen: Option<Vec3>,
    /// Home's sky as it is turned over the ground the world is laid on: the
    /// Sun is one in space, so it stands otherwise in every other place.
    pub turned: Quat,
}

/// The day from high up: later into home's dusk the higher, and out of the air
/// the Sun's whatever the hour at home.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Aloft {
    /// How high the sun stands, as its light at that height on the ground.
    pub height: f32,
    /// How far the air is left: nought as it ends, one well out of it.
    pub out: f32,
}

impl Day {
    #[cfg(test)]
    pub fn at(hour: f32, month: f32) -> Self {
        Day {
            hour,
            month,
            running: false,
            aloft: None,
            moon_seen: None,
            turned: Quat::IDENTITY,
        }
    }

    /// Toward the sun, a unit vector: east (+x) at six, overhead-and-south at
    /// noon, west at eighteen, under the ground at night.
    pub fn sun(&self) -> Vec3 {
        self.turned * on_the_arc(self.hour)
    }

    /// Toward the moon: as far round the sky behind the sun as its month
    /// has gone, beside it new and opposite it full, so a crescent is seen
    /// only near dusk or dawn.
    pub fn moon(&self) -> Vec3 {
        self.moon_seen
            .unwrap_or_else(|| self.turned * on_the_arc(self.hour - self.month * 24.0))
    }

    /// What lights the moon's face: the sun, wherever it stands.
    pub fn moon_lit_from(&self) -> Vec3 {
        self.sun()
    }

    /// How high the sun stands over the ground, or over the limb of the
    /// planet under the ship.
    pub fn height(&self) -> f32 {
        self.aloft.map_or(self.sun().y, |aloft| aloft.height)
    }

    /// How much of the day's light there is: none by night, all by day.
    pub fn light(&self) -> f32 {
        daylight(self.sun().with_y(self.height()))
    }

    /// How many times brighter than by day the eye sees a light of one
    /// strength: one at noon, and by night as much as its exposure has
    /// opened, sixty-four times.
    pub fn gain(&self) -> f32 {
        2f32.powf((EV_DAY - EV_NIGHT) * (1.0 - self.light()))
    }

    /// The moon's light on what it stands over, in lux.
    pub fn by_moon(&self) -> f32 {
        match handed(self.height()) {
            (true, share) => MOONLIGHT * self.moonlit().max(0.25) * share,
            (false, _) => 0.0,
        }
    }

    /// The share of the moon's face that is lit, as it is seen: none with the
    /// Sun behind it, all with the Sun behind the eye.
    pub fn moonlit(&self) -> f32 {
        (0.5 - 0.5 * self.moon().dot(self.sun())).clamp(0.0, 1.0)
    }
}

/// Set, the light casts no shadows: `costs` times the frame without them.
#[derive(Resource, Default)]
pub struct Shadowless(pub bool);

/// The one light, the sun's or the moon's.
#[derive(Component)]
struct Lamp;

const MOON_TINT: Color = Color::srgb(0.78, 0.84, 1.0);
/// The sun's height, of a unit vector toward it, at which the light becomes
/// the moon's: under the horizon, so the sun keeps its twilight.
const HANDOVER: f32 = -0.1;
/// Height over which the light fades out before the handover and back in
/// after, so it changes sides of the sky while it lights nothing.
const FADE: f32 = 0.04;
/// A flat light all night: under a low or a new moon, and while the lamp
/// changes hands, a figure in shade was lost against the deck.
const NIGHT: f32 = 90.0;
/// And out of the air by day, so a planet's night side and a ship's own
/// shade are dark and not black.
const FILL: f32 = 3400.0;
/// Hours the light holds still between steps, a twentieth of a degree of sky:
/// a light turned each frame cuts its shadow maps on a new grid, and edges crawl.
const STEP: f32 = 0.05 / 15.0;
const NIGHT_TINT: Color = Color::srgb(0.62, 0.68, 0.86);

/// The sun's shadow maps: texels across each, how many cascades by day and
/// how far they run. `RENTEARTH_SHADOW_MAP`, `RENTEARTH_SHADOW_CASCADES` and
/// `RENTEARTH_SHADOW_REACH` set them for a run, to time one against another.
const SHADOW_MAP: usize = 4096;
const DAY_CASCADES: usize = 4;
const DAY_REACH: f32 = 300.0;

/// A number from the environment, or what it is without.
fn tuned(name: &str, or: f32) -> f32 {
    crate::base::dev::get(name)
        .and_then(|said| said.parse().ok())
        .unwrap_or(or)
}

/// The first cascade holds the nearest 8 m: spread wider, a face's shadows
/// crawled as the head moved. The whole runs to 300 m in four, by moon as by
/// sun: cut short, a tower's shadow across a deck ended in a ring about the
/// eye, and was seen to move with it.
fn cascades() -> bevy::light::CascadeShadowConfig {
    CascadeShadowConfigBuilder {
        num_cascades: tuned("RENTEARTH_SHADOW_CASCADES", DAY_CASCADES as f32) as usize,
        first_cascade_far_bound: 8.0,
        maximum_distance: tuned("RENTEARTH_SHADOW_REACH", DAY_REACH),
        ..default()
    }
    .build()
}

/// Each planet's air, by its place in `space::Bodies`; the air the world is
/// laid under is swapped in by `centre`.
#[derive(Resource)]
struct Airs(Vec<Atmosphere>);

/// Steps an air's tables take both up it and round its phases: bevy fills the
/// one by the other's count, so unless they match its light comes out in rings.
const MEDIUM: u32 = 512;

/// Metres of Ochre's air, and of the dust that hangs low in it.
const OCHRE_AIR: f32 = 60_000.0;
const DUST_HEIGHT: f32 = 6_000.0;
/// Dust the wind lifts off the ground, of Mars's for each step past calm,
/// and the metres it is thrown up: thick enough low down to hide a range a
/// kilometre or two off while darkening the day less than as much again
/// spread through the whole air.
const BLOWN: f32 = 16.0;
const BLOWN_HEIGHT: f32 = 500.0;

/// Of the dust's scattering, what it throws ahead close about the light: more
/// of the blue, so Ochre's low sun stands in a blue glow as Mars's does.
const AHEAD: Vec3 = Vec3::new(2.5e-6, 4.5e-6, 8.5e-6);

/// Ochre's air: thin, the more of it fine rust dust, so the sky is
/// butterscotch overhead and brown to the horizon. The dust is Mars's
/// (bevy's `ScatteringMedium::mars`), three times as thick on a calm day and
/// `thick` times that as the weather lifts it (`clouds::Weather::dust`).
fn dust(thick: f32) -> ScatteringMedium {
    let blown = (thick - 1.0).max(0.0) * BLOWN;
    ScatteringMedium::new(
        MEDIUM,
        MEDIUM,
        [
            ScatteringTerm {
                absorption: Vec3::ZERO,
                scattering: Vec3::new(9.91e-8, 2.32e-7, 5.65e-7),
                falloff: Falloff::Exponential {
                    scale: 8_000.0 / OCHRE_AIR,
                },
                phase: PhaseFunction::Rayleigh,
            },
            ScatteringTerm {
                absorption: Vec3::new(1.26e-6, 5.25e-6, 9.33e-6) * 3.0 * thick,
                scattering: (Vec3::new(30.67e-6, 25.39e-6, 20.93e-6) - AHEAD) * 3.0 * thick,
                falloff: Falloff::Exponential {
                    scale: DUST_HEIGHT / OCHRE_AIR,
                },
                phase: PhaseFunction::Mie { asymmetry: 0.6 },
            },
            ScatteringTerm {
                absorption: Vec3::ZERO,
                scattering: AHEAD * 3.0 * thick,
                falloff: Falloff::Exponential {
                    scale: DUST_HEIGHT / OCHRE_AIR,
                },
                phase: PhaseFunction::Mie { asymmetry: 0.9 },
            },
            ScatteringTerm {
                absorption: Vec3::new(1.26e-6, 5.25e-6, 9.33e-6) * blown,
                scattering: Vec3::new(30.67e-6, 25.39e-6, 20.93e-6) * blown,
                falloff: Falloff::Exponential {
                    scale: BLOWN_HEIGHT / OCHRE_AIR,
                },
                phase: PhaseFunction::Mie { asymmetry: 0.7 },
            },
        ],
    )
    .with_label("ochre_dust")
}

/// What ozone takes of each colour a metre, at the screen's own red (610 nm):
/// Hillaire's is for 680, which it hardly stops, and left a violet limb.
const OZONE: Vec3 = Vec3::new(2.0e-6, 1.75e-6, 0.12e-6);

/// Earth's air as Hillaire's 2020 sky has it, over [`AIR`]: bevy's own is
/// scaled for 60 km of air, and swaps the haze's scattering and absorption.
fn earth() -> ScatteringMedium {
    air(Vec3::ZERO, Vec3::ZERO)
}

/// Home's air full of rain, the light through it even and grey.
fn murk() -> ScatteringMedium {
    air(Vec3::splat(5.0e-6), Vec3::splat(1.0e-4))
}

/// Home's air, with murk low in it that takes and scatters so much a metre.
fn air(takes: Vec3, scatters: Vec3) -> ScatteringMedium {
    ScatteringMedium::new(
        MEDIUM,
        MEDIUM,
        [
            ScatteringTerm {
                absorption: takes,
                scattering: scatters,
                falloff: Falloff::Exponential {
                    scale: crate::world::weathering::falling::THINS / AIR,
                },
                phase: PhaseFunction::Isotropic,
            },
            ScatteringTerm {
                absorption: Vec3::ZERO,
                scattering: Vec3::new(5.802e-6, 13.558e-6, 33.100e-6),
                falloff: Falloff::Exponential {
                    scale: 8_000.0 / AIR,
                },
                phase: PhaseFunction::Rayleigh,
            },
            ScatteringTerm {
                absorption: Vec3::splat(0.444e-6),
                scattering: Vec3::splat(3.996e-6),
                falloff: Falloff::Exponential {
                    scale: 1_200.0 / AIR,
                },
                phase: PhaseFunction::Mie { asymmetry: 0.8 },
            },
            ScatteringTerm {
                absorption: OZONE,
                scattering: Vec3::ZERO,
                // Falloff runs from the top of the air (0) to the ground (1).
                falloff: Falloff::Tent {
                    center: 1.0 - 25_000.0 / AIR,
                    width: 30_000.0 / AIR,
                },
                phase: PhaseFunction::Isotropic,
            },
        ],
    )
    .with_label("earth_air")
}

/// Of the dust, the least change the air is made again for: each time its
/// tables are worked out again.
const DUST_STEP: f32 = 0.04;

/// A dry world's air as thick with dust as its weather has it.
fn thicken(
    time: Res<Time>,
    held: Option<Res<crate::world::clouds::Held>>,
    globe: Option<Res<crate::world::planet::Globe>>,
    airs: Option<Res<Airs>>,
    mut media: ResMut<Assets<ScatteringMedium>>,
    mut was: Local<f32>,
) {
    let (Some(held), Some(globe), Some(airs)) = (held, globe, airs) else {
        return;
    };
    if globe.land.rain > 0.0 {
        return;
    }
    let Some(air) = airs.0.get(globe.body) else {
        return;
    };
    let thick = held.weather_on(time.elapsed_secs(), true).dust.max(0.1);
    if (thick / was.max(0.1) - 1.0).abs() < DUST_STEP {
        return;
    }
    *was = thick;
    if let Some(mut medium) = media.get_mut(&air.medium) {
        *medium = dust(thick);
    }
}

fn spawn(mut commands: Commands, mut media: ResMut<Assets<ScatteringMedium>>) {
    let radius = crate::world::planet::RADIUS as f32;
    let airs = crate::world::weathering::Airs {
        clear: media.add(earth()),
        murk: media.add(murk()),
        drawn: media.add(earth()),
    };
    let home = Atmosphere {
        inner_radius: radius,
        outer_radius: radius + AIR,
        ..Atmosphere::earth(airs.drawn.clone())
    };
    let ochre_radius = crate::world::space::ochre_radius() as f32;
    let ochre = Atmosphere {
        inner_radius: ochre_radius,
        outer_radius: ochre_radius + OCHRE_AIR,
        ground_albedo: Vec3::new(0.4, 0.22, 0.12),
        medium: media.add(dust(1.0)),
    };
    commands.spawn((home.clone(), Transform::from_xyz(0.0, -radius, 0.0)));
    commands.insert_resource(airs);
    commands.insert_resource(Airs(vec![home, ochre]));
    commands.spawn((
        Lamp,
        DirectionalLight {
            illuminance: sunlight(),
            shadow_maps_enabled: true,
            // A touch past the default, so curved skin does not shade itself
            // in stripes that shimmer as it moves.
            shadow_normal_bias: 2.4,
            ..default()
        },
        SunDisk::EARTH,
        cascades(),
        // A crowd's shades are on a layer of their own, for this to cast.
        bevy::camera::visibility::RenderLayers::from_layers(&[
            0,
            crate::actors::people::baked::SHADES,
        ]),
    ));
}

/// Steps a ray from space takes through the air: at 16 the limb, crossed a
/// thousand kilometres at a slant, loses a third of its light, at 32 a seventh.
const SPACE_SAMPLES: u32 = 32;

/// Metres off the haze is worked out to from `up` metres over the ground: as
/// far as the land is seen, past which it stopped getting bluer as it dimmed.
fn haze_reach(up: f32, radius: f32) -> f32 {
    let horizon = (2.0 * radius * up.max(0.0)).sqrt();
    (horizon * 1.2).max(AtmosphereSettings::default().aerial_view_lut_max_distance)
}

type Looking<'a> = (&'a Transform, Option<&'a mut AtmosphereSettings>);

/// The planet is kept under the eye, as the far sea is: the world is flat
/// ground and only looks round, so the horizon curves by the eye's height
/// alone, wherever over the ground it has flown.
fn centre(
    space: Option<Res<crate::world::space::Space>>,
    globe: Option<Res<crate::world::planet::Globe>>,
    airs: Option<Res<Airs>>,
    mut eye: Query<Looking, (With<Eye>, Without<Atmosphere>)>,
    mut air: Query<(&mut Transform, &mut Atmosphere)>,
) {
    let (Ok((eye, settings)), Ok((mut air, mut atmosphere))) = (eye.single_mut(), air.single_mut())
    else {
        return;
    };
    let body = globe.as_ref().map_or(0, |globe| globe.body);
    if let Some(wanted) = airs.as_ref().and_then(|airs| airs.0.get(body))
        && atmosphere.medium != wanted.medium
    {
        *atmosphere = wanted.clone();
    }
    let radius = atmosphere.inner_radius;
    let out = space.as_ref().is_some_and(|space| space.at.is_some());
    if let Some(mut settings) = settings {
        // The sky's tables are made for an eye inside the air; from outside
        // it the air is marched through instead.
        if matches!(settings.rendering_method, AtmosphereMode::Raymarched) != out {
            settings.rendering_method = match out {
                true => AtmosphereMode::Raymarched,
                false => AtmosphereMode::LookupTexture,
            };
            settings.sky_max_samples = match out {
                true => SPACE_SAMPLES,
                false => AtmosphereSettings::default().sky_max_samples,
            };
        }
        let reach = haze_reach(eye.translation.y, radius);
        if (reach / settings.aerial_view_lut_max_distance - 1.0).abs() > 0.05 {
            settings.aerial_view_lut_max_distance = reach;
        }
    }
    // Out of the air it is the ball's, drawn as near and as small as that is.
    let under = match space.and_then(|space| space.ball) {
        Some(ball) => Transform::from_translation(ball.centre).with_scale(Vec3::splat(ball.scale)),
        None => Transform::from_xyz(eye.translation.x, -radius, eye.translation.z),
    };
    air.set_if_neq(under);
}

/// The camera given the atmosphere, its lighting and an exposure to follow;
/// `RENTEARTH_AIR=0` leaves the atmosphere off, to time what it costs.
fn dress_eye(mut commands: Commands, eyes: Query<Entity, (With<Eye>, Without<Bloom>)>) {
    let air = crate::base::dev::get("RENTEARTH_AIR").is_none_or(|v| v != "0");
    for eye in &eyes {
        let mut eye = commands.entity(eye);
        eye.insert((
            Exposure { ev100: EV_DAY },
            // The sun's disk glows into the sky round it.
            Bloom::NATURAL,
        ));
        if air {
            eye.insert((
                AtmosphereSettings::default(),
                AtmosphereEnvironmentMapLight::default(),
            ));
        }
    }
}

/// Of the sky's light, the share left under a roof: the sky's map lights
/// every surface as if open to it, and a closed hold was washed grey.
const ROOFED_SKY: f32 = 0.05;
/// Stops the eye's exposure opens by under a roof, as an eye adjusts.
const ROOFED_STOPS: f32 = 2.0;

/// Stops the eye's exposure opens by for each doubling of a dry world's dust:
/// a storm's air lets through a few hundredths of the sun, and was black.
const DUST_STOPS: f32 = 1.4;

/// Stops it opens by with the sky closed over by rain.
const MURK_STOPS: f32 = 0.6;

/// How many times the eye's exposure has opened for being `roofed` over.
pub fn opened_by(roofed: f32) -> f32 {
    2f32.powf(ROOFED_STOPS * roofed)
}

/// How roofed over the eye is, eased: 0 in the open, 1 under a roof.
#[derive(Resource, Default)]
pub struct Roofed(pub f32);
/// Metres up a roof is looked for.
const ROOF_LOOK: f32 = 40.0;
/// Over the player's head, where the eye's own roof is looked for too.
const HEAD: f32 = 1.6;

/// The share of a fan of rays up from `from`, steep to low all round, that
/// strike something: a wing or an awning hides some, a room all.
fn roof_over(
    spatial: &avian3d::prelude::SpatialQuery,
    props: &avian3d::prelude::SpatialQueryFilter,
    from: Vec3,
) -> f32 {
    let mut ways = vec![Vec3::Y];
    for (rise, count) in [(2.0f32, 4), (1.0, 8)] {
        ways.extend((0..count).map(|k| {
            let turn = (k as f32 + 0.5) / count as f32 * std::f32::consts::TAU;
            Vec3::new(turn.cos(), rise, turn.sin())
        }));
    }
    let struck = ways
        .iter()
        .filter_map(|way| Dir3::new(*way).ok())
        .filter(|way| {
            spatial
                .cast_ray(from, *way, ROOF_LOOK, true, props)
                .is_some()
        })
        .count();
    struck as f32 / ways.len() as f32
}

/// How roofed over the eye is, eased, and the sky's light eased down by as
/// much. Roofed only where both the eye and the player it follows are, so the
/// camera swung under a wing over the open deck does not close the sky.
#[allow(clippy::type_complexity)]
fn roofed(
    time: Res<Time>,
    mut roof: ResMut<Roofed>,
    spatial: avian3d::prelude::SpatialQuery,
    mut eye: Query<
        (
            &GlobalTransform,
            &mut bevy::light::GeneratedEnvironmentMapLight,
            Option<&mut bevy::light::EnvironmentMapLight>,
        ),
        With<Eye>,
    >,
    player: Query<&GlobalTransform, With<crate::actors::people::Player>>,
    mut eased: Local<Option<f32>>,
) {
    let Ok((at, mut light, lit)) = eye.single_mut() else {
        return;
    };
    let props = avian3d::prelude::SpatialQueryFilter::from_mask(crate::places::solid::Layer::Prop);
    let mut wanted = roof_over(&spatial, &props, at.translation());
    if wanted > 0.0
        && let Ok(player) = player.single()
    {
        wanted = wanted.min(roof_over(
            &spatial,
            &props,
            player.translation() + Vec3::Y * HEAD,
        ));
    }
    let under = eased.get_or_insert(wanted);
    *under += (wanted - *under) * (1.0 - (-2.0 * time.delta_secs()).exp());
    roof.0 = *under;
    let sky = 1.0 - (1.0 - ROOFED_SKY) * *under;
    if (light.intensity - sky).abs() > 0.002 {
        light.intensity = sky;
    }
    if let Some(mut lit) = lit
        && (lit.intensity - sky).abs() > 0.002
    {
        lit.intensity = sky;
    }
}

fn tick(time: Res<Time>, keys: Res<ButtonInput<KeyCode>>, mut day: ResMut<Day>) {
    let mut hours = if day.running {
        time.delta_secs() * 24.0 / day_seconds()
    } else {
        0.0
    };
    if keys.pressed(KeyCode::BracketLeft) {
        hours -= WIND * time.delta_secs();
    }
    if keys.pressed(KeyCode::BracketRight) {
        hours += WIND * time.delta_secs();
    }
    if hours != 0.0 {
        day.hour = (day.hour + hours).rem_euclid(24.0);
        day.month = (day.month + hours / 24.0 / crate::world::moon::month_days()).rem_euclid(1.0);
    }
}

/// Metres up over which the light stops being home's and is the Sun's alone.
const ALOFT: (f64, f64) = (18_000.0, 55_000.0);

fn rise(
    mut day: ResMut<Day>,
    globe: Option<Res<crate::world::planet::Globe>>,
    space: Option<Res<crate::world::space::Space>>,
    bodies: Option<Res<crate::world::space::Bodies>>,
    eye: Query<&GlobalTransform, With<Eye>>,
) {
    let place = space.and_then(|space| space.at);
    let moon_seen = globe.as_deref().and_then(|globe| {
        let eye = place.or_else(|| Some(globe.out(eye.single().ok()?.translation())))?;
        let to = globe.turned(crate::world::moon::at(day.month) - eye);
        to.try_normalize()
    });
    if day.moon_seen != moon_seen {
        day.moon_seen = moon_seen;
    }
    let turned = globe.as_deref().map_or(Quat::IDENTITY, sky_turned);
    if day.turned != turned {
        day.turned = turned;
    }
    let wanted = match (place, globe, bodies) {
        (Some(place), Some(globe), Some(bodies)) => {
            let sun = day.sun();
            let over = (bodies.0.iter())
                .map(|body| over_limb(sun, globe.turned(body.centre - place), body.radius as f32))
                .fold(std::f32::consts::FRAC_PI_2, f32::min);
            let up = bodies.clearance(place);
            let out = smooth(((up - ALOFT.0) / (ALOFT.1 - ALOFT.0)) as f32);
            let ground = from_up(sun, up as f32, globe.planet.radius as f32).y;
            Some(Aloft {
                height: ground.lerp(as_lit(over), out),
                out,
            })
        }
        (None, Some(globe), _) => eye.single().ok().map(|eye| Aloft {
            height: from_up(day.sun(), eye.translation().y, globe.planet.radius as f32).y,
            out: 0.0,
        }),
        _ => None,
    };
    if day.aloft != wanted {
        day.aloft = wanted;
    }
}

/// Home's sky turned over the ground `globe` is laid on. Off home it stays
/// home's, as no other planet turns yet.
pub fn sky_turned(globe: &crate::world::planet::Globe) -> Quat {
    if globe.body != 0 {
        return Quat::IDENTITY;
    }
    let home = crate::world::planet::Globe::home().at_home();
    let axis = |way: Vec3| globe.turned_ground(home.planetward_ground(way));
    Quat::from_mat3(&Mat3::from_cols(
        axis(Vec3::X),
        axis(Vec3::Y),
        axis(Vec3::Z),
    ))
    .normalize()
}

/// Radians the `sun` stands clear of the limb of a ball of `radius`, its
/// middle `to` from the eye: below nought behind it.
fn over_limb(sun: Vec3, to: Vec3, radius: f32) -> f32 {
    sun.angle_between(to) - (radius / to.length().max(1.0)).clamp(0.0, 1.0).asin()
}

/// The sun's height on the ground that lights it as the sun `over` a limb
/// lights what is out of the air: all at once, with no air to dim it.
fn as_lit(over: f32) -> f32 {
    ((over.sin() - HANDOVER) * 2.9 + HANDOVER).clamp(-1.0, 1.0)
}

/// Where on the sky's arc something stands that the sun would at `hour`.
pub(crate) fn on_the_arc(hour: f32) -> Vec3 {
    let turn = (hour - 6.0) / 24.0 * std::f32::consts::TAU;
    let arc = Vec3::new(turn.cos(), turn.sin(), 0.0);
    Quat::from_rotation_x(TILT.to_radians()) * arc
}

/// How many times further round the world than the eye's own horizon the land
/// it looks out on is taken to lie.
const OUTLOOK: f32 = 1.2;

/// The sun as it stands over the land seen from `up` metres over a world of
/// `radius`: higher the higher the eye, which sees past the ground's dusk.
pub fn from_up(sun: Vec3, up: f32, radius: f32) -> Vec3 {
    let dip = (radius / (radius + up.max(0.0))).acos() * OUTLOOK;
    let over = (sun.y.clamp(-1.0, 1.0).asin() + dip).min(std::f32::consts::FRAC_PI_2);
    sun.with_y(over.sin().max(sun.y))
}

/// Seen from how high the sun stands, how much of the day's light there is:
/// none once it is well down, all once it is clear of the horizon.
pub fn daylight(sun: Vec3) -> f32 {
    let t = ((sun.y + 0.1) / 0.35).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn smooth(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Whether the light is the moon's, and its share of full strength.
fn handed(height: f32) -> (bool, f32) {
    let by_moon = height < HANDOVER;
    let past = (height - HANDOVER).abs();
    (by_moon, smooth(past / FADE))
}

/// The sun over the land seen from the eye at `at`, in the air or out of it.
pub fn seen(day: &Day, at: Vec3, globe: &crate::world::planet::Globe) -> Vec3 {
    match day.aloft {
        Some(aloft) => day.sun().with_y(aloft.height),
        None => from_up(day.sun(), at.y, globe.planet.radius as f32),
    }
}

#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn place(
    day: Res<Day>,
    mut lamp: Query<(&mut Transform, &mut DirectionalLight, &mut SunDisk), With<Lamp>>,
    mut eyes: Query<(&mut Exposure, &GlobalTransform), With<Eye>>,
    roofed: Res<Roofed>,
    shadowless: Option<Res<Shadowless>>,
    mut between: ResMut<GlobalAmbientLight>,
    mut was_moon: Local<bool>,
    (time, held, globe, falling): (
        Res<Time>,
        Option<Res<crate::world::clouds::Held>>,
        Option<Res<crate::world::planet::Globe>>,
        Option<Res<crate::world::weathering::falling::Falling>>,
    ),
) {
    let sun = day.sun();
    let light = day.light();
    let out = day.aloft.map_or(0.0, |aloft| aloft.out);
    let (by_moon, share) = handed(sun.y.lerp(day.height(), out));
    let (toward, full, colour) = match by_moon {
        // Come by through the limb, less of it, as the eye is open for it.
        false => (sun, sunlight() * day.gain().powf(-0.8 * out), Color::WHITE),
        // Never less than a quarter of full: with no moon at all the night
        // was black, and a game's night is seen.
        true => (day.moon(), MOONLIGHT * day.moonlit().max(0.25), MOON_TINT),
    };
    // The moon lights nothing from under the ground.
    let risen = match by_moon {
        true => smooth(toward.y / 0.1),
        false => 1.0,
    };
    for (mut transform, mut lamp, mut disk) in &mut lamp {
        let illuminance = full * share * risen;
        if (lamp.illuminance - illuminance).abs() > full.max(1.0) * 0.002 {
            lamp.illuminance = illuminance;
        }
        if lamp.color != colour {
            lamp.color = colour;
        }
        let from = match by_moon {
            false => day.hour,
            true => day.hour - day.month * 24.0,
        };
        let held = day.turned * on_the_arc((from / STEP).round() * STEP);
        transform
            .set_if_neq(Transform::from_translation(held * 100.0).looking_at(Vec3::ZERO, Vec3::Y));
        // A light below the ground only casts the shadows of the ground's
        // underside up through it.
        let up = (toward.y > -0.02 || out >= 1.0) && !shadowless.as_ref().is_some_and(|s| s.0);
        if lamp.shadow_maps_enabled != up {
            lamp.shadow_maps_enabled = up;
        }
        if *was_moon != by_moon {
            // The moon's disk is the dome's (`clouds.wesl`), with its phase.
            *disk = match by_moon {
                false => SunDisk::EARTH,
                true => SunDisk {
                    angular_size: 0.0,
                    intensity: 0.0,
                },
            };
        }
    }
    *was_moon = by_moon;
    // Up where the eye is open for the day past the ground's dusk, and the
    // ground under it has none.
    let high = (eyes.iter())
        .map(|(_, at)| at.translation().y)
        .fold(0.0, f32::max);
    let past = (light - daylight(sun)) * smooth((high - 8_000.0) / 12_000.0);
    let brightness = NIGHT * (1.0 - light) + FILL * past.max(light * out);
    if (between.brightness - brightness).abs() > NIGHT * 0.002 {
        between.brightness = brightness;
    }
    let dusted = match (held, globe.as_ref()) {
        (Some(held), Some(globe)) if globe.land.rain <= 0.0 => {
            held.weather_on(time.elapsed_secs(), true)
                .dust
                .max(1.0)
                .log2()
                * DUST_STOPS
        }
        _ => 0.0,
    };
    let murk = falling.map_or(0.0, |falling| falling.murk * (1.0 - roofed.0)) * MURK_STOPS;
    for (mut exposure, at) in &mut eyes {
        let under = (-at.translation().y.max(0.0) / DUST_HEIGHT).exp();
        let open = match globe.as_ref() {
            Some(globe) => daylight(seen(&day, at.translation(), globe)),
            None => light,
        };
        let ev100 =
            EV_NIGHT + (EV_DAY - EV_NIGHT) * open - ROOFED_STOPS * roofed.0 - dusted * under - murk;
        if (exposure.ev100 - ev100).abs() > 0.01 {
            exposure.ev100 = ev100;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(hour: f32) -> Vec3 {
        Day::at(hour, 0.5).sun()
    }

    #[test]
    fn the_sun_rises_east_and_sets_west() {
        assert!(at(6.0).x > 0.99 && at(6.0).y.abs() < 1e-4);
        assert!(at(18.0).x < -0.99 && at(18.0).y.abs() < 1e-4);
        assert!(at(12.0).y > 0.8, "high at noon");
        assert!(at(0.0).y < -0.8, "under the ground at midnight");
    }

    #[test]
    fn the_moon_stands_by_the_sun_new_and_opposite_it_full() {
        for hour in [0.0, 6.0, 13.0, 18.0] {
            let day = |month: f32| Day::at(hour, month);
            let (new, half, full) = (day(0.0), day(0.25), day(0.5));
            assert!(new.moon().dot(new.sun()) > 0.999);
            assert!(half.moon().dot(half.sun()).abs() < 0.001);
            assert!(full.moon().dot(full.sun()) < -0.999);
        }
    }

    #[test]
    fn the_moon_shows_its_phase_though_it_stands_opposite() {
        let moon = |month: f32| Day::at(0.0, month);
        let full = moon(0.5);
        assert!(full.moonlit() > 0.999);
        assert!(
            full.moon_lit_from().dot(full.moon()) < -0.999,
            "lit face on"
        );
        let new = moon(0.0);
        assert!(new.moonlit() < 0.001);
        assert!(
            new.moon_lit_from().dot(new.moon()) > 0.999,
            "lit from behind"
        );
        let half = moon(0.25);
        assert!((half.moonlit() - 0.5).abs() < 0.001);
        assert!(
            half.moon_lit_from().dot(half.moon()).abs() < 0.001,
            "lit side on"
        );
    }

    #[test]
    fn the_light_is_the_suns_through_twilight_and_the_moons_after() {
        assert_eq!(handed(at(12.0).y), (false, 1.0));
        assert_eq!(handed(at(18.0).y), (false, 1.0));
        assert_eq!(handed(at(0.0).y), (true, 1.0));
        let sun = Vec3::new(0.0, HANDOVER, 0.0);
        assert_eq!(handed(sun.y).1, 0.0, "nothing lit as it changes sides");
    }

    #[test]
    fn dusk_comes_later_to_an_eye_high_over_it() {
        let dusk = at(18.0);
        let from = |up: f32| daylight(from_up(dusk, up, 6_371_000.0));
        assert!((from(0.0) - daylight(dusk)).abs() < 1.0e-4);
        assert!(from(25_000.0) > 0.5, "{}", from(25_000.0));
        assert_eq!(daylight(from_up(at(0.0), 25_000.0, 6_371_000.0)), 0.0);
        let noon = at(12.0);
        assert!(from_up(noon, 400_000.0, 6_371_000.0).y >= noon.y);
    }

    #[test]
    fn out_of_the_air_the_day_ends_at_the_planets_limb() {
        let radius = 6_371_000.0;
        let down = Vec3::NEG_Y * (radius + 400_000.0);
        let lit = |sun: Vec3| daylight(Vec3::Y * as_lit(over_limb(sun, down, radius)));
        assert_eq!(lit(at(12.0)), 1.0);
        assert_eq!(lit(at(18.0)), 1.0, "past the ground's dusk");
        assert_eq!(lit(at(0.0)), 0.0, "in the planet's shadow");
    }

    #[test]
    fn night_is_dark_and_noon_is_day() {
        assert_eq!(daylight(at(0.0)), 0.0);
        assert_eq!(daylight(at(12.0)), 1.0);
        let dusk = daylight(at(18.2));
        assert!(dusk > 0.0 && dusk < 1.0);
    }

    #[test]
    fn the_haze_reaches_as_far_as_the_land_is_seen() {
        let radius = crate::world::planet::RADIUS as f32;
        assert_eq!(haze_reach(2.0, radius), haze_reach(-50.0, radius));
        for up in [2.0, 3_500.0, 20_000.0] {
            assert!(haze_reach(up, radius) > (2.0 * radius * up).sqrt());
        }
    }
}
