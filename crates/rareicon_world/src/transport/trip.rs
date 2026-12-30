//! A body's journey from one place to another, as a schedule on the clock: on
//! foot to a tower, the ships that take it where it is going -- changing at a
//! tower where no one route joins the two ends -- and on foot again from the
//! last tower. Where it is at any hour is worked out, never
//! walked, so a traveller crossing country nobody is near costs nothing and is
//! where it should be the moment somebody arrives.

use std::cell::RefCell;

use bevy_math::Vec2;

use super::airship::{self, Ship};
use super::passage::{self, Leg};
use crate::WorldTime;
use crate::memo;
use crate::structures::{self, Storey};

/// How much further than the crow flies a body walks between two places.
const DETOUR: f32 = 1.3;

/// The most ships one journey changes onto.
pub const MOST_RIDES: usize = 4;

/// Plans [`Trip::plan`] keeps a thread, past which it starts again.
const PLANS_KEPT: usize = 1024;

type TripKey = [u64; 4];

thread_local! {
    static PLANS: RefCell<memo::TileMap<TripKey, Plan>> = RefCell::new(memo::TileMap::default());
}

static PLANS_SHARED: memo::Shared<TripKey, Plan> = memo::Shared::new(PLANS_KEPT * 4);

#[cfg(test)]
thread_local! {
    /// Every plan on this thread worked out afresh: for a test to hold the
    /// keeping to.
    pub(crate) static READ_THROUGH: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

fn read_through() -> bool {
    #[cfg(test)]
    return READ_THROUGH.get();
    #[cfg(not(test))]
    false
}

/// One journey from one place to another.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Trip {
    /// Where it sets out from.
    pub from: Vec2,
    /// Where it is going.
    pub to: Vec2,
    /// When it sets out.
    pub set_out: WorldTime,
    /// World units a second on foot.
    pub pace: f32,
}

/// One ship taken on a journey, from one tower to another.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ride {
    /// The dock it boards at.
    pub board: usize,
    /// The dock it gets off at.
    pub alight: usize,
    /// The ship it rides.
    pub ship: Ship,
    /// When it reaches the tower it boards at: on foot for the first ride,
    /// off the last ship for any other.
    pub at_tower: WorldTime,
    /// When it goes aboard: the ship's tying up, or its own coming.
    pub boards: WorldTime,
    /// When the ship ties up where it gets off.
    pub lands: WorldTime,
}

/// How a trip goes, worked out once when it is set: on foot to a tower, the
/// ships in the order taken, and on foot again. No ships is on foot the whole
/// way.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Plan {
    /// The first `None` ends them.
    rides: [Option<Ride>; MOST_RIDES],
    /// When it gets there.
    pub arrives: WorldTime,
}

impl Plan {
    /// When the trip ends.
    pub fn arrives(&self) -> WorldTime {
        self.arrives
    }

    /// The ships taken, in order.
    pub fn rides(&self) -> impl Iterator<Item = Ride> + '_ {
        self.rides.iter().map_while(|ride| *ride)
    }

    /// The ride being taken or waited for at `now`: the first not yet landed,
    /// else the last.
    pub fn ride_at(&self, now: WorldTime) -> Option<Ride> {
        self.rides()
            .find(|ride| now.elapsed < ride.lands.elapsed)
            .or_else(|| self.rides().last())
    }
}

/// Where a traveller is and what it is doing.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Stage {
    /// On foot toward `toward`.
    Walking {
        /// Where it is.
        at: Vec2,
        /// Where this stretch on foot ends.
        toward: Vec2,
    },
    /// On a tower's deck for its ship.
    Waiting {
        /// The tower's dock.
        dock: usize,
        /// Where it stands.
        at: Vec2,
    },
    /// Aboard a ship.
    Aboard {
        /// The ship.
        ship: Ship,
        /// Where on its deck.
        at: Vec2,
    },
    /// There.
    Arrived {
        /// Where it ended.
        at: Vec2,
    },
}

impl Stage {
    /// Where the traveller is.
    pub fn at(&self) -> Vec2 {
        match *self {
            Stage::Walking { at, .. }
            | Stage::Waiting { at, .. }
            | Stage::Aboard { at, .. }
            | Stage::Arrived { at } => at,
        }
    }

    /// What it stands on.
    pub fn storey(&self) -> Storey {
        match self {
            Stage::Waiting { .. } => Storey::DECK,
            Stage::Aboard { .. } => Storey::ABOARD,
            _ => Storey::GROUND,
        }
    }
}

impl Trip {
    fn walk(&self, from: Vec2, to: Vec2) -> f64 {
        f64::from(from.distance(to) * DETOUR / self.pace.max(1.0))
    }

