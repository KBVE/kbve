//! The tables decoded from the baked registry, and what is made of them, held
//! once per process and raced rather than waited on.
//!
//! A `dev` build can swap a [`Table`] for one read from the rows on disk, so an
//! edited row shows without a regenerate and a rebuild. The old table is
//! leaked, never freed: callers keep the `&'static` they were handed, and a
//! table is a few kilobytes against a few hundred saves a session. Every
//! [`Made`] is made again from the swapped tables the first time it is asked
//! for after one. Without `dev` both are a `OnceBox` and nothing else.

use std::ops::Deref;

use once_cell::race::OnceBox;

/// A table decoded from the baked registry the first time it is asked for.
pub struct Table<T: 'static> {
    bake: fn() -> T,
    baked: OnceBox<T>,
    #[cfg(feature = "dev")]
    swapped: std::sync::atomic::AtomicPtr<T>,
}

impl<T: 'static> Table<T> {
    /// A table `bake` decodes when it is first asked for.
    pub const fn new(bake: fn() -> T) -> Self {
        Self {
            bake,
            baked: OnceBox::new(),
            #[cfg(feature = "dev")]
            swapped: std::sync::atomic::AtomicPtr::new(std::ptr::null_mut()),
        }
    }

    /// Puts `table` in place of this one for every later lookup, and has
    /// every [`Made`] made again.
    #[cfg(feature = "dev")]
    pub fn replace(&self, table: T) {
        dev::store(&self.swapped, table);
        dev::SWAPS.fetch_add(1, std::sync::atomic::Ordering::AcqRel);
    }
}

/// The last table swapped in, else the baked one.
impl<T: 'static> Deref for Table<T> {
    type Target = T;

    #[inline]
    fn deref(&self) -> &T {
        #[cfg(feature = "dev")]
        if let Some(swapped) = dev::load(&self.swapped) {
            return swapped;
        }
        self.baked.get_or_init(|| Box::new((self.bake)()))
    }
}

/// Something made from [`Table`]s the first time it is asked for, and in a
/// `dev` build made again after a swap.
pub struct Made<T: 'static> {
    make: fn() -> T,
    first: OnceBox<T>,
    #[cfg(feature = "dev")]
    remade: std::sync::atomic::AtomicPtr<(u64, T)>,
}

impl<T: 'static> Made<T> {
    /// What `make` makes when it is first asked for.
    pub const fn new(make: fn() -> T) -> Self {
        Self {
            make,
            first: OnceBox::new(),
            #[cfg(feature = "dev")]
            remade: std::sync::atomic::AtomicPtr::new(std::ptr::null_mut()),
        }
    }
}

/// What was made from the tables as they are now.
impl<T: 'static> Deref for Made<T> {
    type Target = T;

    #[inline]
    fn deref(&self) -> &T {
        #[cfg(feature = "dev")]
        {
            let swaps = dev::SWAPS.load(std::sync::atomic::Ordering::Acquire);
            if swaps > 0 {
                // Stamped with the count read before making, so a swap landing
                // while this makes leaves it stale and the next ask makes again.
                return match dev::load(&self.remade) {
                    Some((at, made)) if *at == swaps => made,
                    _ => &dev::store(&self.remade, (swaps, (self.make)())).1,
                };
            }
        }
        self.first.get_or_init(|| Box::new((self.make)()))
    }
}

#[cfg(feature = "dev")]
mod dev {
    use std::sync::atomic::{AtomicPtr, AtomicU64, Ordering};

    /// Swaps of any table so far: what a [`super::Made`] is stamped with.
    pub(super) static SWAPS: AtomicU64 = AtomicU64::new(0);

    pub(super) fn load<T>(at: &AtomicPtr<T>) -> Option<&'static T> {
        // SAFETY: only `store` writes here, with a leaked box that is never
        // freed, so a pointer read is valid for the rest of the process.
        unsafe { at.load(Ordering::Acquire).as_ref() }
    }

    pub(super) fn store<T>(at: &AtomicPtr<T>, value: T) -> &'static T {
        let leaked = Box::leak(Box::new(value));
        at.store(leaked, Ordering::Release);
        leaked
    }
}

#[cfg(all(test, feature = "dev"))]
mod tests {
    use super::*;

