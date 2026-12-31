//! The real land about the point under the eye, as pictures the planet's ball
//! draws its ground from (`globe.wesl`): each wider and coarser than the last,
//! and past them all the whole planet's (`relief::whole`).

use bevy::asset::{RenderAssetUsages, uuid_handle};
use bevy::image::{ImageFilterMode, ImageSampler, ImageSamplerDescriptor};
use bevy::math::DVec3;
use bevy::prelude::*;
use bevy::render::render_resource::{
    Extent3d, TextureDimension, TextureFormat, TextureViewDescriptor, TextureViewDimension,
};
use bevy::render::storage::ShaderBuffer;

use crate::actors::camera::Eye;
use crate::base::Offload;
use crate::world::planet::{Globe, RADIUS};
use crate::world::relief::{self, SLOPED, SOUNDED};
use crate::world::terrain::Broad;
use crate::world::terrain::land::{Climate, Land, Patches, STARTER};

/// Texels a side of a picture, and its sizes, each half the last.
const SIDE: usize = 1024;
const MIPS: usize = 6;
/// Metres from a picture's middle to its edge, finest first, and metres up
/// past which one so fine is not seen.
const WIDTHS: [(f64, f64); 3] = [
    (32_000.0, 130_000.0),
    (128_000.0, 600_000.0),
    (512_000.0, 2_500_000.0),
];
/// Metres up under which the finest is not seen, the streamed ground lying
/// over it, and under which none is.
const FINE_FROM: f64 = 8_000.0;
const LOW: f64 = 100.0;
/// Of its width, how far the eye goes from a picture's middle before it is
/// made again, and how far ahead it is made.
const STRAYS: f64 = 0.2;
const LEADS: f64 = 0.4;
/// Seconds a picture takes to make, about, and to come in over the last.
const MAKING: f64 = 0.8;
const COMING: f32 = 0.5;
/// Nodes a side the weather is worked out at over a picture.
const WEATHERS: usize = 33;

/// The pictures, in any order: [`HELD`] says what each is of.
pub const PICTURES: [Handle<Image>; WIDTHS.len() + 1] = [
    uuid_handle!("0b7d3e61-58c4-4a92-9f1e-a36d27c85e40"),
    uuid_handle!("5f29c8a4-7e13-4d60-b8c5-1f94e0ad7362"),
    uuid_handle!("c81e6b05-2f9a-4374-a6d3-7b50f2e91c84"),
    uuid_handle!("9a43f7d2-e06b-4c58-8d17-d2c96b3e0fa5"),
];
/// For each picture as it is laid, finest first: the way to its middle and
/// its reach in radii, its right and how much of it is in, its up and which
/// of [`PICTURES`] it is. Nought reach is none.
pub const HELD: Handle<ShaderBuffer> = uuid_handle!("e47a0c93-b15f-4826-97d4-3e8f61d02b7a");

pub struct AfarPlugin;

impl Plugin for AfarPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Afar>()
            .add_systems(Startup, hold)
            .add_systems(Update, survey);
    }
}

fn hold(mut images: ResMut<Assets<Image>>, mut buffers: ResMut<Assets<ShaderBuffer>>) {
    for picture in &PICTURES {
        let _ = images.insert(picture, pictured(1, 1, vec![0, 0, 0, 0, 128, 128, 0, 0]));
    }
    Afar::default().put(&mut buffers);
}

/// Where a picture lies: its middle, and its right and up there, with its
/// reach along them, in the planet's radius.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Frame {
    toward: DVec3,
    right: DVec3,
    up: DVec3,
    half: f64,
}

impl Frame {
    fn about(toward: DVec3, half: f64) -> Self {
        let right = DVec3::Y.cross(toward).normalize_or(DVec3::X);
        Self {
            toward,
            right,
            up: toward.cross(right),
            half,
        }
    }

    /// The way out through a place on it, each way from its middle to one.
    fn way(&self, u: f64, v: f64) -> DVec3 {
        (self.toward + self.right * (u * self.half) + self.up * (v * self.half)).normalize()
    }

    /// How far `way` is from its middle, of its reach.
    fn off(&self, way: DVec3) -> f64 {
        way.distance(self.toward) / self.half
    }
}

#[derive(Clone, Copy)]
struct Laid {
    frame: Frame,
    level: usize,
    slot: usize,
    share: f32,
}

/// The pictures laid, one to a level but for one coming in over the last.
#[derive(Resource, Default)]
pub struct Afar {
    laid: Vec<Laid>,
    making: Option<(usize, Frame)>,
    work: Offload<Vec<u8>>,
    was: Option<(DVec3, DVec3)>,
    /// Set the frame a picture is put in, for what binds them to bind it.
    pub fresh: bool,
}

