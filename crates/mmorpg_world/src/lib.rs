//! Deterministic terrain for the KBVE mmorpg.
//!
//! Every elevation in the game comes from [`height_at`], and it is a pure
//! function of a position and a fixed seed. That is what lets the dedicated
//! server build the ground its physics runs on without shipping a renderer,
//! and what keeps that ground identical to the one the player sees.
//!
//! A second copy of this maths would be a desync waiting to happen, so there
//! is one copy and both halves depend on it. [`movement`] is here for the same
//! reason and about the other half of a step: the ground rule that turns a
//! wish into a velocity, which the client runs from a keyboard and the server
//! runs from a packet.

use glam::{IVec2, Vec2, Vec3};

pub mod movement;
pub mod river;

use river::river_at;

pub const WORLD_SEED: u32 = 0x4b_42_56_45;

/// `MMORPG_FLAT` flattens the whole world to one height, a test floor for gait measurement.
static FLAT: std::sync::OnceLock<bool> = std::sync::OnceLock::new();

/// Distance in meters between the samples used to differentiate [`height_at`].
const NORMAL_EPSILON: f32 = 0.5;

/// Ground height at a world-space XZ position; the single source of truth for terrain elevation.
///
/// The river carve lives here rather than in the mesh builder: a bed only the renderer knows about
/// is ground the rest of the game still treats as solid.
pub fn height_at(x: f32, z: f32) -> f32 {
    if *FLAT.get_or_init(|| std::env::var("MMORPG_FLAT").is_ok()) {
        return 18.0;
    }
    let natural = natural_height(x, z);
    let Some(sample) = river_at(x, z) else {
        return natural;
    };
    let carved = sample.bed().min(natural);
    natural + (carved - natural) * sample.carve_weight()
}

/// Terrain elevation before any water is carved into it.
pub fn natural_height(x: f32, z: f32) -> f32 {
    let mut height = 0.0;
    let mut amplitude = 18.0;
    let mut frequency = 1.0 / 140.0;
    for octave in 0..5 {
        height +=
            value_noise(x * frequency, z * frequency, WORLD_SEED ^ (octave * 0x9e37)) * amplitude;
        amplitude *= 0.48;
        frequency *= 2.07;
    }
    height + ridge_at(x, z) - 12.0
}

/// The large-scale trend of [`natural_height`], used to route water.
///
/// Flow only needs to know which way the land falls, and dropping the fine octaves keeps the
/// routing search affordable.
pub fn macro_height(x: f32, z: f32) -> f32 {
    let mut height = 0.0;
    let mut amplitude = 18.0;
    let mut frequency = 1.0 / 140.0;
    for octave in 0..2 {
        height +=
            value_noise(x * frequency, z * frequency, WORLD_SEED ^ (octave * 0x9e37)) * amplitude;
        amplitude *= 0.48;
        frequency *= 2.07;
    }
    height + ridge_at(x, z) - 12.0
}

fn ridge_at(x: f32, z: f32) -> f32 {
    let ridge = 1.0 - (value_noise(x / 320.0, z / 320.0, WORLD_SEED ^ 0x51ed) * 2.0 - 1.0).abs();
    ridge * ridge * 26.0
}

/// Ground normal differentiated from [`height_at`], so it is continuous across chunk and LOD seams.
pub fn normal_at(x: f32, z: f32) -> Vec3 {
    let slope_x = height_at(x + NORMAL_EPSILON, z) - height_at(x - NORMAL_EPSILON, z);
    let slope_z = height_at(x, z + NORMAL_EPSILON) - height_at(x, z - NORMAL_EPSILON);
    Vec3::new(-slope_x, 2.0 * NORMAL_EPSILON, -slope_z).normalize()
}

fn value_noise(x: f32, z: f32, seed: u32) -> f32 {
    let xi = x.floor();
    let zi = z.floor();
    let xf = x - xi;
    let zf = z - zi;
    let u = xf * xf * (3.0 - 2.0 * xf);
    let v = zf * zf * (3.0 - 2.0 * zf);
    let c00 = hash(xi as i32, zi as i32, seed);
    let c10 = hash(xi as i32 + 1, zi as i32, seed);
    let c01 = hash(xi as i32, zi as i32 + 1, seed);
    let c11 = hash(xi as i32 + 1, zi as i32 + 1, seed);
    let a = c00 + (c10 - c00) * u;
    let b = c01 + (c11 - c01) * u;
    a + (b - a) * v
}

/// Deterministic unit-range hash of an integer lattice point.
pub fn hash(x: i32, z: i32, seed: u32) -> f32 {
    let mut h = (x as u32).wrapping_mul(0x27d4_eb2d) ^ (z as u32).wrapping_mul(0x1656_67b1) ^ seed;
    h ^= h >> 15;
    h = h.wrapping_mul(0x85eb_ca6b);
    h ^= h >> 13;
    h = h.wrapping_mul(0xc2b2_ae35);
    h ^= h >> 16;
    (h as f32) / (u32::MAX as f32)
}

/// Full size of a landmark pillar, in meters.
///
/// Quoted once because three things have to agree about it: the mesh the client
/// draws, the collider both halves stand on, and the footprint the nav grid
/// blocks out.
pub const PILLAR: Vec3 = Vec3::new(4.0, 18.0, 4.0);

