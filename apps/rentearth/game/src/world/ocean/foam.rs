//! What foam is drawn from: one tiling picture of a sheet of bubbles opened
//! by round holes of every size, as sea foam is. The sea's shader shows as
//! much of it as there is foam at a point, so a little is clumps where the
//! films between the big holes meet, more is lace, and a lot is a sheet with
//! pinholes.
//!
//! It is made here once as the game starts, as the shore field is, rather
//! than kept as a file. Drawn from noise cut off at a level, foam was blots
//! with nothing of foam's own shape in them.

use bevy::asset::{RenderAssetUsages, uuid_handle};
use bevy::image::{ImageAddressMode, ImageFilterMode, ImageSampler, ImageSamplerDescriptor};
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};

/// Its red is how soon a place is foam as foam comes on (one first, nought
/// last, each share of the range a like share of the picture); green and
/// blue its surface's lean along x and z; alpha its bubbles' height.
pub const FOAM: Handle<Image> = uuid_handle!("6d1c9a53-2e74-4b08-9f3a-b7e05c8a4d12");

/// Texels a side.
const SIDE: usize = 512;

/// A number from nought to one, and the dice moved on.
fn roll(dice: &mut u64) -> f32 {
    *dice = dice.wrapping_add(0x9e37_79b9_7f4a_7c15);
    let mut z = *dice;
    z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    ((z ^ (z >> 31)) >> 40) as f32 / (1u64 << 24) as f32
}

/// A smooth field that tiles: a few products of whole waves across the tile.
struct Drift(Vec<[f32; 4]>);

impl Drift {
    fn new(terms: usize, seed: u64) -> Self {
        let mut dice = seed;
        Self(
            (0..terms)
                .map(|_| {
                    [
                        (1.0 + (roll(&mut dice) * 4.0).floor()).min(4.0),
                        (1.0 + (roll(&mut dice) * 4.0).floor()).min(4.0),
                        roll(&mut dice),
                        roll(&mut dice),
                    ]
                })
                .collect(),
        )
    }

    fn at(&self, x: f32, y: f32) -> f32 {
        use std::f32::consts::TAU;
        self.0
            .iter()
            .map(|&[fx, fy, px, py]| (TAU * (fx * x + px)).sin() * (TAU * (fy * y + py)).cos())
            .sum::<f32>()
            / self.0.len() as f32
    }
}

/// Points scattered one to a cell of an `n` by `n` grid over the tile, each
/// with a size of its own, wrapped at the tile's edges.
struct Scatter {
    n: usize,
    at: Vec<[f32; 3]>,
}

impl Scatter {
    fn new(n: usize, seed: u64, sizes: (f32, f32)) -> Self {
        let mut dice = seed;
        let at = (0..n * n)
            .map(|_| {
                [
                    0.05 + 0.9 * roll(&mut dice),
                    0.05 + 0.9 * roll(&mut dice),
                    (sizes.0 + (sizes.1 - sizes.0) * roll(&mut dice)) * roll(&mut dice).powf(0.6),
                ]
            })
            .collect();
        Self { n, at }
    }

    /// The least, over the points within `reach` cells, of the distance to
    /// one in cells, divided by its size if `sized`.
    fn nearest(&self, x: f32, y: f32, reach: i32, sized: bool) -> f32 {
        let n = self.n as i32;
        let (gx, gy) = (x * n as f32, y * n as f32);
        let (cx, cy) = (gx.floor() as i32, gy.floor() as i32);
        let mut least = 9.0f32;
        for dy in -reach..=reach {
            for dx in -reach..=reach {
                let (ix, iy) = (cx + dx, cy + dy);
                let [jx, jy, size] = self.at[(iy.rem_euclid(n) * n + ix.rem_euclid(n)) as usize];
                let d = (ix as f32 + jx - gx).hypot(iy as f32 + jy - gy);
                least = least.min(if sized { d / size.max(1e-3) } else { d });
            }
        }
        least
    }
}