impl Afar {
    fn put(&self, buffers: &mut Assets<ShaderBuffer>) {
        let mut values = [Vec4::ZERO; PICTURES.len() * 3];
        for (into, laid) in values.as_chunks_mut::<3>().0.iter_mut().zip(&self.laid) {
            let frame = &laid.frame;
            *into = [
                frame.toward.as_vec3().extend(frame.half as f32),
                frame.right.as_vec3().extend(laid.share),
                frame.up.as_vec3().extend(laid.slot as f32),
            ];
        }
        crate::base::held::put_all(buffers, &HELD, &values);
    }

    /// The level to make next for an eye `up` metres over `under`, going
    /// `pace` metres a second: one there is none of, the widest first, or
    /// else the one it has strayed furthest over.
    fn next(&self, under: DVec3, up: f64, pace: f64) -> Option<usize> {
        let strayed = |level: usize| {
            (self.laid.iter())
                .filter(|laid| laid.level == level && laid.share >= 1.0)
                .map(|laid| laid.frame.off(under))
                .fold(f64::INFINITY, f64::min)
        };
        (0..WIDTHS.len())
            .rev()
            .filter(|&level| {
                let (half, to) = WIDTHS[level];
                let from = if level == 0 { FINE_FROM } else { LOW };
                (from..to).contains(&up) && pace * MAKING < half * (LEADS + 0.2)
            })
            .map(|level| (level, strayed(level)))
            .filter(|(_, strayed)| *strayed > STRAYS)
            .reduce(|a, b| if b.1 > a.1 { b } else { a })
            .map(|(level, _)| level)
    }
}

#[allow(clippy::too_many_arguments)]
fn survey(
    time: Res<Time>,
    globe: Res<Globe>,
    space: Option<Res<crate::world::space::Space>>,
    broad: Option<Res<Broad>>,
    eye: Query<&GlobalTransform, With<Eye>>,
    mut afar: ResMut<Afar>,
    mut images: ResMut<Assets<Image>>,
    mut buffers: ResMut<Assets<ShaderBuffer>>,
) {
    let (Ok(eye), Some(broad)) = (eye.single(), broad) else {
        return;
    };
    let afar = afar.bypass_change_detection();
    afar.fresh = false;
    let by = time.delta_secs() / COMING;
    for laid in afar.laid.iter_mut().filter(|laid| laid.share < 1.0) {
        laid.share = (laid.share + by).min(1.0);
    }
    if let Some(whole) = afar.laid.iter().rposition(|laid| laid.share >= 1.0) {
        let newer: Vec<usize> = (0..=whole)
            .filter(|&n| {
                let own = &afar.laid[n];
                afar.laid[..n]
                    .iter()
                    .any(|other| other.level == own.level && other.share >= 1.0)
            })
            .collect();
        for n in newer.into_iter().rev() {
            afar.laid.remove(n);
        }
    }
    let settled = afar.laid.iter().all(|laid| laid.share >= 1.0);
    if settled
        && let Some((level, frame)) = afar.making
        && let Some(texels) = afar.work.done()
    {
        afar.making = None;
        let free = (0..PICTURES.len()).find(|slot| afar.laid.iter().all(|l| l.slot != *slot));
        if let Some(slot) = free {
            let _ = images.insert(&PICTURES[slot], pictured(SIDE, MIPS, texels));
            let at = afar.laid.partition_point(|laid| laid.level < level);
            let share = 0.0;
            afar.laid.insert(
                at,
                Laid {
                    frame,
                    level,
                    slot,
                    share,
                },
            );
            afar.fresh = true;
        }
    }
    afar.put(&mut buffers);
    if globe.body != 0 {
        return;
    }
    let at = match space.and_then(|space| space.at) {
        Some(at) => globe.grounded(at) - globe.centre,
        None => globe.out_ground(eye.translation()) - globe.centre,
    };
    let under = at.normalize();
    let up = at.length() - globe.planet.radius;
    let dt = time.delta_secs_f64().max(1e-3);
    let pace = match afar.was {
        Some((was, pace)) => pace.lerp((under - was) / dt, (dt * 6.0).min(1.0)),
        None => DVec3::ZERO,
    };
    afar.was = Some((under, pace));
    if afar.making.is_some() {
        return;
    }
    let Some(level) = afar.next(under, up, pace.length() * RADIUS) else {
        return;
    };
    let half = WIDTHS[level].0 / RADIUS;
    let ahead = (pace * MAKING * 1.5).clamp_length_max(half * LEADS);
    let frame = Frame::about((under + ahead).normalize(), half);
    afar.making = Some((level, frame));
    let broad = broad.0;
    afar.work.start(move || {
        let threads = std::thread::available_parallelism().map_or(2, |n| n.get() / 4);
        // Read twice as fine where a texel is wide enough to hold a range.
        let fine = 1 + usize::from(level > 0);
        painted(&STARTER, frame, SIDE, fine, threads.max(2), &broad)
    });
}

