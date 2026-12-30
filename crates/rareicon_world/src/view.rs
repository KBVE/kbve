//! Which way the keys walk, as one rule both ends run.
//!
//! A key names a way across the screen, and what that is on the ground depends
//! on how the player is looking at it. The client predicts a step and the
//! server rules on it, so the turn from one to the other is made here: worked
//! out at each end, the two would put the same keys a quarter turn apart.

use bevy_math::Vec2;

/// How a client is looking at the ground.
#[cfg_attr(feature = "bevy", derive(bevy_reflect::Reflect))]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum View {
    /// Straight down, north up the screen.
    #[default]
    Overhead,
    /// The isometric diamond: up the screen is north-west, right is
    /// north-east.
    Diamond,
}

/// How every client build looks at the ground, which the server walks
/// creatures round a gate's rock by too.
pub const DRAWN: View = View::Diamond;

impl View {
    /// A direction across the screen, y up, as one on the ground, y north. A
    /// turn, so a unit direction stays one.
    pub fn ground(self, screen: Vec2) -> Vec2 {
        match self {
            View::Overhead => screen,
            View::Diamond => {
                Vec2::new(screen.x - screen.y, screen.x + screen.y) / std::f32::consts::SQRT_2
            }
        }
    }

    /// Pixels across the screen one world pixel along it takes: a tile is twice
    /// as wide on the diamond as it is deep, and as wide as the square it was.
    pub fn stretch(self) -> f32 {
        match self {
            View::Overhead => 1.0,
            View::Diamond => std::f32::consts::SQRT_2,
        }
    }

    /// The other way: a direction on the ground as one across the screen.
    pub fn screen(self, ground: Vec2) -> Vec2 {
        match self {
            View::Overhead => ground,
            View::Diamond => {
                Vec2::new(ground.x + ground.y, ground.y - ground.x) / std::f32::consts::SQRT_2
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn up_the_diamond_is_north_west_and_right_is_north_east() {
        let north_west = Vec2::new(-1.0, 1.0).normalize();
        let north_east = Vec2::new(1.0, 1.0).normalize();
        assert!(View::Diamond.ground(Vec2::Y).abs_diff_eq(north_west, 1e-6));
        assert!(View::Diamond.ground(Vec2::X).abs_diff_eq(north_east, 1e-6));
    }

    #[test]
    fn a_diagonal_key_walks_as_fast_as_a_straight_one() {
        let diagonal = Vec2::new(1.0, 1.0).normalize();
        assert!((View::Diamond.ground(diagonal).length() - 1.0).abs() < 1e-6);
    }

    #[test]
    fn screen_undoes_ground() {
        let any = Vec2::new(0.3, -0.8);
        for view in [View::Overhead, View::Diamond] {
            assert!(view.screen(view.ground(any)).abs_diff_eq(any, 1e-6));
        }
    }

    #[test]
    fn overhead_the_keys_already_name_the_ground() {
        let any = Vec2::new(0.3, -0.8);
        assert_eq!(View::Overhead.ground(any), any);
    }
}
