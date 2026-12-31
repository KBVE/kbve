//! A traveller's rides still to take, and the party's booked behind its
//! leader.
//!
//! What a traveller does about a ride is `rareicon_world::transport::passage`'s
//! to say; this holds whose rides they are. A follower left on the tower when
//! its leader's ship casts off is booked onto the same route from the same
//! tower, told where to get off once the leader does, and walks the rest. A
//! merchant books its own legs between towns and is walked by the same rule.
//!
//! `RAREICON_RIDE` puts every player aboard the ship in flight nearest them
//! that many seconds in, for a dev to measure a ride without walking to one.

use std::collections::VecDeque;

use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use mmorpg_net::PlayerId;
use mmorpg_net::dim2::{Companion, Driven, Now, Position, Storey};
use rareicon_world::WorldTime;
use rareicon_world::structures::storey_at;
use rareicon_world::transport::airship::{self, Ship};
use rareicon_world::transport::passage::{self, Fare, Leg};

use crate::companions::kin;

/// Legs a traveller holds at once. Past it the newest go unbooked, and a
/// follower that has ridden the rest walks to its leader from there.
const MOST_LEGS: usize = 16;

/// World units within which a follower with rides still booked has caught up
/// with a leader on foot, and goes back to the line.
const REJOINED: f32 = 8.0 * rareicon_world::TILE_SIZE as f32;

/// The rides a traveller is still to take, the next first.
#[derive(Component, Default, Debug)]
pub struct Passage {
    legs: VecDeque<Leg>,
}

impl Passage {
    pub fn book(&mut self, leg: Leg) {
        if self.legs.len() < MOST_LEGS {
            self.legs.push_back(leg);
        }
    }

    pub fn is_empty(&self) -> bool {
        self.legs.is_empty()
    }

    fn clear(&mut self) {
        self.legs.clear();
    }

    /// The legs on `route` whose end was not known, ended at `dock`.
    fn landed(&mut self, route: u8, dock: usize) {
        for leg in &mut self.legs {
            if leg.to.is_none() && leg.route == route {
                leg.to = Some(dock);
            }
        }
    }

    /// Where a body at `at` on `storey` walks for its next ride, put as
    /// `structures::way_to_on` asks it; legs it has finished are let go of.
    /// `None` with nothing left to ride.
    pub fn way(
        &mut self,
        at: Vec2,
        storey: Storey,
        slot: u8,
        now: WorldTime,
    ) -> Option<(Vec2, Vec2, Storey)> {
        while let Some(leg) = self.legs.front().copied() {
            match passage::fare(leg, at, storey, now) {
                Fare::Arrived => {
                    self.legs.pop_front();
                }
                fare => return passage::way(fare, at, slot, now),
            }
        }
        None
    }
}

/// A leader's ride as it was last seen: the ship, the tower it boarded at,
/// and whether the ship has left that tower with it aboard.
#[derive(Clone, Copy, Debug)]
struct Ride {
    leader: Entity,
    ship: Ship,
    from: usize,
    flown: bool,
}

/// Each party's leader's ride, by owner.
#[derive(Resource, Default)]
pub struct Rides(HashMap<u64, Ride>);

pub struct PassagePlugin;

impl Plugin for PassagePlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Rides>()
            .add_systems(FixedUpdate, book.before(crate::companions::heel));
        if let Some(due) = std::env::var("RAREICON_RIDE")
            .ok()
            .and_then(|at| at.trim().parse::<f32>().ok())
        {
            app.add_systems(
                FixedUpdate,
                ride_asked
                    .run_if(move |time: Res<Time>| time.elapsed_secs() >= due)
                    .before(book),
            );
        }
    }
}

type Riders = (With<PlayerId>, Without<Companion>);

fn ride_asked(
    mut commands: Commands,
    mut done: Local<bool>,
    now: Option<Res<Now>>,
    players: Query<(Entity, &Position), Riders>,
) {
    let (false, Some(now)) = (*done, now) else {
        return;
    };
    for (who, at) in &players {
        let flying = airship::ships()
            .filter(|ship| airship::course(*ship, now.0).docked.is_none())
            .map(|ship| airship::deck(ship, now.0).middle)
            .min_by(|a, b| {
                a.distance_squared(at.0)
                    .total_cmp(&b.distance_squared(at.0))
            });
        if let Some(deck) = flying {
            info!("asked by RAREICON_RIDE: aboard at {deck}");
            commands
                .entity(who)
                .insert((Position(deck), Storey::ABOARD));
            *done = true;
        }
    }
}

type Leaders = (
    Entity,
    Option<&'static Companion>,
    Option<&'static PlayerId>,
    &'static Position,
    Option<&'static Storey>,
);

type Party = (
    Entity,
    Option<&'static Companion>,
    Option<&'static PlayerId>,
    &'static Position,
    Option<&'static Storey>,
    Option<&'static mut Passage>,
);

