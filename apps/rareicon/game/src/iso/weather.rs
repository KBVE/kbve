//! The weather drawn over the shown picture: rain falling, mist drifting in
//! banks, an overcast sky's grey, all under the time of day's light. Its own
//! quad over the shown one, as the shown material is at the four uniforms
//! WebGL2 on Safari allows it.
//!
//! The weather is the world clock's under the sky the server sends with the
//! hour, as the rules read it, so what is drawn is what a sight or a march is
//! weighed by. A change eases in over [`SETTLES`] seconds rather than at the
//! spell's edge. How hard it comes down -- a drizzle or a storm, a haze or a
//! fog -- is the spell's [`Strength`], rolled from the same clock.

use bevy::asset::uuid_handle;
use bevy::camera::visibility::RenderLayers;
use bevy::pbr::{Material, MaterialPlugin};
use bevy::prelude::*;
use bevy::render::render_resource::AsBindGroup;
use bevy::shader::ShaderRef;
use rareicon_world::weather::{Sky, Strength, Weather};

use super::globals::{Globals, Slot};
use crate::world::clock::Clock;

/// Seconds a change of weather takes to draw in full.
pub const SETTLES: f32 = 4.0;

/// Seconds of rain that soak the ground through, and of anything else that
/// dry it again: puddles come in over a shower and linger after it.
pub const SOAKS: f32 = 90.0;
pub const DRIES: f32 = 300.0;

/// How soaked the ground is, nought to one, as the lawn's puddles read it:
/// the lawn darkens first, then the lowest of it holds water, and the
/// puddles spread from there as it soaks.
#[derive(Resource, Clone, Copy, Debug, Default, PartialEq)]
pub struct Soaked(pub f32);

impl Soaked {
    /// After `seconds` more of `weather` coming down as `strength`: rain
    /// soaks the ground as far as it is hard, a drizzle never through, and
    /// anything else dries it.
    pub fn after(self, weather: Weather, strength: Strength, seconds: f32) -> Soaked {
        let most = match (weather, strength) {
            (Weather::Rain, Strength::Light) => 0.45,
            (Weather::Rain, Strength::Steady) => 0.8,
            (Weather::Rain, Strength::Heavy) => 1.0,
            _ => 0.0,
        };
        let next = match self.0 < most {
            true => (self.0 + seconds / SOAKS).min(most),
            false => (self.0 - seconds / DRIES).max(most),
        };
        Soaked(next.clamp(0.0, 1.0))
    }
}

/// A strength held over the clock's, for a picture of one; see `dev::shot`.
#[derive(Resource, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct HeldStrength(pub Option<Strength>);

/// The sky the world is under, as the server last said with the hour; the
/// forecast until it has.
#[derive(Resource, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Under(pub Sky);

/// How much of each weather is drawn, each nought to one, and how much of a
/// storm's lightning.
#[derive(Resource, Clone, Copy, Debug, Default, PartialEq)]
pub struct Drawn {
    pub rain: f32,
    pub mist: f32,
    pub overcast: f32,
    pub storm: f32,
}

impl Drawn {
    /// `weather` drawn in full as hard as `strength` brings it. Rain falls
    /// from an overcast sky, a heavy one with lightning in it, and a fog
    /// greys the light half as much.
    pub fn of(weather: Weather, strength: Strength) -> Drawn {
        let hard = match strength {
            Strength::Light => 0.4,
            Strength::Steady => 0.7,
            Strength::Heavy => 1.0,
        };
        match weather {
            Weather::Clear => Drawn::default(),
            Weather::Overcast => Drawn {
                overcast: 1.0,
                ..default()
            },
            Weather::Rain => Drawn {
                rain: hard,
                overcast: 0.5 + 0.5 * hard,
                storm: f32::from(u8::from(strength == Strength::Heavy)),
                ..default()
            },
            Weather::Fog => Drawn {
                mist: hard,
                overcast: 0.5 * hard,
                ..default()
            },
        }
    }

    /// Each part moved toward `to`'s by at most `step`.
    fn toward(self, to: Drawn, step: f32) -> Drawn {
        let go = |from: f32, to: f32| from + (to - from).clamp(-step, step);
        Drawn {
            rain: go(self.rain, to.rain),
            mist: go(self.mist, to.mist),
            overcast: go(self.overcast, to.overcast),
            storm: go(self.storm, to.storm),
        }
    }

