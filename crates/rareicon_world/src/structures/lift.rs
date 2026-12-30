//! A dock tower's lift: its two cars' shafts against the core, the
//! timetable they run to off the world's clock, and the pieces a car and its
//! gates are drawn from.

use bevy_math::Vec2;

use super::{Area, Placed, Side, Structure, deck_height};
use crate::chunk::TILE_SIZE;
use crate::clock::WorldTime;
use crate::noise::smoothstep;

impl Structure {
    /// Where its lift's car `which` stands, in tiles from `stands`: each the
    /// middle of a three-tile square against the core's east face, the first
    /// south of the core's middle line and the second north of it.
    pub(super) fn car_at(&self, which: usize) -> Vec2 {
        let side = if which == 0 { -1.0 } else { 1.0 };
        self.offset() + Vec2::new(self.half.x + CAR_HALF, side * CAR_HALF)
    }

    /// Where the middle of its first lift car is, in the world.
    pub fn car(&self) -> Vec2 {
        self.car_of(0)
    }

    /// Where the middle of its lift car `which` is, in the world.
    pub fn car_of(&self, which: usize) -> Vec2 {
        self.stands + self.car_at(which) * TILE_SIZE as f32
    }

    /// Where a body waits on the ground for the first car: the middle of its
    /// open south side, a tile out.
    pub fn boarding(&self) -> Vec2 {
        self.boarding_of(0)
    }

    /// Where a body waits on the ground for car `which`: a tile out from its
    /// mouth.
    pub fn boarding_of(&self, which: usize) -> Vec2 {
        self.car_of(which) + out(sides(which).mouth) * (CAR_HALF + 1.0) * TILE_SIZE as f32
    }

    pub(crate) fn core(&self) -> Area {
        Area::spanning(self.stands + self.offset() * TILE_SIZE as f32, self.half)
    }

    pub(super) fn shaft(&self, which: usize) -> Area {
        Area::around(self.car_of(which), CAR_HALF)
    }

    /// Its core, low and high corners in the world.
    pub(crate) fn core_rect(&self) -> (Vec2, Vec2) {
        let core = self.core();
        (core.low, core.high)
    }

    /// Its lift's shafts, likewise, by car.
    pub(crate) fn shaft_rects(&self) -> [(Vec2, Vec2); CARS] {
        std::array::from_fn(|which| {
            let shaft = self.shaft(which);
            (shaft.low, shaft.high)
        })
    }

    /// Its lift's shafts together, low and high corners in the world.
    pub fn shafts(&self) -> (Vec2, Vec2) {
        (0..CARS).map(|which| self.shaft(which)).fold(
            (Vec2::splat(f32::INFINITY), Vec2::splat(f32::NEG_INFINITY)),
            |(low, high), shaft| (low.min(shaft.low), high.max(shaft.high)),
        )
    }
}

/// Half the car, in tiles.
pub const CAR_HALF: f32 = 1.5;

/// How many cars a tower's lift has: two on one rope, so one comes down as
/// the other goes up.
pub const CARS: usize = 2;

/// Seconds the car waits at the bottom and at the top.
pub const CAR_WAITS: f64 = 8.0;

/// Seconds it takes to go up or come down.
pub const CAR_RIDES: f64 = 6.0;

/// Where the car is: waiting at one end, or between them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Car {
    /// At the bottom, open to the ground.
    Down,
    /// Going up or coming down, open to nothing.
    Riding,
    /// At the top, open to the deck.
    Up,
}

/// How far `which`'s car is into its round at `now`: the second half a round
/// behind the first, the other end of their rope.
fn car_into(now: WorldTime, which: usize) -> f64 {
    let round = 2.0 * (CAR_WAITS + CAR_RIDES);
    (now.elapsed + which as f64 * round / 2.0).rem_euclid(round)
}

/// Where the first car is at `now`.
pub fn car(now: WorldTime) -> Car {
    car_of(now, 0)
}

/// Where car `which` is at `now`.
pub fn car_of(now: WorldTime, which: usize) -> Car {
    let into = car_into(now, which);
    if into < CAR_WAITS {
        Car::Down
    } else if into < CAR_WAITS + CAR_RIDES {
        Car::Riding
    } else if into < 2.0 * CAR_WAITS + CAR_RIDES {
        Car::Up
    } else {
        Car::Riding
    }
}

/// How far up the first car's floor is at `now`, in tiles: level with the
/// ground at the bottom and with the deck at the top, eased between.
pub fn car_floor(now: WorldTime) -> f32 {
    car_floor_of(now, 0)
}

