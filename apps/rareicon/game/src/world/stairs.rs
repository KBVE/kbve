//! Flights of stairs, cut through a wall or laid over a plateau's edge: the only ways between
//! levels, so they are drawn to be seen. Painted into each chunk's baked edges by
//! [`crate::world::cliffs`], over the edge they cut through.

use bevy::prelude::*;
use rareicon_world::{Descent, STAIR_WIDE, Stair};

use crate::world::terrain::{
    CLIFF_DARK, CLIFF_HIGHLIGHT, CLIFF_LIGHT, CLIFF_MID, CLIFF_SHADOW, hash, unit,
};

/// Dark to light.
const TONES: [[u8; 3]; 5] = [
    CLIFF_SHADOW,
    CLIFF_DARK,
    CLIFF_MID,
    CLIFF_LIGHT,
    CLIFF_HIGHLIGHT,
];

/// Towards the sun, x east and y north: the north-west the rest of the world is lit from.
const SUN: Vec2 = Vec2::new(-0.6, 0.8);

fn roll(at: IVec2, seed: u32) -> f32 {
    unit(hash(at ^ IVec2::splat(seed as i32)))
}

/// Steps in a flight, which is two tiles long, and the share of a tile each riser is.
pub(crate) const STEPS: f32 = 6.0;
const RISER: f32 = 1.5 / 16.0;

/// The low wall at each side of a flight, and the blocks it is laid in, as shares of a tile.
const CHEEK: f32 = 4.0 / 16.0;
const CHEEK_BLOCK: f32 = 5.0 / 16.0;

/// A slab of a step across, before each step sets its joints off from the last.
const SLAB: f32 = 9.0 / 16.0;

/// A joint between stones, in pixels whatever the size: a line, not a gap.
const JOINT: f32 = 1.5;

/// One tile of a flight, `size` pixels square, rows from the top.
pub fn paint(stair: Stair, size: i32) -> Vec<[u8; 4]> {
    let tile = size as f32;
    let (cheek, block, slab, riser) = (CHEEK * tile, CHEEK_BLOCK * tile, SLAB * tile, RISER * tile);
    let down = stair.descent.down().as_vec2();
    let along_x = down.x == 0.0;
    let tread = 2.0 * tile / STEPS;
    let mut out = vec![[0u8; 4]; (size * size) as usize];
    for row in 0..size {
        for column in 0..size {
            let p = Vec2::new(column as f32 + 0.5, tile - row as f32 - 0.5);
            // How far down the flight from its top, and across it from its west or south side.
            let local_down = if down.x + down.y > 0.0 {
                p.dot(down)
            } else {
                tile + p.dot(down)
            };
            let into = stair.down as f32 * tile + local_down;
            let across = stair.across as f32 * tile + if along_x { p.x } else { p.y };
            let wide = STAIR_WIDE as f32 * tile;
            let from_side = across.min(wide - across);
            let tone = if from_side < cheek {
                // The low walls either side, their tops lit on the sun's side.
                let sunward = (across < cheek) == (if along_x { SUN.x < 0.0 } else { SUN.y > 0.0 });
                let joint = into.rem_euclid(block) < JOINT;
                if from_side < JOINT || joint {
                    0
                } else if from_side >= cheek - JOINT {
                    1
                } else if sunward {
                    4
                } else {
                    3
                }
            } else {
                let step = (into / tread).floor();
                let within = into - step * tread;
                let shift = roll(IVec2::new(step as i32, stair.across as i32), 0x3D) * slab;
                let joint = (across + shift).rem_euclid(slab) < JOINT;
                let grain = roll(IVec2::new(column / 3, row / 3), 0x51A7 ^ step as u32);
                // Further down is further under the plateau's edge and out of its light.
                let deeper = usize::from(step >= STEPS - 2.0);
                // Going down away from the eye, the risers face away and only each tread's far
                // edge shows, as a line; and the last step down meets the ground with none.
                let away = stair.descent == Descent::North;
                let riser = if away { JOINT } else { riser };
                let last = into >= 2.0 * tile - riser;
                let base: usize = if within >= tread - riser && !(away && last) {
                    // A riser faces whoever comes up; it is in the sun only when they come north.
                    if stair.descent == Descent::South || away {
                        2
                    } else {
                        1
                    }
                } else if joint {
                    1
                } else if within < JOINT {
                    4
                } else if grain < 0.12 {
                    2
                } else {
                    3
                };
                base.saturating_sub(deeper).max(1)
            };
            let [r, g, b] = TONES[tone];
            out[(row * size + column) as usize] = [r, g, b, 255];
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_flight_is_solid_stone() {
        for descent in [Descent::South, Descent::North, Descent::East, Descent::West] {
            for down in 0..2 {
                for across in 0..STAIR_WIDE as u8 {
                    let tile = paint(
                        Stair {
                            descent,
                            across,
                            down,
                        },
                        48,
                    );
                    assert!(tile.iter().all(|p| p[3] == 255), "{descent:?} has a hole");
                }
            }
        }
    }
}