    fn none(&self) -> bool {
        self.rain <= 0.0 && self.mist <= 0.0 && self.overcast <= 0.0
    }
}

/// The weather at the world clock's now, under `under`.
pub fn now(clock: Option<&Clock>, under: Option<&Under>) -> Weather {
    clock.map_or(Weather::Clear, |clock| {
        under.map_or(Sky::Forecast, |under| under.0).at(clock.0)
    })
}

/// How hard the weather at the world clock's now comes down, unless a
/// picture holds one.
pub fn strength_now(clock: Option<&Clock>, held: Option<&HeldStrength>) -> Strength {
    held.and_then(|held| held.0).unwrap_or_else(|| {
        clock.map_or(Strength::Steady, |clock| {
            rareicon_world::weather::strength(clock.0)
        })
    })
}

/// Whether a storm's lightning lights the sky at all: the Options pick, kept
/// as `lightning`. Off for anybody a flash is too much for.
#[derive(Resource, Clone, Copy, Debug, PartialEq, Eq)]
pub struct Lightning(pub bool);

impl Lightning {
    pub fn asked() -> Lightning {
        Lightning(crate::settings::asked("lightning").as_deref() != Some("off"))
    }
}

/// Seconds between one of a storm's flashes and the next at the soonest, and
/// how long one takes to come up and to die away. Gentle on purpose, with
/// the switch above for anybody it is still too much for: one soft rise and
/// fall a round, no flicker, never sharp, and far under three a second.
const ROLL: f32 = 9.0;
const RISES: f32 = 0.15;
const FADES: f32 = 0.6;

/// A storm's lightning at `seconds`, nought to one: one swell at a different
/// moment of every [`ROLL`].
fn lightning(seconds: f32) -> f32 {
    let round = (seconds / ROLL).floor();
    let at = ((round * 12.9898).sin() * 43_758.547).fract().abs() * (ROLL - RISES - FADES);
    let since = seconds - round * ROLL - at;
    match since {
        t if (0.0..RISES).contains(&t) => t / RISES,
        t if (RISES..RISES + FADES).contains(&t) => 1.0 - (t - RISES) / FADES,
        _ => 0.0,
    }
}

#[derive(Asset, TypePath, AsBindGroup, Clone)]
pub struct WeatherMaterial {
    /// [`super::globals::GLOBALS`], where `paint` writes what moves each frame.
    #[texture(0, sample_type = "float", filterable = false)]
    globals: Handle<Image>,
}

impl Material for WeatherMaterial {
    fn fragment_shader() -> ShaderRef {
        SHADER.into()
    }

    fn alpha_mode(&self) -> AlphaMode {
        AlphaMode::Blend
    }
}

const SHADER: Handle<Shader> = uuid_handle!("5b2e9d14-7a63-4c80-9f1e-3d6c8a27b0f5");

/// The quad the weather is drawn on, a child of the shown one so it is sized
/// with it.
#[derive(Resource)]
struct Sheet {
    quad: Entity,
}

pub struct WeatherPlugin;

impl Plugin for WeatherPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins(MaterialPlugin::<WeatherMaterial>::default())
            .init_resource::<Under>()
            .init_resource::<Drawn>()
            .init_resource::<Soaked>()
            .init_resource::<HeldStrength>()
            .insert_resource(Lightning::asked())
            .add_systems(Startup, compile)
            .add_systems(PostStartup, spread)
            .add_systems(Update, reckon.after(crate::world::clock::tick))
            .add_systems(PostUpdate, paint);
    }
}

fn compile(mut shaders: ResMut<Assets<Shader>>) {
    let _ = shaders.insert(
        &SHADER,
        super::wesl(
            format!(
                "{}{}",
                super::shader_constants(),
                include_str!("weather.wesl")
            ),
            "rareicon/iso/weather.wesl",
        ),
    );
}

