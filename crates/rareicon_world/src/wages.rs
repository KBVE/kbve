//! What a worker is paid, settled a whole day at a time off the clock, so a
//! town nobody is near pays the same days as one somebody watches. A till
//! pays what it holds and owes the rest; a worker owed for
//! [`WALKS_OUT_AFTER`] days lays down tools until what is owed is paid.

use std::ops::Range;

use crate::villagers::{Doing, Villager};

/// Days a worker is paid short before they stop working for it.
pub const WALKS_OUT_AFTER: u16 = 3;

/// Most days settled at once, so a clock that leapt does not stall a tick
/// paying out a season: the rest are settled on the ticks after.
pub const SETTLES_AT_ONCE: u32 = 4;

/// What a worker is owed by the till they work for.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Owed {
    /// Copper earned and not paid.
    pub copper: u64,
    /// Days in a row they were paid short.
    pub short: u16,
    /// Whether they have laid down tools.
    pub out: bool,
}

/// One day settled for a worker whose till holds `held`: what it pays them
/// and what it owes them after. A worker who has walked out earns nothing
/// and comes back once what they are owed is paid in full.
pub fn settle(owed: Owed, wage: u64, held: u64) -> (u64, Owed) {
    if owed.out {
        return match held >= owed.copper {
            true => (owed.copper, Owed::default()),
            false => (0, owed),
        };
    }
    let due = owed.copper + wage;
    let paid = due.min(held);
    if paid == due {
        return (paid, Owed::default());
    }
    let short = owed.short + 1;
    let left = Owed {
        copper: due - paid,
        short,
        out: short >= WALKS_OUT_AFTER,
    };
    (paid, left)
}

/// Whether `villager` works any hours of their day: what they are paid for.
pub fn works(villager: &Villager) -> bool {
    villager.works_in.is_some()
        && villager
            .routine()
            .iter()
            .any(|(_, doing)| *doing == Doing::Work)
}

/// The days to settle when the next unsettled one is `next` and the clock
/// is on `today`: every whole day gone since, the oldest first, a few at a
/// time.
pub fn due(next: u32, today: u32) -> Range<u32> {
    next..today.min(next.saturating_add(SETTLES_AT_ONCE)).max(next)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_till_pays_what_it_holds_and_owes_the_rest() {
        assert_eq!(settle(Owed::default(), 10, 50), (10, Owed::default()));
        let (paid, owed) = settle(Owed::default(), 10, 4);
        assert_eq!((paid, owed.copper, owed.short, owed.out), (4, 6, 1, false));
        let (paid, owed) = settle(owed, 10, 100);
        assert_eq!((paid, owed), (16, Owed::default()), "arrears paid first");
    }

    #[test]
    fn a_worker_paid_short_walks_out_until_paid_in_full() {
        let mut owed = Owed::default();
        for _ in 0..WALKS_OUT_AFTER {
            owed = settle(owed, 10, 0).1;
        }
        assert!(owed.out);
        let owing = owed.copper;
        assert_eq!(owing, 10 * u64::from(WALKS_OUT_AFTER));
        assert_eq!(settle(owed, 10, owing - 1), (0, owed), "earns nothing out");
        assert_eq!(settle(owed, 10, owing), (owing, Owed::default()));
    }

    #[test]
    fn whole_days_are_settled_a_few_at_a_time() {
        assert_eq!(due(5, 5), 5..5);
        assert_eq!(due(5, 7), 5..7);
        assert_eq!(due(5, 100), 5..5 + SETTLES_AT_ONCE);
        assert_eq!(due(9, 3), 9..9, "a clock set back owes nothing");
    }

    #[test]
    fn traders_work_and_are_paid_by_their_rows() {
        let villagers = crate::villagers::villagers();
        let baker = villagers
            .iter()
            .find(|villager| villager.npc == crate::sheet::NpcId::of("baker"))
            .expect("a baker");
        assert!(works(baker));
        assert!(crate::villagers::wage(baker.npc) > 0);
        assert!(!crate::villagers::town_pays(baker.npc));
        let idle = villagers
            .iter()
            .find(|villager| villager.works_in.is_none())
            .expect("somebody with no trade");
        assert!(!works(idle));
        assert!(crate::villagers::town_pays(idle.npc));
        assert!(crate::villagers::wage(idle.npc) > 0);
    }
}
