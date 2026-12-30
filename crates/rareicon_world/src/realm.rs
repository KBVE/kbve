//! Which realm the world is being asked about: the seed its land is built
//! from. One today, the default; a host's room picks another later, and the
//! ground caches keep each realm's apart rather than the game relaunching.

use std::cell::Cell;
use std::sync::atomic::{AtomicU64, Ordering};

use bevy_math::{IVec2, Vec2};

/// The world-gen: bumped by hand when a change moves land or generated places
/// under a seed, so a world saved on the last one is not opened on this.
pub const GENERATION: u32 = 1;

/// Realms a process can hold the ground of at once.
pub const SLOTS: usize = 4;

/// A world's land, by the seed it is built from.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Realm {
    /// What the country, ranges, rivers and coast are rolled from.
    pub seed: u32,
    slot: u8,
}

impl Realm {
    /// The live realm's, and the one every test, soak and bench stands on.
    pub const DEFAULT: Realm = Realm {
        seed: crate::drainage::SEED,
        slot: 0,
    };

    /// The realm `seed` builds, given the next free slot the first time.
    /// Panics on a seed past the [`SLOTS`] this process already holds.
    pub fn of(seed: u32) -> Realm {
        let held = HELD | u64::from(seed);
        for (slot, at) in SEEDS.iter().enumerate() {
            match at.compare_exchange(0, held, Ordering::AcqRel, Ordering::Acquire) {
                Ok(_) => {}
                Err(was) if was == held => {}
                Err(_) => continue,
            }
            return Realm {
                seed,
                slot: slot as u8,
            };
        }
        panic!("seed {seed:#x} is a realm past the {SLOTS} held");
    }

    /// Which of a [`crate::memo::PerRealm`]'s slots is this realm's.
    pub(crate) fn slot(self) -> usize {
        usize::from(self.slot)
    }

    fn packed(self) -> u64 {
        u64::from(self.slot) << 32 | u64::from(self.seed)
    }

    fn unpacked(packed: u64) -> Realm {
        Realm {
            seed: packed as u32,
            slot: (packed >> 32) as u8,
        }
    }
}

/// Marks a slot of [`SEEDS`] taken, so a zero seed is not an empty slot.
const HELD: u64 = 1 << 32;

static SEEDS: [AtomicU64; SLOTS] = [
    AtomicU64::new(HELD | crate::drainage::SEED as u64),
    AtomicU64::new(0),
    AtomicU64::new(0),
    AtomicU64::new(0),
];

static ENTERED: AtomicU64 = AtomicU64::new(crate::drainage::SEED as u64);

thread_local! {
    static SCOPED: Cell<Option<Realm>> = const { Cell::new(None) };
}

/// The realm this thread is asking about: its own inside [`scoped`], and the
/// process's otherwise.
pub fn current() -> Realm {
    SCOPED
        .get()
        .unwrap_or_else(|| Realm::unpacked(ENTERED.load(Ordering::Acquire)))
}

/// `realm` made the process's, for every thread not inside [`scoped`].
pub fn enter(realm: Realm) {
    ENTERED.store(realm.packed(), Ordering::Release);
}

/// `realm` read on this thread, rather than the process's, while `run` runs.
pub fn scoped<T>(realm: Realm, run: impl FnOnce() -> T) -> T {
    struct Leave(Option<Realm>);
    impl Drop for Leave {
        fn drop(&mut self) {
            SCOPED.set(self.0);
        }
    }
    let _leave = Leave(SCOPED.replace(Some(realm)));
    run()
}

/// Whether `realm`'s ground has been built, without building it.
pub fn built(realm: Realm) -> bool {
    scoped(realm, || crate::drainage::built().is_some())
}

/// Why a seed's land does not suit the hand-placed world laid on it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Misfit {
    /// A row that is a port on the default realm's coast has no sea before
    /// its quays: a harbour in a field. By its origin.
    Stranded(IVec2),
    /// A row that is not a port on the default realm's coast meets the sea.
    Shored(IVec2),
    /// The spawn or a gate stands at or past the sea's shore.
    Drowned(&'static str),
}

/// Whether `seed`'s land holds the world the rows lay on it: every port still
/// a port and nothing else one, the spawn and gates well inland. Worked out
/// from the coast's shape alone, so it is cheap and builds no realm.
pub fn fits(seed: u32) -> Result<(), Misfit> {
    let spots = spots();
    let at: Vec<Vec2> = spots.iter().map(|(_, at)| *at).collect();
    let (wanted, _) = crate::coast::shaped(Realm::DEFAULT.seed, &[]);
    let (ports, reaches) = crate::coast::shaped(seed, &at);
    if let Some(row) = wanted.iter().find(|row| !ports.contains(row)) {
        return Err(Misfit::Stranded(*row));
    }
    if let Some(row) = ports.iter().find(|row| !wanted.contains(row)) {
        return Err(Misfit::Shored(*row));
    }
    match spots
        .iter()
        .zip(reaches)
        .find(|(_, reach)| *reach > -crate::drainage::SEA_FAR)
    {
        Some(((named, _), _)) => Err(Misfit::Drowned(named)),
        None => Ok(()),
    }
}

/// Where play opens and where the gates stand, by name.
fn spots() -> Vec<(&'static str, Vec2)> {
    std::iter::once(("the spawn", Vec2::ZERO))
        .chain(
            crate::gates::POSTS
                .iter()
                .map(|post| (post.named, post.stands)),
        )
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_land_is_rolled_from_the_current_realm() {
        assert_eq!(current(), Realm::DEFAULT);
        assert_eq!(crate::drainage::Params::realm().seed, current().seed);
    }

    #[test]
    fn a_seed_keeps_its_slot_and_a_scope_is_left() {
        let other = Realm::of(crate::drainage::SEED + 1);
        assert_eq!(Realm::of(other.seed), other);
        assert_eq!(Realm::of(Realm::DEFAULT.seed), Realm::DEFAULT);
        assert_ne!(other.slot(), Realm::DEFAULT.slot());
        let inner = scoped(other, || {
            assert_eq!(scoped(Realm::DEFAULT, current), Realm::DEFAULT);
            current()
        });
        assert_eq!(inner, other);
        assert_eq!(current(), Realm::DEFAULT);
    }

    #[test]
    fn the_default_realm_fits() {
        assert_eq!(fits(Realm::DEFAULT.seed), Ok(()));
    }

    /// Enough seeds fit that a reroll finds one in a few tries, or the fall
    /// has to be pinned to the port instead.
    #[test]
    fn most_rerolls_find_a_fitting_seed() {
        let tried = 400u32;
        let mut misfits = std::collections::HashMap::<String, u32>::new();
        let fitting = (0..tried)
            .map(|n| crate::noise::hash(IVec2::new(n as i32, 0x5EED)))
            .filter(|seed| match fits(*seed) {
                Ok(()) => true,
                Err(misfit) => {
                    *misfits.entry(format!("{misfit:?}")).or_default() += 1;
                    false
                }
            })
            .count();
        eprintln!("{fitting} of {tried} seeds fit; misfits {misfits:?}");
        assert!(fitting * 4 >= tried as usize, "{fitting} of {tried} fit");
    }
}
