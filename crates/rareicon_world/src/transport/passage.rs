//! Getting from one tower to another by airship, for a body nobody steers: a
//! follower left behind by its leader's ship, and later a merchant between
//! towns. One rule for all of them, read off the timetable as the ships are,
//! so none of them ever runs after a ship in the air.

use bevy_math::Vec2;

use super::airship::{self, Ship};
use crate::WorldTime;
use crate::structures::{self, Storey};

/// Seconds before a ship casts off after which nobody new sets out for its
/// gangway: half way along it when the ship goes is a body left on the plank.
pub const LAST_CALL: f64 = 8.0;

/// World units from a tower's middle within which a body on the ground has
/// got there.
const AT_THE_TOWER: f32 = 12.0 * crate::TILE_SIZE as f32;

/// One ride wanted: from a tower, to a tower, on whatever ship goes there.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Leg {
    /// The dock to board at; `None` for whichever serves the leg nearest.
    pub from: Option<usize>,
    /// The dock to get off at; `None` while it is not known yet -- a leader
    /// still aboard -- and then wherever ships of `route` go.
    pub to: Option<usize>,
    /// The route its leader took, which is all there is to go on while `to`
    /// is unknown.
    pub route: u8,
}

impl Leg {
    /// Whether `ship` takes a body on this leg where it is going.
    pub fn serves(self, ship: Ship) -> bool {
        match self.to {
            Some(to) => airship::calls_at(ship.route, to),
            None => ship.route == self.route,
        }
    }

    /// Whether a body could board at dock `dock` for this leg.
    fn boards_at(self, dock: usize) -> bool {
        match self.to {
            Some(to) => {
                dock != to
                    && airship::routes().iter().enumerate().any(|(route, _)| {
                        airship::calls_at(route as u8, dock) && airship::calls_at(route as u8, to)
                    })
            }
            None => airship::calls_at(self.route, dock),
        }
    }
}

/// What a body on a leg does next.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Fare {
    /// Stays aboard `ship`.
    Ride(Ship),
    /// Goes aboard `ship`, tied up at its tower with time to spare.
    Board(Ship),
    /// Gets off onto the deck of dock `dock`'s tower.
    Alight(usize),
    /// Goes up onto dock `dock`'s deck and waits there for a ship.
    Wait(usize),
    /// Off at the leg's end.
    Arrived,
}

/// What a body at `at` on `storey` does at `now` about `leg`.
pub fn fare(leg: Leg, at: Vec2, storey: Storey, now: WorldTime) -> Fare {
    if storey == Storey::ABOARD
        && let Some(ship) = airship::aboard(at, now)
    {
        return match airship::course(ship, now).docked {
            Some(dock) if leg.to == Some(dock) => Fare::Alight(dock),
            Some(dock) if !leg.serves(ship) => Fare::Alight(dock),
            _ => Fare::Ride(ship),
        };
    }
    if storey != Storey::ABOARD
        && let Some(to) = leg.to
        && at_tower(to, at)
    {
        return Fare::Arrived;
    }
    // On a gangway the plank's own tower, wherever the leg said: that is
    // where the body is, and a ship there may well serve.
    let here = match storey == Storey::ABOARD {
        true => nearest_tower(at),
        false => None,
    }
    .or(leg.from)
    .or_else(|| standing_at(at).filter(|dock| leg.boards_at(*dock)))
    .or_else(|| nearest_boarding(leg, at));
    let Some(here) = here else {
        return Fare::Arrived;
    };
    // On the plank at the end of the leg: off, not back aboard the ship it
    // came on, which calls where it is going because it is there.
    if leg.to == Some(here) {
        return Fare::Alight(here);
    }
    let on_the_plank = storey == Storey::ABOARD;
    let spare = match on_the_plank {
        true => 1.0,
        false => LAST_CALL,
    };
    airship::tied(here, now)
        .map(|(ship, _)| ship)
        .find(|ship| {
            leg.serves(*ship)
                && airship::call(*ship, here, now)
                    .is_some_and(|call| call.casts_off.elapsed - now.elapsed > spare)
        })
        .map_or(Fare::Wait(here), Fare::Board)
}

/// The next ship that will take a body waiting at dock `dock` on `leg`, and
/// when it ties up there.
pub fn next_ship(leg: Leg, dock: usize, now: WorldTime) -> Option<(Ship, airship::Call)> {
    airship::ships()
        .filter(|ship| leg.serves(*ship))
        .filter_map(|ship| airship::call(ship, dock, now).map(|call| (ship, call)))
        .filter(|(_, call)| call.casts_off.elapsed - now.elapsed > LAST_CALL)
        .min_by(|a, b| a.1.ties.elapsed.total_cmp(&b.1.ties.elapsed))
}

/// Whether `at` is at dock `dock`'s tower: on its deck or in its house, or
/// on the ground at its foot.
pub fn at_tower(dock: usize, at: Vec2) -> bool {
    structures::all().nth(dock).is_some_and(|tower| {
        let (low, high) = tower.core_rect();
        at.cmpge(low).all() && at.cmple(high).all() || tower.stands.distance(at) < AT_THE_TOWER
    })
}

/// The dock whose tower `at` is in or at the foot of.
fn standing_at(at: Vec2) -> Option<usize> {
    (0..airship::docks().len()).find(|dock| at_tower(*dock, at))
}