/// A picture's texels, all its sizes: for each of its two layers, its colour's
/// square root with the height about the sea in alpha, and its slope along its
/// right and up, each size after the last.
fn painted(
    land: &Land,
    frame: Frame,
    side: usize,
    fine: usize,
    threads: usize,
    broad: &[Vec3; 8],
) -> Vec<u8> {
    let wide = side * fine + 2;
    let place = |n: usize| ((n as f64 - 0.5) / (side * fine) as f64) * 2.0 - 1.0;
    let mut heights = vec![0.0f32; wide * wide];
    by_rows(&mut heights, wide, threads, |j, row| {
        for (i, y) in row.iter_mut().enumerate() {
            *y = land.height(frame.way(place(i), -place(j)) * RADIUS);
        }
    });
    let mut weather = vec![land.climate(frame.toward * RADIUS); WEATHERS * WEATHERS];
    by_rows(&mut weather, WEATHERS, threads, |j, row| {
        let node = |n: usize| n as f64 / (WEATHERS - 1) as f64 * 2.0 - 1.0;
        for (i, held) in row.iter_mut().enumerate() {
            *held = land.climate(frame.way(node(i), -node(j)) * RADIUS);
        }
    });
    let step = (2.0 * frame.half * RADIUS / (side * fine) as f64) as f32;
    // Patches finer than a texel are a speckle.
    let shown = (1.2 - step * fine as f32 / 600.0).clamp(0.0, 1.0);
    let byte = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
    let mut texels = vec![[0u8; 8]; side * side];
    by_rows(&mut texels, side, threads, |j, row| {
        for (i, texel) in row.iter_mut().enumerate() {
            let (mut plain, mut sloped) = (Vec4::ZERO, Vec2::ZERO);
            let at = |n: usize| (n as f64 + 0.5) / side as f64 * 2.0 - 1.0;
            let here = frame.way(at(i), -at(j)) * RADIUS;
            let climate = between(&weather, (i as f32 + 0.5) / side as f32, j, side);
            let mut patches = None;
            for y in j * fine + 1..=(j + 1) * fine {
                for x in i * fine + 1..=(i + 1) * fine {
                    let at = y * wide + x;
                    let own = heights[at];
                    let slope = Vec2::new(
                        heights[at + 1] - heights[at - 1],
                        heights[at - wide] - heights[at + wide],
                    ) / (2.0 * step);
                    let up = (1.0 + slope.length_squared()).sqrt().recip();
                    let grows = (own > 0.0).then(|| {
                        (
                            climate,
                            *patches.get_or_insert_with(|| patched(land, here, shown)),
                        )
                    });
                    plain += relief::tone(grows, own, up, Some(broad))
                        .extend((0.5 + own / (2.0 * SOUNDED)).clamp(0.0, 1.0));
                    sloped += slope;
                }
            }
            let share = 1.0 / (fine * fine) as f32;
            let colour = (plain * share).truncate().map(f32::sqrt);
            let sloped = sloped * share / SLOPED + 0.5;
            *texel = [
                byte(colour.x),
                byte(colour.y),
                byte(colour.z),
                byte(plain.w * share),
                byte(sloped.x),
                byte(sloped.y),
                0,
                255,
            ];
        }
    });
    let mut out = Vec::with_capacity(side * side * 11);
    for layer in 0..2 {
        let mut level: Vec<u8> = (texels.iter())
            .flat_map(|texel| texel[layer * 4..layer * 4 + 4].iter().copied())
            .collect();
        let mut wide = side;
        for size in 0..MIPS {
            if size > 0 {
                level = relief::halved(&level, wide, wide);
                wide /= 2;
            }
            out.extend_from_slice(&level);
        }
    }
    out
}

/// How growth lies in patches at `at`, with so much of it `shown`.
fn patched(land: &Land, at: DVec3, shown: f32) -> Patches {
    if shown <= 0.0 {
        return relief::BROADLY;
    }
    relief::BROADLY.lerp(land.patches(at), shown)
}

