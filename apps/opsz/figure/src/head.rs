use glam::{Vec2, Vec3};

use crate::draw::{SCALE, STEP};

const DARK: u8 = 1;
const HAIR_LOW: u8 = 2;
const HAIR: u8 = 3;
const LIP: u8 = 5;
const SHADE: u8 = 7;
const SKIN: u8 = 8;
const WHITE: u8 = 9;
pub const HAIR_LIT: u8 = 12;

/// The middle of the ball in a head's box, and how far across it is to where a face lies.
pub const MIDDLE: Vec2 = Vec2::new(44.0, 46.0);
const ROUND: f32 = 40.0;
/// Detail is kept to this grid, which is the painter's, so that a face does not shimmer as it moves.
const GRID: f32 = 4.0;

pub const HEART: Vec3 = Vec3::new(0.0, 0.05, 0.01);
pub const EYE: Vec3 = Vec3::new(0.027, 0.047, 0.085);
const NOSE: Vec3 = Vec3::new(0.0, 0.016, 0.105);
const MOUTH: Vec3 = Vec3::new(0.0, -0.02, 0.1);
const CHIN: Vec3 = Vec3::new(0.0, -0.066, 0.095);

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Head {
    /// Which way it faces: 0 is to the camera, and below 0 is to the left of the picture.
    pub facing: f32,
    pub pitch: f32,
    /// Where the eyes look, against the head, from -1 to 1.
    pub glance: f32,
    pub shut: bool,
    /// For eyes that glow.
    pub lit: bool,
    /// How far what hangs loose has swung to the right at its end.
    pub sway: f32,
    pub short: bool,
    /// Of the dead, whose mouths hang open.
    pub dead: bool,
}