fn spread(
    canvas: Option<Res<super::Canvas>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<WeatherMaterial>>,
    rehearsing: Option<Res<crate::rehearse::Rehearsing>>,
    mut commands: Commands,
) {
    let Some(canvas) = canvas else { return };
    let material = materials.add(WeatherMaterial {
        globals: super::globals::GLOBALS,
    });
    let quad = commands
        .spawn((
            Mesh3d(meshes.add(Rectangle::new(1.0, 1.0))),
            MeshMaterial3d(material.clone()),
            Transform::from_xyz(0.0, 0.0, 0.5),
            RenderLayers::layer(super::SHOWN),
            Visibility::Hidden,
            ChildOf(canvas.quad),
        ))
        .id();
    commands.spawn((
        Mesh3d(meshes.add(Rectangle::new(1.0, 1.0))),
        MeshMaterial3d(materials.add(WeatherMaterial {
            globals: super::globals::GLOBALS,
        })),
        Transform::from_xyz(0.0, -10_000.0, 0.5),
        RenderLayers::layer(super::SHOWN),
        ChildOf(canvas.quad),
        crate::rehearse::rehearsal(rehearsing.as_deref()),
    ));
    commands.insert_resource(Sheet { quad });
}

pub(crate) fn reckon(
    time: Res<Time>,
    clock: Option<Res<Clock>>,
    under: Res<Under>,
    held: Option<Res<HeldStrength>>,
    mut drawn: ResMut<Drawn>,
    mut soaked: ResMut<Soaked>,
    mut globals: ResMut<super::globals::Globals>,
) {
    let weather = now(clock.as_deref(), Some(&under));
    let strength = strength_now(clock.as_deref(), held.as_deref());
    let next = drawn.toward(Drawn::of(weather, strength), time.delta_secs() / SETTLES);
    drawn.set_if_neq(next);
    let wetter = soaked.after(weather, strength, time.delta_secs());
    soaked.set_if_neq(wetter);
    super::globals::Globals::set(
        &mut globals,
        super::globals::Slot::Wet,
        Vec4::new(soaked.0, 0.0, 0.0, 0.0),
    );
}

fn paint(
    time: Res<Time>,
    drawn: Res<Drawn>,
    lit: Res<Lightning>,
    clock: Res<crate::world::daylight::TimeOfDay>,
    sheet: Option<Res<Sheet>>,
    windows: Query<&Window>,
    mut shown: Query<&mut Visibility>,
    mut globals: ResMut<Globals>,
) {
    let Some(sheet) = sheet else { return };
    let showing = match drawn.none() {
        true => Visibility::Hidden,
        false => Visibility::Inherited,
    };
    if let Ok(mut visibility) = shown.get_mut(sheet.quad) {
        visibility.set_if_neq(showing);
    }
    // Written under a clear sky too: the smoke is laid by the same view.
    let scale = windows.single().map_or(1.0, Window::scale_factor);
    let Some((pan, art)) = super::view_on_the_world() else {
        return;
    };
    let Ok(window) = windows.single() else {
        return;
    };
    // The window's top left on the world, right and down, so a pixel's own
    // place over it is all the shader adds.
    let middle = Vec2::new(window.width(), window.height()) / 2.0 / art.max(f32::EPSILON);
    let corner = Vec2::new(pan.x - middle.x, -pan.y - middle.y);
    let light = crate::world::daylight::light_at(clock.clock);
    let look = Vec4::new(
        drawn.rain,
        drawn.mist,
        drawn.overcast,
        time.elapsed_secs_wrapped(),
    );
    let flash = match lit.0 {
        true => lightning(time.elapsed_secs_wrapped()) * drawn.storm,
        false => 0.0,
    };
    let view = Vec4::new(corner.x, corner.y, (art * scale).max(f32::EPSILON), flash);
    Globals::set(&mut globals, Slot::Look, look);
    Globals::set(&mut globals, Slot::View, view);
    Globals::set(&mut globals, Slot::Light, light.extend(1.0));
}

#[cfg(test)]
mod tests {
    use super::*;
    use rareicon_world::WorldTime;

    #[test]
    fn what_is_drawn_is_the_weather_the_rules_read_on_the_client_clock() {
        for days in [0.1, 0.7, 2.3, 5.9, 11.4, 40.2] {
            let at = WorldTime::from_days(days);
            let clock = Clock(at);
            let under = Under(Sky::Forecast);
            assert_eq!(
                now(Some(&clock), Some(&under)),
                rareicon_world::weather::forecast(at),
                "day {days}"
            );
        }
    }

    #[test]
    fn a_held_weather_is_drawn_whatever_the_hour() {
        for weather in Weather::ALL {
            let under = Under(Sky::Held(weather));
            for days in [0.0, 0.5, 3.25, 17.75] {
                let clock = Clock(WorldTime::from_days(days));
                assert_eq!(now(Some(&clock), Some(&under)), weather);
            }
        }
    }

