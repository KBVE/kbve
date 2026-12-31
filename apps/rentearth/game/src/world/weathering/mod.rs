//! A StandardMaterial weathered: rust and grime by its wear, and wet or
//! snowed on by what has [`Fallen`], one value for the whole world. What falls
//! is [`falling`]'s, what it falls on [`cover`]'s, and [`soak`] wets and
//! whitens all that is drawn under the open sky. [`overcast`] closes the sky
//! over it and [`air`] greys the light.

mod air;
pub mod cover;
pub mod falling;
pub mod lightning;
mod overcast;
pub mod soak;

use bevy::asset::uuid_handle;
use bevy::pbr::{ExtendedMaterial, MaterialExtension, MaterialPlugin, ScreenSpaceReflections};
use bevy::prelude::*;
use bevy::render::render_resource::AsBindGroup;
use bevy::shader::ShaderRef;

pub struct WeatheringPlugin;

impl Plugin for WeatheringPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins((
            MaterialPlugin::<Weathered>::default(),
            falling::FallingPlugin,
            lightning::LightningPlugin,
            soak::SoakPlugin,
            air::AirPlugin,
            overcast::OvercastPlugin,
        ))
        .init_resource::<Fallen>()
        .init_resource::<cover::Cover>()
        .add_systems(Startup, (compile, cover::lay))
        .add_systems(
            Update,
            (settle.after(falling::fall), follow_fallen, mirror).chain(),
        )
        .add_systems(PostUpdate, cover::look.after(TransformSystems::Propagate));
    }
}

pub use air::Airs;

pub type Weathered = ExtendedMaterial<StandardMaterial, Weathering>;

#[derive(Asset, AsBindGroup, Reflect, Clone, Default)]
pub struct Weathering {
    /// x wear, y sheltered (1 keeps the weather off), z wetness, w snow.
    #[uniform(100)]
    slots: Vec4,
}

impl Weathering {
    /// Worn by `wear` (0 new, 1 broken), out of the weather if `sheltered`.
    pub fn new(wear: f32, sheltered: bool, fallen: &Fallen) -> Self {
        let mut made = Self {
            slots: Vec4::new(0.0, if sheltered { 1.0 } else { 0.0 }, 0.0, 0.0),
        };
        made.set_wear(wear);
        made.set_fallen(fallen);
        made
    }

    pub fn wear(&self) -> f32 {
        self.slots.x
    }

    pub fn sheltered(&self) -> bool {
        self.slots.y > 0.5
    }

    pub fn set_wear(&mut self, wear: f32) {
        self.slots.x = wear.clamp(0.0, 1.0);
    }

    fn set_fallen(&mut self, fallen: &Fallen) {
        self.slots.z = fallen.wet.clamp(0.0, 1.0);
        self.slots.w = fallen.snow.clamp(0.0, 1.0);
    }
}

/// How wet the world's surfaces are and how much snow lies on them, 0 to 1.
#[derive(Resource, Default, Clone, Copy, PartialEq, Debug)]
pub struct Fallen {
    pub wet: f32,
    pub snow: f32,
    /// How far puddles have spread.
    pub pools: f32,
}

impl MaterialExtension for Weathering {
    fn fragment_shader() -> ShaderRef {
        SHADER.into()
    }
    fn deferred_fragment_shader() -> ShaderRef {
        SHADER.into()
    }
}

const SHADER: Handle<Shader> = uuid_handle!("5e0d7c41-93b2-4a6f-8c1e-f27a40b9d613");
const POOLED: Handle<Shader> = uuid_handle!("a8c3f15e-6b42-4d97-8e0a-3c71d9b52f64");

fn compile(mut shaders: ResMut<Assets<Shader>>) {
    let _ = shaders.insert(
        &POOLED,
        Shader::from_wesl(
            include_str!("pools.wesl"),
            "rentearth/weathering/pools.wesl".to_owned(),
        ),
    );
    let _ = shaders.insert(
        &SHADER,
        Shader::from_wesl(
            include_str!("weathering.wesl"),
            "rentearth/weathering/weathering.wesl".to_owned(),
        ),
    );
}

/// Seconds rain takes to wet a dry surface through, and a wet one to dry.
const WETS: f32 = 40.0;
const DRIES: f32 = 300.0;
/// Seconds rain takes to fill the puddles, and they to dry away.
const POOLS: f32 = 240.0;
const POOLS_DRY: f32 = 600.0;
/// Seconds from launch the mirror is on, dry or not (`mirror`).
const MIRROR_WARMS: f32 = 40.0;
/// Seconds snow takes to cover the ground, and to melt off it under rain or
/// none.
const COVERS: f32 = 90.0;
const MELTS: f32 = 180.0;
/// Changes smaller than this wait, so the materials are written now and then
/// rather than every frame.
const STEP: f32 = 0.02;