/// How far up car `which`'s floor is at `now`, likewise.
pub fn car_floor_of(now: WorldTime, which: usize) -> f32 {
    let into = car_into(now, which);
    let up = if into < CAR_WAITS {
        0.0
    } else if into < CAR_WAITS + CAR_RIDES {
        smoothstep(0.0, 1.0, ((into - CAR_WAITS) / CAR_RIDES) as f32)
    } else if into < 2.0 * CAR_WAITS + CAR_RIDES {
        1.0
    } else {
        1.0 - smoothstep(
            0.0,
            1.0,
            ((into - 2.0 * CAR_WAITS - CAR_RIDES) / CAR_RIDES) as f32,
        )
    };
    up * deck_height()
}

/// Seconds a car's gate takes to swing: open as it arrives, and shut before
/// it leaves, when nobody new is let in. Boarding is decided as the gate
/// shuts, a moment everyone sees coming, rather than the tick the car moves.
pub const GATE_SWINGS: f64 = 0.6;

/// Seconds before its gate shuts that a car is on its last call.
pub const LAST_CALL: f64 = 3.0;

/// A car's mouth, at the bottom or the top, as a body before it finds it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Mouth {
    /// The car is here and the gate open.
    Open {
        /// Seconds until the gate shuts.
        shuts_in: f64,
    },
    /// Open, but shutting within [`LAST_CALL`].
    LastCall {
        /// Seconds until the gate shuts.
        shuts_in: f64,
    },
    /// Shut: the car is away, or about to leave.
    Shut {
        /// Seconds until it opens again.
        opens_in: f64,
    },
}

impl Mouth {
    /// Whether a body may step in.
    pub fn open(self) -> bool {
        !matches!(self, Mouth::Shut { .. })
    }
}

/// When car `which` arrives at the top, `top`, or the bottom, into its round.
fn arrives(top: bool) -> f64 {
    match top {
        true => CAR_WAITS + CAR_RIDES,
        false => 0.0,
    }
}

/// Car `which`'s mouth at the top, `top`, or at the bottom, at `now`.
pub fn mouth(now: WorldTime, which: usize, top: bool) -> Mouth {
    let round = 2.0 * (CAR_WAITS + CAR_RIDES);
    let into = (car_into(now, which) - arrives(top)).rem_euclid(round);
    let shuts = CAR_WAITS - GATE_SWINGS;
    match into < shuts {
        true if shuts - into <= LAST_CALL => Mouth::LastCall {
            shuts_in: shuts - into,
        },
        true => Mouth::Open {
            shuts_in: shuts - into,
        },
        false => Mouth::Shut {
            opens_in: round - into,
        },
    }
}

/// Seconds until car `which`'s mouth at the top, `top`, or the bottom next
/// opens: nought while it is open.
pub fn next(now: WorldTime, which: usize, top: bool) -> f64 {
    match mouth(now, which, top) {
        Mouth::Shut { opens_in } => opens_in,
        _ => 0.0,
    }
}

/// A count that moves whenever any car's mouth opens or shuts, as
/// [`crate::great_doors::swung`] moves for a door: what gave up at a shut
/// mouth tries again when it opens. The two cars run half a round apart, so
/// their mouths turn together.
pub fn turned(now: WorldTime) -> i64 {
    let half = CAR_WAITS + CAR_RIDES;
    let rounds = now.elapsed.div_euclid(half);
    let into = now.elapsed.rem_euclid(half);
    rounds as i64 * 2 + i64::from(into >= CAR_WAITS - GATE_SWINGS)
}

/// How far open car `which`'s gate at the top, `top`, or the bottom is drawn
/// at `now`: swinging open over [`GATE_SWINGS`] as the car arrives, and shut
/// over the last of its wait.
pub fn gate_open(now: WorldTime, which: usize, top: bool) -> f32 {
    let round = 2.0 * (CAR_WAITS + CAR_RIDES);
    let into = (car_into(now, which) - arrives(top)).rem_euclid(round);
    let open = if into < GATE_SWINGS {
        into / GATE_SWINGS
    } else if into < CAR_WAITS - GATE_SWINGS {
        1.0
    } else if into < CAR_WAITS {
        (CAR_WAITS - into) / GATE_SWINGS
    } else {
        0.0
    };
    smoothstep(0.0, 1.0, open as f32)
}

/// Which car will be `wanted` soonest after `now`: the one that is, or else
/// the one that comes to it first.
pub(super) fn soonest(now: WorldTime, wanted: Car) -> usize {
    (0..CARS)
        .min_by(|a, b| wait_for(now, *a, wanted).total_cmp(&wait_for(now, *b, wanted)))
        .unwrap_or(0)
}