    #[test]
    fn rain_falls_from_an_overcast_sky_and_clear_draws_nothing() {
        for strength in Strength::ALL {
            assert!(Drawn::of(Weather::Clear, strength).none());
            let rain = Drawn::of(Weather::Rain, strength);
            assert!(rain.rain > 0.0 && rain.overcast > 0.0);
            assert!(Drawn::of(Weather::Fog, strength).mist > 0.0);
        }
    }

    #[test]
    fn a_storm_falls_harder_than_a_drizzle_and_only_it_has_lightning() {
        let drizzle = Drawn::of(Weather::Rain, Strength::Light);
        let storm = Drawn::of(Weather::Rain, Strength::Heavy);
        assert!(storm.rain > drizzle.rain);
        assert_eq!((drizzle.storm, storm.storm), (0.0, 1.0));
        let haze = Drawn::of(Weather::Fog, Strength::Light);
        assert!(Drawn::of(Weather::Fog, Strength::Heavy).mist > haze.mist);
    }

    /// Nothing that flickers: a frame at sixty a second never brightens by
    /// more than a step of the swell, and there is one swell to a round.
    #[test]
    fn lightning_swells_and_fades_once_a_round_and_never_flickers() {
        let frame = 1.0 / 60.0;
        let mut was = 0.0;
        let mut rises = 0;
        for n in 0..(60.0 * ROLL * 20.0) as usize {
            let now = lightning(n as f32 * frame);
            assert!(now - was <= frame / RISES + 1e-4, "a jump at frame {n}");
            if was == 0.0 && now > 0.0 {
                rises += 1;
            }
            was = now;
        }
        assert!((18..=21).contains(&rises), "{rises} flashes in 20 rounds");
    }

    #[test]
    fn lightning_switched_off_stays_off() {
        crate::settings::keep("lightning", "off");
        assert!(!Lightning::asked().0);
        crate::settings::keep("lightning", "on");
        assert!(Lightning::asked().0);
    }

    #[test]
    fn a_change_of_weather_eases_in_over_its_seconds() {
        let mut app = App::new();
        app.insert_resource(Time::<()>::default())
            .insert_resource(Clock(WorldTime::from_days(1.0)))
            .insert_resource(Under(Sky::Held(Weather::Rain)))
            .insert_resource(HeldStrength(Some(Strength::Heavy)))
            .init_resource::<Drawn>()
            .init_resource::<Soaked>()
            .init_resource::<crate::iso::globals::Globals>()
            .add_systems(Update, reckon);
        let step = std::time::Duration::from_secs_f32(SETTLES / 4.0);
        app.world_mut().resource_mut::<Time>().advance_by(step);
        app.update();
        let partway = *app.world().resource::<Drawn>();
        assert!(
            partway.rain > 0.2 && partway.rain < 0.3,
            "{partway:?} after a quarter"
        );
        assert!(app.world().resource::<Soaked>().0 > 0.0, "no wetter");
        for _ in 0..4 {
            app.world_mut().resource_mut::<Time>().advance_by(step);
            app.update();
        }
        assert_eq!(
            *app.world().resource::<Drawn>(),
            Drawn::of(Weather::Rain, Strength::Heavy)
        );
    }

    #[test]
    fn rain_soaks_the_ground_as_hard_as_it_falls_and_it_dries_slower_than_it_wet() {
        let heavy = Strength::Heavy;
        let soaked = Soaked::default().after(Weather::Rain, heavy, SOAKS / 2.0);
        assert_eq!(soaked, Soaked(0.5));
        assert_eq!(soaked.after(Weather::Rain, heavy, SOAKS), Soaked(1.0));
        let drizzled = Soaked::default().after(Weather::Rain, Strength::Light, SOAKS);
        assert!(
            drizzled.0 < 0.5,
            "a drizzle soaked it through: {drizzled:?}"
        );
        assert!(
            Soaked(1.0).after(Weather::Rain, Strength::Light, 1.0).0 < 1.0,
            "a storm's puddles did not shrink in the drizzle after"
        );
        let drying = Soaked(1.0).after(Weather::Clear, heavy, SOAKS);
        assert!(drying.0 > 0.5, "dried as fast as it soaked: {drying:?}");
        assert_eq!(Soaked(0.1).after(Weather::Fog, heavy, DRIES), Soaked(0.0));
    }
}