/// `work` on each row of `wide` of `all`, some rows at a time on each thread.
fn by_rows<T: Send>(
    all: &mut [T],
    wide: usize,
    threads: usize,
    work: impl Fn(usize, &mut [T]) + Sync,
) {
    let rows = std::sync::Mutex::new(all.chunks_mut(wide).enumerate());
    std::thread::scope(|scope| {
        for _ in 0..threads {
            scope.spawn(|| {
                loop {
                    let taken: Vec<_> = match rows.lock() {
                        Ok(mut rows) => rows.by_ref().take(8).collect(),
                        Err(_) => return,
                    };
                    if taken.is_empty() {
                        return;
                    }
                    for (j, row) in taken {
                        work(j, row);
                    }
                }
            });
        }
    });
}

/// The weather `across` a picture and at its row `j` of `high`.
fn between(nodes: &[Climate], across: f32, j: usize, high: usize) -> Climate {
    let last = (WEATHERS - 1) as f32;
    let (x, y) = (across * last, (j as f32 + 0.5) / high as f32 * last);
    let (i, k) = (x as usize, y as usize);
    let (fx, fy) = (x - i as f32, y - k as f32);
    let at = |i: usize, k: usize| nodes[k.min(WEATHERS - 1) * WEATHERS + i.min(WEATHERS - 1)];
    at(i, k)
        .lerp(at(i + 1, k), fx)
        .lerp(at(i, k + 1).lerp(at(i + 1, k + 1), fx), fy)
}

fn pictured(side: usize, mips: usize, texels: Vec<u8>) -> Image {
    let mut image = Image {
        data: Some(texels),
        texture_view_descriptor: Some(TextureViewDescriptor {
            dimension: Some(TextureViewDimension::D2Array),
            ..default()
        }),
        asset_usage: RenderAssetUsages::RENDER_WORLD,
        sampler: ImageSampler::Descriptor(ImageSamplerDescriptor {
            mag_filter: ImageFilterMode::Linear,
            min_filter: ImageFilterMode::Linear,
            mipmap_filter: ImageFilterMode::Linear,
            anisotropy_clamp: 8,
            ..default()
        }),
        ..default()
    };
    let descriptor = &mut image.texture_descriptor;
    descriptor.size = Extent3d {
        width: side as u32,
        height: side as u32,
        depth_or_array_layers: 2,
    };
    descriptor.dimension = TextureDimension::D2;
    descriptor.format = TextureFormat::Rgba8Unorm;
    descriptor.mip_level_count = mips as u32;
    image
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_picture_shows_the_land_where_it_lies() {
        let toward = STARTER.home;
        let frame = Frame::about(toward, 32_000.0 / RADIUS);
        let side = 64;
        let out = painted(&STARTER, frame, side, 1, 2, &[Vec3::ONE; 8]);
        let place = |n: usize| (n as f64 + 0.5) / side as f64 * 2.0 - 1.0;
        let (mut wet, mut dry) = (0, 0);
        for j in 0..side {
            for i in 0..side {
                let y = STARTER.height(frame.way(place(i), -place(j)) * RADIUS);
                let level = out[(j * side + i) * 4 + 3];
                if y.abs() > 1.0 {
                    assert_eq!(y > 0.0, level > 127, "{i} {j}: {y} {level}");
                }
                match y > 0.0 {
                    true => dry += 1,
                    false => wet += 1,
                }
            }
        }
        assert!(wet > 100 && dry > 100, "{wet} {dry}");
    }

    #[test]
    fn the_widest_is_made_first_and_again_only_once_strayed_from() {
        let mut afar = Afar::default();
        let under = STARTER.home.normalize();
        assert_eq!(afar.next(under, 50_000.0, 0.0), Some(2));
        for (level, (half, _)) in WIDTHS.into_iter().enumerate() {
            afar.laid.push(Laid {
                frame: Frame::about(under, half / RADIUS),
                level,
                slot: level,
                share: 1.0,
            });
        }
        assert_eq!(afar.next(under, 50_000.0, 0.0), None);
        let off = (under + DVec3::Y * (10_000.0 / RADIUS)).normalize();
        assert_eq!(afar.next(off, 50_000.0, 0.0), Some(0));
        assert_eq!(afar.next(off, 200_000.0, 0.0), None, "too high to see it");
        assert_eq!(
            afar.next(off, 50_000.0, 1e6),
            None,
            "gone before it is made"
        );
        assert_eq!(afar.next(off, 10.0, 0.0), None);
    }
}
