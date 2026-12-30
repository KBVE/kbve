//! A place's slow figures: how many live there, how long its food would
//! last them, how many households are going without and the coins its
//! households hold. Read off its houses as they are settled, so a place
//! nobody is near has figures as stale as it is and right again the moment
//! it is looked at. What grows a place, empties it and sets the faction
//! wars on it reads these, never every body.

use crate::clock::WorldTime;
use crate::make::MEALS_A_DAY;
use crate::treasury::rate;

/// Days a household goes without before it leaves its house: the town
/// charter row's `leaves-after-<n>`.
pub fn leaves_after_days() -> f64 {
    rate("leaves-after-") as f64
}

/// Days a house a household left stands empty before another comes to it:
/// the town charter row's `stands-empty-<n>`.
pub fn stands_empty_days() -> f64 {
    rate("stands-empty-") as f64
}

/// Days an emptied place stands with nobody in it before a household
/// settles it again: the town charter row's `resettled-after-<n>`.
pub fn resettled_after_days() -> f64 {
    rate("resettled-after-") as f64
}

/// Days of food a place's households must hold for it to take one in: the
/// town charter row's `takes-in-food-<n>`.
pub fn takes_in_food_days() -> f64 {
    rate("takes-in-food-") as f64
}

/// Copper a place's households must hold, one with another, for it to take
/// one in: the town charter row's `takes-in-coins-<n>`.
pub fn takes_in_coins_each() -> u64 {
    rate("takes-in-coins-")
}

/// Days a place must thrive, without a break, before it grows a tier: the
/// town charter row's `grows-after-<n>`.
pub fn grows_after_days() -> f64 {
    rate("grows-after-") as f64
}

/// Days a grown place must wane, without a break, before it shrinks back a
/// tier: the town charter row's `shrinks-after-<n>`.
pub fn shrinks_after_days() -> f64 {
    rate("shrinks-after-") as f64
}

/// Days from one raid on the realm's towns to the next, none at nought: the
/// town charter row's `raided-every-<n>`.
pub fn raided_every_days() -> u64 {
    rate("raided-every-")
}

/// How many come on a raid: the town charter row's `raiders-<n>`.
pub fn raiders() -> usize {
    rate("raiders-") as usize
}

/// One household as it stands at a look.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Household {
    /// Who eats from its stores.
    pub eaters: u16,
    /// Meals in its stores.
    pub food: u32,
    /// Days it has gone without; none while fed.
    pub hungry_days: f64,
    /// Copper in its purse.
    pub coins: u64,
}

/// A place's figures as of `at`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Figures {
    /// When they were read.
    pub at: WorldTime,
    /// Everybody living there.
    pub people: u32,
    /// Everybody there now: its people less those away, with those come
    /// from elsewhere to work (`commute::present`).
    pub present: u32,
    /// Houses somebody lives in.
    pub households: u16,
    /// Houses standing empty.
    pub empty: u16,
    /// Households going without.
    pub hungry: u16,
    /// The longest any of them has.
    pub hungriest_days: f64,
    /// Days its people could eat from what its households hold.
    pub food_days: f64,
    /// Copper its households hold.
    pub coins: u64,
    /// Posts its watch keeps.
    pub posts: u16,
    /// Of them, kept now: a post is empty while the one sent to take it up
    /// is on their way.
    pub watch: u16,
}

impl Household {
    /// Whether it has gone without long enough to leave.
    pub fn leaves(&self) -> bool {
        self.eaters > 0 && self.hungry_days >= leaves_after_days()
    }
}

