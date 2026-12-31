//! Clouds: a layer of cumulus between two heights, marched through shaped
//! noise along each line of sight and lit by whichever of the sun and moon
//! is up (Schneider, *The Real-time Volumetric Cloudscapes of Horizon Zero
//! Dawn*, 2015).
//!
//! They are marched a sixteenth of the pixels a frame (`cloud_pass`) and laid
//! over the picture by a dome that follows the eye, under its stars. The noise is made here once as the game starts, as the sea's foam
//! is, rather than kept as a file.

use bevy::asset::{RenderAssetUsages, uuid_handle};
use bevy::image::{ImageAddressMode, ImageFilterMode, ImageSampler, ImageSamplerDescriptor};
use bevy::light::{NotShadowCaster, NotShadowReceiver};
use bevy::pbr::{Material, MaterialPlugin};
use bevy::prelude::*;
use bevy::render::render_resource::{AsBindGroup, Extent3d, TextureDimension, TextureFormat};
use bevy::render::storage::ShaderBuffer;
use bevy::shader::ShaderRef;

use crate::actors::camera::Eye;
use crate::world::sky::Day;

pub struct CloudsPlugin;

impl Plugin for CloudsPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Held>();
        // `RENTEARTH_CLOUDS=0` leaves them out, to time a frame without.
        if crate::base::dev::get("RENTEARTH_CLOUDS").is_some_and(|v| v == "0") {
            return;
        }
        app.add_plugins((
            MaterialPlugin::<Sky>::default(),
            crate::world::cloud_pass::CloudPassPlugin,
        ))
        .add_systems(Startup, (compile, spawn, hold))
        .add_systems(PostUpdate, follow)
        .add_systems(Update, light);
    }
}

/// How deep the layer is, from its floor (which the weather sets) to its
/// ceiling, in metres.
pub(crate) const DEEP: f32 = 1600.0;
/// The dome's radius: inside the camera's far plane.
const DOME: f32 = 900.0;
/// Texels a side of the noise.
const SIDE: usize = 96;

const NOISE: Handle<Image> = uuid_handle!("b3e7a1c4-5d92-4f60-8a1e-c2d47f9b6035");
const SHADER: Handle<Shader> = uuid_handle!("7c41d8e2-0a6b-4b35-9f17-3e58c9a2d640");
const MARCH: Handle<Shader> = uuid_handle!("e5a03b71-9c2d-4f84-b6e1-27d8c4f93a50");
pub(crate) const TRACE: Handle<Shader> = uuid_handle!("41c8e9d2-6b3a-4e07-9f51-a2d7c08b6e34");
pub(crate) const RESOLVE: Handle<Shader> = uuid_handle!("8d2f61b4-0e97-4c3a-a5d8-f19c3e7b2064");
/// The one material, read by the dome and the pass that marches the layer.
pub(crate) const MATERIAL: Handle<Clouds> = uuid_handle!("c73e0a95-4b18-4d6f-9e2a-58b1d7f0c3e6");

/// The layer as marched (`cloud_pass`): what changes each frame rides in
/// buffers of its own, so this is made once and left.
#[derive(Asset, AsBindGroup, Reflect, Clone)]
pub struct Clouds {
    /// What the layer is lit by ([`Shone`]).
    #[storage(0, read_only)]
    shone: Handle<ShaderBuffer>,
    /// The sky's light, and the time.
    #[storage(1, read_only)]
    sky: Handle<ShaderBuffer>,
    #[storage(3, read_only)]
    layer: Handle<ShaderBuffer>,
    /// Red a billowing base shape, the rest finer and finer cells to wear its
    /// edges away with.
    #[texture(4, dimension = "3d")]
    #[sampler(5)]
    noise: Handle<Image>,
    /// The cloud map of the planet the world is on (`cloud_map`).
    #[texture(11, dimension = "cube")]
    #[sampler(12)]
    map: Handle<Image>,
    #[storage(13, read_only)]
    overhead: Handle<ShaderBuffer>,
    #[storage(14, read_only)]
    frame: Handle<ShaderBuffer>,
    #[texture(20)]
    #[sampler(21)]
    seen: Handle<Image>,
}

/// The dome round the eye: the stars and moon, the layer as the pass left
/// it, and the shadow it casts on what is drawn.
#[derive(Asset, AsBindGroup, Reflect, Clone)]
pub struct Sky {
    #[storage(0, read_only)]
    shone: Handle<ShaderBuffer>,
    #[storage(1, read_only)]
    sky: Handle<ShaderBuffer>,
    #[storage(3, read_only)]
    layer: Handle<ShaderBuffer>,
    #[texture(4, dimension = "3d")]
    #[sampler(5)]
    noise: Handle<Image>,
    #[storage(13, read_only)]
    overhead: Handle<ShaderBuffer>,
    #[storage(14, read_only)]
    frame: Handle<ShaderBuffer>,
    /// The layer as marched and carried from frame to frame, one written
    /// while the other is read.
    #[texture(15)]
    #[sampler(16)]
    seen_one: Handle<Image>,
    #[texture(17)]
    seen_two: Handle<Image>,
    /// How much of the light the layer lets through, along the light.
    #[texture(18)]
    shadow: Handle<Image>,
    #[texture(19)]
    shadow_far: Handle<Image>,
}

