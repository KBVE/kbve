//! The one source of chance for the rules engine: system entropy, unless the
//! caller runs inside [`seeded`].

use std::cell::RefCell;
use std::convert::Infallible;

use rand::{Rng, SeedableRng, TryRng};
use rand_chacha::ChaCha8Rng;

thread_local! {
    static SEEDED: RefCell<Option<ChaCha8Rng>> = const { RefCell::new(None) };
}

/// A handle on the dice in force on this thread.
pub struct Dice;

pub fn rng() -> Dice {
    Dice
}

/// Run `f` with every roll it makes on this thread drawn from `seed`.
pub fn seeded<R>(seed: u64, f: impl FnOnce() -> R) -> R {
    struct Restore(Option<ChaCha8Rng>);
    impl Drop for Restore {
        fn drop(&mut self) {
            SEEDED.set(self.0.take());
        }
    }

    let _restore = Restore(SEEDED.replace(Some(ChaCha8Rng::seed_from_u64(seed))));
    f()
}

fn roll<R>(f: impl FnOnce(&mut dyn Rng) -> R) -> R {
    SEEDED.with_borrow_mut(|dice| match dice {
        Some(dice) => f(dice),
        None => f(&mut rand::rng()),
    })
}

impl TryRng for Dice {
    type Error = Infallible;

    fn try_next_u32(&mut self) -> Result<u32, Infallible> {
        Ok(roll(|r| r.next_u32()))
    }

    fn try_next_u64(&mut self) -> Result<u64, Infallible> {
        Ok(roll(|r| r.next_u64()))
    }

    fn try_fill_bytes(&mut self, dst: &mut [u8]) -> Result<(), Infallible> {
        roll(|r| r.fill_bytes(dst));
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_same_seed_rolls_the_same_and_ends_with_its_scope() {
        let draw = || (rng().next_u64(), rng().next_u64());
        let first = seeded(7, draw);
        assert_eq!(first, seeded(7, draw));
        assert_ne!(first, seeded(8, draw));
        assert_ne!(first, draw());
    }

    #[test]
    fn an_inner_seed_gives_the_outer_one_back() {
        let plain = seeded(7, || (rng().next_u64(), rng().next_u64()));
        let nested = seeded(7, || {
            let a = rng().next_u64();
            seeded(9, || rng().next_u64());
            (a, rng().next_u64())
        });
        assert_eq!(plain, nested);
    }
}
