//! The planet's land as the map draws it: all of it, and nearer about a
//! place, from the same [`Land`] the ground is made of.

use bevy::math::DVec3;
use bevy::prelude::*;

use crate::world::planet::RADIUS;
use crate::world::terrain::land::{Climate, Land, Patches, STARTER};
use crate::world::terrain::{AFAR, Underfoot, WET, WOODED, afar, cover, seen_afar, seen_wet};

/// The ground textures' own colours (`terrain::Broad`), once known:
/// painted with them, or by the far palette alone.
pub type Broad = Option<[Vec3; 8]>;

/// The whole planet, longitude across and latitude down.
pub const WHOLE_WIDE: usize = 4096;
pub const WHOLE_HIGH: usize = 2048;
/// A side of the picture about a place.
pub const ABOUT: usize = 2048;
/// The least reach of a picture about a place, in the planet's radius: a
/// texel of it a few metres, as fine as the map's floats tell apart.
const LEAST: f64 = 4e-4;
/// Metres either side of the sea's level the fourth channel tells apart, as
/// the island's picture does.
pub const SOUNDED: f32 = 16.0;
const SUN: Vec3 = Vec3::new(-0.5, 0.62, -0.5);
/// Stood up for the light, more than the island's: a texel here is
/// kilometres, and slopes that steep stand out at it only so.
const RELIEF: f32 = 6.0;
/// Ground too broad to show its patches.
pub const BROADLY: Patches = Patches {
    woods: WOODED,
    wet: WET,
    wobble: 0.0,
};
/// A first, coarse whole picture's side over the full one's: baked in a
/// fraction of the time, so the planet is never seen without its land.
pub const GLIMPSE: usize = 4;
/// Reads a side to each texel of the full picture.
pub const FINE: usize = 2;

/// The way out through a texel of a whole planet's picture `wide` by `high`.
pub fn whole_way(i: usize, j: usize, wide: usize, high: usize) -> DVec3 {
    let lon = ((i as f64 + 0.5) / wide as f64 - 0.5) * std::f64::consts::TAU;
    let lat = (0.5 - (j as f64 + 0.5) / high as f64) * std::f64::consts::PI;
    DVec3::new(lat.cos() * lon.cos(), lat.sin(), lat.cos() * lon.sin())
}

/// The whole planet's land, as the map and as the ball draw it.
pub struct Whole {
    /// Lit from the north-west, with its height about the sea in alpha.
    pub map: Vec<u8>,
    /// Twice as high: over, the unlit colour's square root with the height
    /// about the sea in alpha; under, its slopes east and south ([`SLOPED`]).
    /// All its [`LEVELS`], one after the other.
    pub ground: Vec<u8>,
}

/// Slope over one stored in the ground picture's lower half, about a half.
pub const SLOPED: f32 = 2.0;

/// Levels the ground picture is kept at, each half the last.
pub const LEVELS: usize = 5;

/// All the planet's land, `wide` by `high`, each texel the mean of `fine`
/// by `fine` read within it: read once, the ranges finer than a texel
/// showed as a speckle and the coasts as stairs.
pub fn whole(land: &Land, wide: usize, fine: usize, threads: usize, broad: Broad) -> Whole {
    let high = wide / 2;
    let mut map = vec![0; wide * high * 4];
    let mut colours = vec![0; wide * high * 4];
    let mut slopes = vec![0; wide * high * 4];
    let rows = map
        .chunks_mut(wide * 4)
        .zip(colours.chunks_mut(wide * 4))
        .zip(slopes.chunks_mut(wide * 4))
        .enumerate();
    // Taken a few rows at a time: some latitudes are all sea, and quick.
    let rows = std::sync::Mutex::new(rows);
    std::thread::scope(|scope| {
        for _ in 0..threads.max(1) {
            scope.spawn(|| {
                let mut strip = Strip::new(land, wide * fine);
                loop {
                    let taken: Vec<_> = match rows.lock() {
                        Ok(mut rows) => rows.by_ref().take(8).collect(),
                        Err(_) => return,
                    };
                    if taken.is_empty() {
                        return;
                    }
                    for (j, ((map, colours), slopes)) in taken {
                        strip.paint(j, fine, broad.as_ref(), map, colours, slopes);
                    }
                }
            });
        }
    });
    let mut ground = Vec::with_capacity(wide * high * 11);
    let (mut w, mut h) = (wide, high);
    for level in 0..LEVELS {
        if level > 0 {
            (colours, slopes) = (halved(&colours, w, h), halved(&slopes, w, h));
            (w, h) = (w / 2, h / 2);
        }
        ground.extend_from_slice(&colours);
        ground.extend_from_slice(&slopes);
    }
    Whole { map, ground }
}