impl Material for Sky {
    fn fragment_shader() -> ShaderRef {
        SHADER.into()
    }

    fn alpha_mode(&self) -> AlphaMode {
        AlphaMode::Premultiplied
    }

    /// Drawn first of what lets light through, so a ship's glow is not
    /// shaded by the cloud.
    fn depth_bias(&self) -> f32 {
        -1.0e7
    }

    /// Over all that is drawn, near or far: the shadow falls on all of it,
    /// and the shader puts the cloud behind what stands in front of it.
    fn specialize(
        _: &bevy::pbr::MaterialPipeline,
        descriptor: &mut bevy::render::render_resource::RenderPipelineDescriptor,
        _: &bevy::mesh::MeshVertexBufferLayoutRef,
        _: bevy::pbr::MaterialPipelineKey<Self>,
    ) -> Result<(), bevy::render::render_resource::SpecializedMeshPipelineError> {
        if let Some(depth) = descriptor.depth_stencil.as_mut() {
            depth.depth_compare = Some(bevy::render::render_resource::CompareFunction::Always);
        }
        Ok(())
    }
}

impl bevy::sprite_render::Material2d for Clouds {
    fn fragment_shader() -> ShaderRef {
        TRACE.into()
    }
}

fn compile(
    mut commands: Commands,
    mut shaders: ResMut<Assets<Shader>>,
    mut images: ResMut<Assets<Image>>,
) {
    for (handle, source, path) in [
        (&SHADER, include_str!("clouds.wesl"), "clouds"),
        (&MARCH, include_str!("cloud_march.wesl"), "cloud_march"),
        (&TRACE, include_str!("cloud_trace.wesl"), "cloud_trace"),
        (
            &RESOLVE,
            include_str!("cloud_resolve.wesl"),
            "cloud_resolve",
        ),
    ] {
        let _ = shaders.insert(
            handle,
            Shader::from_wesl(source, format!("rentearth/{path}.wesl")),
        );
    }
    let noise = noise();
    // Kept here too, to tell how much cloud stands between the eye and the
    // light (`shade`).
    commands.insert_resource(Shape(noise.data.clone().unwrap_or_default()));
    let _ = images.insert(&NOISE, noise);
}

#[derive(Component)]
struct Dome;

fn spawn(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut clouds: ResMut<Assets<Clouds>>,
    mut skies: ResMut<Assets<Sky>>,
) {
    // Seen from inside, so its faces are turned to face in.
    let Ok(sphere) = Sphere::new(DOME).mesh().ico(4) else {
        return;
    };
    commands.spawn((
        Dome,
        crate::world::space::Aloft,
        Mesh3d(
            meshes.add(
                sphere
                    .with_inverted_winding()
                    .unwrap_or_else(|_| Sphere::new(DOME).mesh().uv(32, 18)),
            ),
        ),
        MeshMaterial3d(skies.add(Sky {
            shone: SHONE,
            sky: SKY,
            layer: LAYER,
            noise: NOISE,
            overhead: crate::world::cloud_map::OVERHEAD,
            frame: crate::world::cloud_pass::FRAME,
            seen_one: crate::world::cloud_pass::SEEN[0].clone(),
            seen_two: crate::world::cloud_pass::SEEN[1].clone(),
            shadow: crate::world::cloud_pass::SHADOW,
            shadow_far: crate::world::cloud_pass::SHADOW_FAR,
        })),
        NotShadowCaster,
        NotShadowReceiver,
    ));
    let _ = clouds.insert(
        &MATERIAL,
        Clouds {
            shone: SHONE,
            sky: SKY,
            layer: LAYER,
            noise: NOISE,
            map: crate::world::cloud_map::map(0),
            overhead: crate::world::cloud_map::OVERHEAD,
            frame: crate::world::cloud_pass::FRAME,
            seen: crate::world::cloud_map::SEEN,
        },
    );
}

/// The sky's light and the time, and the layer and its drift: each frame's,
/// so kept apart from the material (`base::held`).
const SHONE: Handle<ShaderBuffer> = uuid_handle!("5a0e7c93-d1b4-4f26-8e3a-c97f1d2b6a08");
const SKY: Handle<ShaderBuffer> = uuid_handle!("2b8e61d4-7f3a-4c59-9e02-d4a71c5b83f6");
pub(crate) const LAYER: Handle<ShaderBuffer> = uuid_handle!("9f14c7a2-3d58-4e6b-81a0-5c2e9b74d10f");

fn hold(mut buffers: ResMut<Assets<ShaderBuffer>>) {
    crate::base::held::put(&mut buffers, &SKY, Vec4::ZERO);
    let shone = Shone {
        light: Vec4::ZERO,
        stars: Vec4::Y,
        toward: Vec4::new(0.0, 1.0, 0.0, 0.5),
        weather: Vec4::new(FAIR.kind, FAIR.dark, FAIR.soft, 0.0),
        moon: Vec4::NEG_Y,
        sun: Vec4::Y,
        tint: Vec4::ONE,
        bare: Vec4::ZERO,
    };
    crate::base::held::put_all(&mut buffers, &SHONE, &shone.held());
    let layer = [
        Vec4::new(FAIR.floor, FAIR.floor + DEEP, 0.0, 0.0),
        Vec4::new(0.0, -6_371_000.0, 0.0, 6_371_000.0),
    ];
    crate::base::held::put_all(&mut buffers, &LAYER, &layer);
}

