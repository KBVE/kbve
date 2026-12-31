//! The robot that goes out with the player: where it keeps beside them, and
//! what it cannot roll up.

use bevy::prelude::*;

/// Metres behind the player and out to the side it keeps, walking; and
/// closer in, the player stood.
const BEHIND: f32 = 3.0;
const OUT: f32 = 2.2;
const CLOSE_BEHIND: f32 = 1.4;
const CLOSE_OUT: f32 = 1.6;
/// Metres between floor samples along a way, and the most the floor may
/// rise or drop between two of them for wheels to take it: a ramp's slope,
/// not a stair's riser.
pub const SAMPLE: f32 = 0.25;
const RISER: f32 = 0.11;

/// Where it keeps, over the ground, by the player at `player` facing
/// `facing`: behind them and to the side away from their companion, if they
/// have one; closer in once they have `stopped`.
pub fn slot(player: Vec2, facing: Vec2, companion: Option<Vec2>, stopped: bool) -> Vec2 {
    let ahead = facing.try_normalize().unwrap_or(Vec2::NEG_Y);
    let right = Vec2::new(-ahead.y, ahead.x);
    let side = match companion.map(|c| (c - player).dot(right)) {
        Some(d) if d > 0.0 => -1.0,
        _ => 1.0,
    };
    let (behind, out) = match stopped {
        true => (CLOSE_BEHIND, CLOSE_OUT),
        false => (BEHIND, OUT),
    };
    player - ahead * behind + right * side * out
}

/// The first floor sample, of samples `SAMPLE` apart, that wheels cannot
/// roll onto from the one before: a step up or down.
pub fn riser(floors: &[f32]) -> Option<usize> {
    floors
        .windows(2)
        .position(|w| (w[1] - w[0]).abs() > RISER)
        .map(|n| n + 1)
}

/// How far a way to the player's side can be rolled: all of it, only up to
/// what it cannot climb (and where it waits then), or not at all as far as
/// is known.
#[derive(Debug, Clone, PartialEq)]
pub enum Reach {
    Clear(Vec<Vec3>),
    Short(Vec<Vec3>),
    Lost,
}

/// What it is told of the player each time it plans: its place by them, in
/// the ship's frame; whether they are too far to follow; whether they have
/// gone aboard.
#[derive(Debug, Clone, Copy)]
pub struct Escorting {
    pub slot: Vec3,
    pub far: bool,
    pub called: bool,
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Walking, it keeps behind the player and off to the side the companion
    /// is not on; the player stood, it closes in.
    #[test]
    fn it_keeps_its_slot_off_the_companion() {
        let player = Vec2::ZERO;
        let facing = Vec2::NEG_Y;
        let right = Vec2::X;
        for companion in [right * 2.0, -right * 2.0] {
            let at = slot(player, facing, Some(companion), false);
            assert!(at.dot(facing) < -2.0, "behind: {at}");
            assert!(at.dot(companion) < 0.0, "away from the companion: {at}");
            let close = slot(player, facing, Some(companion), true);
            assert!(close.length() < at.length());
            assert!(close.dot(companion) < 0.0);
        }
    }

    /// A ramp's even rise rolls; a stair's riser does not.
    #[test]
    fn stairs_stop_it_and_ramps_do_not() {
        let ramp: Vec<f32> = (0..40).map(|n| n as f32 * SAMPLE * 0.33).collect();
        assert_eq!(riser(&ramp), None);
        let stairs: Vec<f32> = (0..40)
            .map(|n| match n < 10 {
                true => 0.0,
                false => ((n - 10) / 2) as f32 * 0.18,
            })
            .collect();
        assert_eq!(riser(&stairs), Some(12));
    }
}