/// The ship `at` on `storey` is standing on the deck of.
fn on_ship(at: Vec2, storey: Storey, now: WorldTime) -> Option<Ship> {
    (storey == Storey::ABOARD)
        .then(|| airship::aboard(at, now))
        .flatten()
}

fn nearest_tower(at: Vec2) -> Option<usize> {
    rareicon_world::structures::all()
        .enumerate()
        .min_by(|a, b| {
            a.1.stands
                .distance_squared(at)
                .total_cmp(&b.1.stands.distance_squared(at))
        })
        .map(|(dock, _)| dock)
}

/// Books every party member left behind when its leader's ship casts off,
/// tells them where the leader got off, and lets go of the bookings of any
/// who have caught up.
pub(crate) fn book(
    now: Option<Res<Now>>,
    mut commands: Commands,
    mut rides: ResMut<Rides>,
    leaders: Query<Leaders, With<Driven>>,
    mut party: Query<Party, Without<Driven>>,
) {
    let now = now.map_or_else(WorldTime::default, |now| now.0);
    for (leader, companion, id, at, storey) in &leaders {
        let Some((owner, _)) = kin(companion, id) else {
            continue;
        };
        let on = storey.copied().unwrap_or_else(|| storey_at(at.0));
        let prior = rides
            .0
            .get(&owner)
            .copied()
            .filter(|ride| ride.leader == leader);
        let theirs = |companion: Option<&Companion>, id: Option<&PlayerId>| {
            kin(companion, id).is_some_and(|(of, _)| of == owner)
        };

        match on_ship(at.0, on, now) {
            Some(ship) => {
                let docked = airship::course(ship, now).docked;
                let mut ride = match prior {
                    Some(ride) if ride.ship == ship => ride,
                    _ => Ride {
                        leader,
                        ship,
                        from: docked.or_else(|| nearest_tower(at.0)).unwrap_or(0),
                        flown: false,
                    },
                };
                if docked.is_none() && !ride.flown {
                    ride.flown = true;
                    let leg = Leg {
                        from: Some(ride.from),
                        to: None,
                        route: ship.route,
                    };
                    for (body, companion, id, at, storey, passage) in &mut party {
                        let on = storey.copied().unwrap_or_else(|| storey_at(at.0));
                        if !theirs(companion, id) || on_ship(at.0, on, now) == Some(ship) {
                            continue;
                        }
                        match passage {
                            Some(mut passage) => passage.book(leg),
                            None => {
                                let mut passage = Passage::default();
                                passage.book(leg);
                                commands.entity(body).insert(passage);
                            }
                        }
                    }
                }
                rides.0.insert(owner, ride);
                // Aboard one ship together: whatever was booked is ridden
                // already.
                for (_, companion, id, at, storey, passage) in &mut party {
                    let on = storey.copied().unwrap_or_else(|| storey_at(at.0));
                    if let Some(mut passage) = passage
                        && theirs(companion, id)
                        && !passage.is_empty()
                        && on_ship(at.0, on, now) == Some(ship)
                    {
                        passage.clear();
                    }
                }
            }
            // On the plank, neither aboard nor off: as it was.
            None if on == Storey::ABOARD => {}
            None => {
                if let Some(ride) = prior.filter(|ride| ride.flown) {
                    let landed = nearest_tower(at.0).unwrap_or(ride.from);
                    for (body, companion, id, them, storey, passage) in &mut party {
                        if !theirs(companion, id) {
                            continue;
                        }
                        let on = storey.copied().unwrap_or_else(|| storey_at(them.0));
                        let mut passage = match passage {
                            Some(passage) => passage,
                            None if on_ship(them.0, on, now) == Some(ride.ship) => {
                                let mut passage = Passage::default();
                                passage.book(Leg {
                                    from: None,
                                    to: Some(landed),
                                    route: ride.ship.route,
                                });
                                commands.entity(body).insert(passage);
                                continue;
                            }
                            None => continue,
                        };
                        passage.landed(ride.ship.route, landed);
                        // Still aboard the ship the leader left: off it where
                        // the leader got off, or round again to there.
                        if on_ship(them.0, on, now) == Some(ride.ship) {
                            passage.book(Leg {
                                from: None,
                                to: Some(landed),
                                route: ride.ship.route,
                            });
                        }
                    }
                }
                rides.0.remove(&owner);
                // Caught up on foot.
                for (_, companion, id, them, storey, passage) in &mut party {
                    let Some(mut passage) = passage else {
                        continue;
                    };
                    if !theirs(companion, id) || passage.is_empty() {
                        continue;
                    }
                    let on = storey.copied().unwrap_or_else(|| storey_at(them.0));
                    if on != Storey::ABOARD && them.0.distance(at.0) < REJOINED {
                        passage.clear();
                    }
                }
            }
        }
    }
}
