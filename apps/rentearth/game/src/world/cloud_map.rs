//! Where the cloud is over each planet: cover, kind, rain and storm on a cube
//! about its middle, baked once off the frame thread. The ball seen from
//! space and the layer flown through read the same map (`cloud_map.wesl`),
//! and near the player the weather of the hour is laid over it.

use bevy::asset::{RenderAssetUsages, uuid_handle};
use bevy::image::{ImageAddressMode, ImageFilterMode, ImageSampler, ImageSamplerDescriptor};
use bevy::math::{DVec2, DVec3};
use bevy::prelude::*;
use bevy::render::render_resource::{
    Extent3d, TextureDimension, TextureFormat, TextureViewDescriptor, TextureViewDimension,
};
use bevy::render::storage::ShaderBuffer;
use bevy::tasks::{AsyncComputeTaskPool, Task, block_on, poll_once};

use crate::world::planet::Globe;
use crate::world::space::Bodies;

/// Texels a side of a face: about 13 km at home's equator.
const SIDE: usize = 768;
/// Metres round the player within which the weather of the hour holds, and
/// past which the map's is all there is.
pub const HOLDS_TO: f32 = 30_000.0;
pub const HOLDS_GONE: f32 = 90_000.0;
/// Metres off over the ground across which the layer flown through gives
/// way to the ball's own cloud, seen from low; from higher up, wider
/// ([`layer_wide`]).
const LAYER_TO: f32 = 45_000.0;
const LAYER_GONE: f32 = 100_000.0;
/// Metres up over which the layer itself gives way to the ball's cloud.
const LAYER_THINS: (f64, f64) = (22_000.0, 34_000.0);

const MAPS: [Handle<Image>; 2] = [
    uuid_handle!("4c1e9a73-6b2d-4f85-a0e7-d93b51c2e846"),
    uuid_handle!("a7d05f18-2c94-4e3b-b6f1-08e5c7d924a3"),
];
/// How the layer looks from above for each cover and kind (`seen`).
pub const SEEN: Handle<Image> = uuid_handle!("6f2b9c81-d4e7-4a35-b0c8-7e1d5a3f9b24");
/// Covers and kinds a side of [`SEEN`].
const SEEN_SIDE: usize = 16;
/// The frame's word on the map: [`Overhead`] as the shaders read it.
pub const OVERHEAD: Handle<ShaderBuffer> = uuid_handle!("e5b28d47-91c3-4a06-8f7d-3c6a0b9e1d52");
const SHADER: Handle<Shader> = uuid_handle!("1d7f3e95-a842-4c6b-9e10-5b2c8f4d7a36");

/// The map over body `n` of [`Bodies`].
pub fn map(n: usize) -> Handle<Image> {
    MAPS[n.min(MAPS.len() - 1)].clone()
}

pub struct CloudMapPlugin;

impl Plugin for CloudMapPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Startup, hold)
            .add_systems(PostStartup, bake)
            .add_systems(Update, (baked, overhead));
    }
}

fn hold(
    mut shaders: ResMut<Assets<Shader>>,
    mut images: ResMut<Assets<Image>>,
    mut buffers: ResMut<Assets<ShaderBuffer>>,
) {
    let _ = shaders.insert(
        &SHADER,
        Shader::from_wesl(
            include_str!("cloud_map.wesl"),
            "rentearth/cloud_map.wesl".to_owned(),
        ),
    );
    for handle in &MAPS {
        let _ = images.insert(handle, cube(1, vec![[102, 128, 0, 0]; 6]));
    }
    let _ = images.insert(&SEEN, table(1, vec![[102, 230, 140, 0]]));
    crate::base::held::put_all(&mut buffers, &OVERHEAD, &[Vec4::ZERO; 9]);
}

#[derive(Resource)]
struct Baking(Task<Baked>);

/// Each planet's map by its number, and the layer seen from above.
type Baked = (Vec<(usize, Image)>, Option<Image>);

