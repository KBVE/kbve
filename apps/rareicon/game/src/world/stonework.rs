//! Our own stone for cliff edges, made to stand in for the licensed sheets' at their detail: 48
//! pixels to a tile, three times the ground's.
//!
//! The cobbles are a plateau's rim seen from above, a band of rounded stones along a west edge.
//! They repeat without a seam down the edge they are laid on, which is what lets an edge be drawn
//! from them at any length.

use bevy::math::{IVec2, Vec2};
use rareicon_world::noise::{hash, unit};

use crate::world::terrain::{CLIFF_DARK, CLIFF_HIGHLIGHT, CLIFF_LIGHT, CLIFF_MID, CLIFF_SHADOW};

pub const CELL: u32 = 48;

/// Dark to light.
const TONES: [[u8; 3]; 5] = [
    CLIFF_SHADOW,
    CLIFF_DARK,
    CLIFF_MID,
    CLIFF_LIGHT,
    CLIFF_HIGHLIGHT,
];

/// The sun, towards it: from the north-west, as the rest of the world is lit.
const SUN: Vec2 = Vec2::new(-0.6, -0.8);

/// Pixels between cobbles across the band and down it, and how far each strays from its place.
const COBBLE_ACROSS: f32 = 9.0;
const COBBLE_DOWN: f32 = 8.0;
const COBBLE_JITTER: f32 = 0.35;

/// Stones seen from a little south of overhead are wider than they are deep.
const COBBLE_SQUAT: f32 = 1.15;

/// How much of the space to its neighbours a cobble fills; the rest is the crevice between.
const COBBLE_FILL: f32 = 0.56;

/// Pixels the band reaches in from the edge, at its thinnest and its thickest.
const BAND_NEAR: f32 = 11.0;
const BAND_FAR: f32 = 19.0;

fn roll(x: i32, y: i32, seed: u32) -> f32 {
    unit(hash(IVec2::new(x, y) ^ IVec2::splat(seed as i32)))
}

/// Smooth noise down a column of `period` pixels, wrapping so the column repeats.
fn wave(at: f32, period: u32, cells: u32, seed: u32) -> f32 {
    let p = at / period as f32 * cells as f32;
    let i = p.floor() as i32;
    let f = p - i as f32;
    let f = f * f * (3.0 - 2.0 * f);
    let a = roll(i.rem_euclid(cells as i32), 0, seed);
    let b = roll((i + 1).rem_euclid(cells as i32), 0, seed);
    a + (b - a) * f
}

fn tone(index: i32) -> [u8; 4] {
    let [r, g, b] = TONES[index.clamp(0, TONES.len() as i32 - 1) as usize];
    [r, g, b, 255]
}

/// A west rim's cobbles on a cell `CELL` square, transparent where the plateau's grass shows. The
/// drop is at column 0; the band repeats down the cell.
pub fn cobbles(seed: u32) -> Vec<[u8; 4]> {
    let rows = (CELL as f32 / COBBLE_DOWN) as i32;
    let columns = (BAND_FAR / COBBLE_ACROSS).ceil() as i32 + 1;
    let seed_at = |column: i32, row: i32| {
        let row = row.rem_euclid(rows);
        let jitter = |axis: i32| (roll(column * 2 + axis, row, seed) - 0.5) * 2.0 * COBBLE_JITTER;
        // Every other row set off by half a stone, as stones settle between the ones beside them.
        let offset = if row % 2 == 1 { 0.5 } else { 0.0 };
        Vec2::new(
            (column as f32 + offset + jitter(0) + 0.25) * COBBLE_ACROSS,
            (row as f32 + 0.5 + jitter(1)) * COBBLE_DOWN,
        )
    };

    let mut out = vec![[0; 4]; (CELL * CELL) as usize];
    for y in 0..CELL {
        for x in 0..CELL {
            let at = Vec2::new(x as f32 + 0.5, y as f32 + 0.5);
            let row = (at.y / COBBLE_DOWN).floor() as i32;
            let mut near = (f32::MAX, Vec2::ZERO, IVec2::ZERO);
            let mut next = f32::MAX;
            for dy in -1..=1 {
                for column in 0..=columns {
                    let r = row + dy;
                    let centre = seed_at(column, r);
                    // Down the band the stones wrap, so a stone over the cell's foot is the one
                    // over its head in the cell below.
                    let mut offset = at - centre;
                    offset.y =
                        (offset.y + CELL as f32 / 2.0).rem_euclid(CELL as f32) - CELL as f32 / 2.0;
                    let d = (offset * Vec2::new(1.0, COBBLE_SQUAT)).length();
                    if d < near.0 {
                        next = near.0;
                        near = (d, offset, IVec2::new(column, r.rem_euclid(rows)));
                    } else if d < next {
                        next = d;
                    }
                }
            }
            let (d, offset, stone) = near;
            let centre = seed_at(stone.x, stone.y);
            let depth = BAND_NEAR + (BAND_FAR - BAND_NEAR) * wave(centre.y, CELL, 3, seed ^ 0xB4);
            // A stone is laid or not as a whole, by where its middle falls.
            if centre.x > depth {
                continue;
            }
            let radius =
                COBBLE_FILL * COBBLE_ACROSS * (0.85 + 0.3 * roll(stone.x, stone.y, seed ^ 0x3C));
            let pixel = if d < radius {
                let n = offset / radius;
                let lit = -n.dot(SUN.normalize());
                let own = roll(stone.x, stone.y, seed ^ 0x77) - 0.5;
                let mut index = 2 + (lit * 1.6 + own).round() as i32;
                if d > radius - 1.2 && lit < 0.0 {
                    index -= 1;
                }
                if next - d < 1.0 {
                    index = 0;
                }
                tone(index.clamp(0, 4))
            } else if x as f32 <= depth {
                // The crevice between stones: dark, lighter where it is shallow near a stone's lit
                // side, so it is a gap and not a hole.
                tone(if (x + y) % 2 == 0 { 0 } else { 1 })
            } else {
                continue;
            };
            out[(y * CELL + x) as usize] = pixel;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Writes the textures where `RAREICON_ART_OUT` says, for the cliff lab to draw edges from:
    /// `cargo test -p rareicon stonework -- --ignored`.
    #[test]
    #[ignore = "writes files; run by hand for the cliff lab"]
    fn dump() {
        let Ok(dir) = std::env::var("RAREICON_ART_OUT") else {
            return;
        };
        let save = |name: &str, pixels: Vec<[u8; 4]>, width: u32| {
            let height = pixels.len() as u32 / width;
            let bytes: Vec<u8> = pixels.into_iter().flatten().collect();
            image::RgbaImage::from_raw(width, height, bytes)
                .expect("the pixels fill the image")
                .save(format!("{dir}/{name}.png"))
                .expect("the lab's directory is writable");
        };
        save("cobbles_a", cobbles(0x1D), CELL);
        save("cobbles_b", cobbles(0x5B), CELL);
    }

    #[test]
    fn cobbles_repeat_down_the_band() {
        let cell = cobbles(0x1D);
        let row = |y: u32| &cell[(y * CELL) as usize..((y + 1) * CELL) as usize];
        // The foot and the head of the cell meet as the head meets the row under it.
        let differ = |a: &[[u8; 4]], b: &[[u8; 4]]| a.iter().zip(b).filter(|(p, q)| p != q).count();
        assert!(differ(row(CELL - 1), row(0)) <= differ(row(0), row(1)) + CELL as usize / 4);
    }
}