fn follow(eye: Query<&GlobalTransform, With<Eye>>, mut domes: Query<&mut Transform, With<Dome>>) {
    let Ok(eye) = eye.single() else {
        return;
    };
    for mut transform in &mut domes {
        transform.set_if_neq(Transform::from_translation(eye.translation()));
    }
}

/// How bright a light stands for the clouds by how high it is: gone under
/// the horizon, and reddened low over it by the air its light has crossed.
fn lit(height: f32) -> Vec3 {
    let up = ((height + 0.06) / 0.2).clamp(0.0, 1.0);
    let clear = (height / 0.4).clamp(0.0, 1.0);
    Vec3::new(1.0, 0.42, 0.18).lerp(Vec3::ONE, clear * clear * (3.0 - 2.0 * clear)) * up * up
}

/// A weather: what the one noise is made into. The clouds of a fine day and
/// of a wet one are not the same cloud more or less of it, so each is a
/// setting of five things.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Weather {
    /// The share of the sky that is cloud.
    pub cover: f32,
    /// The kind of cloud: nought a flat sheet, a half the lumpy middle sort,
    /// one a cumulus that towers.
    pub kind: f32,
    /// Metres over the sea its floor stands.
    pub floor: f32,
    /// How dark its base is, nought to one.
    pub dark: f32,
    /// How soft its edges are, nought (cut crisp) to one (no edge to see).
    pub soft: f32,
    /// How many times its calm the dust in a dry world's air is; nought on
    /// a wet one.
    pub dust: f32,
}

impl Weather {
    /// How hard it rains under this sky, nought to one: only from a dark,
    /// closed deck.
    pub fn rain(&self) -> f32 {
        if self.dust > 0.0 {
            return 0.0;
        }
        let x = ((self.dark * self.cover - 0.5) / 0.3).clamp(0.0, 1.0);
        x * x * (3.0 - 2.0 * x)
    }

    fn toward(self, next: Weather, by: f32) -> Weather {
        let mix = |a: f32, b: f32| a + (b - a) * by;
        Weather {
            cover: mix(self.cover, next.cover),
            kind: mix(self.kind, next.kind),
            floor: mix(self.floor, next.floor),
            dark: mix(self.dark, next.dark),
            soft: mix(self.soft, next.soft),
            dust: mix(self.dust, next.dust),
        }
    }
}

/// A few high puffs in a blue sky.
pub const FAIR: Weather = Weather {
    cover: 0.3,
    kind: 0.72,
    floor: 900.0,
    dark: 0.0,
    soft: 0.0,
    dust: 0.0,
};
/// Half the sky in lumpy cloud.
pub const BROKEN: Weather = Weather {
    cover: 0.52,
    kind: 0.58,
    floor: 700.0,
    dark: 0.15,
    soft: 0.1,
    dust: 0.0,
};
/// A grey sheet over nearly all of it.
pub const OVERCAST: Weather = Weather {
    cover: 0.9,
    kind: 0.3,
    floor: 520.0,
    dark: 0.4,
    soft: 0.6,
    dust: 0.0,
};
/// A low, thick, dark deck with no edge to it: rain.
pub const RAIN: Weather = Weather {
    cover: 1.0,
    kind: 0.5,
    floor: 330.0,
    dark: 0.85,
    soft: 0.95,
    dust: 0.0,
};
/// Towers with dark bases and crisp tops, and gaps between: a storm.
pub const STORM: Weather = Weather {
    cover: 0.72,
    kind: 1.0,
    floor: 450.0,
    dark: 1.0,
    soft: 0.05,
    dust: 0.0,
};

/// A dry world's still day: a little high dust in a butterscotch sky.
pub const CALM: Weather = Weather {
    cover: 0.22,
    kind: 0.35,
    floor: 3_500.0,
    dark: 0.0,
    soft: 0.7,
    dust: 1.0,
};
/// Dust lifted by the wind: a brown haze and a thin high deck of it.
pub const HAZE: Weather = Weather {
    cover: 0.6,
    kind: 0.3,
    floor: 1_800.0,
    dark: 0.25,
    soft: 0.9,
    dust: 2.5,
};
/// A dust storm: a low dark wall of it and the air too thick to see far.
pub const DUST_STORM: Weather = Weather {
    cover: 1.0,
    kind: 0.4,
    floor: 700.0,
    dark: 0.6,
    soft: 1.0,
    dust: 6.0,
};

/// A dry world's weathers as they come round: still, hazing over, a storm
/// that blows itself out.
const DRY_ROUND: [Weather; 6] = [CALM, CALM, HAZE, DUST_STORM, DUST_STORM, HAZE];
/// What each of [`NAMED`] is on a dry world.
const DRY_NAMED: [Weather; 5] = [CALM, CALM, HAZE, DUST_STORM, DUST_STORM];

/// The weathers in the order they come round, each a few minutes, a wet
/// spell and then a storm between fine ones.
const ROUND: [Weather; 8] = [
    FAIR, BROKEN, OVERCAST, RAIN, OVERCAST, BROKEN, STORM, BROKEN,
];
/// Seconds a weather holds, and seconds of those it spends becoming the next.
const HOLDS: f32 = 150.0;
const TURNS: f32 = 60.0;