fn smooth(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn mix(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * smooth(t)
}

impl Head {
    /// The colour at a point, or 0 for none.
    pub fn at(&self, at: Vec2) -> u8 {
        let at = (at / GRID).floor() * GRID + GRID / 2.0;
        self.lock(at)
            .or_else(|| self.face(at))
            .or_else(|| self.hair(at))
            .or_else(|| self.neck(at))
            .unwrap_or(0)
    }

    fn place(&self, at: Vec3) -> (Vec2, f32) {
        let at = at - HEART;
        let ((sin, cos), (low, high)) = (self.facing.sin_cos(), self.pitch.sin_cos());
        let (across, near) = (at.x * cos + at.z * sin, at.z * cos - at.x * sin);
        let down = near * low - at.y * high;
        (Vec2::new(across, down) * SCALE * STEP, near)
    }

    fn seen(&self, at: Vec3) -> Option<Vec2> {
        let (place, near) = self.place(at);
        (near > 0.012).then_some(place)
    }

    fn eyes(&self) -> f32 {
        self.place(EYE.with_x(0.0)).0.y
    }

    /// How far round from the face a point is.
    fn off_face(&self, at: Vec2) -> f32 {
        let way = (at.x / (ROUND + 3.0)).clamp(-1.0, 1.0).asin() - self.facing;
        (way + std::f32::consts::PI).rem_euclid(std::f32::consts::TAU) - std::f32::consts::PI
    }

    /// How low the hair comes over the face. It is parted to one side, and frames the cheeks.
    fn hairline(&self, by: f32) -> f32 {
        let off = (by - 0.25).abs();
        // To the ears on both sides, wherever it is parted.
        let beside = by.abs() > mix(1.3, 1.55, self.facing.sin().abs());
        if self.short {
            return if beside {
                8.0
            } else {
                mix(-25.0, -17.0, off / 0.9)
            };
        }
        mix(-27.0, -11.0, off / 0.95) + if beside { 90.0 } else { 0.0 }
    }

    fn jaw(&self, at: Vec2) -> bool {
        let side = self.facing.sin();
        let (chin, eyes) = (self.place(CHIN).0, self.eyes());
        let down = (at.y - eyes) / (chin.y - eyes);
        let half = mix(31.0, 10.0, (down - 0.05) / 0.95);
        let middle = mix(side * 5.0, chin.x * 0.55, down);
        let (nose, _) = self.place(NOSE);
        let nose = side.abs() > 0.6 && (-6.0..3.0).contains(&(at.y - nose.y));
        let reach = half
            + if nose && (at.x - middle) * side > 0.0 {
                4.0
            } else {
                0.0
            };
        down < 1.0 && (at.x - middle).abs() < reach
    }

    fn face(&self, at: Vec2) -> Option<u8> {
        let by = self.off_face(at);
        let line = self.hairline(by) + self.eyes().min(12.0);
        if self.facing.cos() < -0.35 || !self.jaw(at) || at.y < line || by.abs() > 1.75 {
            return None;
        }
        // Eyes are wider seen from before, and the lid is the dark of them.
        for side in [-1.0, 1.0] {
            let Some(middle) = self.seen(EYE * Vec3::new(side, 1.0, 1.0)) else {
                continue;
            };
            let middle = Vec2::new(middle.x, (middle.y / GRID).round() * GRID);
            let wide = mix(4.0, 7.0, (self.facing + side * 0.3).cos());
            let (x, y) = (at.x - middle.x, at.y - middle.y);
            if x.abs() < wide {
                let lid = if self.shut { 0.0..GRID } else { -GRID..0.0 };
                if lid.contains(&y) {
                    return Some(DARK);
                }
                if !self.shut && (0.0..GRID).contains(&y) {
                    let iris = (x - self.glance * 2.0 - self.facing.sin() * 3.0).abs() < 4.0;
                    return Some(if iris && !self.lit { DARK } else { WHITE });
                }
            }
            if x.abs() < wide + 1.0 && (-12.0..-8.0).contains(&y) {
                return Some(HAIR);
            }
        }
        if let Some(mouth) = self.seen(MOUTH) {
            let mouth = Vec2::new(mouth.x, (mouth.y / GRID).round() * GRID);
            let (x, y) = (at.x - mouth.x, at.y - mouth.y);
            if self.dead && x.abs() < 8.0 && (-4.0..8.0).contains(&y) {
                return Some(DARK);
            }
            if x.abs() < 6.0 && (-GRID..0.0).contains(&y) {
                return Some(LIP);
            }
        }
        if let Some(nose) = self.seen(NOSE) {
            let beside = if self.facing > 0.0 { -4.0 } else { 4.0 };
            if (at.x - nose.x - beside).abs() < 2.5 && (-4.0..2.0).contains(&(at.y - nose.y)) {
                return Some(SHADE);
            }
        }
        // What the fringe keeps the light off, and the side away from it.
        let shaded = at.y < line + 5.0
            || at.x - self.facing.sin() * 18.0 > 25.0 - at.y * 0.25
            || at.y > self.place(CHIN).0.y - 5.0;
        Some(if shaded { SHADE } else { SKIN })
    }

    fn hair(&self, at: Vec2) -> Option<u8> {
        let low = if self.short { 24.0 } else { 46.0 };
        let broad = if self.short { 38.0 } else { 42.0 };
        let half = if at.y < 0.0 {
            broad * (1.0 - (at.y / 46.0).powi(2)).max(0.0).sqrt()
        } else {
            mix(broad, if self.short { 24.0 } else { 27.0 }, at.y / low)
        };
        // It hangs, so the ends go further than the roots.
        let x = at.x - self.sway * smooth(at.y / 50.0) * 0.6;
        let by = self.off_face(at);
        let strand = (by * 11.0 + at.y * 0.06 + (by * 4.0).sin()).sin();
        let ends = low - if strand > 0.3 { 6.0 } else { 0.0 };
        if x.abs() > half || at.y > ends {
            return None;
        }
        // Behind the face, and seen past the jaw, is the inside of it.
        let inside = by.abs() < 1.25 && at.y > 8.0 && self.facing.cos() > 0.0;
        Some(if inside {
            DARK
        } else if (-34.0..-22.0).contains(&at.y) && strand < -0.1 && x < 20.0 && x > -32.0 {
            HAIR_LIT
        } else if strand > 0.78 || at.y > 18.0 || x > half - 7.0 || x < 5.0 - half && at.y > -8.0 {
            HAIR_LOW
        } else {
            HAIR
        })
    }

    /// A lock that hangs loose beside the face, on her right.
    fn lock(&self, at: Vec2) -> Option<u8> {
        if self.short || !(-6.0..58.0).contains(&at.y) {
            return None;
        }
        let way = self.facing - 1.65;
        if way.cos() < -0.25 {
            return None;
        }
        let down = smooth((at.y + 6.0) / 64.0);
        let x = at.x - way.sin() * (ROUND - 2.0) - self.sway * down;
        let half = mix(8.0, 3.0, down);
        (x.abs() < half).then_some(if x > half - 4.0 { DARK } else { HAIR_LOW })
    }

    fn neck(&self, at: Vec2) -> Option<u8> {
        let half = if self.short { 19.0 } else { 11.0 };
        let x = at.x - self.facing.sin() * 3.0;
        (x.abs() < half && (10.0..50.0).contains(&at.y)).then_some(SHADE)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn count(head: Head, of: impl Fn(u8) -> bool) -> usize {
        (0..26 * 22)
            .filter(|i| of(head.at(Vec2::new((i % 22) as f32, (i / 22) as f32) * 4.0 - 42.0)))
            .count()
    }

    #[test]
    fn a_face_goes_round_with_the_head() {
        let skin = |facing| {
            count(
                Head {
                    facing,
                    ..Head::default()
                },
                |c| matches!(c, SKIN | WHITE | LIP),
            )
        };
        assert!(skin(0.0) > skin(1.3) && skin(1.3) > 20);
        assert_eq!(skin(3.1), 0);
    }

    #[test]
    fn eyes_are_in_the_sockets_of_the_skull() {
        for facing in [-0.9, -0.5, 0.0, 0.5, 0.9] {
            for pitch in [-0.1, 0.2, 0.5] {
                let head = Head {
                    facing,
                    pitch,
                    ..Head::default()
                };
                for side in [-1.0, 1.0] {
                    let Some(socket) = head.seen(EYE * Vec3::new(side, 1.0, 1.0)) else {
                        continue;
                    };
                    let eye = (-1..=1).any(|i| {
                        let at = socket + Vec2::new(-facing.signum() * 2.0, i as f32 * GRID / 2.0);
                        matches!(head.at(at), DARK | WHITE)
                    });
                    assert!(eye, "no eye at {socket} facing {facing} from {pitch} above");
                }
            }
        }
    }

    #[test]
    fn eyes_shut_and_hair_is_cut() {
        let open = Head::default();
        assert!(count(open, |c| c == WHITE) >= 2);
        assert_eq!(count(Head { shut: true, ..open }, |c| c == WHITE), 0);
        let hair = |short| {
            count(Head { short, ..open }, |c| {
                matches!(c, HAIR | HAIR_LOW | HAIR_LIT)
            })
        };
        assert!(hair(true) * 4 < hair(false) * 3);
    }
}