fn bake(
    mut commands: Commands,
    bodies: Option<Res<Bodies>>,
    shape: Option<Res<crate::world::clouds::Shape>>,
) {
    let shape = shape.map(|shape| shape.clone());
    let Some(bodies) = bodies else {
        return;
    };
    let wanted: Vec<(usize, Bake)> = bodies
        .0
        .iter()
        .enumerate()
        .take(MAPS.len())
        .map(|(n, body)| {
            let (seed, least) = body.surface.clouded();
            (
                n,
                Bake {
                    seed,
                    least,
                    wet: body.land.rain > 0.0,
                },
            )
        })
        .collect();
    let task = AsyncComputeTaskPool::get().spawn(async move {
        let maps = wanted
            .into_iter()
            .map(|(n, how)| (n, cube(SIDE as u32, how.faces())))
            .collect();
        (maps, shape.map(|shape| seen(&shape)))
    });
    commands.insert_resource(Baking(task));
}

fn baked(
    mut commands: Commands,
    baking: Option<ResMut<Baking>>,
    mut images: ResMut<Assets<Image>>,
) {
    let Some(mut baking) = baking else {
        return;
    };
    let Some((maps, seen)) = block_on(poll_once(&mut baking.0)) else {
        return;
    };
    for (n, image) in maps {
        let _ = images.insert(&MAPS[n], image);
    }
    if let Some(seen) = seen {
        let _ = images.insert(&SEEN, seen);
    }
    commands.remove_resource::<Baking>();
}

/// What the shaders are told each frame, in order: the wind's carrying of
/// the whole map (axis, angle); where the weather of the hour holds (the way
/// out to the player, and whether); that weather (cover, kind, and how far
/// it holds); the planet the world is laid on, in the world (middle and
/// radius, then its east, up and north); and over how far round the player
/// the layer flown through is drawn in place of the ball's cloud, whether it
/// is drawn at all, and how much of it to the horizon (`clouds::horizon`).
fn overhead(
    time: Res<Time>,
    globe: Res<Globe>,
    wind: Res<crate::world::wind::Wind>,
    held: Res<crate::world::clouds::Held>,
    space: Option<Res<crate::world::space::Space>>,
    followed: Query<&GlobalTransform, With<crate::actors::camera::Followed>>,
    mut buffers: ResMut<Assets<ShaderBuffer>>,
) {
    let radius = globe.planet.radius;
    let axis = |way: Vec3| globe.planetward_ground(way);
    let (east, up, north) = (axis(Vec3::X), axis(Vec3::Y), axis(Vec3::NEG_Z));
    let carried = wind.carried(time.elapsed_secs_f64());
    let moved = east * carried.x - north * carried.y;
    let drift = up
        .cross(moved)
        .try_normalize()
        .map_or(Vec4::new(1.0, 0.0, 0.0, 0.0), |axis| {
            axis.as_vec3().extend((moved.length() / radius) as f32)
        });
    let way = match (space.as_ref().and_then(|space| space.at), followed.single()) {
        (Some(at), _) => (globe.grounded(at) - globe.centre).try_normalize(),
        (None, Ok(held)) => Some(DVec3::from_array(globe.way(held.translation()))),
        _ => None,
    };
    let stamp = way.map_or(Vec4::ZERO, |way| way.as_vec3().extend(1.0));
    let height = match (space.as_ref().and_then(|space| space.at), followed.single()) {
        (Some(at), _) => (at - globe.centre).length() - radius,
        (None, Ok(held)) => f64::from(held.translation().y - crate::world::terrain::SEA),
        _ => 0.0,
    };
    let layered = layer_share(height);
    let wide = layer_wide(height);
    let dry = globe.land.rain <= 0.0;
    let weather = held.weather_on(time.elapsed_secs(), dry);
    let centre = centre(&globe).as_vec3();
    crate::base::held::put_all(
        &mut buffers,
        &OVERHEAD,
        &[
            drift,
            stamp,
            Vec4::new(weather.cover, weather.kind, HOLDS_TO, HOLDS_GONE),
            centre.extend(radius as f32),
            east.as_vec3().extend(scrappy(height)),
            up.as_vec3().extend(0.0),
            north.as_vec3().extend(0.0),
            Vec4::new(
                LAYER_TO * wide,
                LAYER_GONE * wide,
                layered,
                crate::world::clouds::horizon(height),
            ),
            Vec4::new(
                weather.rain(),
                storm_of(&weather),
                weather.soft,
                weather.floor + crate::world::clouds::DEEP * 0.3,
            ),
        ],
    );
}

/// How much of the cloud round the eye, `height` metres up, is the layer's to
/// draw and not the ball's: all of it, to none where it is let go.
pub fn layer_share(height: f64) -> f32 {
    let (from, gone) = LAYER_THINS;
    let x = ((height - from) / (gone - from)).clamp(0.0, 1.0) as f32;
    1.0 - x * x * (3.0 - 2.0 * x)
}