pub const NAMED: [(&str, Weather); 5] = [
    ("fair", FAIR),
    ("broken", BROKEN),
    ("overcast", OVERCAST),
    ("rain", RAIN),
    ("storm", STORM),
];

/// Which of [`NAMED`] the weather is held at, if it is: from the start, as
/// the save's world has it (`kept`).
#[derive(Resource, Clone, Copy, Debug, PartialEq)]
pub struct Held(pub Option<usize>);

impl Default for Held {
    fn default() -> Self {
        Self(crate::world::kept::held_weather(
            crate::world::kept::loaded().weather,
        ))
    }
}

impl Held {
    /// Seconds the weathers have gone round `t` seconds into this run, from
    /// where the save's world left them.
    pub fn clock(t: f32) -> f32 {
        t + crate::world::kept::loaded().weather_clock.unwrap_or(0.0) as f32
    }

    /// The weather `t` seconds in.
    pub fn weather(self, t: f32) -> Weather {
        self.weather_on(t, crate::world::planet::now().land.rain <= 0.0)
    }

    /// The weather `t` seconds in on a world wet or `dry`.
    pub fn weather_on(self, t: f32, dry: bool) -> Weather {
        match (self.0, dry) {
            (Some(at), false) => NAMED[at].1,
            (Some(at), true) => DRY_NAMED[at],
            (None, false) => round(Self::clock(t), &ROUND),
            (None, true) => round(Self::clock(t), &DRY_ROUND),
        }
    }

    /// Which of [`NAMED`] it is, or is nearest to.
    pub fn nearest(self, t: f32) -> usize {
        self.0.unwrap_or_else(|| {
            let at = (Self::clock(t) / HOLDS).rem_euclid(ROUND.len() as f32);
            let into = (at.fract() * HOLDS - (HOLDS - TURNS)) / TURNS;
            let now = at.floor() as usize + usize::from(into > 0.5);
            let weather = ROUND[now % ROUND.len()];
            NAMED.iter().position(|(_, w)| *w == weather).unwrap_or(0)
        })
    }
}

pub fn named(name: &str) -> Option<usize> {
    NAMED.iter().position(|(called, _)| *called == name)
}

/// The weather `t` seconds round `turn`.
fn round(t: f32, turn: &[Weather]) -> Weather {
    let at = (t / HOLDS).rem_euclid(turn.len() as f32);
    let now = at.floor() as usize % turn.len();
    let next = (now + 1) % turn.len();
    let into = ((at.fract() * HOLDS - (HOLDS - TURNS)) / TURNS).clamp(0.0, 1.0);
    turn[now].toward(turn[next], into * into * (3.0 - 2.0 * into))
}

/// Which light the clouds are lit by, the sun or the moon: toward it, and
/// its colour and strength on them.
pub(crate) fn lamp(day: &Day) -> (Vec3, Vec3) {
    let (toward, light, _) = lamp_bare(day);
    (toward, light)
}

/// [`lamp`], with the light as it is before the air reddens and dims it.
fn lamp_bare(day: &Day) -> (Vec3, Vec3, Vec3) {
    let sun = day.sun();
    let bare_sun = Vec3::splat(bevy::light::light_consts::lux::RAW_SUNLIGHT);
    let moon = day.moon();
    let bare_moon = Vec3::new(0.78, 0.84, 1.0) * 600.0 * day.moonlit();
    let (by_sun, by_moon) = (lit(day.height()) * bare_sun, lit(moon.y) * bare_moon);
    if by_sun.max_element() >= by_moon.max_element() {
        (sun, by_sun, bare_sun)
    } else {
        (moon, by_moon, bare_moon)
    }
}

/// The noise as the shader has it, kept to be read here.
#[derive(Resource, Clone)]
pub(crate) struct Shape(Vec<u8>);

impl Shape {
    /// The noise at `p`, in tiles, between its texels as the sampler takes
    /// it.
    fn at(&self, p: Vec3) -> Vec4 {
        let n = SIDE as i32;
        let g = p * SIDE as f32 - 0.5;
        let c = g.floor();
        let f = g - c;
        let texel = |dx: i32, dy: i32, dz: i32| {
            let wrap = |v: f32, d: i32| (v as i32 + d).rem_euclid(n) as usize;
            let at = ((wrap(c.z, dz) * SIDE + wrap(c.y, dy)) * SIDE + wrap(c.x, dx)) * 4;
            match self.0.get(at..at + 4) {
                Some(t) => Vec4::new(t[0] as f32, t[1] as f32, t[2] as f32, t[3] as f32) / 255.0,
                None => Vec4::ZERO,
            }
        };
        let along = |dy, dz| texel(0, dy, dz).lerp(texel(1, dy, dz), f.x);
        let across = |dz| along(0, dz).lerp(along(1, dz), f.y);
        across(0).lerp(across(1), f.z)
    }

    #[cfg(test)]
    pub(crate) fn made() -> Self {
        Shape(noise().data.expect("the noise has its texels"))
    }