impl Figures {
    /// Summed over the households that live there; an empty house counts
    /// for nothing.
    pub fn of(households: impl IntoIterator<Item = Household>, at: WorldTime) -> Figures {
        let mut figures = Figures {
            at,
            ..Figures::default()
        };
        let mut food = 0u64;
        for house in households {
            if house.eaters == 0 {
                figures.empty = figures.empty.saturating_add(1);
                continue;
            }
            figures.people += u32::from(house.eaters);
            figures.households = figures.households.saturating_add(1);
            if house.hungry_days > 0.0 {
                figures.hungry = figures.hungry.saturating_add(1);
                figures.hungriest_days = figures.hungriest_days.max(house.hungry_days);
            }
            food += u64::from(house.food);
            figures.coins = figures.coins.saturating_add(house.coins);
        }
        figures.present = figures.people;
        if figures.people > 0 {
            figures.food_days = food as f64 / (f64::from(figures.people) * MEALS_A_DAY);
        }
        figures
    }

    /// Whether any of its households is going without.
    pub fn going_hungry(&self) -> bool {
        self.hungry > 0
    }

    /// Whether a household would come to an empty house there: nobody
    /// going without, food in hand and coin to spare.
    pub fn takes_in(&self) -> bool {
        self.households > 0
            && !self.going_hungry()
            && self.food_days >= takes_in_food_days()
            && self.coins >= u64::from(self.households) * takes_in_coins_each()
    }

    /// Whether it is outgrowing itself: every house lived in, and it would
    /// take another household in if it had a house to put it in.
    pub fn thrives(&self) -> bool {
        self.empty == 0 && self.takes_in()
    }

    /// Whether it is emptying: more of its houses stand empty than are
    /// lived in.
    pub fn wanes(&self) -> bool {
        self.empty > self.households
    }

    /// How many days a house must have stood empty for a household to come
    /// to it: a fed place's own draw, or an emptied place settled again
    /// from outside, since nobody there is left to draw anyone. None for a
    /// place that draws nobody.
    pub fn draws_after(&self) -> Option<f64> {
        match self.households {
            0 => Some(resettled_after_days()),
            _ if self.takes_in() => Some(stands_empty_days()),
            _ => None,
        }
    }
}

/// How long a place has thrived without a break, kept from one look at its
/// figures to the next.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Thriving {
    since: Option<WorldTime>,
}

impl Thriving {
    /// Its figures at a look, and whether it has now thrived long enough to
    /// grow. A look it does not thrive at starts it over.
    pub fn look(&mut self, figures: &Figures) -> bool {
        lasted(
            &mut self.since,
            figures.thrives(),
            figures.at,
            grows_after_days(),
        )
    }
}

/// How long a grown place has waned without a break, kept from one look at
/// its figures to the next.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Waning {
    since: Option<WorldTime>,
}

impl Waning {
    /// Its figures at a look, and whether it has now waned long enough to
    /// shrink. A look it does not wane at starts it over.
    pub fn look(&mut self, figures: &Figures) -> bool {
        lasted(
            &mut self.since,
            figures.wanes(),
            figures.at,
            shrinks_after_days(),
        )
    }
}

fn lasted(since: &mut Option<WorldTime>, holds: bool, at: WorldTime, days: f64) -> bool {
    if !holds {
        *since = None;
        return false;
    }
    let since = *since.get_or_insert(at);
    at.days() - since.days() >= days
}

#[cfg(test)]
mod tests {
    use super::*;

    fn house(eaters: u16, food: u32, hungry_days: f64, coins: u64) -> Household {
        Household {
            eaters,
            food,
            hungry_days,
            coins,
        }
    }

    #[test]
    fn a_place_is_the_sum_of_who_lives_in_it() {
        let at = WorldTime::from_days(4.0);
        let figures = Figures::of(
            [
                house(2, 8, 0.0, 30),
                house(4, 4, 1.5, 5),
                house(0, 40, 0.0, 100),
            ],
            at,
        );
        assert_eq!(figures.people, 6);
        assert_eq!(figures.households, 2, "an empty house was counted");
        assert_eq!(figures.hungry, 1);
        assert_eq!(figures.hungriest_days, 1.5);
        assert!(
            (figures.food_days - 1.0).abs() < 1e-9,
            "{}",
            figures.food_days
        );
        assert_eq!(figures.coins, 35);
        assert!(figures.going_hungry());
    }