/// How much of the fair weather's own scraps, finer than the ball tells,
/// fill the layer's gaps `height` metres up: all low down, none from high,
/// where they close up into a lattice.
fn scrappy(height: f64) -> f32 {
    let x = ((9_000.0 - height) / 6_000.0).clamp(0.0, 1.0) as f32;
    x * x * (3.0 - 2.0 * x)
}

/// How many times as far round the eye the layer is drawn from `height`
/// metres up as from low.
fn layer_wide(height: f64) -> f32 {
    1.0 + ((height - 12_000.0) / 30_000.0).clamp(0.0, 1.6) as f32
}

/// How much of a storm a weather is: towers with dark bases.
fn storm_of(weather: &crate::world::clouds::Weather) -> f32 {
    let x = ((weather.kind - 0.85) / 0.15).clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x) * weather.dark
}

/// The middle of the planet the world is laid on, in the world.
pub fn centre(globe: &Globe) -> DVec3 {
    let middle = globe.from_plane(DVec2::ZERO).as_dvec2();
    DVec3::new(
        middle.x,
        f64::from(crate::world::terrain::SEA) - globe.planet.radius,
        middle.y,
    )
}

/// How a planet's cloud is laid: its seed, the cover's threshold (higher for
/// less), and whether it rains there at all.
#[derive(Clone, Copy)]
struct Bake {
    seed: f32,
    least: f32,
    wet: bool,
}

impl Bake {
    fn faces(self) -> Vec<[u8; 4]> {
        let lows = &lows(self.seed)[..];
        std::thread::scope(|scope| {
            let faces: Vec<_> = (0..6)
                .map(|face| scope.spawn(move || self.face(face, lows)))
                .collect();
            faces
                .into_iter()
                .flat_map(|face| face.join().unwrap_or_default())
                .collect()
        })
    }

    fn face(self, face: usize, lows: &[Low]) -> Vec<[u8; 4]> {
        let mut texels = Vec::with_capacity(SIDE * SIDE);
        for y in 0..SIDE {
            for x in 0..SIDE {
                let u = (x as f32 + 0.5) / SIDE as f32 * 2.0 - 1.0;
                let v = (y as f32 + 0.5) / SIDE as f32 * 2.0 - 1.0;
                let at = self.at(facing(face, u, v).normalize(), lows);
                texels.push(at.map(|c| (c.clamp(0.0, 1.0) * 255.0).round() as u8));
            }
        }
        texels
    }

    /// Cover, kind, rain and storm over the way out `way`.
    fn at(self, way: Vec3, lows: &[Low]) -> [f32; 4] {
        let seed = self.seed;
        let (wound, storm, arm) = wound(way, lows);
        // Long streaks east and west, as the winds draw them.
        let streaked = wound * Vec3::new(1.0, 2.2, 1.0);
        let warp = Vec2::new(
            fbm(streaked * 2.0 + seed, 4),
            fbm(streaked * 2.0 + seed + 5.2, 4),
        ) * 0.9;
        let warp = Vec3::new(warp.x, warp.y, warp.x);
        let mass = fbm(streaked * 3.2 + warp + seed * 0.7, 6);
        let mut field = mass + belts(way.y);
        if self.wet {
            // Fronts: long bands between the lows, in the middle latitudes.
            let ridge = fbm(streaked * 1.5 + warp * 0.8 + seed + 9.1, 4) / 0.94;
            let front = smoothstep(0.86, 1.0, 1.0 - (2.0 * ridge - 1.0).abs());
            let lat = way.y.clamp(-1.0, 1.0).asin().abs();
            let middling = smoothstep(0.35, 0.55, lat) * (1.0 - smoothstep(1.1, 1.3, lat));
            field += arm * 0.22 + front * middling * 0.16 - storm * (1.0 - arm) * 0.06;
        } else {
            field += storm * 0.12;
        }
        let least = self.least;
        let cover = smoothstep(least - 0.16, least + 0.3, field).max(match self.wet {
            // Fair-weather cumulus under the open skies of a wet world.
            true => {
                let fair = fbm(streaked * 14.0 + seed * 1.9 + 3.3, 3);
                0.4 * smoothstep(0.2, 0.5, fair)
            }
            false => 0.0,
        });
        // Torn and streaked where it is neither full nor clear.
        let torn = fbm(streaked * 26.0 + warp * 5.0 + seed, 4) / 0.94 - 0.5;
        let cover =
            cover + torn * (0.5 + 2.2 * cover * (1.0 - cover)) * smoothstep(0.0, 0.1, cover);
        let storm = storm * storm;
        let kind = smoothstep(least - 0.1, least + 0.25, field).max(storm);
        let rain = match self.wet {
            true => smoothstep(least + 0.1, least + 0.3, field),
            false => 0.0,
        };
        [cover, kind, rain, storm]
    }
}