    /// How much of the light a column of the layer at (`x`, `z`) stops,
    /// seen straight down, under a sky of `cover` and `kind` (`cloud_map`).
    pub(crate) fn column(&self, x: f32, z: f32, cover: f32, kind: f32) -> f32 {
        const STEPS: usize = 24;
        let weather = Weather {
            cover,
            kind,
            floor: 0.0,
            dark: 0.0,
            soft: 1.0,
            dust: 0.0,
        };
        let pace = DEEP / STEPS as f32;
        let bulk: f32 = (0..STEPS)
            .map(|i| {
                let p = Vec3::new(x, (i as f32 + 0.5) * pace, z);
                self.bulk(p, 0.0, Vec2::ZERO, weather)
            })
            .sum();
        1.0 - (-bulk * pace * 0.034).exp()
    }

    /// How much cloud stands at `p`, `t` seconds in, the layer carried
    /// `drift` by the wind (`Wind::drift(t)`), by its bulk alone: as
    /// `clouds.wesl`'s `cloud` at its least closeness, on a flat world.
    fn bulk(&self, p: Vec3, t: f32, drift: Vec2, weather: Weather) -> f32 {
        let q = Vec3::new(p.x - drift.x, p.y, p.z - drift.y);
        let broad = self.at(Vec3::new(q.x / 31000.0, 0.37, q.z / 31000.0));
        let share = (weather.cover + (broad.x - 0.5) * 0.7 * (1.0 - weather.soft)).clamp(0.0, 1.0);
        let least = 0.42 - 0.32 * ((weather.cover - 0.7) / 0.25).clamp(0.0, 1.0);
        let kind = (weather.kind + (broad.z - 0.45) * 2.4 * (1.0 - weather.soft)).clamp(least, 1.0);
        let h = (p.y - weather.floor) / DEEP - broad.w * 0.1;
        if h <= 0.0 || h >= 1.0 || share <= 0.0 {
            return 0.0;
        }
        let step = |lo: f32, hi: f32, v: f32| {
            let x = ((v - lo) / (hi - lo)).clamp(0.0, 1.0);
            x * x * (3.0 - 2.0 * x)
        };
        let lumpy = step(0.0, 0.15, h) * (1.0 - step(0.28, 0.5, h));
        let towering = step(0.0, 0.16, h) * (1.0 - step(0.55, 1.0, h));
        let sheet = step(0.0, 0.09, h) * (1.0 - step(0.12, 0.22, h));
        let room = sheet
            .lerp(lumpy, (kind * 2.0).clamp(0.0, 1.0))
            .lerp(towering, (kind * 2.0 - 1.0).clamp(0.0, 1.0));
        let read = self.at((q + Vec3::Y * t * 5.0) / 4600.0);
        let d = ((read.x * room - (1.0 - share)) / share.max(1e-4)).clamp(0.0, 1.0) * share;
        step(0.0, 0.22, d * 0.42) * (0.55 + 0.7 * step(0.0, 0.6, h))
    }
}

/// A dry world's dust, of the light it is lit by, and its sky's light.
const DUST: Vec3 = Vec3::new(1.0, 0.66, 0.42);
const DUST_SKY: Vec3 = Vec3::new(1.0, 0.72, 0.5);

/// How much brighter than a night's the stars are drawn out of the air, where
/// the eye is still set for daylight.
const STARS_OUT: f32 = 40.0;
/// Metres up over which the stars come up to that, as the air thins under
/// the eye: all the way by where out of the air takes over the dome.
const STARS_FROM: (f64, f64) = (5_000.0, 100_000.0);
/// Metres up out of the air under which the layer is still drawn below, where
/// the ship truly is.
pub(crate) const SEEN_FROM_OUT: f64 = 150_000.0;
/// Metres past which what is drawn is not in front of the layer seen from out
/// of the air: the planet's ball, drawn nearer than it is (`space::squeezed`).
const NEAR_DRAWN: f32 = 2_000.0;

/// Metres up at which the far layer begins to be the ball's to draw.
const HORIZON_FROM: f32 = 10_000.0;