    /// The quickest way: on foot, or by whichever ships get it there soonest.
    /// Kept for every thread, as a commuter's is asked every tick of its day;
    /// not while the docks are being placed, when it would go without them.
    pub fn plan(&self) -> Plan {
        if super::stations::placing() || read_through() {
            return self.worked_out();
        }
        let key = [
            u64::from(self.from.x.to_bits()) << 32 | u64::from(self.from.y.to_bits()),
            u64::from(self.to.x.to_bits()) << 32 | u64::from(self.to.y.to_bits()),
            self.set_out.elapsed.to_bits(),
            u64::from(self.pace.to_bits()),
        ];
        PLANS_SHARED.recall(&PLANS, PLANS_KEPT, key, || self.worked_out())
    }

    /// [`Self::plan`] worked out afresh, never kept.
    ///
    /// Earliest arrival over the docks: each is reached on foot from the start
    /// or off a ship, and from each the next ship of every route calling there
    /// is taken to every later stop. Docks are few, so every one is weighed.
    pub fn worked_out(&self) -> Plan {
        let walk = Plan {
            rides: [None; MOST_RIDES],
            arrives: after(self.set_out, self.walk(self.from, self.to)),
        };
        let towers: Vec<Vec2> = structures::all().map(|tower| tower.stands).collect();
        let mut reached: Vec<Option<Reached>> = towers
            .iter()
            .map(|tower| {
                Some(Reached {
                    at: after(self.set_out, self.walk(self.from, *tower)),
                    rides: [None; MOST_RIDES],
                    taken: 0,
                    settled: false,
                })
            })
            .collect();
        let mut best = walk;
        while let Some(here) = earliest_unsettled(&reached) {
            let Some(label) = reached[here].as_mut() else {
                break;
            };
            label.settled = true;
            let label = *label;
            if label.at.elapsed >= best.arrives().elapsed {
                break;
            }
            if label.taken > 0 {
                let arrives = after(label.at, self.walk(towers[here], self.to));
                if arrives.elapsed < best.arrives().elapsed {
                    best = Plan {
                        rides: label.rides,
                        arrives,
                    };
                }
            }
            if label.taken == MOST_RIDES {
                continue;
            }
            for route in 0..airship::routes().len() as u8 {
                if !airship::calls_at(route, here) {
                    continue;
                }
                let leg = Leg {
                    from: Some(here),
                    to: None,
                    route,
                };
                let Some((ship, call)) = passage::next_ship(leg, here, label.at) else {
                    continue;
                };
                let boards = WorldTime {
                    elapsed: call.ties.elapsed.max(label.at.elapsed),
                };
                for (there, known) in reached.iter_mut().enumerate() {
                    if there == here || !airship::calls_at(route, there) {
                        continue;
                    }
                    let Some(lands) = airship::call(ship, there, boards).map(|call| call.ties)
                    else {
                        continue;
                    };
                    if known.is_some_and(|known| known.at.elapsed <= lands.elapsed) {
                        continue;
                    }
                    let mut rides = label.rides;
                    rides[label.taken] = Some(Ride {
                        board: here,
                        alight: there,
                        ship,
                        at_tower: label.at,
                        boards,
                        lands,
                    });
                    *known = Some(Reached {
                        at: lands,
                        rides,
                        taken: label.taken + 1,
                        settled: false,
                    });
                }
            }
        }
        best
    }

    /// Where the traveller is at `now` by `plan`.
    pub fn stage(&self, plan: &Plan, now: WorldTime) -> Stage {
        let walked = |from: Vec2, to: Vec2, began: WorldTime, ends: WorldTime| {
            let span = (ends.elapsed - began.elapsed).max(1e-6);
            let done = ((now.elapsed - began.elapsed) / span).clamp(0.0, 1.0) as f32;
            Stage::Walking {
                at: from.lerp(to, done),
                toward: to,
            }
        };
        if now.elapsed >= plan.arrives().elapsed {
            return Stage::Arrived { at: self.to };
        }
        let mut on_foot_from = (self.from, self.set_out);
        for ride in plan.rides() {
            let (Some(from_tower), Some(to_tower)) = (tower(ride.board), tower(ride.alight)) else {
                return Stage::Arrived { at: self.to };
            };
            if now.elapsed < ride.at_tower.elapsed {
                return walked(on_foot_from.0, from_tower, on_foot_from.1, ride.at_tower);
            }
            if now.elapsed < ride.boards.elapsed {
                return Stage::Waiting {
                    dock: ride.board,
                    at: from_tower,
                };
            }
            if now.elapsed < ride.lands.elapsed {
                return Stage::Aboard {
                    ship: ride.ship,
                    at: airship::deck(ride.ship, now).middle,
                };
            }
            on_foot_from = (to_tower, ride.lands);
        }
        walked(on_foot_from.0, self.to, on_foot_from.1, plan.arrives())
    }
}

