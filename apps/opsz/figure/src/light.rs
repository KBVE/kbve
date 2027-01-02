use glam::{Vec2, Vec3};

use crate::draw::{COLORS, Camera, FOOT, Part, SCALE};

pub(crate) const SUN: Vec3 = Vec3::new(-0.3164, 0.7513, 0.5792);
const TURNED: f32 = 0.02;
const SQUARE: f32 = 0.72;
const CLEAR: f32 = 0.1;
const AHEAD: f32 = 0.35;
const DIMS: [f32; 2] = [1.1, 0.4];
const SOFT: [f32; 2] = [0.03, 0.14];
const ARM: f32 = 0.04;

#[derive(Clone, Copy, Debug)]
pub struct Light {
    pub ends: [Vec3; 2],
    pub half: f32,
    pub deep: f32,
    pub casts: [Option<([Vec3; 2], f32)>; 4],
    pub even: bool,
    pub flat: bool,
}

pub(crate) fn in_view(camera: &Camera, at: Vec3) -> Vec3 {
    Vec3::new(at.dot(camera.right), at.dot(camera.up), camera.depth(at))
}

pub(crate) fn sun() -> Vec3 {
    in_view(&Camera::new(0.0), SUN)
}

fn shade([a, b]: [Vec3; 2], round: f32, soft: f32, at: Vec3, sun: Vec3) -> f32 {
    let (a, b) = (a - at, b - at);
    let flat = |v: Vec3| v - sun * v.dot(sun);
    let (from, way) = (flat(a), flat(b) - flat(a));
    let t = (-from.dot(way) / way.length_squared().max(1e-6)).clamp(0.0, 1.0);
    let within = (round + soft / 2.0 - (from + way * t).length()) / soft;
    let before = (a.lerp(b, t).dot(sun) - round) / CLEAR;
    within.clamp(0.0, 1.0) * before.clamp(0.0, 1.0)
}

impl Light {
    fn on(&self, on: Vec2, sun: Vec3) -> [f32; 2] {
        let at = Vec2::new(on.x - FOOT.x, FOOT.y - on.y) / SCALE;
        let [a, b] = self.ends;
        let way = (b - a).truncate();
        let t = ((at - a.truncate()).dot(way) / way.length_squared().max(1e-6)).clamp(0.0, 1.0);
        let axis = a.lerp(b, t);
        let out = way.perp().normalize_or(Vec2::X);
        let by = ((at - axis.truncate()).dot(out) / self.half).clamp(-1.0, 1.0);
        let along = (b - a).normalize_or(Vec3::Y);
        let toward = (Vec3::Z - along * along.z).normalize_or(Vec3::Z);
        let ahead = toward.dot(sun).max(AHEAD);
        let lit = |by: f32| (out * by).extend(0.0).dot(sun) + ahead * (1.0 - by * by).sqrt();
        let here = match self.flat {
            false => axis,
            true => at.extend(axis.z + (1.0 - by * by).sqrt() * self.deep),
        };
        let casts = self.casts.iter().flatten();
        let shade = casts.fold(0.0f32, |most, (ends, round)| {
            most.max(shade(
                *ends,
                *round,
                SOFT[usize::from(!self.flat)],
                here,
                sun,
            ))
        });
        let edge = if self.flat { by * by * by } else { by };
        [lit(edge) - shade * DIMS[usize::from(!self.flat)], lit(by)]
    }

    pub(crate) fn falls(&self, color: u8, on: Vec2, sun: Vec3) -> u8 {
        let (part, own) = (color / COLORS as u8, color % COLORS as u8);
        let coat = part == Part::Coat as u8;
        let bright = match own {
            4..=6 if coat => 6,
            7 | 8 => 8,
            _ => return color,
        };
        let [light, square] = self.on(on, sun);
        let now = if light < TURNED {
            bright - if coat && bright == 6 { 2 } else { 1 }
        } else if square > SQUARE || self.even && own != 5 {
            bright
        } else {
            own
        };
        part * COLORS as u8 + now
    }
}

pub(crate) fn arm([a, b]: [Vec3; 2]) -> Option<([Vec3; 2], f32)> {
    Some(([a, b], ARM))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_side_to_the_sun_is_bright_and_the_other_dark_however_it_was_painted() {
        assert!(sun().x < -0.4);
        let coat = Part::Coat as u8 * COLORS as u8;
        for even in [false, true] {
            let light = Light {
                ends: [Vec3::ZERO, Vec3::Y * 0.5],
                half: 0.15,
                deep: 0.1,
                casts: [None; 4],
                even,
                flat: true,
            };
            let at = |x: f32| FOOT + Vec2::new(x, -0.25) * SCALE;
            for painted in [4, 6] {
                assert_eq!(light.falls(coat + painted, at(-0.14), sun()), coat + 6);
                assert_eq!(light.falls(coat + painted, at(0.145), sun()), coat + 4);
            }
            assert_eq!(light.falls(coat + 11, at(0.145), sun()), coat + 11);
        }
    }

    #[test]
    fn what_is_between_a_place_and_the_sun_shades_it() {
        let (at, sun) = (Vec3::ZERO, sun());
        let across = sun.any_orthonormal_vector() * 0.3;
        let bar = |from: f32| [sun * from - across, sun * from + across];
        let falls = |ends| shade(ends, ARM, SOFT[0], at, sun);
        assert!(falls(bar(0.3)) > 0.9);
        assert_eq!(falls(bar(-0.3)), 0.0);
        assert_eq!(falls(bar(0.3).map(|p| p + sun.cross(across))), 0.0);
    }
}