#[allow(clippy::too_many_arguments)]
fn light(
    time: Res<Time>,
    day: Res<Day>,
    space: Option<Res<crate::world::space::Space>>,
    mut clouds: ResMut<Assets<Clouds>>,
    mut buffers: ResMut<Assets<ShaderBuffer>>,
    wind: Res<crate::world::wind::Wind>,
    held: Res<Held>,
    globe: Option<Res<crate::world::planet::Globe>>,
    followed: Query<&GlobalTransform, With<crate::actors::camera::Followed>>,
) {
    let (toward, light, bare) = lamp_bare(&day);
    // Out of the air but near, the world's ship is held where it left; how
    // far the planet has it from there.
    let near_out = match (space.as_ref().and_then(|s| s.at), &globe, followed.single()) {
        (Some(at), Some(globe), Ok(held))
            if (at - globe.centre).length() - globe.planet.radius < SEEN_FROM_OUT =>
        {
            globe.back(at).map(|truly| truly - held.translation())
        }
        _ => None,
    };
    let out = space.as_ref().is_some_and(|space| space.at.is_some()) && near_out.is_none();
    let up = match (space.as_ref().and_then(|s| s.at), &globe, followed.single()) {
        (Some(at), Some(globe), _) => (at - globe.centre).length() - globe.planet.radius,
        (None, _, Ok(held)) => f64::from(held.translation().y - crate::world::terrain::SEA),
        _ => 0.0,
    };
    // The sky's own light on them: a share of what the light gives, blue by
    // day, and never quite nothing.
    let dry = globe.as_ref().is_some_and(|globe| globe.land.rain <= 0.0);
    let (blue, tint) = match dry {
        false => (Vec3::new(0.5, 0.68, 1.0), Vec4::ONE),
        true => (DUST_SKY, DUST.extend(1.0)),
    };
    let sky = light.max_element() * 0.2 * blue + Vec3::splat(4.0);
    // Carried by the one wind the grass and the flags lean in.
    let drift = (wind.drift(time.elapsed_secs_f64()).as_dvec2()
        - crate::world::planet::now().pattern_origin())
    .as_vec2();
    let weather = held.weather_on(time.elapsed_secs(), dry);
    // With how much of a night it is, for the stars: none while the sun is
    // up, all once it is well down.
    let night = 1.0 - ((day.height() + 0.16) / 0.2).clamp(0.0, 1.0);
    // Replica Gaia's stars are a projection, turned about the sun's axis once
    // a month and not once a day: once a day, the whole sky was seen to slide.
    let axis = Quat::from_rotation_x(crate::world::sky::TILT.to_radians()) * Vec3::Z;
    let mut lit = Shone {
        light: light.extend(night * night * (3.0 - 2.0 * night)),
        stars: axis.extend(day.month * std::f32::consts::TAU),
        toward: toward.extend(weather.cover),
        weather: Vec4::new(
            weather.kind,
            weather.dark,
            weather.soft,
            if near_out.is_some() { NEAR_DRAWN } else { 0.0 },
        ),
        moon: day.moon().extend(stars_by_height(up)),
        sun: day
            .moon_lit_from()
            .extend(match space.as_ref().and_then(|s| s.at) {
                Some(_) => crate::world::backdrop::shown(up as f32),
                None => 0.0,
            }),
        tint,
        bare: bare.extend(horizon(up)),
    };
    // And the time, by which they change shape as they go.
    let mut sky = sky.extend(time.elapsed_secs());
    // Out of the air the dome is the stars alone: no cloud, no lit haze, and
    // the stars as bright by the day's exposure as by the night's.
    if out {
        lit.light = Vec3::ZERO.extend(STARS_OUT);
        sky = Vec3::ZERO.extend(time.elapsed_secs());
        lit.toward = toward.extend(-1.0);
        lit.bare = Vec4::ZERO;
    }
    crate::base::held::put(&mut buffers, &SKY, sky);
    // Out of the air but near, the eye truly stands `off` from where the
    // world holds it, and so the planet stands that much the other way.
    let off = near_out.unwrap_or(Vec3::ZERO);
    let (centre, radius) = globe.as_ref().map_or((Vec3::NEG_Y, 1.0), |globe| {
        let centre = crate::world::cloud_map::centre(globe) - off.as_dvec3();
        (centre.as_vec3(), globe.planet.radius as f32)
    });
    let layer = [
        Vec4::new(
            weather.floor,
            weather.floor + DEEP,
            drift.x - off.x,
            drift.y - off.z,
        ),
        centre.extend(radius),
    ];
    crate::base::held::put_all(&mut buffers, &LAYER, &layer);
    crate::base::held::put_all(&mut buffers, &SHONE, &lit.held());
    let map = crate::world::cloud_map::map(globe.as_ref().map_or(0, |globe| globe.body));
    if clouds.get(&MATERIAL).is_some_and(|m| m.map != map)
        && let Some(mut material) = clouds.get_mut(&MATERIAL)
    {
        material.map = map;
    }
}

/// How much of the layer's horizon past the march's reach is the march's to
/// draw `up` metres over the sea: all of it low in the air, none out of it,
/// where the ball draws its own.
pub(crate) fn horizon(up: f64) -> f32 {
    use crate::world::space::SPACE_AT;
    let x = ((up as f32 - HORIZON_FROM) / (SPACE_AT - HORIZON_FROM)).clamp(0.0, 1.0);
    1.0 - x * x * (3.0 - 2.0 * x)
}

/// How bright the stars are drawn `up` metres over the ground, of a night's:
/// none low down by day, coming up to [`STARS_OUT`] as the air thins.
fn stars_by_height(up: f64) -> f32 {
    let x = ((up - STARS_FROM.0) / (STARS_FROM.1 - STARS_FROM.0)).clamp(0.0, 1.0) as f32;
    x * x * (3.0 - 2.0 * x) * STARS_OUT
}

/// What the layer is lit by, written each frame to [`SHONE`].
struct Shone {
    light: Vec4,
    stars: Vec4,
    toward: Vec4,
    weather: Vec4,
    moon: Vec4,
    sun: Vec4,
    tint: Vec4,
    bare: Vec4,
}

impl Shone {
    fn held(&self) -> [Vec4; 8] {
        [
            self.light,
            self.stars,
            self.toward,
            self.weather,
            self.moon,
            self.sun,
            self.tint,
            self.bare,
        ]
    }
}

/// A number from nought to one for a cell of a lattice `period` cells round.
fn dice(x: i32, y: i32, z: i32, period: i32, salt: u32) -> f32 {
    let (x, y, z) = (
        x.rem_euclid(period) as u32,
        y.rem_euclid(period) as u32,
        z.rem_euclid(period) as u32,
    );
    let mut h = x
        .wrapping_mul(0x9e37_79b1)
        .wrapping_add(y.wrapping_mul(0x85eb_ca77))
        .wrapping_add(z.wrapping_mul(0xc2b2_ae3d))
        .wrapping_add(salt.wrapping_mul(0x27d4_eb2f));
    h ^= h >> 15;
    h = h.wrapping_mul(0x2c1b_3c6d);
    h ^= h >> 12;
    h = h.wrapping_mul(0x297a_2d39);
    h ^= h >> 15;
    (h >> 8) as f32 / (1u32 << 24) as f32
}