/// Rows of heights a thread keeps as it paints down the whole picture.
struct Strip<'a> {
    land: &'a Land,
    wide: usize,
    held: std::collections::VecDeque<(usize, Vec<f32>)>,
}

impl<'a> Strip<'a> {
    fn new(land: &'a Land, wide: usize) -> Self {
        Self {
            land,
            wide,
            held: default(),
        }
    }

    /// Row `j` of the heights, in `held` from here on.
    fn read(&mut self, j: usize) {
        if self.held.iter().any(|(row, _)| *row == j) {
            return;
        }
        let (wide, high) = (self.wide, self.wide / 2);
        let heights = (0..wide)
            .map(|i| self.land.height(whole_way(i, j, wide, high) * RADIUS))
            .collect();
        self.held.push_back((j, heights));
    }

    fn row(&self, j: usize) -> &[f32] {
        self.held
            .iter()
            .find(|(row, _)| *row == j)
            .map_or(&[], |(_, heights)| heights)
    }

    /// Row `j` of the picture, `fine` of the strip's a side to each texel.
    fn paint(
        &mut self,
        j: usize,
        fine: usize,
        broad: Option<&[Vec3; 8]>,
        map: &mut [u8],
        colours: &mut [u8],
        slopes: &mut [u8],
    ) {
        let (wide, high) = (self.wide, self.wide / 2);
        let first = j * fine;
        let above = first.saturating_sub(1);
        self.held.retain(|(row, _)| *row >= above);
        for row in above..=(first + fine).min(high - 1) {
            self.read(row);
        }
        let north = (std::f64::consts::PI * RADIUS / high as f64) as f32;
        let share = 1.0 / (fine * fine) as f32;
        let byte = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
        let rows: Vec<_> = (first..first + fine)
            .map(|row| {
                let lat = (0.5 - (row as f64 + 0.5) / high as f64) * std::f64::consts::PI;
                let east = (std::f64::consts::TAU * RADIUS * lat.cos() / wide as f64) as f32;
                (
                    self.row(row.saturating_sub(1)),
                    self.row(row),
                    self.row((row + 1).min(high - 1)),
                    east.max(1.0),
                )
            })
            .collect();
        for i in 0..wide / fine {
            let (mut lit_up, mut plain, mut sloped) = (Vec4::ZERO, Vec4::ZERO, Vec2::ZERO);
            let mut climate = None;
            for &(over, own, under, east) in &rows {
                for k in i * fine..(i + 1) * fine {
                    let y = own[k];
                    let slope = Vec2::new(
                        (own[(k + 1) % wide] - own[(k + wide - 1) % wide]) / (2.0 * east),
                        (under[k] - over[k]) / (2.0 * north),
                    );
                    let up = Vec3::new(-slope.x, 1.0, -slope.y).normalize().y;
                    let weather = (y > 0.0).then(|| {
                        *climate.get_or_insert_with(|| {
                            self.land
                                .climate(whole_way(i, j, wide / fine, high / fine) * RADIUS)
                        })
                    });
                    let colour = tone(weather.map(|w| (w, BROADLY)), y, up, broad);
                    let level = (0.5 + y / (2.0 * SOUNDED)).clamp(0.0, 1.0);
                    lit_up += (colour * lit(slope)).extend(level);
                    plain += colour.extend(level);
                    sloped += slope;
                }
            }
            let (lit_up, plain) = (lit_up * share, plain * share);
            let sloped = sloped * share / SLOPED + 0.5;
            let rooted = plain.truncate().map(f32::sqrt).extend(plain.w);
            let at = i * 4..i * 4 + 4;
            map[at.clone()].copy_from_slice(&lit_up.to_array().map(byte));
            colours[at.clone()].copy_from_slice(&rooted.to_array().map(byte));
            slopes[at].copy_from_slice(&[byte(sloped.x), byte(sloped.y), 0, 255]);
        }
    }
}

