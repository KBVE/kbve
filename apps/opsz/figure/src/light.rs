use std::sync::LazyLock;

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

static SEEN: LazyLock<Vec3> = LazyLock::new(|| in_view(&Camera::new(0.0), SUN));

pub(crate) fn sun() -> Vec3 {
    *SEEN
}

struct Shade {
    ends: [Vec3; 2],
    way: Vec3,
    long: f32,
    round: f32,
    soft: f32,
}

impl Shade {
    fn new([a, b]: [Vec3; 2], round: f32, soft: f32) -> Self {
        let sun = sun();
        let flat = b - a - sun * (b - a).dot(sun);
        Self {
            ends: [a, b],
            way: flat,
            long: flat.length_squared().max(1e-6),
            round,
            soft,
        }
    }

    fn at(&self, at: Vec3) -> f32 {
        let sun = sun();
        let (a, b) = (self.ends[0] - at, self.ends[1] - at);
        let from = a - sun * a.dot(sun);
        let t = (-from.dot(self.way) / self.long).clamp(0.0, 1.0);
        let within = (self.round + self.soft / 2.0 - (from + self.way * t).length()) / self.soft;
        let before = (a.lerp(b, t).dot(sun) - self.round) / CLEAR;
        within.clamp(0.0, 1.0) * before.clamp(0.0, 1.0)
    }
}

pub(crate) struct Lamp {
    light: Light,
    way: Vec2,
    long: f32,
    out: Vec2,
    across: f32,
    ahead: f32,
    dims: f32,
    casts: [Option<Shade>; 4],
}

impl Lamp {
    pub(crate) fn new(light: Light) -> Self {
        let sun = sun();
        let [a, b] = light.ends;
        let way = (b - a).truncate();
        let out = way.perp().normalize_or(Vec2::X);
        let along = (b - a).normalize_or(Vec3::Y);
        let toward = (Vec3::Z - along * along.z).normalize_or(Vec3::Z);
        let soft = usize::from(!light.flat);
        Self {
            light,
            way,
            long: way.length_squared().max(1e-6),
            out,
            across: out.dot(sun.truncate()),
            ahead: toward.dot(sun).max(AHEAD),
            dims: DIMS[soft],
            casts: light
                .casts
                .map(|cast| cast.map(|(ends, round)| Shade::new(ends, round, SOFT[soft]))),
        }
    }

    fn lit(&self, by: f32) -> f32 {
        self.across * by + self.ahead * (1.0 - by * by).sqrt()
    }

    fn dark(&self, at: Vec2, t: f32, by: f32) -> bool {
        let flat = self.light.flat;
        let lit = self.lit(if flat { by * by * by } else { by });
        if lit < TURNED {
            return true;
        }
        let axis = self.light.ends[0].lerp(self.light.ends[1], t);
        let here = match flat {
            false => axis,
            true => at.extend(axis.z + (1.0 - by * by).sqrt() * self.light.deep),
        };
        let mut casts = self.casts.iter().flatten();
        casts.any(|cast| lit - cast.at(here) * self.dims < TURNED)
    }

    pub(crate) fn falls(&self, color: u8, on: Vec2) -> u8 {
        let (part, own) = (color / COLORS as u8, color % COLORS as u8);
        let coat = part == Part::Coat as u8;
        let bright = match own {
            4..=6 if coat => 6,
            7 | 8 => 8,
            _ => return color,
        };
        let at = Vec2::new(on.x - FOOT.x, FOOT.y - on.y) / SCALE;
        let [a, b] = self.light.ends.map(Vec3::truncate);
        let t = ((at - a).dot(self.way) / self.long).clamp(0.0, 1.0);
        let by = ((at - a.lerp(b, t)).dot(self.out) / self.light.half).clamp(-1.0, 1.0);
        let now = if self.dark(at, t, by) {
            bright - if coat && bright == 6 { 2 } else { 1 }
        } else if self.lit(by) > SQUARE || self.light.even && own != 5 {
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
            let light = Lamp::new(Light {
                ends: [Vec3::ZERO, Vec3::Y * 0.5],
                half: 0.15,
                deep: 0.1,
                casts: [None; 4],
                even,
                flat: true,
            });
            let at = |x: f32| FOOT + Vec2::new(x, -0.25) * SCALE;
            for painted in [4, 6] {
                assert_eq!(light.falls(coat + painted, at(-0.14)), coat + 6);
                assert_eq!(light.falls(coat + painted, at(0.145)), coat + 4);
            }
            assert_eq!(light.falls(coat + 11, at(0.145)), coat + 11);
        }
    }

    #[test]
    fn what_is_between_a_place_and_the_sun_shades_it() {
        let (at, sun) = (Vec3::ZERO, sun());
        let across = sun.any_orthonormal_vector() * 0.3;
        let bar = |from: f32| [sun * from - across, sun * from + across];
        let falls = |ends| Shade::new(ends, ARM, SOFT[0]).at(at);
        assert!(falls(bar(0.3)) > 0.9);
        assert_eq!(falls(bar(-0.3)), 0.0);
        assert_eq!(falls(bar(0.3).map(|p| p + sun.cross(across))), 0.0);
    }
}
