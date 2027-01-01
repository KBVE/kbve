//! A head, as a rule for what is seen at each point of it: a ball with a face and hair on it,
//! that turns as a ball does. Lengths are in pixels of the eightfold atlas, from its middle.

use glam::Vec2;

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
const GRID: f32 = 8.0;
/// How far round to each side the eyes are, and how high.
const EYES: f32 = 0.45;
const EYE_ROW: f32 = 0.0;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Head {
    /// Which way it faces: 0 is to the camera, and below 0 is to the left of the picture.
    pub facing: f32,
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

    /// Where on the picture something is that is so far round the head from its face, if it is on
    /// the side that is seen.
    fn round(&self, by: f32) -> Option<f32> {
        let way = self.facing + by;
        (way.cos() > 0.05).then(|| way.sin() * ROUND)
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
        let half = if at.y < 8.0 {
            31.0
        } else {
            mix(31.0, 12.0, (at.y - 8.0) / 28.0)
        };
        let chin = side * mix(6.0, 17.0, at.y / 34.0);
        let nose = side.abs() > 0.6 && (4.0..12.0).contains(&at.y);
        let reach = half
            + if nose && (at.x - chin) * side > 0.0 {
                4.0
            } else {
                0.0
            };
        at.y < 37.0 && (at.x - chin).abs() < reach
    }

    fn face(&self, at: Vec2) -> Option<u8> {
        let by = self.off_face(at);
        let line = self.hairline(by);
        if self.facing.cos() < -0.35 || !self.jaw(at) || at.y < line || by.abs() > 1.75 {
            return None;
        }
        // Eyes are wider seen from before, and the lid is the dark of them.
        for side in [-1.0, 1.0] {
            let Some(middle) = self.round(side * EYES) else {
                continue;
            };
            let wide = mix(4.0, 7.0, (self.facing + side * EYES).cos());
            let (x, y) = (at.x - middle, at.y - EYE_ROW);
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
            if x.abs() < wide + 1.0 && (-2.0 * GRID..-GRID).contains(&y) {
                return Some(HAIR);
            }
        }
        if let Some(middle) = self.round(0.0) {
            let x = at.x - middle;
            if self.dead && x.abs() < 8.0 && (18.0..28.0).contains(&at.y) {
                return Some(DARK);
            }
            if x.abs() < 6.0 && (20.0..24.0).contains(&at.y) {
                return Some(LIP);
            }
            let beside = if self.facing > 0.0 { -4.0 } else { 4.0 };
            if (x - beside).abs() < 2.5 && (8.0..14.0).contains(&at.y) {
                return Some(SHADE);
            }
        }
        // What the fringe keeps the light off, and the side away from it.
        let shaded = at.y < line + 5.0
            || at.x - self.facing.sin() * 18.0 > 25.0 - at.y * 0.25
            || at.y > 32.0;
        Some(if shaded { SHADE } else { SKIN })
    }

    fn hair(&self, at: Vec2) -> Option<u8> {
        let low = if self.short { 11.0 } else { 46.0 };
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
        let half = if self.short { 14.0 } else { 10.0 };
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
