//! What the light bakes share: a volume's sides, its cells worked over a few
//! threads, and the rays a bounce is gathered along.

use bevy::math::{UVec3, Vec3};

const THREADS: usize = 4;

/// The six sides in the order a volume keeps them.
pub const SIDES: [Vec3; 6] = [
    Vec3::NEG_X,
    Vec3::X,
    Vec3::NEG_Y,
    Vec3::Y,
    Vec3::NEG_Z,
    Vec3::Z,
];

pub fn index(size: UVec3, at: UVec3) -> usize {
    ((at.z * size.y + at.y) * size.x + at.x) as usize
}

/// Each cell's six sides, worked out over a few threads.
pub fn cells(size: UVec3, each: impl Fn(UVec3) -> [Vec3; 6] + Sync) -> Vec<[Vec3; 6]> {
    let mut all = vec![[Vec3::ZERO; 6]; (size.x * size.y * size.z) as usize];
    let slab = (size.x * size.y) as usize;
    let per = (size.z as usize).div_ceil(THREADS);
    std::thread::scope(|scope| {
        for (chunk, part) in all.chunks_mut(slab * per).enumerate() {
            let each = &each;
            scope.spawn(move || {
                for (k, sides) in part.iter_mut().enumerate() {
                    let flat = chunk * slab * per + k;
                    let at = UVec3::new(
                        (flat % size.x as usize) as u32,
                        ((flat / size.x as usize) % size.y as usize) as u32,
                        (flat / slab) as u32,
                    );
                    *sides = each(at);
                }
            });
        }
    });
    all
}

/// The `k`th of `rays` ways round `axis`, leaning out from it.
pub fn spread(axis: Vec3, k: usize, rays: usize) -> Vec3 {
    let other = if axis.y.abs() > 0.5 { Vec3::X } else { Vec3::Y };
    let (u, v) = (
        axis.cross(other).normalize(),
        axis.cross(other).normalize().cross(axis),
    );
    let turn = k as f32 / rays as f32 * std::f32::consts::TAU;
    (axis + (u * turn.cos() + v * turn.sin()) * 0.8).normalize()
}