/// The soonest a search has got to one dock, and how.
#[derive(Clone, Copy)]
struct Reached {
    at: WorldTime,
    rides: [Option<Ride>; MOST_RIDES],
    taken: usize,
    settled: bool,
}

fn earliest_unsettled(reached: &[Option<Reached>]) -> Option<usize> {
    reached
        .iter()
        .enumerate()
        .filter_map(|(dock, label)| {
            label
                .filter(|label| !label.settled)
                .map(|label| (dock, label))
        })
        .min_by(|a, b| a.1.at.elapsed.total_cmp(&b.1.at.elapsed))
        .map(|(dock, _)| dock)
}

/// Where a body sent to `to` sets out from: the foot of the nearest city's
/// tower further than `beyond` from it, so a place is never sent its own;
/// else of the nearest tower that far, where there is no city.
pub fn muster(to: Vec2, beyond: f32) -> Option<Vec2> {
    let far = |stands: Vec2| stands.distance(to) > beyond;
    let nearest = |cities: bool| {
        structures::all()
            .enumerate()
            .filter(|(dock, tower)| far(tower.stands) && (!cities || airship::is_city(*dock)))
            .min_by(|a, b| {
                a.1.stands
                    .distance_squared(to)
                    .total_cmp(&b.1.stands.distance_squared(to))
            })
            .map(|(_, tower)| tower.boarding())
    };
    nearest(true).or_else(|| nearest(false))
}

fn after(time: WorldTime, seconds: f64) -> WorldTime {
    WorldTime {
        elapsed: time.elapsed + seconds,
    }
}