/// How many pillars there are and how far out they stand.
const PILLAR_COUNT: u32 = 12;
const PILLAR_RING: f32 = 42.0;

/// Where every landmark pillar stands, centre-of-cuboid, ground included.
///
/// Here rather than in the client for the same reason [`chunk_heights`] is: the
/// server only knew about the ground, so a player who walked into a pillar
/// stopped on their own screen and kept walking on everyone else's. Scenery a
/// player can be stopped by is world, not decoration.
pub fn landmarks() -> impl Iterator<Item = Vec3> {
    (0..PILLAR_COUNT).map(|index| {
        let angle = index as f32 / PILLAR_COUNT as f32 * core::f32::consts::TAU;
        let x = angle.cos() * PILLAR_RING;
        let z = angle.sin() * PILLAR_RING;
        Vec3::new(x, height_at(x, z) + PILLAR.y * 0.5, z)
    })
}

/// Side length of one chunk in meters.
pub const CHUNK_SIZE: f32 = 64.0;

/// Quads per chunk side at LOD 0, and so the resolution of a chunk's collider.
pub const CHUNK_QUADS: u32 = 32;

/// World-space center of a chunk.
pub fn chunk_center(coord: IVec2) -> Vec2 {
    coord.as_vec2() * CHUNK_SIZE
}

/// Chunk containing a world-space position.
pub fn chunk_at(position: Vec3) -> IVec2 {
    (Vec2::new(position.x, position.z) / CHUNK_SIZE)
        .round()
        .as_ivec2()
}

/// The height lattice of one chunk, row-major over `CHUNK_QUADS + 1` samples a side.
///
/// Both halves of the game build their collider from this rather than from
/// their own sampling loop: a heightfield the server disagrees with is a
/// player standing on nothing, and the disagreement would be a stride length.
pub fn chunk_heights(coord: IVec2) -> Vec<Vec<f32>> {
    let quads = CHUNK_QUADS;
    let step = CHUNK_SIZE / quads as f32;
    let half = CHUNK_SIZE * 0.5;
    let center = chunk_center(coord);

    (0..=quads)
        .map(|row| {
            (0..=quads)
                .map(|col| {
                    let world_x = center.x + (-half + row as f32 * step);
                    let world_z = center.y + (-half + col as f32 * step);
                    height_at(world_x, world_z)
                })
                .collect()
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn height_is_a_pure_function_of_position() {
        for (x, z) in [(0.0, 0.0), (37.5, -211.25), (-1024.0, 768.0)] {
            assert_eq!(height_at(x, z), height_at(x, z));
        }
    }

    #[test]
    fn chunk_heights_match_height_at_on_the_lattice() {
        // The whole point of the shared crate: a collider built from this grid
        // has to agree with the height every other system samples, or a player
        // stands on ground the server does not believe in.
        let coord = IVec2::new(3, -2);
        let grid = chunk_heights(coord);
        let step = CHUNK_SIZE / CHUNK_QUADS as f32;
        let half = CHUNK_SIZE * 0.5;
        let center = chunk_center(coord);

        assert_eq!(grid.len(), CHUNK_QUADS as usize + 1);
        for (row, heights) in grid.iter().enumerate() {
            assert_eq!(heights.len(), CHUNK_QUADS as usize + 1);
            for (col, height) in heights.iter().enumerate() {
                let x = center.x + (-half + row as f32 * step);
                let z = center.y + (-half + col as f32 * step);
                assert_eq!(*height, height_at(x, z));
            }
        }
    }

    #[test]
    fn neighboring_chunks_agree_on_every_shared_height() {
        let last = CHUNK_QUADS as usize;
        for coord in [IVec2::new(-1, -1), IVec2::new(3, 2)] {
            let grid = chunk_heights(coord);
            let east = chunk_heights(coord + IVec2::X);
            let north = chunk_heights(coord + IVec2::Y);
            for i in 0..=last {
                assert_eq!(
                    grid[last][i].to_bits(),
                    east[0][i].to_bits(),
                    "x edge {coord:?} at {i}"
                );
                assert_eq!(
                    grid[i][last].to_bits(),
                    north[i][0].to_bits(),
                    "z edge {coord:?} at {i}"
                );
            }
        }
    }

    #[test]
    fn chunks_tile_without_overlap_or_gap() {
        for coord in [IVec2::ZERO, IVec2::new(-4, 7)] {
            let center = chunk_center(coord);
            assert_eq!(chunk_at(Vec3::new(center.x, 0.0, center.y)), coord);
            let edge = CHUNK_SIZE * 0.5 - 0.01;
            assert_eq!(chunk_at(Vec3::new(center.x + edge, 0.0, center.y)), coord);
            assert_eq!(chunk_at(Vec3::new(center.x - edge, 0.0, center.y)), coord);
        }
    }

    #[test]
    fn the_seed_is_not_accidentally_changed() {
        // A changed seed is a different world. Every saved position, every
        // screenshot and every bug report about terrain is against this number.
        assert_eq!(WORLD_SEED, 0x4b_42_56_45);
    }
}