    static NUMBERS: Table<Vec<u32>> = Table::new(|| vec![1, 2, 3]);
    static SUM: Made<u32> = Made::new(|| NUMBERS.iter().sum());

    #[test]
    fn a_swap_is_seen_by_a_later_lookup_and_by_what_is_made_of_it() {
        let before: &'static [u32] = &NUMBERS;
        assert_eq!(*SUM, 6);
        NUMBERS.replace(vec![10, 20]);
        assert_eq!(*NUMBERS, [10, 20]);
        assert_eq!(*SUM, 30);
        assert_eq!(before, [1, 2, 3], "a reference handed out stays good");
    }

    // The tables below are the baked ones swapped for an equal copy, so a test
    // running beside these reads the same rows; a fresh address is the proof.

    #[test]
    fn a_swapped_creature_registry_changes_its_art() {
        use crate::sheet::NpcId;
        use kbve_proto::kbve::npc::v1::NpcRegistry;
        use prost::Message;

        let mut registry = NpcRegistry::decode(kbve_registry::NPCDB).unwrap();
        let before = NpcId::of("minion").art().unwrap();
        let mut dummy = registry
            .npcs
            .iter()
            .find(|npc| npc.r#ref == "minion")
            .unwrap()
            .clone();
        dummy.r#ref = "live-swap-dummy".into();
        dummy.sprites[0].frame_width += 1;
        registry.npcs.push(dummy);
        assert!(NpcId::of("live-swap-dummy").art().is_none());

        crate::art::swap(&registry).unwrap();

        let dummy = NpcId::of("live-swap-dummy").art().expect("the swapped row");
        let after = NpcId::of("minion").art().unwrap();
        assert_eq!(dummy.frame[0], after.frame[0] + 1);
        assert!(!std::ptr::eq(before, after));
        assert_eq!(before.frame, after.frame);
    }

    #[test]
    fn a_creature_registry_that_does_not_decode_keeps_the_last() {
        use crate::sheet::NpcId;
        use kbve_proto::kbve::npc::v1::NpcRegistry;
        use prost::Message;

        let mut registry = NpcRegistry::decode(kbve_registry::NPCDB).unwrap();
        let minion = registry
            .npcs
            .iter_mut()
            .find(|npc| npc.r#ref == "minion")
            .unwrap();
        minion.sprites[0].frame_width = -1;
        let fault = crate::art::swap(&registry).unwrap_err();
        assert!(fault.contains("minion"), "{fault}");
        assert!(NpcId::of("minion").art().unwrap().frame[0] > 0);
    }

    #[test]
    fn a_swapped_item_registry_is_what_a_later_lookup_reads() {
        use crate::items::{get, item, key_of};
        use kbve_proto::kbve::item::v1::ItemRegistry;
        use prost::Message;

        let before = get(item::STONE);
        crate::items::swap(ItemRegistry::decode(kbve_registry::ITEMDB).unwrap());
        let after = get(item::STONE);
        assert!(!std::ptr::eq(before, after));
        assert_eq!(before, after);
        assert_eq!(key_of(&after.r#ref), Some(item::STONE));
    }

    #[test]
    fn swapped_habitats_grounds_and_maps_are_what_a_later_lookup_reads() {
        use kbve_proto::kbve::map::v1::{GroundRegistry, HabitatRegistry, MapRegistry};
        use prost::Message;

        let habitats = crate::habitat::all();
        crate::habitat::swap(HabitatRegistry::decode(kbve_registry::HABITATDB).unwrap());
        assert!(!std::ptr::eq(habitats, crate::habitat::all()));

        let grounds = crate::ground::all();
        crate::ground::swap(GroundRegistry::decode(kbve_registry::GROUNDDB).unwrap());
        assert!(!std::ptr::eq(grounds, crate::ground::all()));

        let settlements = crate::settlement::settlements();
        let factions = crate::faction::factions();
        crate::settlement::swap(MapRegistry::decode(kbve_registry::MAPDB).unwrap());
        assert!(std::ptr::eq(settlements, crate::settlement::settlements()));
        assert!(!std::ptr::eq(factions, crate::faction::factions()));
        assert_eq!(factions, crate::faction::factions());
    }
}
