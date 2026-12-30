//! How a thing wears out: one rule over every item and whoever holds it, a
//! player, a villager or a barrel. A row's `wear` block says how long it lasts
//! and how fast use and the clock spend it; where it sits scales the clock.
//!
//! Wear is never ticked. A thing carries what it had worn when last settled
//! and when that was, and anyone holding the same row, place and clock reads
//! the same answer from them. It is settled only when where it sits changes.

use once_cell::race::OnceBox;

use crate::clock::WorldTime;
use crate::items::{Garb, Item, ItemKey, get, key_of, keys};

/// What a row says about wearing out.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Wear {
    /// Wear it takes before it is ruined.
    pub life: f32,
    /// Wear each use adds.
    pub per_use: f32,
    /// Wear a world day adds anywhere but worn.
    pub per_day: f32,
    /// Wear a world day adds while worn or held; a row that says nothing of
    /// it wears as fast on a body as off one.
    pub worn_per_day: f32,
    /// What it becomes once ruined; gone where none.
    pub spoils_into: Option<ItemKey>,
}

impl Wear {
    /// The `wear` block of `key`'s row; none for a thing that never wears.
    pub fn of(key: ItemKey) -> Option<Wear> {
        static WEARS: OnceBox<Vec<Option<Wear>>> = OnceBox::new();
        WEARS
            .get_or_init(|| {
                let mut wears = Vec::new();
                for key in keys() {
                    let at = usize::from(key.0);
                    wears.resize(wears.len().max(at + 1), None);
                    wears[at] = Wear::read(key);
                }
                Box::new(wears)
            })
            .get(usize::from(key.0))
            .copied()
            .flatten()
    }

    fn read(key: ItemKey) -> Option<Wear> {
        let wear = get(key).wear.as_ref()?;
        let per_day = wear.per_day.unwrap_or(0.0);
        Some(Wear {
            life: wear.life? as f32,
            per_use: wear.per_use.unwrap_or(0) as f32,
            per_day,
            worn_per_day: wear.worn_per_day.unwrap_or(per_day),
            spoils_into: wear.spoils_into_ref.as_deref().and_then(key_of),
        })
    }

    /// What `garb` wears by: its row's `wear`, or where the row says nothing
    /// a tool's or a weapon's [`HANDHELD`] and anything else's [`GARMENT`].
    pub fn of_garb(garb: &Garb) -> Wear {
        Item::Garb(*garb)
            .row()
            .and_then(Wear::of)
            .filter(|wear| wear.life > 0.0)
            .unwrap_or(match garb.wears_by_use() {
                true => HANDHELD,
                false => GARMENT,
            })
    }

    /// Wear a world day adds at `at`.
    pub fn per_day_at(&self, at: Where) -> f32 {
        match at {
            Where::Open => self.per_day,
            Where::Worn => self.worn_per_day,
            Where::Kept(keeps) => self.per_day * keeps,
        }
    }
}

/// A tool's or a weapon's wear where its row gives none: a blow a use, four
/// hundred to a life, and the clock leaves it be.
pub const HANDHELD: Wear = Wear {
    life: 400.0,
    per_use: 1.0,
    per_day: 0.0,
    worn_per_day: 0.0,
    spoils_into: None,
};

/// A garment's where its row gives none: worn through by two and a half
/// world days on a body, an hour of play, and kept as it is in a bag.
pub const GARMENT: Wear = Wear {
    life: 100.0,
    per_use: 0.0,
    per_day: 0.0,
    worn_per_day: 40.0,
    spoils_into: None,
};

/// Where a thing sits, which sets how fast the clock wears it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Where {
    /// Loose: in a pack, on the ground, on a shelf.
    Open,
    /// On a body, or in its hand.
    Worn,
    /// In something that keeps it, at that container's rate.
    Kept(f32),
}

impl Where {
    /// Inside a `container` row: kept at its `keeps`, or loose if it keeps
    /// nothing better than the open.
    pub fn inside(container: ItemKey) -> Where {
        get(container)
            .container
            .as_ref()
            .and_then(|container| container.keeps)
            .map_or(Where::Open, Where::Kept)
    }
}