/// Smooth noise that tiles, `period` cells to the tile, at `p` in tiles.
fn smooth(p: Vec3, period: i32, salt: u32) -> f32 {
    let g = p * period as f32;
    let c = g.floor();
    let f = g - c;
    let f = f * f * (Vec3::splat(3.0) - 2.0 * f);
    let (x, y, z) = (c.x as i32, c.y as i32, c.z as i32);
    let at = |dx, dy, dz| dice(x + dx, y + dy, z + dz, period, salt);
    let along = |dy, dz| at(0, dy, dz) + (at(1, dy, dz) - at(0, dy, dz)) * f.x;
    let across = |dz| along(0, dz) + (along(1, dz) - along(0, dz)) * f.y;
    across(0) + (across(1) - across(0)) * f.z
}

/// How near the nearest of a scatter of points lies, one to a cell of a
/// lattice `period` cells to the tile: one at a point, nought far from all.
fn cells(p: Vec3, period: i32, salt: u32) -> f32 {
    let g = p * period as f32;
    let c = g.floor();
    let (x, y, z) = (c.x as i32, c.y as i32, c.z as i32);
    let mut least = f32::MAX;
    for dz in -1..=1 {
        for dy in -1..=1 {
            for dx in -1..=1 {
                let (i, j, k) = (x + dx, y + dy, z + dz);
                let point = Vec3::new(i as f32, j as f32, k as f32)
                    + Vec3::new(
                        dice(i, j, k, period, salt),
                        dice(i, j, k, period, salt + 1),
                        dice(i, j, k, period, salt + 2),
                    );
                least = least.min(point.distance_squared(g));
            }
        }
    }
    1.0 - least.sqrt().min(1.0)
}

/// Cells at three sizes run together, the coarsest counting most: what
/// Schneider wears a cloud's shape with.
fn cells_run(p: Vec3, period: i32, salt: u32) -> f32 {
    0.625 * cells(p, period, salt)
        + 0.25 * cells(p, period * 2, salt + 3)
        + 0.125 * cells(p, period * 4, salt + 6)
}

/// One texel of the noise the clouds are cut from.
///
/// Red is Schneider's base shape: his Perlin-Worley, a smooth noise pushed
/// out by round cells so that what stands above a level is heaped in lobes
/// and not a blur, worn back by cells at three sizes so the lobes are cut
/// round and stand apart. Green, blue and alpha are cells alone at three
/// sizes, each finer, for wearing a cloud's edges.
fn texel(p: Vec3) -> [f32; 4] {
    let soft = 0.5 * smooth(p, 4, 1)
        + 0.25 * smooth(p, 8, 2)
        + 0.15 * smooth(p, 16, 3)
        + 0.1 * smooth(p, 32, 4);
    let round = cells_run(p, 4, 10);
    // remap(soft, 0, 1, round, 1): the smooth noise kept, but nowhere under
    // the cells.
    let billow = round + soft * (1.0 - round);
    // remap(billow, worn - 1, 1, 0, 1).
    let worn = cells_run(p, 6, 40);
    [
        (billow - (worn - 1.0)) / (2.0 - worn),
        cells_run(p, 6, 40),
        cells_run(p, 12, 50),
        cells_run(p, 24, 60),
    ]
}

