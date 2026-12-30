//! The noise the ground is made of: a hash of a lattice point, interpolated,
//! warped and summed. Nothing here holds state.
//!
//! Adds, multiplies, comparisons and integer mixing only. No `sin`, `powf`,
//! `sqrt` or `mul_add`: libm may differ in the last bit between machines, and
//! one bit puts water on the server where the client drew grass. [`tests`]
//! pins the output.

use bevy_math::{IVec2, Vec2};

/// How many octaves of value noise a field is summed from.
const OCTAVES: u32 = 3;
/// How much each successive octave's amplitude falls.
const GAIN: f32 = 0.5;
/// How much each successive octave's frequency rises.
const LACUNARITY: f32 = 2.0;

/// How far, in cells, a field drags its own input before sampling. Warping is
/// what turns round blobs into the wandering, interlocking shapes ground has.
const WARP_STRENGTH: f32 = 0.4;

/// Offsets keeping the octaves, the warps and the two fields off each other's
/// lattice. Sharing corners puts visible grid structure into the sum.
const OCTAVE_OFFSET: Vec2 = Vec2::new(31.7, 17.3);
const WARP_OFFSET_X: Vec2 = Vec2::new(5.2, 1.3);
const WARP_OFFSET_Y: Vec2 = Vec2::new(-9.8, 7.1);

/// A cheap, stable hash of a lattice coordinate, integers only. The root of
/// every random-looking decision, so moving it moves the whole world.
pub fn hash(cell: IVec2) -> u32 {
    let mut h =
        (cell.x as u32).wrapping_mul(0x9E37_79B9) ^ (cell.y as u32).wrapping_mul(0x85EB_CA6B);
    h ^= h >> 15;
    h = h.wrapping_mul(0x2545_F491);
    h ^= h >> 13;
    h
}

/// A hash spread over `0.0..1.0`.
pub fn unit(h: u32) -> f32 {
    // Top 24 bits: the low bits of the mix are the weakest, and 24 bits is more
    // resolution than an f32 mantissa keeps anyway.
    (h >> 8) as f32 / (1u32 << 24) as f32
}

/// Straight-line blend from `a` to `b`.
pub fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

/// Nought below `a`, one above `b`, and an ease between the two.
pub fn smoothstep(a: f32, b: f32, t: f32) -> f32 {
    let t = ((t - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// The value at one lattice corner.
fn corner(cell: IVec2) -> f32 {
    unit(hash(cell))
}

/// Value noise: a random value per lattice corner, smoothly interpolated. One
/// octave; [`field`] is the usual way in.
pub fn value_noise(p: Vec2) -> f32 {
    let cell = p.floor();
    let frac = p - cell;
    // Smoothstep the interpolant, so the field has no derivative kink at a cell
    // boundary -- with a linear blend the lattice is plainly visible.
    let w = frac * frac * (Vec2::splat(3.0) - 2.0 * frac);

    let c = cell.as_ivec2();
    let bottom = lerp(corner(c), corner(c + IVec2::X), w.x);
    let top = lerp(corner(c + IVec2::Y), corner(c + IVec2::ONE), w.x);
    lerp(bottom, top, w.y)
}

/// How far to displace a sample, from two more noise fields. Centred on zero,
/// so the world is not dragged one way.
pub fn warp(p: Vec2) -> Vec2 {
    Vec2::new(
        value_noise(p + WARP_OFFSET_X) - 0.5,
        value_noise(p + WARP_OFFSET_Y) - 0.5,
    ) * WARP_STRENGTH
}

/// Octaves of value noise at falling amplitude and rising frequency,
/// normalised back to `0.0..=1.0`.
fn fbm(p: Vec2) -> f32 {
    let mut sum = 0.0;
    let mut amplitude = 1.0;
    let mut total = 0.0;
    let mut frequency = 1.0;

    for octave in 0..OCTAVES {
        sum += value_noise(p * frequency + OCTAVE_OFFSET * octave as f32) * amplitude;
        total += amplitude;
        amplitude *= GAIN;
        frequency *= LACUNARITY;
    }

    // Dividing by the amplitudes actually used keeps the range right whatever
    // OCTAVES and GAIN are set to.
    sum / total
}

/// A warped, multi-octave noise field in `0.0..=1.0`: what the rest of the
/// world samples.
pub fn field(p: Vec2) -> f32 {
    let warped = p + warp(p);
    fbm(warped).clamp(0.0, 1.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The numbers are only what this code computes today. If this fails and
    /// the change was deliberate, the whole world moved -- every tree, pond
    /// and save: update them knowingly.
    #[test]
    fn the_field_is_the_same_field_it_was() {
        let samples = [
            (Vec2::new(0.0, 0.0), 0.303_191_63_f32),
            (Vec2::new(1.5, -2.5), 0.529_082_4),
            (Vec2::new(-37.25, 91.75), 0.415_887_77),
            (Vec2::new(1024.0, -1024.0), 0.368_014_9),
        ];

        for (p, expected) in samples {
            let got = field(p);
            assert!(
                (got - expected).abs() < 1e-6,
                "field({p}) was {got}, expected {expected} -- the world has moved"
            );
        }
    }

    /// Same reasoning as the field, one layer down. Integer arithmetic, so this
    /// one is exact rather than within a tolerance.
    #[test]
    fn the_hash_is_the_same_hash_it_was() {
        assert_eq!(hash(IVec2::new(0, 0)), 0);
        assert_eq!(hash(IVec2::new(1, 0)), 1_027_641_548);
        assert_eq!(hash(IVec2::new(-7, 13)), 1_861_871_391);
    }

    /// A field that left `0.0..=1.0` would put every threshold in the world at
    /// a different place than its author read it at.
    #[test]
    fn the_field_stays_in_its_range() {
        for x in -40..40 {
            for y in -40..40 {
                let v = field(Vec2::new(x as f32 * 3.7, y as f32 * 2.3));
                assert!((0.0..=1.0).contains(&v), "field left its range: {v}");
            }
        }
    }

    /// Warping is what stops the field reading as a grid. Without it the
    /// lattice is visible in the ground, which is the bug this guards.
    #[test]
    fn the_field_is_not_flat_across_a_lattice_cell() {
        let a = field(Vec2::new(10.0, 10.0));
        let b = field(Vec2::new(10.5, 10.5));

        assert_ne!(a, b);
    }
}