/// What a thing has worn, as of `since`.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Worn {
    /// Wear settled so far.
    pub wear: f32,
    /// When it was settled.
    pub since: WorldTime,
}

impl Worn {
    /// Fresh, as of `now`.
    pub fn new(now: WorldTime) -> Worn {
        Worn {
            wear: 0.0,
            since: now,
        }
    }

    /// Its wear at `now`, having sat at `at` since it was settled.
    pub fn at(&self, wear: &Wear, at: Where, now: WorldTime) -> f32 {
        let days = (now.days() - self.since.days()).max(0.0) as f32;
        self.wear + wear.per_day_at(at) * days
    }

    /// The clock's wear folded in up to `now`, as it leaves `at`.
    pub fn settle(&mut self, wear: &Wear, at: Where, now: WorldTime) {
        self.wear = self.at(wear, at, now);
        self.since = WorldTime {
            elapsed: self.since.elapsed.max(now.elapsed),
        };
    }

    /// `times` uses' wear.
    pub fn used(&mut self, wear: &Wear, times: u32) {
        self.wear += wear.per_use * times as f32;
    }

    /// What is left of it at `now`, from 1.0 new to 0.0.
    pub fn left(&self, wear: &Wear, at: Where, now: WorldTime) -> f32 {
        1.0 - (self.at(wear, at, now) / wear.life).clamp(0.0, 1.0)
    }

    /// Whether it is worn through at `now`.
    pub fn ruined(&self, wear: &Wear, at: Where, now: WorldTime) -> bool {
        self.at(wear, at, now) >= wear.life
    }

    /// `count` of these and `more` of `other`, both at `at`, put together at
    /// `now`: one wear between them, weighed by how many of each.
    pub fn merge(
        self,
        count: u32,
        other: Worn,
        more: u32,
        wear: &Wear,
        at: Where,
        now: WorldTime,
    ) -> Worn {
        let total = count + more;
        if total == 0 {
            return Worn::new(now);
        }
        let mine = self.at(wear, at, now) * count as f32;
        let theirs = other.at(wear, at, now) * more as f32;
        Worn {
            wear: (mine + theirs) / total as f32,
            since: now,
        }
    }
}

/// A [`Worn`] in whole numbers, as a garment carries it so it stays `Eq` and
/// `Hash`: thousandths of wear, and the whole world second it was settled
/// at. A second of nought is one never settled, fresh whenever it is read.
#[cfg_attr(feature = "bevy", derive(bevy_reflect::Reflect))]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Stamp {
    /// Thousandths of wear settled so far.
    pub milli: u32,
    /// The world second it was settled at.
    pub since: u32,
}

impl Stamp {
    /// Never worn and never settled.
    pub const NEW: Stamp = Stamp { milli: 0, since: 0 };

    /// What it has worn, read at `now`.
    pub fn worn(self, now: WorldTime) -> Worn {
        Worn {
            wear: self.milli as f32 / 1000.0,
            since: match self.since {
                0 => now,
                since => WorldTime {
                    elapsed: f64::from(since),
                },
            },
        }
    }

    /// `worn` kept, to the thousandth and the second; settled at a whole
    /// second, so nothing is lost but the part of one.
    pub fn of(worn: Worn) -> Stamp {
        Stamp {
            milli: (worn.wear.max(0.0) * 1000.0).round() as u32,
            since: (worn.since.elapsed.floor().clamp(1.0, f64::from(u32::MAX))) as u32,
        }
    }

    /// The clock's last `seconds` taken as not having passed for it.
    pub fn paused(self, seconds: f64) -> Stamp {
        match self.since {
            0 => self,
            since => Stamp {
                since: (f64::from(since) + seconds.max(0.0)).min(f64::from(u32::MAX)) as u32,
                ..self
            },
        }
    }

    /// `now` at the whole second a stamp can be settled at.
    pub fn second(now: WorldTime) -> WorldTime {
        WorldTime {
            elapsed: now.elapsed.floor(),
        }
    }