/// Seconds until car `which` is `wanted`: nought while it is.
fn wait_for(now: WorldTime, which: usize, wanted: Car) -> f64 {
    if car_of(now, which) == wanted {
        return 0.0;
    }
    let round = 2.0 * (CAR_WAITS + CAR_RIDES);
    let starts: &[f64] = match wanted {
        Car::Down => &[0.0],
        Car::Riding => &[CAR_WAITS, 2.0 * CAR_WAITS + CAR_RIDES],
        Car::Up => &[CAR_WAITS + CAR_RIDES],
    };
    let into = car_into(now, which);
    starts
        .iter()
        .map(|start| (start - into).rem_euclid(round))
        .fold(f64::INFINITY, f64::min)
}

/// Which sides of car `which`'s shaft are open: one mouth on the ground, away
/// from the other car, and the top onto the deck. The walk rule, the router
/// and the car's and gates' pieces all read this, so they cannot disagree on
/// where a body gets in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Sides {
    /// Where it is walked into from the ground.
    pub mouth: Side,
    /// Where it is stepped off onto the deck, against the core.
    pub top: Side,
    /// Shut at both ends.
    pub walled: [Side; 2],
}

/// Car `which`'s [`Sides`].
pub fn sides(which: usize) -> Sides {
    match which {
        0 => Sides {
            mouth: Side::South,
            top: Side::West,
            walled: [Side::North, Side::East],
        },
        _ => Sides {
            mouth: Side::North,
            top: Side::West,
            walled: [Side::South, Side::East],
        },
    }
}

/// One tile out across `side`, in tiles.
fn out(side: Side) -> Vec2 {
    side.out().as_vec2()
}

/// A side's three one-tile sections, `by` out from a car's middle, in tiles.
fn sections(side: Side, by: f32) -> impl Iterator<Item = Placed> {
    let (piece, across) = match side {
        Side::North | Side::South => ("rail_x", Vec2::X),
        Side::East | Side::West => ("rail_y", Vec2::Y),
    };
    (-1..=1).map(move |i| Placed {
        piece,
        at: out(side) * by + across * i as f32,
        up: 0.0,
    })
}

impl Structure {
    /// Car `which`'s walled sides as edges of no width in the world, for a
    /// step to be refused at from either side.
    pub(super) fn walls(&self, which: usize) -> impl Iterator<Item = Area> {
        let shaft = self.shaft(which);
        sides(which).walled.into_iter().map(move |side| match side {
            Side::North => Area {
                low: Vec2::new(shaft.low.x, shaft.high.y),
                high: shaft.high,
            },
            Side::South => Area {
                low: shaft.low,
                high: Vec2::new(shaft.high.x, shaft.low.y),
            },
            Side::East => Area {
                low: Vec2::new(shaft.high.x, shaft.low.y),
                high: shaft.high,
            },
            Side::West => Area {
                low: shaft.low,
                high: Vec2::new(shaft.low.x, shaft.high.y),
            },
        })
    }
}

/// Car `which`, in tiles from its middle and up from its floor: the floor, and
/// a railing along each walled side. Set a hair inside the car, so each
/// railing is reckoned as riding in it.
pub fn car_pieces(which: usize) -> Vec<Placed> {
    let edge = CAR_HALF - 0.01;
    std::iter::once(Placed {
        piece: "car",
        at: Vec2::ZERO,
        up: 0.0,
    })
    .chain(
        sides(which)
            .walled
            .into_iter()
            .flat_map(|side| sections(side, edge)),
    )
    .collect()
}

/// Where a car's landing is barred while the car is away from it, in tiles
/// from its middle: across its mouth on the ground, a hair outside its shaft,
/// and at the top across its side onto the deck, a hair inside the core.
/// `true` for the top's.
pub fn gate_pieces(which: usize) -> Vec<(Placed, bool)> {
    let out = CAR_HALF + 0.01;
    let sides = sides(which);
    sections(sides.mouth, out)
        .map(|placed| (placed, false))
        .chain(sections(sides.top, out).map(|placed| (placed, true)))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scanned(now: WorldTime, wanted: Car) -> usize {
        let wait = |which: usize| {
            (0..400)
                .map(|step| step as f64 * 0.1)
                .find(|ahead| {
                    car_of(
                        WorldTime {
                            elapsed: now.elapsed + ahead,
                        },
                        which,
                    ) == wanted
                })
                .unwrap_or(f64::INFINITY)
        };
        (0..CARS)
            .min_by(|a, b| wait(*a).total_cmp(&wait(*b)))
            .unwrap_or(0)
    }

    #[test]
    fn soonest_picks_the_car_a_scan_ahead_does() {
        let round = 2.0 * (CAR_WAITS + CAR_RIDES);
        for step in 0..(2.0 * round * 100.0) as i64 {
            let now = WorldTime {
                elapsed: step as f64 * 0.01,
            };
            for wanted in [Car::Down, Car::Up] {
                assert_eq!(
                    soonest(now, wanted),
                    scanned(now, wanted),
                    "{wanted:?} at {}",
                    now.elapsed
                );
            }
        }
    }
}
