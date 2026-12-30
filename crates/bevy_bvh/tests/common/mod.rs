//! What the tests and the bench share: numbers from a seed, a bumpy ground,
//! and the hit worked out the long way.
#![allow(dead_code)]

use bevy::math::DVec3;
use bevy::prelude::*;

/// xorshift: the same numbers on every run and machine. Not seeded with 0.
pub struct Dice(pub u64);

impl Dice {
    /// From -1 to 1.
    pub fn roll(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 40) as f32 / (1u32 << 23) as f32 - 1.0
    }

    pub fn within(&mut self, half: f32) -> Vec3 {
        Vec3::new(self.roll(), self.roll(), self.roll()) * half
    }

    pub fn way(&mut self) -> Dir3 {
        loop {
            if let Ok(way) = Dir3::new(self.within(1.0)) {
                return way;
            }
        }
    }

    pub fn turn(&mut self) -> Quat {
        Quat::from_axis_angle(*self.way(), self.roll() * std::f32::consts::PI)
    }
}

/// `side` by `side` squares of bumpy ground about the origin, `wide` across.
pub fn ground(side: usize, wide: f32) -> Vec<[Vec3; 3]> {
    let corner = |x: usize, z: usize| {
        let at = Vec2::new(x as f32, z as f32) / side as f32 - 0.5;
        let up = (at.x * 37.0).sin() * (at.y * 29.0).cos() * wide * 0.02;
        Vec3::new(at.x * wide, up, at.y * wide)
    };
    (0..side * side)
        .flat_map(|n| {
            let (x, z) = (n % side, n / side);
            let (a, b) = (corner(x, z), corner(x + 1, z));
            let (c, d) = (corner(x, z + 1), corner(x + 1, z + 1));
            [[a, b, c], [b, d, c]]
        })
        .collect()
}

/// The nearest of every triangle, tried one by one in f64 by Cramer's rule:
/// none of the crate's own arithmetic.
pub fn every(triangles: &[[Vec3; 3]], ray: Ray3d, reach: f32) -> Option<(u32, f32)> {
    let from = ray.origin.as_dvec3();
    let way = ray.direction.as_dvec3();
    let mut nearest: Option<(u32, f64)> = None;
    for (n, corners) in triangles.iter().enumerate() {
        let [a, b, c] = corners.map(|corner| corner.as_dvec3());
        let (ab, ac, off) = (b - a, c - a, from - a);
        let volume = DVec3::dot(way.cross(ac), ab);
        if volume == 0.0 {
            continue;
        }
        let u = way.cross(ac).dot(off) / volume;
        let v = off.cross(ab).dot(way) / volume;
        let t = off.cross(ab).dot(ac) / volume;
        let closer = nearest.is_none_or(|(_, was)| t < was);
        if u >= 0.0 && v >= 0.0 && u + v <= 1.0 && t >= 0.0 && t <= reach as f64 && closer {
            nearest = Some((n as u32, t));
        }
    }
    nearest.map(|(n, t)| (n, t as f32))
}