/// A picture at half the size, each texel the mean of the four under it.
pub fn halved(texels: &[u8], wide: usize, high: usize) -> Vec<u8> {
    let mut out = Vec::with_capacity(wide * high);
    for j in 0..high / 2 {
        for i in 0..wide / 2 {
            for part in 0..4 {
                let at = |x: usize, y: usize| {
                    u32::from(texels[((j * 2 + y) * wide + i * 2 + x) * 4 + part])
                };
                out.push(((at(0, 0) + at(1, 0) + at(0, 1) + at(1, 1) + 2) / 4) as u8);
            }
        }
    }
    out
}

/// Where a picture about a place lies: the way to its middle, its east and
/// north there, and how far it reaches, in the planet's radius along them.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct About {
    pub toward: DVec3,
    pub right: DVec3,
    pub up: DVec3,
    pub half: f64,
}

impl About {
    /// A picture about `toward` for a view `span` high and `wide` across,
    /// reaching past it to be dragged a little way.
    pub fn for_view(toward: DVec3, right: DVec3, up: DVec3, span: f64, wide: f64) -> Self {
        Self {
            toward,
            right,
            up,
            half: (1.5 * span * wide).max(LEAST),
        }
    }

    /// The way out through a texel of it.
    pub fn way(&self, i: usize, j: usize) -> DVec3 {
        let step = 2.0 * self.half / ABOUT as f64;
        let u = -self.half + (i as f64 + 0.5) * step;
        let v = self.half - (j as f64 + 0.5) * step;
        (self.toward + self.right * u + self.up * v).normalize()
    }

    /// Whether it shows all of a view `span` high and `wide` across about
    /// `toward`, at no less than half its texels a pixel.
    pub fn covers(&self, toward: DVec3, span: f64, wide: f64) -> bool {
        let off = toward / toward.dot(self.toward) - self.toward;
        let reach = off.dot(self.right).abs().max(off.dot(self.up).abs()) + span * wide;
        reach <= self.half && self.half <= (3.0 * span * wide).max(LEAST)
    }
}

/// The land about a place, as [`whole`] draws it.
pub fn about(land: &Land, at: About, broad: Broad) -> Vec<u8> {
    let heights = sampled(ABOUT, ABOUT, |i, j| read(land, at.way(i, j)));
    let step = (2.0 * at.half * RADIUS / ABOUT as f64) as f32;
    painted(&heights, ABOUT, ABOUT, step, broad)
}

/// The land's height and weather along `way`; the weather only over land.
fn read(land: &Land, way: DVec3) -> (f32, Option<Climate>) {
    let at = way * RADIUS;
    let y = land.height(at);
    (y, (y > 0.0).then(|| land.climate(at)))
}

/// `at` of every texel, row by row, across the threads there are.
fn sampled<T: Copy + Send>(
    wide: usize,
    high: usize,
    at: impl Fn(usize, usize) -> T + Sync,
) -> Vec<T> {
    let mut out = vec![at(0, 0); wide * high];
    let threads = std::thread::available_parallelism().map_or(4, |n| n.get());
    let rows = high.div_ceil(threads);
    std::thread::scope(|scope| {
        for (n, chunk) in out.chunks_mut(rows * wide).enumerate() {
            let at = &at;
            scope.spawn(move || {
                for (k, held) in chunk.iter_mut().enumerate() {
                    *held = at(k % wide, n * rows + k / wide);
                }
            });
        }
    });
    out
}

