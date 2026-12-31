//! This end's dice, so no client picks its own roll.

use bevy::prelude::*;

/// Thrown off a count from a seed of this process's own: from a fixed seed a
/// restart would replay one known sequence to anyone who counts.
#[derive(Resource)]
pub(crate) struct Dice {
    seed: u32,
    thrown: u32,
}

impl Default for Dice {
    fn default() -> Self {
        Self {
            seed: seed(),
            thrown: 0,
        }
    }
}

// `SystemTime::now` panics in a browser tab, which hosts this end too. There
// `RandomState` is fixed, which costs only a lone player their own dice.
fn seed() -> u32 {
    use std::hash::BuildHasher;
    match cfg!(test) {
        true => 0,
        false => std::hash::RandomState::new().hash_one(0_u8) as u32,
    }
}

impl Dice {
    pub(crate) fn roll(&mut self) -> u32 {
        self.thrown = self.thrown.wrapping_add(1);
        rareicon_world::noise::hash(IVec2::new(self.thrown as i32, self.seed as i32))
    }

    /// A roll spread over `0.0..1.0`.
    pub(crate) fn unit(&mut self) -> f32 {
        rareicon_world::noise::unit(self.roll())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn thrown(seed: u32) -> Vec<u32> {
        let mut dice = Dice { seed, thrown: 0 };
        (0..8).map(|_| dice.roll()).collect()
    }

    #[test]
    fn a_seed_throws_its_own_sequence_and_tests_throw_the_same_one() {
        assert_ne!(thrown(1), thrown(2));
        let mut dice = Dice::default();
        assert_eq!((0..8).map(|_| dice.roll()).collect::<Vec<_>>(), thrown(0));
    }
}