    /// `count` of these and `more` of `other` in one square: [`Worn::merge`]
    /// without the clock. Both wear at the square's one rate from here on,
    /// and wear is straight in time, so the mean of their wears and the mean
    /// of their seconds read the same as merging at any later moment; a
    /// square is filled where nothing knows the time. One never settled is
    /// fresh as of the other's second.
    pub fn merge(self, count: u16, other: Stamp, more: u16) -> Stamp {
        let (one, two) = match (self.since, other.since) {
            (0, 0) => return Stamp::NEW,
            (0, since) => (Stamp { since, ..self }, other),
            (since, 0) => (self, Stamp { since, ..other }),
            _ => (self, other),
        };
        let (n, m) = (u64::from(count), u64::from(more));
        let total = n + m;
        if total == 0 {
            return one;
        }
        let mean =
            |a: u32, b: u32| ((u64::from(a) * n + u64::from(b) * m + total / 2) / total) as u32;
        Stamp {
            milli: mean(one.milli, two.milli),
            since: mean(one.since, two.since),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use kbve_registry::item;

    fn day(days: f64) -> WorldTime {
        WorldTime::from_days(days)
    }

    #[test]
    fn a_tool_wears_by_use() {
        let axe = Wear::of(item::FELLING_AXE).expect("the felling axe wears");
        let mut worn = Worn::new(day(1.0));
        worn.used(&axe, axe.life as u32 - 1);
        assert!(!worn.ruined(&axe, Where::Worn, day(1.0)));
        worn.used(&axe, 1);
        assert!(worn.ruined(&axe, Where::Worn, day(1.0)));
    }

    #[test]
    fn a_row_silent_on_its_worn_rate_wears_as_fast_in_hand() {
        let meat = Wear::of(item::MEAT).unwrap();
        assert_eq!(meat.per_day_at(Where::Worn), meat.per_day_at(Where::Open));
    }

    #[test]
    fn meat_spoils_in_a_day_into_rotten_meat() {
        let meat = Wear::of(item::MEAT).expect("meat wears");
        assert_eq!(meat.spoils_into, Some(item::ROTTEN_MEAT));
        let worn = Worn::new(day(2.0));
        assert!((worn.left(&meat, Where::Open, day(2.5)) - 0.5).abs() < 1e-4);
        assert!(worn.ruined(&meat, Where::Open, day(3.0)));
    }

    #[test]
    fn what_keeps_it_slows_the_clock() {
        let meat = Wear::of(item::MEAT).unwrap();
        let worn = Worn::new(day(0.0));
        assert!(!worn.ruined(&meat, Where::Kept(0.25), day(3.9)));
        assert!(worn.ruined(&meat, Where::Kept(0.25), day(4.0)));
    }

    #[test]
    fn settling_changes_nothing_but_when() {
        let meat = Wear::of(item::MEAT).unwrap();
        let mut worn = Worn::new(day(0.0));
        let unsettled = worn.at(&meat, Where::Open, day(0.7));
        worn.settle(&meat, Where::Open, day(0.4));
        assert!((worn.at(&meat, Where::Open, day(0.7)) - unsettled).abs() < 1e-5);
        assert_eq!(worn.since, day(0.4));
    }

    #[test]
    fn a_clock_behind_the_settling_wears_nothing_back() {
        let meat = Wear::of(item::MEAT).unwrap();
        let mut worn = Worn::new(day(5.0));
        worn.settle(&meat, Where::Open, day(4.0));
        assert_eq!(worn, Worn::new(day(5.0)));
    }

    #[test]
    fn two_stacks_put_together_share_their_wear_by_count() {
        let meat = Wear::of(item::MEAT).unwrap();
        let stale = Worn::new(day(0.0));
        let fresh = Worn::new(day(0.5));
        let both = stale.merge(1, fresh, 3, &meat, Where::Open, day(0.5));
        assert!((both.wear - 0.125).abs() < 1e-5);
        assert_eq!(both.since, day(0.5));
    }

    #[test]
    fn a_row_without_a_wear_block_never_wears() {
        assert_eq!(Wear::of(item::DAISY), None);
        assert_eq!(Where::inside(item::DAISY), Where::Open);
    }
}