/// Heights to colour, lit by their slope; `step` is a texel's metres.
fn painted(
    heights: &[(f32, Option<Climate>)],
    wide: usize,
    high: usize,
    step: f32,
    broad: Broad,
) -> Vec<u8> {
    let at = |i: isize, j: isize| {
        let (i, j) = (i.clamp(0, wide as isize - 1), j.clamp(0, high as isize - 1));
        heights[j as usize * wide + i as usize].0
    };
    let mut out = Vec::with_capacity(wide * high * 4);
    for j in 0..high {
        for i in 0..wide {
            let (x, z) = (i as isize, j as isize);
            let y = at(x, z);
            // East, and south as the world's z runs.
            let slope =
                Vec2::new(at(x + 1, z) - at(x - 1, z), at(x, z + 1) - at(x, z - 1)) / (2.0 * step);
            let up = Vec3::new(-slope.x, 1.0, -slope.y).normalize().y;
            let weather = heights[j * wide + i].1.map(|w| (w, BROADLY));
            let colour = tone(weather, y, up, broad.as_ref()) * lit(slope);
            let level = 0.5 + y / (2.0 * SOUNDED);
            for part in [colour.x, colour.y, colour.z, level] {
                out.push((part.clamp(0.0, 1.0) * 255.0).round() as u8);
            }
        }
    }
    out
}

/// How lit ground of a slope east and south is from the north-west: flat
/// ground as it is, slopes lit and shaded about it.
fn lit(slope: Vec2) -> f32 {
    let sun = SUN.normalize();
    let stood = Vec3::new(-slope.x * RELIEF, 1.0, -slope.y * RELIEF).normalize();
    1.0 + 1.5 * (stood.dot(sun) - sun.y).clamp(-0.45, 0.4)
}

/// The ground's colour by the ground's own rule, as it shows from afar.
pub fn tone(grows: Option<(Climate, Patches)>, y: f32, up: f32, broad: Option<&[Vec3; 8]>) -> Vec3 {
    let Some((climate, patches)) = grows else {
        return broad.map_or(AFAR[0], seen_wet);
    };
    let ground = Underfoot {
        high: y / STARTER.bands,
        y,
        up,
        inland: 40.0,
        wobble: patches.wobble,
        woods: patches.woods,
        wet: patches.wet,
    };
    let shares = cover(&climate, &ground);
    broad.map_or_else(|| afar(&shares), |broad| seen_afar(broad, &shares))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_whole_pictures_texels_run_east_then_south() {
        let (w, h) = (WHOLE_WIDE, WHOLE_HIGH);
        let middle = whole_way(w / 2, h / 2, w, h);
        assert!(middle.y.abs() < 1e-3 && middle.x > 0.99);
        assert!(whole_way(w / 2, 0, w, h).y > 0.99);
        assert!(whole_way(w / 2 + 10, h / 2, w, h).z > 0.0);
    }

    #[test]
    fn a_picture_about_a_place_covers_a_view_about_it_and_not_one_much_nearer() {
        let toward = DVec3::new(0.3, 0.8, 0.5).normalize();
        let right = DVec3::Y.cross(toward).normalize();
        let at = About {
            toward,
            right,
            up: toward.cross(right),
            half: 0.02,
        };
        assert_eq!(About::for_view(toward, right, at.up, 1e-6, 1.8).half, LEAST);
        assert!(About::for_view(toward, right, at.up, 1e-6, 1.8).covers(toward, 1e-6, 1.8));
        assert!(at.covers(toward, 0.008, 1.8));
        assert!(!at.covers(toward, 0.001, 1.8), "too coarse for it");
        assert!(!at.covers((toward + right * 0.03).normalize(), 0.008, 1.8));
        assert!(at.way(0, 0).dot(right) < 0.0 && at.way(0, 0).dot(at.up) > 0.0);
    }

    #[test]
    fn the_sea_is_under_half_and_the_land_over() {
        let heights = [(-30.0, None), (40.0, None)];
        let out = painted(&heights, 2, 1, 1000.0, None);
        assert!(out[3] < 128 && out[7] > 128);
    }
}