/// The layer as it is seen from above, for each cover (across) and kind
/// (down): how much of the ground it hides, how much light the cloud there
/// stops, and the level the ball's fine noise must stand over to hide as
/// much. Worked from the layer's own density (`clouds::Shape`), so the ball
/// from orbit shows what the layer flown through would.
fn seen(shape: &crate::world::clouds::Shape) -> Image {
    const COLUMNS: usize = 16;
    // The layer's base shape repeats every 4.6 km; its columns over one tile.
    const TILE: f32 = 4600.0;
    let mut fine: Vec<f32> = (0..4096)
        .map(|n| {
            let r = hash3(Vec3::splat(n as f32), 3.7);
            fbm(r * 97.0, 4)
        })
        .collect();
    fine.sort_by(f32::total_cmp);
    let quantile =
        |q: f32| fine[((q * (fine.len() - 1) as f32).round() as usize).min(fine.len() - 1)];
    let mut texels = Vec::with_capacity(SEEN_SIDE * SEEN_SIDE);
    for kind in 0..SEEN_SIDE {
        for cover in 0..SEEN_SIDE {
            let (cover, kind) = (
                cover as f32 / (SEEN_SIDE - 1) as f32,
                kind as f32 / (SEEN_SIDE - 1) as f32,
            );
            let mut hidden = 0usize;
            let mut stopped = 0.0;
            for i in 0..COLUMNS * COLUMNS {
                let at = (Vec2::new((i % COLUMNS) as f32, (i / COLUMNS) as f32) + 0.5)
                    / COLUMNS as f32
                    * TILE;
                let stops = shape.column(at.x, at.y, cover, kind);
                if stops > 0.5 {
                    hidden += 1;
                    stopped += stops;
                }
            }
            let share = hidden as f32 / (COLUMNS * COLUMNS) as f32;
            let thick = if hidden > 0 {
                stopped / hidden as f32
            } else {
                0.0
            };
            let level = quantile(1.0 - share);
            texels.push(
                [share, thick, level, 0.0].map(|c| (c.clamp(0.0, 1.0) * 255.0).round() as u8),
            );
        }
    }
    table(SEEN_SIDE as u32, texels)
}

fn table(side: u32, texels: Vec<[u8; 4]>) -> Image {
    let mut image = Image::new(
        Extent3d {
            width: side,
            height: side,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        texels.into_flattened(),
        TextureFormat::Rgba8Unorm,
        RenderAssetUsages::RENDER_WORLD,
    );
    image.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor {
        mag_filter: ImageFilterMode::Linear,
        min_filter: ImageFilterMode::Linear,
        ..default()
    });
    image
}

/// The way through texel (`u`, `v`) of a cube's face, in the order and
/// handedness the GPU reads a cube by.
fn facing(face: usize, u: f32, v: f32) -> Vec3 {
    match face {
        0 => Vec3::new(1.0, -v, -u),
        1 => Vec3::new(-1.0, -v, u),
        2 => Vec3::new(u, 1.0, v),
        3 => Vec3::new(u, -1.0, -v),
        4 => Vec3::new(u, -v, 1.0),
        _ => Vec3::new(-u, -v, -1.0),
    }
}

