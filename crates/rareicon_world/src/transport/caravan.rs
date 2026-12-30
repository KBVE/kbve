//! Merchants who travel between the realm's cities, on foot and by ship, on a
//! timetable of their own.
//!
//! One caravan for each pair of cities next to each other on the royal round,
//! so the world grows them as it grows its cities. Where a caravan is at any
//! hour is its [`Trip`]'s stage, worked out on the clock: a caravan nobody is
//! near is nowhere but the timetable, and is where it should be the moment
//! somebody arrives.

use std::cell::RefCell;
use std::collections::HashMap;

use bevy_math::Vec2;
use once_cell::race::OnceBox;

use super::airship;
use super::trip::{Plan, Stage, Trip};
use crate::WorldTime;
use crate::clock::DAY_SECONDS;
use crate::structures;

/// Bodies in one caravan: the merchant who leads it and the porters behind.
pub const MEMBERS: u8 = 3;

/// Seconds from one setting out to the next, ends taking turns: time enough
/// for the longest ride the realm has and a day's trading at its end.
const PERIOD: f64 = 2.0 * DAY_SECONDS;

/// The share of a day into each period a caravan sets out, before each
/// caravan's own spread: mid-morning.
const SETS_OUT: f64 = 0.35;

/// Plans kept per thread. Two legs a caravan are wanted at once at most.
const KEPT: usize = 64;

/// One caravan: the docks it goes between and when.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Caravan {
    /// Its place in [`caravans`].
    pub id: u16,
    /// The two cities' docks, the first the one it first sets out from.
    pub ends: [usize; 2],
    /// Seconds after the period's start it sets out.
    sets_out: f64,
    /// World units a second on foot.
    pub pace: f32,
}

/// Every caravan in the realm.
pub fn caravans() -> &'static [Caravan] {
    static ALL: OnceBox<Vec<Caravan>> = OnceBox::new();
    ALL.get_or_init(|| Box::new(world_caravans()))
}

fn world_caravans() -> Vec<Caravan> {
    let Some(round) = airship::routes().first() else {
        return Vec::new();
    };
    let cities: Vec<usize> = round
        .stops
        .iter()
        .map(|row| airship::dock(row))
        .filter(|dock| airship::is_city(*dock))
        .collect();
    if cities.len() < 2 {
        return Vec::new();
    }
    // Round the loop, the last back to the first, but a pair of two only once.
    let pairs = match cities.len() {
        2 => 1,
        n => n,
    };
    (0..pairs)
        .map(|at| {
            let id = at as u16;
            Caravan {
                id,
                ends: [cities[at], cities[(at + 1) % cities.len()]],
                sets_out: (SETS_OUT + spread(id)) * DAY_SECONDS,
                pace: crate::sheet::WALK_SPEED,
            }
        })
        .collect()
}

/// A share of a day, so caravans do not all set out on one stroke.
fn spread(id: u16) -> f64 {
    f64::from(crate::noise::hash(bevy_math::IVec2::new(i32::from(id), 9311)) % 1000) / 4000.0
}

impl Caravan {
    /// Where it trades at dock `end`: the foot of that city's tower.
    pub fn market(&self, end: usize) -> Vec2 {
        structures::all()
            .nth(self.ends[end])
            .map_or(Vec2::ZERO, |tower| tower.boarding())
    }

    /// Its `leg`th journey: from one end to the other, the ends taking turns.
    pub fn trip(&self, leg: i64) -> Trip {
        let from = leg.rem_euclid(2) as usize;
        Trip {
            from: self.market(from),
            to: self.market(1 - from),
            set_out: WorldTime {
                elapsed: leg as f64 * PERIOD + self.sets_out,
            },
            pace: self.pace,
        }
    }

    /// How its `leg`th journey goes, worked out once.
    pub fn plan(&self, leg: i64) -> Plan {
        thread_local! {
            static PLANS: RefCell<HashMap<(u16, i64), Plan>> = RefCell::new(HashMap::new());
        }
        let key = (self.id, leg);
        if let Some(plan) = PLANS.with_borrow(|plans| plans.get(&key).copied()) {
            return plan;
        }
        let plan = self.trip(leg).plan();
        PLANS.with_borrow_mut(|plans| {
            if plans.len() >= KEPT {
                plans.clear();
            }
            plans.insert(key, plan);
        });
        plan
    }

    /// The journey under way at `now`, or the last one ended: one that ran
    /// past the next setting out is finished before the next begins.
    pub fn leg(&self, now: WorldTime) -> i64 {
        let leg = ((now.elapsed - self.sets_out) / PERIOD).floor() as i64;
        match now.elapsed < self.plan(leg - 1).arrives().elapsed {
            true => leg - 1,
            false => leg,
        }
    }

    /// Where it is at `now`, and on which journey.
    pub fn stage(&self, now: WorldTime) -> (i64, Stage) {
        let leg = self.leg(now);
        let trip = self.trip(leg);
        (leg, trip.stage(&self.plan(leg), now))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_caravan_goes_between_two_cities() {
        assert!(!caravans().is_empty(), "the realm has no caravans");
        for caravan in caravans() {
            assert_ne!(caravan.ends[0], caravan.ends[1]);
            assert!(caravan.ends.iter().all(|end| airship::is_city(*end)));
        }
    }

    /// A caravan sets out from one end and gets to the other before it sets
    /// out again, and the next journey starts where the last one ended.
    #[test]
    fn a_caravan_goes_to_and_fro() {
        let ridden = caravans()
            .iter()
            .filter(|caravan| caravan.plan(0).rides().next().is_some())
            .count();
        assert!(
            ridden > 0,
            "no caravan of {} takes a ship",
            caravans().len()
        );
        for caravan in caravans() {
            for leg in 0..4 {
                let plan = caravan.plan(leg);
                let next = caravan.trip(leg + 1);
                assert!(
                    plan.arrives().elapsed <= next.set_out.elapsed + PERIOD,
                    "caravan {} leg {leg} takes more than two periods",
                    caravan.id
                );
                assert_eq!(caravan.trip(leg).to, next.from);
            }
        }
    }

    /// Where it is never jumps: every second of two journeys, it is a short
    /// step from where it was the second before, or on a ship that carried it.
    #[test]
    fn a_caravan_is_never_in_two_places_at_once() {
        let caravan = caravans()[0];
        let start = caravan.trip(3).set_out.elapsed - 10.0;
        let mut was = caravan.stage(WorldTime { elapsed: start }).1;
        let mut second = start;
        while second < start + 2.0 * PERIOD {
            second += 1.0;
            let now = caravan.stage(WorldTime { elapsed: second }).1;
            let jump = now.at().distance(was.at());
            let carried =
                matches!(now, Stage::Aboard { .. }) || matches!(was, Stage::Aboard { .. });
            assert!(
                carried
                    || jump < caravan.pace * 2.0 + 1.0
                    || matches!(now, Stage::Waiting { .. }) != matches!(was, Stage::Waiting { .. }),
                "jumped {jump} at {second}: {was:?} to {now:?}"
            );
            was = now;
        }
    }
}