impl Fallen {
    pub fn any(&self) -> bool {
        self.wet > 0.0 || self.snow > 0.0 || self.pools > 0.0
    }
}

/// Wetter while it rains and whiter while it snows, drying and melting
/// slowly after.
fn settle(
    time: Res<Time>,
    falling: Res<falling::Falling>,
    mut fallen: ResMut<Fallen>,
    mut now: Local<Fallen>,
) {
    let dt = time.delta_secs();
    let snow = toward(now.snow, falling.snow, dt / COVERS, dt / MELTS);
    // Snow melting wets what it lay on.
    let rain = falling.rain.max((now.snow - falling.snow).clamp(0.0, 0.5));
    *now = Fallen {
        wet: toward(now.wet, rain, dt / WETS, dt / DRIES),
        snow,
        pools: toward(now.pools, falling.rain, dt / POOLS, dt / POOLS_DRY),
    };
    let due = |now: f32, told: f32| {
        (now - told).abs() >= STEP || (now != told && (now == 0.0 || now == 1.0))
    };
    if due(now.wet, fallen.wet) || due(now.snow, fallen.snow) || due(now.pools, fallen.pools) {
        *fallen = *now;
    }
}

/// While puddles stand, they mirror what is on the screen over them. On from
/// the start for a while too, so every pipeline it keys is built at load and
/// not when the rain comes.
fn mirror(
    mut commands: Commands,
    fallen: Res<Fallen>,
    time: Res<Time<Real>>,
    eyes: Query<(Entity, Has<ScreenSpaceReflections>), With<crate::actors::camera::Eye>>,
) {
    let wanted = fallen.pools > 0.0 || time.elapsed_secs() < MIRROR_WARMS;
    for (eye, has) in &eyes {
        match (wanted, has) {
            (true, false) => {
                commands.entity(eye).insert(ScreenSpaceReflections {
                    min_perceptual_roughness: 0.0..0.0,
                    max_perceptual_roughness: 0.05..0.1,
                    edge_fadeout: 0.0..0.12,
                    linear_steps: 4,
                    bisection_steps: 2,
                    ..default()
                });
            }
            (false, true) => {
                commands.entity(eye).remove::<ScreenSpaceReflections>();
            }
            _ => {}
        }
    }
}

/// `now` moved toward `wanted`, up by no more than `up` and down by `down`.
fn toward(now: f32, wanted: f32, up: f32, down: f32) -> f32 {
    match wanted > now {
        true => (now + up).min(wanted),
        false => (now - down).max(wanted),
    }
}

fn smooth(from: f32, to: f32, at: f32) -> f32 {
    let x = ((at - from) / (to - from)).clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}

/// What has fallen, written into every weathered material once.
fn follow_fallen(fallen: Res<Fallen>, mut materials: ResMut<Assets<Weathered>>) {
    if !fallen.is_changed() || fallen.is_added() {
        return;
    }
    for (_, material) in materials.iter_mut() {
        material.extension.set_fallen(&fallen);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rain_wets_in_under_a_minute_and_dries_over_minutes() {
        let mut wet = 0.0;
        for _ in 0..41 {
            wet = toward(wet, 1.0, 1.0 / WETS, 1.0 / DRIES);
        }
        assert_eq!(wet, 1.0);
        for _ in 0..60 {
            wet = toward(wet, 0.0, 1.0 / WETS, 1.0 / DRIES);
        }
        assert!(wet > 0.75 && wet < 0.85);
        for _ in 0..300 {
            wet = toward(wet, 0.0, 1.0 / WETS, 1.0 / DRIES);
        }
        assert_eq!(wet, 0.0);
    }

    #[test]
    fn wear_is_kept_between_new_and_broken() {
        let mut w = Weathering::new(1.4, false, &Fallen::default());
        assert_eq!(w.wear(), 1.0);
        w.set_wear(-0.2);
        assert_eq!(w.wear(), 0.0);
    }

    #[test]
    fn what_falls_reaches_every_weathered_material() {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .init_resource::<Assets<Weathered>>()
            .init_resource::<Fallen>()
            .add_systems(Update, follow_fallen);
        let made = app
            .world_mut()
            .resource_mut::<Assets<Weathered>>()
            .add(Weathered {
                base: StandardMaterial::default(),
                extension: Weathering::new(0.3, true, &Fallen::default()),
            });
        app.update();
        *app.world_mut().resource_mut::<Fallen>() = Fallen {
            wet: 0.8,
            snow: 0.25,
            pools: 0.0,
        };
        app.update();
        let slots = app
            .world()
            .resource::<Assets<Weathered>>()
            .get(&made)
            .unwrap()
            .extension
            .slots;
        assert_eq!(slots, Vec4::new(0.3, 1.0, 0.8, 0.25));
    }
}