/// A cube of `faces`, each in levels, half the size at a time.
fn cube(side: u32, faces: Vec<[u8; 4]>) -> Image {
    let one = (side * side) as usize;
    let mut texels = Vec::with_capacity(faces.len() * 4 / 3 + 8);
    for face in faces.chunks_exact(one) {
        let (mut level, mut wide) = (face.to_vec(), side as usize);
        while wide > 1 {
            texels.extend_from_slice(&level);
            level = halved(&level, wide);
            wide /= 2;
        }
        texels.extend_from_slice(&level);
    }
    let levels = side.ilog2() + 1;
    let mut image = Image::new_uninit(
        Extent3d {
            width: side,
            height: side,
            depth_or_array_layers: 6,
        },
        TextureDimension::D2,
        TextureFormat::Rgba8Unorm,
        RenderAssetUsages::RENDER_WORLD,
    );
    image.texture_descriptor.mip_level_count = levels;
    image.data = Some(texels.into_flattened());
    image.texture_view_descriptor = Some(TextureViewDescriptor {
        dimension: Some(TextureViewDimension::Cube),
        ..default()
    });
    image.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor {
        address_mode_u: ImageAddressMode::ClampToEdge,
        address_mode_v: ImageAddressMode::ClampToEdge,
        address_mode_w: ImageAddressMode::ClampToEdge,
        mag_filter: ImageFilterMode::Linear,
        min_filter: ImageFilterMode::Linear,
        mipmap_filter: ImageFilterMode::Linear,
        ..default()
    });
    image
}

/// A picture `wide` across at half the size.
fn halved(texels: &[[u8; 4]], wide: usize) -> Vec<[u8; 4]> {
    let half = wide / 2;
    let mut out = Vec::with_capacity(half * half);
    for y in 0..half {
        for x in 0..half {
            let at = |dx: usize, dy: usize| texels[(y * 2 + dy) * wide + x * 2 + dx];
            let four = [at(0, 0), at(1, 0), at(0, 1), at(1, 1)];
            out.push(std::array::from_fn(|c| {
                (four.iter().map(|t| u16::from(t[c])).sum::<u16>() / 4) as u8
            }));
        }
    }
    out
}

/// More or less cloud by latitude, as Earth's circulation lays it: a wet
/// belt at the equator, clear deserts' skies at thirty degrees, the storm
/// tracks at fifty and sixty.
fn belts(y: f32) -> f32 {
    let lat = y.clamp(-1.0, 1.0).asin().abs();
    let wet = (-(lat / 0.1).powi(2)).exp() * 0.12;
    let dry = (-((lat - 0.47) / 0.13).powi(2)).exp() * 0.16;
    let storms = (-((lat - 0.95) / 0.2).powi(2)).exp() * 0.1;
    wet - dry + storms
}

/// A low the weather winds in about: where, how far it reaches, and which of
/// many it is, nought to one.
struct Low {
    eye: Vec3,
    reach: f32,
    roll: f32,
}

/// The lows of a planet, none in the tropics or at its poles.
fn lows(seed: f32) -> Vec<Low> {
    const CELLS: f32 = 2.6;
    let span = || (-4..=4).map(|n| n as f32);
    let mut found = Vec::new();
    for x in span() {
        for y in span() {
            for z in span() {
                let cell = Vec3::new(x, y, z);
                let r = hash3(cell, seed);
                let at = cell + r;
                let eye = at.normalize_or(Vec3::Y);
                if (at.length() - CELLS).abs() <= 0.5
                    && r.x >= 0.66
                    && (0.3..=0.9).contains(&eye.y.abs())
                {
                    found.push(Low {
                        eye,
                        reach: 0.13 + 0.12 * r.y,
                        roll: r.z,
                    });
                }
            }
        }
    }
    found
}

/// `way` wound round the `lows` near it, turning the other way south; how
/// near the eye of one it is; and how much in the arm of cloud one draws in.
fn wound(way: Vec3, lows: &[Low]) -> (Vec3, f32, f32) {
    let (mut out, mut eye_of, mut arm_of) = (way, 0.0f32, 0.0f32);
    for &Low { eye, reach, roll } in lows {
        let off = way - eye;
        let x = off.length() / reach;
        if x >= 2.5 {
            continue;
        }
        let pull = (-x * x).exp() * (1.0 - smoothstep(1.5, 2.5, x));
        let hand = eye.y.signum();
        out = Quat::from_axis_angle(eye, hand * pull * (1.5 + 1.2 * roll)) * out;
        eye_of = eye_of.max(pull);
        let east = Vec3::Y.cross(eye).normalize_or(Vec3::X);
        let round = off.dot(eye.cross(east)).atan2(off.dot(east)) * hand;
        let spiral =
            0.5 + 0.5 * (round + 2.2 * x.max(0.05).ln() + roll * std::f32::consts::TAU).cos();
        let ring = (-((x - 0.75) / 0.6).powi(2)).exp() * (1.0 - smoothstep(1.7, 2.5, x));
        arm_of = arm_of.max(spiral * spiral * ring);
    }
    (out.normalize(), eye_of, arm_of)
}