/// The picture, with its mips.
pub fn image() -> Image {
    let n = SIDE;
    let (bend_x, bend_y) = (Drift::new(8, 1), Drift::new(8, 2));
    let (rough, rougher, clump) = (Drift::new(10, 5), Drift::new(8, 6), Drift::new(8, 3));
    let big = Scatter::new(5, 21, (0.5, 1.5));
    let middling = Scatter::new(11, 22, (0.45, 1.3));
    let small = Scatter::new(26, 23, (0.4, 1.1));
    let bubbles = Scatter::new(44, 13, (1.0, 1.0));
    let finer = Scatter::new(90, 14, (1.0, 1.0));

    // How far outside every hole each place lies, and its bubbles.
    let mut clear = vec![0.0f32; n * n];
    let mut dome = vec![0.0f32; n * n];
    let mut fine = vec![0.0f32; n * n];
    for j in 0..n {
        for i in 0..n {
            let (x, y) = ((i as f32 + 0.5) / n as f32, (j as f32 + 0.5) / n as f32);
            // The holes are bent out of round; the bubbles are not.
            let (bx, by) = (
                (x + bend_x.at(x, y) * 0.03).rem_euclid(1.0),
                (y + bend_y.at(x, y) * 0.03).rem_euclid(1.0),
            );
            let ragged = 1.0
                + 0.22 * rough.at(x, y)
                + 0.1 * rougher.at((x * 3.0).fract(), (y * 3.0).fract());
            let k = j * n + i;
            dome[k] = (1.0 - (bubbles.nearest(x, y, 1, false) / 0.62).powi(2)).clamp(0.0, 1.0);
            fine[k] = (1.0 - (finer.nearest(x, y, 1, false) / 0.62).powi(2)).clamp(0.0, 1.0);
            // The films between the big holes go last; the small holes open
            // only in foam already thin.
            let outside = (big.nearest(bx, by, 2, true) * ragged)
                .min(middling.nearest(bx, by, 2, true) * ragged * 1.5 + 0.15)
                .min(small.nearest(x, y, 2, true) * 2.4 + 0.5);
            clear[k] = outside * (0.8 + 0.4 * (clump.at(x, y) * 0.5 + 0.5))
                + 0.06 * dome[k]
                + 0.03 * fine[k];
        }
    }

    // Ranked, so that an amount of foam covers that share of the water.
    let mut order: Vec<usize> = (0..n * n).collect();
    order.sort_by(|&a, &b| clear[a].total_cmp(&clear[b]));
    let mut ramp = vec![0.0f32; n * n];
    for (rank, &k) in order.iter().enumerate() {
        ramp[k] = rank as f32 / (n * n - 1) as f32;
    }

    let height = |i: usize, j: usize| {
        let k = (j % n) * n + (i % n);
        0.55 * ramp[k] + 0.3 * dome[k] + 0.15 * fine[k]
    };
    let byte = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
    let mut data = Vec::with_capacity(n * n * 4);
    for j in 0..n {
        for i in 0..n {
            let k = j * n + i;
            let across = (height(i + 1, j) - height(i + n - 1, j)) * 0.5 * n as f32;
            let down = (height(i, j + 1) - height(i, j + n - 1)) * 0.5 * n as f32;
            data.extend([
                byte(ramp[k]),
                byte((-across * 0.012).clamp(-1.0, 1.0) * 0.5 + 0.5),
                byte((-down * 0.012).clamp(-1.0, 1.0) * 0.5 + 0.5),
                byte(0.6 * dome[k] + 0.4 * fine[k]),
            ]);
        }
    }

    let mut image = Image::new(
        Extent3d {
            width: n as u32,
            height: n as u32,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        data,
        TextureFormat::Rgba8Unorm,
        RenderAssetUsages::RENDER_WORLD,
    );
    // Far off, a texel's worth of sea is many holes and films at once, and
    // their average is the share of it that is foam, which is what is wanted.
    if !crate::actors::model::mipmapped(&mut image) {
        warn!("ocean: foam picture left without mips");
    }
    image.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor {
        mag_filter: ImageFilterMode::Linear,
        min_filter: ImageFilterMode::Linear,
        mipmap_filter: ImageFilterMode::Linear,
        anisotropy_clamp: 16,
        address_mode_u: ImageAddressMode::Repeat,
        address_mode_v: ImageAddressMode::Repeat,
        ..default()
    });
    image
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_amount_of_foam_covers_that_share() {
        let image = image();
        let data = image.data.expect("the picture has its pixels");
        let top = &data[..SIDE * SIDE * 4];
        for share in [0.25f32, 0.5, 0.75] {
            let over = top
                .as_chunks::<4>()
                .0
                .iter()
                .filter(|px| px[0] as f32 / 255.0 > 1.0 - share)
                .count() as f32
                / (SIDE * SIDE) as f32;
            assert!(
                (over - share).abs() < 0.02,
                "{share} of foam covered {over}"
            );
        }
    }
}
