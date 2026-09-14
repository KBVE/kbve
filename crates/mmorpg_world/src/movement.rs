//! The ground-movement rule both halves of the game run.
//!
//! The client walks a body from a keyboard and the server walks the same body
//! from a packet, and everyone else in the world sees the server's answer. When
//! the two disagree, a player's body arrives somewhere its owner never stood --
//! so the rule is written once, here, where neither a renderer nor a socket can
//! reach it.
//!
//! What is *not* here is everything a client knows and a server does not: walls
//! to slide along, a pose to keep the feet under, a camera to face. Those shape
//! a wish before it gets here; this turns a wish into a velocity.

use bevy::math::{Quat, Vec3};

/// Ground speed with nothing held, and with the run modifier held.
pub const WALK_SPEED: f32 = 2.2;
pub const RUN_SPEED: f32 = 5.5;

/// Ground acceleration in metres per second squared, for speeding up and
/// turning; easing off to a slower gait uses [`GROUND_DECEL`], and letting go
/// brakes instantly.
pub const GROUND_ACCEL: f32 = 14.0;
pub const GROUND_DECEL: f32 = 9.0;

/// Upward speed a jump leaves the ground with, and the gravity that brings it
/// back down.
///
/// Shared for the same reason the ground speeds are: the client jumps by giving
/// avian this much velocity and letting the world's gravity have it back, and
/// the server -- whose bodies are kinematic, and so are moved by nothing but
/// their own velocity -- has to arrive at the same arc by hand.
pub const JUMP_SPEED: f32 = 5.5;
pub const GRAVITY: f32 = 24.0;

/// How fast ground travel may swing its heading, radians per second.
pub const TURN_RATE: f32 = 4.0;

/// Past this angle a change of direction is a reversal rather than a turn, and
/// is taken outright: arcing through 180 degrees is a body that circles when
/// the player asked it to come back.
pub const REVERSAL_ARC: f32 = 2.1;

/// How far past its own radius a body looks for a wall along its wish, how
/// upright a surface may be and still count as one, and how much of the wish
/// has to survive sliding along it for the push to count as movement.
pub const WALL_REACH: f32 = 0.2;
pub const WALL_LEAN: f32 = 0.5;
pub const WALL_GLANCE: f32 = 0.35;

/// Takes the part of `v` that pushes into a wall out of it, leaving the part
/// that runs along the wall.
///
/// The cast that finds the wall belongs to whichever half is asking -- the two
/// have their own physics worlds -- but what to do with the answer does not,
/// and a server that slid differently would put a body through a pillar its
/// owner walked around.
pub fn slide(v: Vec3, normal: Vec3) -> Vec3 {
    if v.dot(normal) < 0.0 {
        v - normal * v.dot(normal)
    } else {
        v
    }
}

/// Whether a surface with this normal is a wall to be slid along rather than
/// ground to be walked up.
pub fn is_wall(normal: Vec3) -> bool {
    normal.y.abs() < WALL_LEAN
}

/// Moves ground velocity toward `wish`.
///
/// Speed climbs at [`GROUND_ACCEL`] and settles at [`GROUND_DECEL`], a release
/// brakes instantly, and the heading swings round at [`TURN_RATE`] so a turn is
/// an arc the feet can walk rather than a sideways jump.
pub fn steer(planar: Vec3, wish: Vec3, dt: f32) -> Vec3 {
    let speed = planar.length();
    let want = wish.length();
    let target = if want <= f32::EPSILON {
        0.0
    } else if want <= speed {
        (speed - GROUND_DECEL * dt).max(want)
    } else {
        (speed + GROUND_ACCEL * dt).min(want)
    };
    if target <= f32::EPSILON {
        return Vec3::ZERO;
    }
    let from = if speed > f32::EPSILON {
        planar / speed
    } else {
        wish / want
    };
    let to = wish / want;
    let angle = from.dot(to).clamp(-1.0, 1.0).acos();
    if angle <= f32::EPSILON || angle > REVERSAL_ARC {
        return to * target;
    }
    let step = (TURN_RATE * dt).min(angle);
    let axis = from.cross(to).normalize_or(Vec3::Y);
    Quat::from_axis_angle(axis, step) * from * target
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A body at rest accelerates along the wish rather than jumping to speed.
    #[test]
    fn a_standing_body_accelerates() {
        let step = steer(Vec3::ZERO, Vec3::NEG_Z * RUN_SPEED, 1.0 / 30.0);
        assert!(step.length() < RUN_SPEED);
        assert!(step.length() > 0.0);
        assert!(step.z < 0.0);
    }

    /// A turn is an arc: one tick of a right-angle change leaves the body still
    /// travelling mostly the way it was.
    #[test]
    fn a_turn_is_an_arc() {
        let moving = Vec3::NEG_Z * WALK_SPEED;
        let step = steer(moving, Vec3::X * WALK_SPEED, 1.0 / 30.0);
        assert!(step.z < 0.0, "the turn skipped straight to the new heading");
        assert!(step.x > 0.0, "the turn did not start");
    }

    /// A reversal is not an arc, or a body asked to come back circles instead.
    #[test]
    fn a_reversal_is_immediate() {
        let step = steer(Vec3::NEG_Z * WALK_SPEED, Vec3::Z * WALK_SPEED, 1.0 / 30.0);
        assert!(step.z > 0.0);
    }

    /// A wall takes the push into it and leaves the run along it.
    #[test]
    fn a_wall_keeps_what_runs_along_it() {
        let along = slide(Vec3::new(-1.0, 0.0, -1.0), Vec3::X);
        assert!(along.x.abs() < f32::EPSILON);
        assert!((along.z + 1.0).abs() < f32::EPSILON);
    }

    /// Moving away from a wall is not sliding.
    #[test]
    fn a_wall_behind_you_is_not_a_wall() {
        let away = Vec3::new(1.0, 0.0, -1.0);
        assert_eq!(slide(away, Vec3::X), away);
    }

    /// Letting go stops the body rather than coasting it.
    #[test]
    fn a_release_brakes() {
        assert_eq!(
            steer(Vec3::NEG_Z * RUN_SPEED, Vec3::ZERO, 1.0 / 30.0),
            Vec3::ZERO
        );
    }
}