fn hash(c: Vec3, seed: f32) -> f32 {
    let [x, y, z] = c.to_array().map(|v| v as i32 as u32);
    let mut h = x.wrapping_mul(0x8da6_b343)
        ^ y.wrapping_mul(0xd816_3841)
        ^ z.wrapping_mul(0xcb1a_b31f)
        ^ seed.to_bits().wrapping_mul(0x9e37_79b9);
    h ^= h >> 15;
    h = h.wrapping_mul(0x2c1b_3c6d);
    h ^= h >> 12;
    h = h.wrapping_mul(0x297a_2d39);
    h ^= h >> 15;
    h as f32 / u32::MAX as f32
}

fn hash3(c: Vec3, seed: f32) -> Vec3 {
    Vec3::new(hash(c, seed), hash(c, seed + 19.1), hash(c, seed + 41.3))
}

fn noise(p: Vec3) -> f32 {
    let i = p.floor();
    let f = p - i;
    let u = f * f * (3.0 - 2.0 * f);
    let at = |x: f32, y: f32, z: f32| hash(i + Vec3::new(x, y, z), 0.0);
    let lerp = |a: f32, b: f32, t: f32| a + (b - a) * t;
    let a = lerp(
        lerp(at(0.0, 0.0, 0.0), at(1.0, 0.0, 0.0), u.x),
        lerp(at(0.0, 1.0, 0.0), at(1.0, 1.0, 0.0), u.x),
        u.y,
    );
    let b = lerp(
        lerp(at(0.0, 0.0, 1.0), at(1.0, 0.0, 1.0), u.x),
        lerp(at(0.0, 1.0, 1.0), at(1.0, 1.0, 1.0), u.x),
        u.y,
    );
    lerp(a, b, u.z)
}

fn fbm(p: Vec3, octaves: usize) -> f32 {
    let (mut sum, mut amp, mut q) = (0.0, 0.5, p);
    for _ in 0..octaves {
        sum += noise(q) * amp;
        q = q * 2.03 + Vec3::new(17.0, 31.0, 7.0);
        amp *= 0.5;
    }
    sum
}

fn smoothstep(lo: f32, hi: f32, x: f32) -> f32 {
    let t = ((x - lo) / (hi - lo)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_cubes_faces_meet_where_their_edges_do() {
        let edge = 1.0 - 1e-6;
        assert!(
            facing(0, edge, 0.0)
                .normalize()
                .distance(facing(5, -edge, 0.0).normalize())
                < 1e-3
        );
        assert!(
            facing(2, 0.0, edge)
                .normalize()
                .distance(facing(4, 0.0, -edge).normalize())
                < 1e-3
        );
    }

    #[test]
    fn more_cover_hides_more_ground_from_above() {
        let table = seen(&crate::world::clouds::Shape::made());
        let data = table.data.expect("the table has its texels");
        let hidden = |cover: usize, kind: usize| u16::from(data[(kind * SEEN_SIDE + cover) * 4]);
        for kind in [0, SEEN_SIDE / 2, SEEN_SIDE - 1] {
            assert_eq!(hidden(0, kind), 0);
            assert!(hidden(SEEN_SIDE - 1, kind) > 200, "kind {kind}");
            for cover in 1..SEEN_SIDE {
                assert!(hidden(cover, kind) + 8 >= hidden(cover - 1, kind));
            }
        }
    }

    #[test]
    fn home_has_cloud_and_clear_sky_both() {
        let bake = Bake {
            seed: 0.0,
            least: 0.5,
            wet: true,
        };
        let lows = lows(bake.seed);
        let covers: Vec<f32> = (0..400)
            .map(|n| {
                let a = n as f32 * 2.399;
                let y = 1.0 - 2.0 * (n as f32 + 0.5) / 400.0;
                let r = (1.0 - y * y).sqrt();
                bake.at(Vec3::new(r * a.cos(), y, r * a.sin()), &lows)[0]
            })
            .collect();
        let mean = covers.iter().sum::<f32>() / covers.len() as f32;
        assert!((0.4..0.8).contains(&mean), "mean cover {mean}");
        assert!(covers.iter().any(|c| *c < 0.1) && covers.iter().any(|c| *c > 0.9));
    }
}