fn nearest_tower(at: Vec2) -> Option<usize> {
    structures::all()
        .enumerate()
        .min_by(|a, b| {
            a.1.stands
                .distance_squared(at)
                .total_cmp(&b.1.stands.distance_squared(at))
        })
        .map(|(dock, _)| dock)
}

fn nearest_boarding(leg: Leg, at: Vec2) -> Option<usize> {
    structures::all()
        .enumerate()
        .filter(|(dock, _)| leg.boards_at(*dock))
        .min_by(|a, b| {
            a.1.stands
                .distance_squared(at)
                .total_cmp(&b.1.stands.distance_squared(at))
        })
        .map(|(dock, _)| dock)
}

/// Where a body taking `fare` walks to, put as [`structures::way_to_on`]
/// asks it: a place, the point it is beside, and that point's storey. `slot`
/// spreads several waiting at one tower so they do not stand in a heap.
pub fn way(fare: Fare, at: Vec2, slot: u8, now: WorldTime) -> Option<(Vec2, Vec2, Storey)> {
    let deck = |dock: usize| {
        structures::all().nth(dock).map(|tower| {
            let place = crate::line::station(tower.stands, usize::from(slot));
            (place, tower.stands, Storey::DECK)
        })
    };
    match fare {
        Fare::Ride(_) => Some((at, at, Storey::ABOARD)),
        Fare::Board(ship) => {
            let middle = airship::deck(ship, now).middle;
            Some((middle, middle, Storey::ABOARD))
        }
        Fare::Alight(dock) | Fare::Wait(dock) => deck(dock),
        Fare::Arrived => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FIRST: Ship = Ship { route: 0, nth: 0 };

    /// The first ship's first stop, and a time it is tied up there with the
    /// whole hold ahead of it.
    fn tied_up() -> (usize, WorldTime) {
        let mut time = WorldTime { elapsed: 0.0 };
        loop {
            if let Some(dock) = airship::course(FIRST, time).docked {
                let call = airship::call(FIRST, dock, time).expect("it calls where it is");
                return (dock, call.ties);
            }
            time.elapsed += 1.0;
        }
    }

    #[test]
    fn a_call_is_the_stay_the_ship_is_seen_making() {
        let (dock, ties) = tied_up();
        let call = airship::call(FIRST, dock, ties).expect("a call");
        assert_eq!(call.ties, ties);
        let before = WorldTime {
            elapsed: call.ties.elapsed - 0.5,
        };
        let last = WorldTime {
            elapsed: call.casts_off.elapsed - 0.5,
        };
        let after = WorldTime {
            elapsed: call.casts_off.elapsed + 0.5,
        };
        assert_ne!(airship::course(FIRST, before).docked, Some(dock));
        assert_eq!(airship::course(FIRST, last).docked, Some(dock));
        assert_ne!(airship::course(FIRST, after).docked, Some(dock));
        let next = airship::call(FIRST, dock, after).expect("it comes round again");
        assert!(next.ties.elapsed > after.elapsed);
        assert_eq!(airship::course(FIRST, next.ties).docked, Some(dock));
    }

    #[test]
    fn a_body_at_the_tower_boards_a_ship_with_time_to_spare_and_waits_for_one_without() {
        let (dock, ties) = tied_up();
        let tower = structures::all().nth(dock).expect("its tower");
        let leg = Leg {
            from: Some(dock),
            to: None,
            route: FIRST.route,
        };
        assert!(matches!(
            fare(leg, tower.stands, Storey::DECK, ties),
            Fare::Board(ship) if ship.route == FIRST.route
        ));
        let late = WorldTime {
            elapsed: ties.elapsed + airship::HOLD - LAST_CALL / 2.0,
        };
        assert!(
            !matches!(fare(leg, tower.stands, Storey::DECK, late), Fare::Board(ship) if ship == FIRST),
            "it set out for a gangway the ship is about to leave"
        );
    }

    #[test]
    fn a_body_in_the_air_rides_and_gets_off_where_it_is_going() {
        let (dock, ties) = tied_up();
        let flying = WorldTime {
            elapsed: ties.elapsed + airship::HOLD + 5.0,
        };
        let deck = airship::deck(FIRST, flying);
        let route = &airship::routes()[0];
        let next = airship::dock(
            route.stops[(route
                .stops
                .iter()
                .position(|row| airship::dock(row) == dock)
                .unwrap()
                + 1)
                % route.stops.len()],
        );
        let leg = Leg {
            from: None,
            to: Some(next),
            route: FIRST.route,
        };
        assert_eq!(
            fare(leg, deck.middle, Storey::ABOARD, flying),
            Fare::Ride(FIRST)
        );
        let arrives = airship::call(FIRST, next, flying)
            .expect("it calls there")
            .ties;
        let there = WorldTime {
            elapsed: arrives.elapsed + 1.0,
        };
        let deck = airship::deck(FIRST, there);
        assert_eq!(
            fare(leg, deck.middle, Storey::ABOARD, there),
            Fare::Alight(next)
        );
        let tower = structures::all().nth(next).expect("its tower");
        assert_eq!(fare(leg, tower.stands, Storey::DECK, there), Fare::Arrived);
    }
}