    #[test]
    fn a_household_leaves_only_after_days_without() {
        let after = leaves_after_days();
        assert!(after > 0.0, "the charter sets no days");
        assert!(!house(3, 0, after - 0.1, 0).leaves());
        assert!(house(3, 0, after, 0).leaves());
        assert!(!house(0, 0, after * 2.0, 0).leaves());
    }

    #[test]
    fn a_fed_place_with_coin_to_spare_takes_a_household_in() {
        let at = WorldTime::from_days(4.0);
        let fed = |coins| Figures::of([house(2, 8, 0.0, coins), house(2, 8, 0.0, coins)], at);
        let each = takes_in_coins_each();
        assert!(fed(each).takes_in());
        assert!(!fed(each - 1).takes_in(), "a poor place");
        assert_eq!(fed(each).draws_after(), Some(stands_empty_days()));
        assert_eq!(fed(each - 1).draws_after(), None);
        let short = Figures::of([house(2, 1, 0.0, 100), house(2, 1, 0.0, 100)], at);
        assert!(!short.takes_in(), "a place with no food in hand");
        let hungry = Figures::of([house(2, 8, 0.0, 100), house(2, 8, 0.5, 100)], at);
        assert!(!hungry.takes_in(), "a place going without");
        assert!(!Figures::of([], at).takes_in(), "an empty place");
    }

    #[test]
    fn an_emptied_place_is_settled_again_from_outside() {
        let emptied = Figures::of([house(0, 0, 0.0, 0)], WorldTime::from_days(9.0));
        assert_eq!(emptied.draws_after(), Some(resettled_after_days()));
        assert!(resettled_after_days() > stands_empty_days());
    }

    #[test]
    fn a_full_place_that_thrives_without_a_break_grows() {
        let after = grows_after_days();
        assert!(after > 0.0, "the charter sets no days");
        let each = takes_in_coins_each();
        let full = |day: f64| {
            Figures::of(
                [house(2, 8, 0.0, each), house(2, 8, 0.0, each)],
                WorldTime::from_days(day),
            )
        };
        let room = |day: f64| {
            Figures::of(
                [house(2, 8, 0.0, each), house(0, 0, 0.0, 0)],
                WorldTime::from_days(day),
            )
        };
        assert!(full(1.0).thrives());
        assert!(!room(1.0).thrives(), "a place with a house to spare");

        let mut waning = Waning::default();
        let back = shrinks_after_days();
        assert!(back > 0.0, "the charter sets no days");
        let empty = |day: f64| {
            Figures::of(
                [
                    house(2, 8, 0.0, each),
                    house(0, 0, 0.0, 0),
                    house(0, 0, 0.0, 0),
                ],
                WorldTime::from_days(day),
            )
        };
        assert!(!room(1.0).wanes(), "as many lived in as empty");
        assert!(!waning.look(&empty(1.0)));
        assert!(!waning.look(&empty(1.0 + back - 0.1)));
        assert!(waning.look(&empty(1.0 + back)));
        let mut broken = Waning::default();
        assert!(!broken.look(&empty(1.0)));
        assert!(!broken.look(&full(2.0)));
        assert!(!broken.look(&empty(1.0 + back)), "waned with a break");

        let mut thriving = Thriving::default();
        assert!(!thriving.look(&full(1.0)));
        assert!(!thriving.look(&full(1.0 + after - 0.1)));
        assert!(thriving.look(&full(1.0 + after)));

        let mut broken = Thriving::default();
        assert!(!broken.look(&full(1.0)));
        assert!(!broken.look(&room(2.0)));
        assert!(
            !broken.look(&full(1.0 + after)),
            "grew through a lean spell"
        );
        assert!(broken.look(&full(1.0 + 2.0 * after)));
    }

    #[test]
    fn nobody_living_there_is_nothing_to_feed() {
        let figures = Figures::of([], WorldTime::from_days(1.0));
        assert_eq!((figures.people, figures.food_days), (0, 0.0));
        assert!(!figures.going_hungry());
    }
}