fn tower(dock: usize) -> Option<Vec2> {
    structures::all().nth(dock).map(|tower| tower.stands)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sheet::WALK_SPEED;

    fn trip(from: Vec2, to: Vec2) -> Trip {
        Trip {
            from,
            to,
            set_out: WorldTime { elapsed: 100.0 },
            pace: WALK_SPEED,
        }
    }

    /// Two towers a route joins, the furthest apart of any such pair, so the
    /// ride beats walking.
    fn far_towers() -> (Vec2, Vec2) {
        let towers: Vec<Vec2> = structures::all().map(|tower| tower.stands).collect();
        let mut best = (Vec2::ZERO, Vec2::ZERO, 0.0);
        for route in 0..airship::routes().len() {
            for (a, from) in towers.iter().enumerate() {
                for (b, to) in towers.iter().enumerate() {
                    let joined =
                        airship::calls_at(route as u8, a) && airship::calls_at(route as u8, b);
                    let apart = from.distance(*to);
                    if a != b && joined && apart > best.2 {
                        best = (*from, *to, apart);
                    }
                }
            }
        }
        (best.0, best.1)
    }

    #[test]
    fn a_replacement_is_sent_from_a_city_never_its_own_place() {
        let rareford = airship::docks()[airship::dock("rareford")].stands;
        let near_rareford = rareford + Vec2::X * 100.0;
        let from = muster(near_rareford, 2000.0).expect("somewhere to send from");
        assert!(from.distance(near_rareford) > 2000.0);
        let elsewhere = structures::all()
            .map(|tower| tower.stands)
            .find(|stands| stands.distance(rareford) > 4000.0)
            .expect("a tower far from Rareford");
        let sent = muster(elsewhere, 200.0).expect("somewhere to send from");
        assert!(
            structures::all()
                .enumerate()
                .any(|(dock, tower)| tower.boarding() == sent && airship::is_city(dock)),
            "sent from a tower that is not a city's"
        );
    }

    #[test]
    fn a_short_trip_is_walked() {
        let from = Vec2::new(1000.0, 1000.0);
        let trip = trip(from, from + Vec2::X * 64.0);
        assert_eq!(trip.plan().rides().count(), 0);
    }

    #[test]
    fn a_long_trip_rides_and_gets_there_sooner_than_walking() {
        let (a, b) = far_towers();
        let trip = trip(a + Vec2::Y * 200.0, b + Vec2::Y * 200.0);
        let plan = trip.plan();
        assert!(plan.rides().next().is_some(), "walked {plan:?}");
        in_order(&trip, &plan);
        let walking = trip.walk(trip.from, trip.to);
        assert!(plan.arrives().elapsed - trip.set_out.elapsed < walking);
    }

    /// Each ride after the one before it, each landing before the next boards,
    /// and each boarding where the last got off.
    fn in_order(trip: &Trip, plan: &Plan) {
        let mut was = trip.set_out;
        let mut off_at = None;
        for ride in plan.rides() {
            assert!(was.elapsed <= ride.at_tower.elapsed, "{plan:?}");
            assert!(ride.at_tower.elapsed <= ride.boards.elapsed, "{plan:?}");
            assert!(ride.boards.elapsed < ride.lands.elapsed, "{plan:?}");
            if let Some(off_at) = off_at {
                assert_eq!(ride.board, off_at, "changed ship at another tower");
            }
            assert!(airship::calls_at(ride.ship.route, ride.board));
            assert!(airship::calls_at(ride.ship.route, ride.alight));
            was = ride.lands;
            off_at = Some(ride.alight);
        }
        assert!(was.elapsed <= plan.arrives().elapsed);
    }

    /// Two towers no one route joins are still a journey by ship: off one at a
    /// tower both routes call at, and onto the other.
    #[test]
    fn towers_no_route_joins_are_reached_by_changing_ship() {
        let towers: Vec<Vec2> = structures::all().map(|tower| tower.stands).collect();
        let routes = airship::routes().len() as u8;
        let joined = |a: usize, b: usize| {
            (0..routes).any(|route| airship::calls_at(route, a) && airship::calls_at(route, b))
        };
        // The pair where the end is furthest from any tower one ship from the
        // start reaches, so riding one ship and walking the rest is the slow way.
        let short_of = |a: usize, b: usize| {
            (0..towers.len())
                .filter(|near| joined(a, *near))
                .map(|near| towers[near].distance(towers[b]))
                .fold(f32::INFINITY, f32::min)
        };
        // Tried in that order until one is best ridden by a change: which
        // pair that is moves whenever the docks do, and the first by the
        // measure can still be quicker walked from one ship's last call.
        let mut pairs: Vec<(usize, usize)> = (0..towers.len())
            .flat_map(|a| (0..towers.len()).map(move |b| (a, b)))
            .filter(|(a, b)| a != b && !joined(*a, *b))
            .collect();
        assert!(
            !pairs.is_empty(),
            "every pair of towers shares a route, so nothing to change at"
        );
        pairs.sort_by(|x, y| short_of(y.0, y.1).total_cmp(&short_of(x.0, x.1)));
        let (trip, plan) = pairs
            .into_iter()
            .map(|(a, b)| trip(towers[a] + Vec2::Y * 200.0, towers[b] + Vec2::Y * 200.0))
            .map(|trip| {
                let plan = trip.plan();
                (trip, plan)
            })
            // A change is waited for on the tower, to the second the walk is sampled at.
            .find(|(_, plan)| {
                plan.rides().count() >= 2
                    && plan
                        .rides()
                        .skip(1)
                        .any(|ride| ride.boards.elapsed - ride.at_tower.elapsed >= 2.0)
            })
            .expect("no two towers apart are best reached by changing ship");
        in_order(&trip, &plan);
        let mut now = trip.set_out;
        let mut waited_between = false;
        while now.elapsed <= plan.arrives().elapsed {
            if let Stage::Waiting { dock, .. } = trip.stage(&plan, now) {
                waited_between |= plan.rides().skip(1).any(|ride| ride.board == dock);
            }
            now.elapsed += 1.0;
        }
        assert!(waited_between, "never stood on the tower it changed at");
    }

    /// Every stage is where the world has it: aboard, on the ship's deck as
    /// the timetable flies it; waiting, on the tower it boards at.
    #[test]
    fn a_traveller_is_where_its_stage_says_all_the_way() {
        let (a, b) = far_towers();
        let trip = trip(a + Vec2::Y * 200.0, b + Vec2::Y * 200.0);
        let plan = trip.plan();
        let mut now = trip.set_out;
        let mut seen = [false; 4];
        while now.elapsed <= plan.arrives().elapsed + 1.0 {
            let stage = trip.stage(&plan, now);
            match stage {
                Stage::Walking { .. } => seen[0] = true,
                Stage::Waiting { dock, at } => {
                    seen[1] = true;
                    assert!(passage::at_tower(dock, at));
                }
                Stage::Aboard { ship, at } => {
                    seen[2] = true;
                    assert_eq!(airship::aboard(at, now), Some(ship));
                }
                Stage::Arrived { at } => {
                    seen[3] = true;
                    assert_eq!(at, trip.to);
                }
            }
            now.elapsed += 1.0;
        }
        assert!(seen[0] && seen[2] && seen[3], "stages seen {seen:?}");
    }
}
