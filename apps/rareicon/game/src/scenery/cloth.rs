//! Cloth moves in held poses on its own beat, not every frame. A sim holds
//! its pose relative to what it hangs from, so the cloth keeps up with a body
//! between beats and only its shape waits.
#![cfg_attr(not(test), expect(dead_code, reason = "the sim half waits for a sim"))]

use bevy::prelude::*;
use bevy::shader::load_shader_library;

pub struct ClothPlugin;

impl Plugin for ClothPlugin {
    fn build(&self, app: &mut App) {
        load_shader_library!(app, "cloth.wesl");
    }
}

const SPREAD_X: u32 = 0x9E37_79B1;
const SPREAD_Y: u32 = 0x85EB_CA77;
const MIX: u32 = 0x2C1B_3C6D;

/// A hitch would otherwise run a burst of beats, and the cloth would snap
/// through every pose it missed.
const CATCH_UP: u32 = 2;

/// Pixels past the half a point must go before its pixel moves: one sitting
/// on a boundary otherwise flips between two pixels every beat.
const STICK: f32 = 0.3;

/// Twin of `cloth.wesl`'s `offset_at`, in `[0, 1)`.
pub fn offset_at(at: IVec2) -> f32 {
    let mut h = (at.x as u32).wrapping_mul(SPREAD_X) ^ (at.y as u32).wrapping_mul(SPREAD_Y);
    h = (h ^ (h >> 15)).wrapping_mul(MIX);
    h ^= h >> 12;
    (h >> 8) as f32 / 16_777_216.0
}

/// Twin of `cloth.wesl`'s `held`.
pub fn held(clock: f32, rate: f32, offset: f32) -> f32 {
    ((clock * rate + offset).floor() - offset) / rate
}

/// The cloth an entity carries, as every system that draws or moves it reads
/// it: poses a second, and its share of a beat off its neighbours'. A drawn
/// cloth carries both on its vertices, so one material serves every rate.
#[derive(Component, Debug, Clone, Copy, PartialEq)]
pub struct Cloth {
    pub rate: f32,
    pub offset: f32,
}

impl Cloth {
    /// Put off its neighbours by the tile it hangs over.
    pub fn hung_at(rate: f32, tile: IVec2) -> Self {
        Self {
            rate,
            offset: offset_at(tile),
        }
    }

    /// A sim's beat, on this cloth's.
    pub fn beat(self) -> Beat {
        Beat::new(self.rate, self.offset)
    }
}

/// Where a sim's cloth stands on its beat.
#[derive(Component, Debug, Clone, Copy)]
pub struct Beat {
    pub rate: f32,
    pub offset: f32,
    on: Option<i64>,
}

impl Beat {
    pub fn new(rate: f32, offset: f32) -> Self {
        Self {
            rate,
            offset,
            on: None,
        }
    }

    /// Steps owed since last asked, so a sim runs on its beat whatever the
    /// frame rate.
    pub fn steps(&mut self, clock: f32) -> u32 {
        let now = (clock * self.rate + self.offset).floor() as i64;
        let owed = match self.on {
            Some(on) => (now - on).clamp(0, i64::from(CATCH_UP)) as u32,
            None => 1,
        };
        self.on = Some(now);
        owed
    }
}

/// The pixel a point is drawn on, moved from the one it was drawn on only
/// once it is plainly past it.
pub fn snap(shown: i32, truth: f32) -> i32 {
    if (truth - shown as f32).abs() > 0.5 + STICK {
        truth.round() as i32
    } else {
        shown
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SHADER_SOURCE: &str = include_str!("cloth.wesl");

    fn constant(named: &str) -> u32 {
        let from = SHADER_SOURCE
            .find(&format!("const {named}: u32 = 0x"))
            .unwrap_or_else(|| panic!("the shader has no constant called {named}"));
        let rest = &SHADER_SOURCE[from + format!("const {named}: u32 = 0x").len()..];
        u32::from_str_radix(
            rest[..rest.find("u;").expect("a constant never ends")].trim(),
            16,
        )
        .expect("a constant is a hex number")
    }

    #[test]
    fn the_shader_keeps_the_same_beat() {
        for (named, ours) in [("SPREAD_X", SPREAD_X), ("SPREAD_Y", SPREAD_Y), ("MIX", MIX)] {
            assert_eq!(constant(named), ours, "the shader's {named} has drifted");
        }
        for line in [
            "var h = (bitcast<u32>(at.x) * SPREAD_X) ^ (bitcast<u32>(at.y) * SPREAD_Y);",
            "h = (h ^ (h >> 15u)) * MIX;",
            "h = h ^ (h >> 12u);",
            "return f32(h >> 8u) / 16777216.0;",
            "return (floor(clock * rate + offset) - offset) / rate;",
        ] {
            assert!(
                SHADER_SOURCE.contains(line),
                "the shader no longer reads {line:?}"
            );
        }
    }

    #[test]
    fn a_pose_changes_only_on_the_beat() {
        let rate = 12.0;
        let mut poses = 0;
        let mut last = held(0.0, rate, 0.4);
        for frame in 1..=600 {
            let clock = frame as f32 / 60.0;
            let now = held(clock, rate, 0.4);
            assert!(now <= clock + 1e-4, "a pose ran ahead of the clock");
            assert!(
                clock - now < 1.0 / rate + 1e-4,
                "a pose was held past its beat"
            );
            if now != last {
                poses += 1;
            }
            last = now;
        }
        assert_eq!(poses, 120, "ten seconds at 12 a second is 120 poses");
    }

    #[test]
    fn neighbours_change_on_different_frames() {
        let offsets: Vec<f32> = (0..64)
            .map(|i| offset_at(IVec2::new(i % 8, i / 8)))
            .collect();
        assert!(offsets.iter().all(|o| (0.0..1.0).contains(o)));
        let mut quarters = [0; 4];
        for o in &offsets {
            quarters[(o * 4.0) as usize] += 1;
        }
        assert!(
            quarters.iter().all(|&n| n >= 8),
            "a block of cloth beats together: {quarters:?}"
        );
        assert_ne!(offset_at(IVec2::new(-3, 5)), offset_at(IVec2::new(3, 5)));
    }

    #[test]
    fn a_sim_steps_on_its_beat_whatever_the_frame_rate() {
        for fps in [30.0, 60.0, 144.0] {
            let mut beat = Beat::new(10.0, 0.0);
            let steps: u32 = (0..(fps as u32 * 3))
                .map(|f| beat.steps(f as f32 / fps))
                .sum();
            assert!(
                (30..=31).contains(&steps),
                "{fps} fps stepped {steps} times in 3s"
            );
        }
    }

    #[test]
    fn a_hitch_does_not_run_a_burst() {
        let mut beat = Cloth::hung_at(10.0, IVec2::new(3, -7)).beat();
        beat.steps(0.0);
        assert_eq!(beat.steps(2.0), CATCH_UP);
        assert_eq!(beat.steps(2.0), 0);
    }

    #[test]
    fn a_point_on_a_boundary_holds_its_pixel() {
        let mut shown = 0;
        for beat in 0..40 {
            let truth = 0.5 + if beat % 2 == 0 { 0.2 } else { -0.2 };
            shown = snap(shown, truth);
            assert_eq!(shown, 0, "it flipped at beat {beat}");
        }
        assert_eq!(snap(shown, 1.0), 1);
        assert_eq!(snap(4, -2.6), -3);
    }
}