/// The noise the clouds are cut from, tiling every way.
fn noise() -> Image {
    let n = SIDE;
    let byte = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
    let mut made = vec![[0.0f32; 4]; n * n * n];
    // A slab to a thread: made on one, it held the game's start up by
    // seconds.
    std::thread::scope(|scope| {
        for (k, slab) in made.chunks_mut(n * n).enumerate() {
            scope.spawn(move || {
                for j in 0..n {
                    for i in 0..n {
                        let p = (Vec3::new(i as f32, j as f32, k as f32) + 0.5) / n as f32;
                        slab[j * n + i] = texel(p);
                    }
                }
            });
        }
    });
    // The base shape is ranked, so that a share of the sky asked for is the
    // share of it that stands above the level: as it came, nearly all of it
    // stood above any level worth asking for, and the sky was one grey lid.
    let mut order: Vec<u32> = (0..made.len() as u32).collect();
    order.sort_unstable_by(|&a, &b| made[a as usize][0].total_cmp(&made[b as usize][0]));
    let last = (made.len() - 1) as f32;
    for (rank, &at) in order.iter().enumerate() {
        made[at as usize][0] = rank as f32 / last;
    }
    let data: Vec<u8> = made.iter().flat_map(|texel| texel.map(byte)).collect();
    let mut image = Image::new(
        Extent3d {
            width: n as u32,
            height: n as u32,
            depth_or_array_layers: n as u32,
        },
        TextureDimension::D3,
        data,
        TextureFormat::Rgba8Unorm,
        RenderAssetUsages::RENDER_WORLD,
    );
    image.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor {
        mag_filter: ImageFilterMode::Linear,
        min_filter: ImageFilterMode::Linear,
        mipmap_filter: ImageFilterMode::Linear,
        address_mode_u: ImageAddressMode::Repeat,
        address_mode_v: ImageAddressMode::Repeat,
        address_mode_w: ImageAddressMode::Repeat,
        ..default()
    });
    image
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_rains_only_under_the_wet_skies() {
        assert!(RAIN.rain() > 0.95);
        assert!(STORM.rain() > 0.5);
        for dry in [FAIR, BROKEN, OVERCAST, CALM, HAZE, DUST_STORM] {
            assert_eq!(dry.rain(), 0.0);
        }
    }

    #[test]
    fn a_dry_world_has_its_dust_storms_and_no_rain() {
        let held = Held(None);
        let storms = (0..(DRY_ROUND.len() as u32 * HOLDS as u32))
            .map(|t| held.weather_on(t as f32, true))
            .filter(|weather| weather.dust >= DUST_STORM.dust)
            .count();
        assert!(storms > 0, "a storm comes round");
        let wet = named("rain").map(|at| Held(Some(at)));
        assert_eq!(wet.map(|held| held.weather_on(0.0, true)), Some(DUST_STORM));
        assert_eq!(wet.map(|held| held.weather_on(0.0, false)), Some(RAIN));
        assert_eq!(Held(None).weather_on(0.0, false).dust, 0.0);
    }

    #[test]
    fn the_noise_tiles() {
        for (period, salt) in [(4, 1), (8, 2), (6, 40)] {
            for p in [Vec3::new(0.0, 0.37, 0.81), Vec3::new(0.52, 0.0, 0.13)] {
                let over =
                    p + Vec3::new(1.0, 1.0, 1.0) * if p.x == 0.0 { Vec3::X } else { Vec3::Y };
                assert!((smooth(p, period, salt) - smooth(over, period, salt)).abs() < 1e-4);
                assert!((cells(p, period, salt) - cells(over, period, salt)).abs() < 1e-4);
            }
        }
    }

    #[test]
    fn an_amount_of_cloud_asked_for_is_that_share_of_the_noise() {
        let image = noise();
        let data = image.data.expect("the noise has its texels");
        for share in [0.25f32, 0.5] {
            let over = data
                .as_chunks::<4>()
                .0
                .iter()
                .filter(|texel| texel[0] as f32 / 255.0 > 1.0 - share)
                .count() as f32
                / (SIDE * SIDE * SIDE) as f32;
            assert!((over - share).abs() < 0.02, "{share} asked, {over} stood");
        }
    }

    #[test]
    fn the_weather_goes_round_all_five_and_never_jumps() {
        for wanted in [FAIR, BROKEN, OVERCAST, RAIN, STORM] {
            assert!(
                (0..ROUND.len()).any(|n| round(n as f32 * HOLDS + 1.0, &ROUND) == wanted),
                "{wanted:?} comes round"
            );
        }
        let mut last = round(0.0, &ROUND);
        for tenth in 1..(ROUND.len() as f32 * HOLDS * 10.0) as usize {
            let now = round(tenth as f32 * 0.1, &ROUND);
            assert!(
                (now.cover - last.cover).abs() < 0.01,
                "cover jumps at {tenth}"
            );
            assert!(
                (now.floor - last.floor).abs() < 5.0,
                "the floor jumps at {tenth}"
            );
            last = now;
        }
    }

    #[test]
    fn there_is_cloud_in_the_layer_and_none_outside_it() {
        let shape = Shape(noise().data.expect("the noise has its texels"));
        for weather in [FAIR, BROKEN, OVERCAST, RAIN, STORM] {
            let mid = weather.floor + DEEP * 0.22;
            let mut clouded = 0;
            for i in 0..400 {
                let at = Vec3::new(i as f32 * 173.0, mid, i as f32 * -91.0);
                assert_eq!(
                    shape.bulk(at.with_y(weather.floor - 50.0), 0.0, Vec2::ZERO, weather),
                    0.0
                );
                assert_eq!(
                    shape.bulk(
                        at.with_y(weather.floor + DEEP * 1.15),
                        0.0,
                        Vec2::ZERO,
                        weather
                    ),
                    0.0
                );
                if shape.bulk(at, 0.0, Vec2::ZERO, weather) > 0.0 {
                    clouded += 1;
                }
            }
            // More of the sky is cloud the more cover the weather has.
            let share = clouded as f32 / 400.0;
            assert!(
                (share - weather.cover).abs() < 0.3,
                "{weather:?}: {share} of the sky clouded"
            );
        }
        let count = |weather: Weather| {
            (0..400)
                .filter(|&i| {
                    let at = Vec3::new(
                        i as f32 * 173.0,
                        weather.floor + DEEP * 0.22,
                        i as f32 * -91.0,
                    );
                    shape.bulk(at, 0.0, Vec2::ZERO, weather) > 0.0
                })
                .count()
        };
        assert!(count(FAIR) < count(BROKEN) && count(BROKEN) < count(RAIN));
    }

    #[test]
    fn a_light_under_the_horizon_lights_nothing() {
        assert_eq!(lit(-0.3), Vec3::ZERO);
        assert!(lit(1.0).min_element() > 0.99);
        let low = lit(0.05);
        assert!(low.x > low.z * 2.0, "reddened low over the horizon");
    }
}
