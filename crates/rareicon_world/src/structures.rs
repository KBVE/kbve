//! What is built in the world: each structure as the kit pieces it is put
//! together from, the ground it takes up, and how a body gets up it. One list
//! for both ends; what a piece looks like is the client's.
//!
//! A lift runs to a timetable off the world's clock, so nothing about it is
//! sent. A body's [`Storey`] is, since one spot of ground can be a house's
//! downstairs and its upstairs both; [`step_on`] alone changes it.

use std::cell::RefCell;
use std::sync::Arc;

use bevy_math::{IVec2, Vec2};

use crate::built_index::{Kind, WORN_FULL, WORN_REACH};
use crate::chunk::{TILE_SIZE, world_to_tile};
use crate::clock::WorldTime;
use crate::estate::{self, Estate, Stamp, Town};
use crate::height::LEVEL_RISE;
use crate::noise::smoothstep;
use crate::transport::airship::{self, docks};

mod curtain;
mod house;
mod lift;

pub use curtain::{Run, runs, walk_at};
pub(crate) use house::Built;
pub use house::{
    Cover, Edge, FLIGHT, Fill, Furnish, Gap, House, HouseKey, LIFT_STEP, Layer, Opening, Outside,
    PORTCULLIS_RISE, Part, Plan, Portcullis, Purpose, Ridge, Room, STOREY, Section, Shape, Side,
    Sign, Stair, WALL, baked_house_at, fire, furniture, great_curve, great_soffit, great_span,
    house_at, houses, houses_raised, inward_at, keep_out, leaves_ways_clear, on_a_walk,
    raise_houses, room_at, signs_near,
};
use lift::soonest;
pub use lift::{
    CAR_HALF, CAR_RIDES, CAR_WAITS, CARS, Car, GATE_SWINGS, LAST_CALL, Mouth, Sides, car,
    car_floor, car_floor_of, car_of, car_pieces, gate_open, gate_pieces, mouth, next, sides,
    turned,
};

/// One kit piece where it stands.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Placed {
    /// Which piece.
    pub piece: &'static str,
    /// Where its ground origin is, in tiles from the structure's.
    pub at: Vec2,
    /// How far above the structure's ground it stands, in tiles.
    pub up: f32,
}

/// A building, where it stands, and what of it is solid.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Structure {
    /// Its ground origin in the world. The middle of a tile.
    pub stands: Vec2,
    /// Half its core across and along, in tiles: one of [`SHAPES`].
    pub half: Vec2,
}

impl Structure {
    /// A tower of shape `half` standing at `stands`.
    pub(crate) fn at(stands: Vec2, half: Vec2) -> Self {
        Structure { stands, half }
    }

    /// The pieces, in tiles from `stands`. Built when asked: only what draws a
    /// structure needs them, and what asks whether ground is taken asks often.
    pub fn pieces(&self) -> Vec<Placed> {
        tower(self)
    }

    /// Its core's middle, in tiles from `stands`: half a tile over along a
    /// side an even count of tiles long, so the core keeps to the grid.
    fn offset(&self) -> Vec2 {
        let even = |half: f32| if half.fract() == 0.0 { 0.5 } else { 0.0 };
        Vec2::new(even(self.half.x), even(self.half.y))
    }

    /// All of it on the ground, core and shafts, low and high corners in the
    /// world.
    pub fn bounds(&self) -> (Vec2, Vec2) {
        (0..CARS)
            .map(|which| self.shaft(which))
            .fold((self.core().low, self.core().high), |(low, high), shaft| {
                (low.min(shaft.low), high.max(shaft.high))
            })
    }

    /// Where its gangway toward `berth`, one of [`BERTHS`], leaves its deck, in
    /// tiles from `stands`: that face's edge, a tile in from the corner away
    /// from the other berth's -- the north's at its east end, the west's at
    /// its south -- so the two ships lie a whole core apart.
    fn gangway_from(&self, berth: Vec2) -> Vec2 {
        let o = self.offset();
        match berth.y != 0.0 {
            true => Vec2::new(o.x + self.half.x - BERTH_IN, o.y + self.half.y * berth.y),
            false => Vec2::new(o.x + self.half.x * berth.x, o.y - self.half.y + BERTH_IN),
        }
    }

    /// Where its gangway toward `berth` leaves its deck, in the world.
    pub(crate) fn gangway_foot(&self, berth: Vec2) -> Vec2 {
        self.stands + self.gangway_from(berth) * TILE_SIZE as f32
    }

    /// From its deck's edge to the gate of the ship tied up at `berth`, in
    /// world units: [`airship::GANGWAY_GAP`], or further where a corner of the
    /// core stands out past the gangway's foot toward the ship, so the hull
    /// clears it.
    pub(crate) fn gangway_gap(&self, berth: Vec2) -> f32 {
        let (low, high) = self.core_rect();
        let out = [
            low,
            high,
            Vec2::new(low.x, high.y),
            Vec2::new(high.x, low.y),
        ]
        .into_iter()
        .map(|corner| (corner - self.gangway_foot(berth)).dot(berth))
        .fold(f32::NEG_INFINITY, f32::max);
        airship::GANGWAY_GAP.max(out + HULL_CLEAR)
    }

    fn gangway(&self, berth: Vec2) -> Gangway {
        Gangway {
            from: self.gangway_foot(berth) - berth * GANGWAY_IN,
            across: berth,
            length: GANGWAY_IN + self.gangway_gap(berth) + GANGWAY_OVER,
        }
    }

    /// A gangway at each of its berths.
    fn gangways(&self) -> impl Iterator<Item = Gangway> + '_ {
        BERTHS.into_iter().map(|berth| self.gangway(berth))
    }
}

/// The faces of a dock tower a ship ties up along, each a gangway out: both
/// behind the tower from the camera, so a ship there never hides it. A ship
/// takes the one square to the way it came in, and never turns to tie up.
pub const BERTHS: [Vec2; 2] = [Vec2::Y, Vec2::NEG_X];

/// Half the gangway's width, and how far it runs back into the deck and on
/// under the hull, in world units.
const GANGWAY_HALF: f32 = 10.0;
const GANGWAY_IN: f32 = 8.0;
const GANGWAY_OVER: f32 = 12.0;

/// How far a hull's side stands past the core's corner nearest it, at least,
/// in world units: the side's own reach past its rail, and room.
const HULL_CLEAR: f32 = 8.0 * crate::transport::airship::SCALE;

/// How far in from its corner a gangway leaves the deck, in tiles: the middle
/// of the tile next to the corner one.
const BERTH_IN: f32 = 1.5;

/// Tiles kept clear between two hulls at one tower, both tied up or one coming
/// in or going out past the other: room a landing is seen to have, not the
/// least that misses. Every shape in [`SHAPES`] is held to it.
pub const BERTH_CLEARANCE: f32 = 4.0;

/// Half a dock tower's core across and along, in tiles, as its `dock-tower-*`
/// row is drawn. A ship is fifteen tiles with its gate amidships, so nine
/// either way is the least that misses the other berth's; thirteen keeps
/// [`BERTH_CLEARANCE`].
pub const SHAPES: [Vec2; 3] = [
    Vec2::new(8.0, 8.0),
    Vec2::new(7.5, 7.0),
    Vec2::new(7.0, 7.0),
];

/// How many storeys a dock tower stands under its deck: its inside is a
/// house's, a `dock-tower` row, climbed a stair at a time.
pub const TOWER_LEVELS: i32 = 4;

/// How thick a gangway's planks are, in tiles: laid with their top level with
/// the deck.
const PLANK: f32 = 0.15;

/// How high a tower's deck is, in tiles: its house's top walk, a storey over
/// each of its storeys.
pub fn deck_height() -> f32 {
    TOWER_LEVELS as f32 * crate::sizing::STOREY
}

/// A dock tower, without its car, which moves and is [`car_pieces`]. A piece
/// on a tile's edge is placed on that edge: the client sorts by it.
fn tower(structure: &Structure) -> Vec<Placed> {
    let mut pieces = Vec::new();
    let deck = deck_height();
    let at = |piece, x: f32, y: f32, up| Placed {
        piece,
        at: Vec2::new(x, y),
        up,
    };
    let cars: Vec<Vec2> = (0..CARS).map(|which| structure.car_at(which)).collect();
    // Each shaft, from the ground to the deck: a post at each corner a level
    // at a time, and a beam along every side but the one against the core at
    // each storey. The two share the beam and posts between them.
    let mut up = 0.0;
    while up < deck {
        for car in &cars {
            let (west, east) = (car.x - CAR_HALF, car.x + CAR_HALF);
            let (low, high) = (car.y - CAR_HALF, car.y + CAR_HALF);
            for (x, y) in [(west, low), (east, low), (west, high), (east, high)] {
                if y == low && car.y > cars[0].y {
                    continue;
                }
                pieces.push(at("post", x, y, up));
            }
        }
        up += LEVEL_RISE as f32;
    }
    for level in 0..TOWER_LEVELS {
        let up = level as f32 * crate::sizing::STOREY;
        for car in &cars {
            let (east, low, high) = (car.x + CAR_HALF, car.y - CAR_HALF, car.y + CAR_HALF);
            if car.y == cars[0].y {
                pieces.push(at("beam_x", car.x, low, up));
            }
            pieces.push(at("beam_x", car.x, high, up));
            pieces.push(at("beam_y", east, car.y, up));
        }
    }
    // The gangway's planks, their tops level with the deck. The core itself,
    // its storeys, stairs and the deck's rail and mast, are its house's.
    for berth in BERTHS {
        let from = structure.gangway_from(berth);
        let reach = (structure.gangway_gap(berth) + GANGWAY_OVER) / TILE_SIZE as f32;
        let mut out = 0.5;
        while out < reach {
            let on = from + berth * out;
            pieces.push(at("plank", on.x, on.y, deck - PLANK));
            out += 1.0;
        }
    }
    pieces
}

/// Every tower in the world: one at each airship dock. Houses are
/// [`houses`].
pub fn all() -> impl Iterator<Item = Structure> {
    docks_of(docks())
}

/// The towers the rows build, without the world's: what the start-up survey
/// files. See [`crate::transport::airship::generated_docks`].
pub fn baked() -> impl Iterator<Item = Structure> {
    docks_of(crate::transport::airship::baked_docks())
}

fn docks_of(docks: &'static [crate::transport::airship::Dock]) -> impl Iterator<Item = Structure> {
    docks
        .iter()
        .map(|dock| Structure::at(dock.stands, dock.half))
}

/// The tower standing at `stands`, or one of the smallest shape where none
/// does, as a route laid out over made-up docks asks.
pub(crate) fn tower_standing_at(stands: Vec2) -> Structure {
    all()
        .find(|tower| tower.stands == stands)
        .unwrap_or_else(|| Structure::at(stands, SHAPES[SHAPES.len() - 1]))
}

/// Whether any structure stands on `tile`, or a settlement's square, lane,
/// garden or prop takes it, for what grows and what lies about.
pub fn covers(tile: IVec2) -> bool {
    crate::built_index::current(|index| index.covers(tile)) || crate::generated::covers(tile)
}

/// [`covers`] by walking everything built. For what runs before the index may
/// be built: anything the settlement rows' decoding calls would survey from
/// inside its own survey. Also the reference the index is tested against.
pub fn covers_scan(tile: IVec2) -> bool {
    let middle = (tile.as_vec2() + Vec2::splat(0.5)) * TILE_SIZE as f32;
    baked().any(|structure| {
        structure.core().holds(middle)
            || (0..CARS).any(|which| structure.shaft(which).holds(middle))
    }) || house::covers(tile)
        || crate::settlement::covers(tile)
}

/// How trodden the ground at a tile corner is by what stands on it, from one
/// at a wall to nought a few tiles out: the terrain bares it as it would a trail.
pub fn worn(corner: IVec2) -> f32 {
    crate::built_index::current(|index| index.worn(corner)).max(crate::generated::worn(corner))
}

/// [`worn`] by walking everything built: see [`covers_scan`].
pub fn worn_scan(corner: IVec2) -> f32 {
    // A lane or a square is trodden bare to its edge.
    let laid = [IVec2::ZERO, IVec2::X, IVec2::Y, IVec2::ONE]
        .into_iter()
        .any(|off| crate::settlement::trodden(corner - off));
    if laid {
        return 1.0;
    }
    let at = corner.as_vec2() * TILE_SIZE as f32;
    let indoors = 1.0
        - smoothstep(
            WORN_FULL,
            WORN_REACH,
            house::distance(at) / TILE_SIZE as f32,
        );
    baked()
        .map(|structure| {
            let near = (0..CARS)
                .map(|which| structure.shaft(which).distance(at))
                .fold(structure.core().distance(at), f32::min)
                / TILE_SIZE as f32;
            1.0 - smoothstep(WORN_FULL, WORN_REACH, near)
        })
        .fold(indoors, f32::max)
}

/// Which house `at` is inside, if any.
pub fn inside(at: Vec2) -> Option<u16> {
    crate::built_index::current(|index| index.inside(at)).or_else(|| crate::generated::inside(at))
}

/// [`inside`] by walking every house: see [`covers_scan`].
pub fn inside_scan(at: Vec2) -> Option<u16> {
    house::inside(at)
}

/// Which floor a body stands on, counted in levels up from the ground; a
/// tower's deck is [`Storey::DECK`]. Changed only by [`step_on`].
#[cfg_attr(
    feature = "bevy",
    derive(bevy_ecs::prelude::Component, bevy_reflect::Reflect)
)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Storey(pub u8);

impl Storey {
    /// The ground, and everything built level with it.
    pub const GROUND: Storey = Storey(0);
    /// A dock tower's deck.
    pub const DECK: Storey = Storey(TOWER_LEVELS as u8);
    /// The airship's deck, or the gangway out to it.
    pub const ABOARD: Storey = Storey(u8::MAX);
}

/// Which part of a tower `at` is in: the rows' towers, then the world's, a
/// shaft before the core it stands against. The world's are asked of their
/// footprints, as finding a place lays it out.
pub(crate) fn tower_at(at: Vec2) -> Option<Kind> {
    crate::built_index::current(|index| index.tower_at(at)).or_else(|| {
        let first = crate::transport::airship::baked_docks().len() as u32;
        let towers = || docks_of(crate::transport::airship::generated_docks()).zip(first..);
        towers()
            .find_map(|(tower, n)| {
                (0..CARS)
                    .find(|which| tower.shaft(*which).holds(at))
                    .map(|which| Kind::Shaft(n, which as u8))
            })
            .or_else(|| {
                towers().find_map(|(tower, n)| tower.core().holds(at).then_some(Kind::Core(n)))
            })
    })
}

/// How high the floor of the car whose shaft `at` is in stands at `now`, in
/// tiles; `None` outside every shaft.
pub fn shaft_floor(at: Vec2, now: WorldTime) -> Option<f32> {
    shaft_car(at).map(|which| car_floor_of(now, which))
}

/// Which car's shaft `at` is in; `None` outside every shaft.
pub fn shaft_car(at: Vec2) -> Option<usize> {
    match tower_at(at) {
        Some(Kind::Shaft(_, which)) => Some(usize::from(which)),
        _ => None,
    }
}

/// What a body found at `at` with nothing known of its storey stands on: a
/// tower's deck inside its core, the ground anywhere else. For a spot rather
/// than a body -- the camera's, a mark's -- and for what walks without one.
pub fn storey_at(at: Vec2) -> Storey {
    match tower_at(at) {
        Some(Kind::Core(_)) => Storey::DECK,
        _ => stands_on(at, Storey::GROUND),
    }
}

/// The storey a body that was on `storey` is on once it stands at `at`.
/// Aboard a car it keeps the one it boarded from.
pub fn stands_on(at: Vec2, storey: Storey) -> Storey {
    if storey == Storey::ABOARD {
        return storey;
    }
    match tower_at(at) {
        Some(Kind::Shaft(..)) => storey,
        _ => house::standing(at, storey)
            .or_else(|| curtain::standing(at, storey))
            .unwrap_or(Storey::GROUND),
    }
}

/// How far above the ground a body on `storey` standing at `at` is, in tiles.
/// A storey with nothing built under it is the highest one that has, so a
/// body whose storey arrives before its position never stands on air.
pub fn elevation(at: Vec2, storey: Storey, now: WorldTime) -> f32 {
    // On a plank under either storey: crossing it, the storey changes a frame
    // or two apart from the place, and asked as the deck's off the deck it
    // was nought, and the body was drawn on the ground below.
    let on_plank = match storey {
        Storey::ABOARD => plank_under(at, now).is_some(),
        Storey::DECK => all().any(|tower| tower.gangways().any(|plank| plank.holds(at))),
        _ => false,
    };
    if on_plank {
        return deck_height();
    }
    if storey == Storey::ABOARD {
        return airship::nearest(at, now).map_or(deck_height(), |ship| airship::deck_up(ship, now));
    }
    match tower_at(at) {
        Some(Kind::Shaft(_, which)) => car_floor_of(now, usize::from(which)),
        _ => house::height(at, storey)
            .or_else(|| curtain::height(at, storey))
            .unwrap_or_else(|| match storey == Storey::GROUND {
                true => crate::bridge::height(at),
                false => 0.0,
            }),
    }
}

/// How far apart two bodies are, in world units, counting how high each
/// stands: what every blow, bite and deed is measured by.
pub fn apart(a: Vec2, b: Vec2, now: WorldTime) -> f32 {
    apart_kept(a, None, b, None, now)
}

/// [`apart`] by each body's own storey where it keeps one, and by
/// [`storey_at`] only where it keeps none: a guess cannot tell a body upstairs
/// from one on the floor under it, and a bite went through the boards.
pub fn apart_kept(
    a: Vec2,
    on_a: Option<Storey>,
    b: Vec2,
    on_b: Option<Storey>,
    now: WorldTime,
) -> f32 {
    let on = |at: Vec2, kept: Option<Storey>| kept.unwrap_or_else(|| storey_at(at));
    apart_on(a, on(a, on_a), b, on(b, on_b), now)
}

/// [`apart`] for two bodies whose storeys are known. Two storeys of one house
/// are out of every reach of each other, however near overhead: a storey is
/// less than a swing, and nothing is struck through a floor. On a stair the
/// two meet, and the distance is the one through the air.
pub fn apart_on(a: Vec2, on_a: Storey, b: Vec2, on_b: Storey, now: WorldTime) -> f32 {
    if house::floor_between(a, on_a, b, on_b) {
        return f32::INFINITY;
    }
    let rise = (elevation(a, on_a, now) - elevation(b, on_b, now)) * TILE_SIZE as f32;
    a.distance(b).hypot(rise)
}

/// How far apart two bodies may stand up and down, in tiles, and still fight:
/// a stair's step between them, not a tower's height.
pub const FIGHTS_WITHIN_RISE: f32 = 1.0;

/// Where a body stands up and down as of a tick: what decides whom it can
/// fight. Worked out once a tick for every body, so a choice of quarry reads
/// it rather than asking the buildings again for each pair.
#[cfg_attr(feature = "bevy", derive(bevy_ecs::prelude::Component))]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Level {
    /// Where it was standing when worked out.
    pub at: Vec2,
    /// Its storey, or the one [`storey_at`] says for a body that keeps none.
    pub storey: Storey,
    /// How high it stands, in tiles.
    pub height: f32,
}

impl Level {
    /// A body at `at` on `storey` at `now`.
    pub fn of(at: Vec2, storey: Option<Storey>, now: WorldTime) -> Level {
        let storey = storey.unwrap_or_else(|| storey_at(at));
        Level {
            at,
            storey,
            height: elevation(at, storey, now),
        }
    }

    /// Whether it and `other` are on one level for a fight: no floor between
    /// them, and no higher or lower than [`FIGHTS_WITHIN_RISE`]. Every choice
    /// of whom to fight and every blow where it lands asks this.
    pub fn fights(&self, other: &Level) -> bool {
        !house::floor_between(self.at, self.storey, other.at, other.storey)
            && (self.height - other.height).abs() <= FIGHTS_WITHIN_RISE
    }

    /// Whether a blow, a bite or a thrown strike from it to `other` is stopped
    /// by the ground between, by [`crate::route::steel_stopped`]. Asked of
    /// every kind of blow, so none of them reaches across a rim another cannot.
    /// Only on the ground: a deck or a floor is its own ground.
    pub fn steel_stopped(&self, other: &Level) -> bool {
        self.storey == Storey::GROUND
            && other.storey == Storey::GROUND
            && crate::route::steel_stopped(self.at, other.at)
    }
}

/// [`Level::fights`] for two bodies not yet levelled.
pub fn can_fight(
    a: Vec2,
    on_a: Option<Storey>,
    b: Vec2,
    on_b: Option<Storey>,
    now: WorldTime,
) -> bool {
    Level::of(a, on_a, now).fights(&Level::of(b, on_b, now))
}

/// Whether a body standing at `standing` reaches what stands at `at` from
/// `reach` away, measured by [`apart`]. Every deed's reach is asked this, the
/// client offering one and the server granting it.
pub fn within(standing: Vec2, at: Vec2, reach: f32, now: WorldTime) -> bool {
    apart(standing, at, now) <= reach
}

/// [`within`] for a body on `storey`, reaching for what is on `on`.
pub fn within_on(
    standing: Vec2,
    storey: Storey,
    at: Vec2,
    on: Storey,
    reach: f32,
    now: WorldTime,
) -> bool {
    apart_on(standing, storey, at, on, now) <= reach
}

/// Where a body with footprint `feet` on `storey` taking a step from `from`
/// to `to` ends up, and on which storey, as far as anything built has a say.
/// The one rule both ends walk by.
pub fn step_on(from: Vec2, to: Vec2, storey: Storey, feet: f32, now: WorldTime) -> (Vec2, Storey) {
    if storey == Storey::ABOARD {
        return aboard(from, to, feet, now);
    }
    for structure in all() {
        let core = structure.core();
        for which in 0..CARS {
            let (shaft, car) = (structure.shaft(which), car_of(now, which));
            if shaft.holds(from) {
                let to = match car {
                    Car::Riding => shaft.keep(to, feet),
                    // Out by its mouth alone. Across the wall it shares with
                    // the car beside it, up at the deck whenever this one is
                    // down, a body stood at once at the top.
                    Car::Down => {
                        let to = (0..CARS)
                            .filter(|other| *other != which)
                            .fold(core.grown(feet).push_out(to), |to, other| {
                                structure.shaft(other).grown(feet).push_out(to)
                            });
                        structure
                            .walls(which)
                            .fold(to, |to, wall| wall.grown(feet).refuse(from, to))
                    }
                    // Off at the top onto the deck, whatever it boarded from;
                    // any other way kept off the rails as when riding: let to
                    // the very edge, a body pressed at a rail shook and rolled
                    // back online.
                    Car::Up if core.holds(to) => return (to, Storey::DECK),
                    Car::Up => shaft.keep_open_to(to, feet, core),
                };
                return (to, stands_on(to, storey));
            }
        }
        if storey == Storey::DECK && core.holds(from) {
            // Up to the core's edge beside a car waiting at the top: kept in
            // by its feet, a body could never reach the car. Only into the
            // deck or the car, not the corner of ground past it.
            for which in 0..CARS {
                let shaft = structure.shaft(which);
                let boarding = mouth(now, which, true).open() && shaft.grown(feet).holds(to);
                if boarding && (core.holds(to) || shaft.holds(to)) {
                    return (to, storey);
                }
            }
            if structure.gangways().any(|plank| plank.holds(to)) {
                return (
                    to,
                    if core.holds(to) {
                        storey
                    } else {
                        Storey::ABOARD
                    },
                );
            }
            // On the deck's walk as on any house's: its rail, and down its
            // stair. Kept to the core but where a car or the gangway takes it.
            let (to, storey) = house::through(from, to, storey, feet);
            return (core.keep_from(from, to, feet), storey);
        }
    }
    let (to, storey) = match curtain::near(from, storey) || curtain::near(to, storey) {
        // A wall walk's parapet is as thin as a house's wall, and stepped
        // over at a slow frame as easily.
        true => {
            let strides = ((to - from).length() / STRIDE).ceil().max(1.0) as usize;
            let by = (to - from) / strides as f32;
            (0..strides).fold((from, storey), |(at, storey), _| {
                let (next, storey) = house::through(at, at + by, storey, feet);
                (curtain::clear(next, storey, feet), storey)
            })
        }
        false => house::through(from, to, storey, feet),
    };
    let to = clear_on(to, feet, Some(now), storey);
    // A shut gate stops a step at it rather than pushing the body back off:
    // one that shut on a body halfway in leaves it standing where it was.
    // A shaft's walls are shut whatever the car is doing.
    let to = all().fold(to, |to, structure| {
        (0..CARS).fold(to, |to, which| {
            let to = structure
                .walls(which)
                .fold(to, |to, wall| wall.grown(feet).refuse(from, to));
            match mouth(now, which, false).open() {
                true => to,
                false => structure.shaft(which).grown(feet).refuse(from, to),
            }
        })
    });
    (to, stands_on(to, storey))
}

/// How far a body may go in one push near a wall walk before its parapets
/// are asked again, in world pixels: as in a house.
const STRIDE: f32 = 1.5;

/// [`step_on`] for a body whose storey nobody keeps, taken to be whatever
/// [`storey_at`] says of where it set off from: the ground, in a house. For
/// what never goes upstairs.
pub fn step(from: Vec2, to: Vec2, feet: f32, now: WorldTime) -> Vec2 {
    step_on(from, to, storey_at(from), feet, now).0
}

/// Where a body that rides lifts heads for, standing at `from` and wanting to
/// be at `goal`: the goal on the same footing, else the car that joins them.
/// Walking at the car is what waiting looks like, [`step`] holding a body
/// short of one not there.
///
/// `goal` is worked out on the flat and can fall off the car or the deck its
/// `leader` is on, so it is drawn onto it first.
pub fn way_to(from: Vec2, goal: Vec2, leader: Vec2, now: WorldTime) -> Vec2 {
    way_to_on(from, storey_at(from), goal, leader, storey_at(leader), now)
}

/// [`way_to`] for a follower on `storey` whose leader is on `leads_on`: by a
/// house's stair as by a tower's car.
pub fn way_to_on(
    from: Vec2,
    storey: Storey,
    goal: Vec2,
    leader: Vec2,
    leads_on: Storey,
    now: WorldTime,
) -> Vec2 {
    if (storey == Storey::ABOARD || leads_on == Storey::ABOARD)
        && let Some(way) = gangway_way(from, storey, goal, leader, leads_on, now)
    {
        return way;
    }
    // A leader aboard a ship tied up is reached up its tower: the goal is the
    // deck, and the car below takes the follower there.
    let docked = match leads_on == Storey::ABOARD {
        true => airship::aboard(leader, now).and_then(|ship| airship::course(ship, now).docked),
        false => None,
    };
    // The deck's floor with it: left aboard, the lift below never took a body
    // up to a leader on no storey of the tower, and it walked into the wall.
    let (goal, leader, leads_on) = match docked.and_then(|i| all().nth(i)) {
        Some(tower) => (tower.stands, tower.stands, Storey::DECK),
        None => (goal, leader, leads_on),
    };
    // In a car, it rides it out before any stair is thought of; its leader in
    // one is on no storey of the house round it, whatever it boarded from.
    let in_a_car = all().any(|tower| {
        (0..CARS).any(|which| tower.shaft(which).holds(from) || tower.shaft(which).holds(leader))
    });
    // At the foot of a tower whose deck its leader stands on, it takes the car
    // its leader did rather than four flights of the stair: the party went up
    // together and came apart at the lift.
    let at_the_lift = storey == Storey::GROUND
        && leads_on == Storey::DECK
        && all().any(|tower| {
            tower.core().holds(leader)
                && !tower.core().holds(from)
                && (0..CARS).any(|which| tower.boarding_of(which).distance(from) <= TAKES_THE_LIFT)
        });
    if !in_a_car
        && !at_the_lift
        && let Some(way) = curtain::way(from, storey, goal, leader, leads_on)
    {
        return way;
    }
    if !in_a_car
        && !at_the_lift
        && let Some(way) = house::way(from, storey, goal, leader, leads_on)
    {
        return way;
    }
    let goal = all()
        .find_map(|structure| {
            let core = structure.core();
            if core.holds(leader) {
                return Some(core.keep(goal, BESIDE));
            }
            (0..CARS)
                .map(|which| structure.shaft(which))
                .find(|shaft| shaft.holds(leader))
                .map(|shaft| shaft.keep(goal, BESIDE))
        })
        .unwrap_or(goal);
    for structure in all() {
        let core = structure.core();
        // On its deck, not in its house below. Where the leader is is read
        // off the leader, not off the goal: a place in the line that fell in
        // a shaft sent a follower riding with its leader on the ground.
        let (up_here, up_there) = (
            storey == Storey::DECK && core.holds(from),
            leads_on == Storey::DECK && core.holds(leader),
        );
        let riding = (0..CARS).find(|which| structure.shaft(*which).holds(from));
        let theirs = (0..CARS).find(|which| structure.shaft(*which).holds(leader));
        if !(up_here || up_there || riding.is_some() || theirs.is_some()) {
            continue;
        }
        // Down by whichever car is at the top or gets there first; up by the
        // leader's own, or else whichever is at the bottom or gets there
        // first.
        let down = soonest(now, Car::Up);
        let up = theirs.unwrap_or_else(|| soonest(now, Car::Down));
        let car_up = |which| car_of(now, which) == Car::Up;
        return match (up_here, riding, theirs) {
            // On the deck with the leader in a car: into it at the top.
            (true, _, Some(which)) if mouth(now, which, true).open() => structure.car_of(which),
            (true, _, Some(which)) => core.keep(structure.car_of(which), BESIDE),
            (true, _, None) if up_there => goal,
            // On the deck: off it only by a car, and only from the top.
            // Until then beside where it will be, rather than walking at the
            // rail: a follower that leans on a wall long enough decides the
            // way is shut and stops trying.
            (true, _, None) if mouth(now, down, true).open() => structure.car_of(down),
            (true, _, None) => core.keep(structure.car_of(down), BESIDE),
            // In the leader's car: with them.
            (_, Some(which), Some(theirs)) if which == theirs => goal,
            // In the other: off at whichever end it stops, toward theirs.
            (_, Some(which), Some(theirs)) if car_up(which) => {
                core.keep(structure.car_of(theirs), BESIDE)
            }
            (_, Some(which), Some(theirs)) if car_of(now, which) == Car::Down => {
                structure.boarding_of(theirs)
            }
            // In a car: out at whichever end the goal is, once it is there.
            (_, Some(which), None) if up_there && car_up(which) => goal,
            (_, Some(which), None) if !up_there && car_of(now, which) == Car::Down => goal,
            (_, Some(which), _) => structure.car_of(which),
            // The leader's car, or else the one whose mouth it stands at: the
            // one down soonest flipped, and it never boarded.
            (false, None, _) => {
                let which = theirs.unwrap_or_else(|| {
                    (0..CARS)
                        .min_by(|one, two| {
                            let apart = |which| structure.boarding_of(which).distance_squared(from);
                            apart(*one).total_cmp(&apart(*two))
                        })
                        .unwrap_or(up)
                });
                match mouth(now, which, false).open() {
                    true => structure.car_of(which),
                    false => structure.boarding_of(which),
                }
            }
        };
    }
    goal
}

/// How far in from a car's or a deck's edge a follower's place is drawn.
const BESIDE: f32 = 6.0;

/// How near a car's mouth a follower stands to take the car up to its leader
/// rather than the stair, in world pixels: six tiles, the foot of the shafts
/// and no further, so one round the far side of the house still climbs.
const TAKES_THE_LIFT: f32 = 6.0 * TILE_SIZE as f32;

/// [`way_to_on`] where the ship is in it. A follower on the deck whose leader
/// is aboard lines up on the gangway of the tower the ship is tied to and goes
/// out along it; one aboard keeps to whatever its leader stands on; one aboard
/// whose leader is not comes back along the gangway onto the deck.
fn gangway_way(
    from: Vec2,
    storey: Storey,
    goal: Vec2,
    leader: Vec2,
    leads_on: Storey,
    now: WorldTime,
) -> Option<Vec2> {
    // The ship in it: the one underfoot, or the leader's.
    let which = airship::aboard(from, now)
        .or_else(|| airship::aboard(leader, now))
        .or_else(|| airship::ships().next())?;
    let ship = airship::deck(which, now);
    let tied = airship::course(which, now).docked.and_then(|i| {
        let face = airship::berth(usize::from(which.route), i).face;
        all().nth(i).map(|tower| tower.gangway(face))
    });
    let plank_under = |at: Vec2| {
        all()
            .flat_map(|tower| tower.gangways().collect::<Vec<_>>())
            .find(|plank| plank.holds(at))
    };
    // From the ship's deck, round the hatch to wherever that is.
    let round = |to: Vec2| match ship.holds(from) {
        true => ship.way(from, to),
        false => to,
    };
    match (storey == Storey::ABOARD, leads_on == Storey::ABOARD) {
        (true, true) => Some(round(match (plank_under(leader), ship.holds(from)) {
            (Some(plank), _) => plank.keep(goal, BESIDE),
            (None, true) => ship.keep(goal, BESIDE),
            (None, false) => plank_under(from).map_or(ship.keep(goal, BESIDE), Gangway::end),
        })),
        (false, true) => {
            let plank = tied?;
            let on_its_tower = all().any(|tower| {
                tower.core().holds(from) && tower.gangways().any(|other| other.from == plank.from)
            });
            if storey != Storey::DECK || !on_its_tower {
                return None;
            }
            Some(match plank.lined_up(from) {
                true => plank.end(),
                false => plank.from,
            })
        }
        (true, false) => Some(round(match plank_under(from) {
            Some(plank) => plank.from,
            None => tied.map_or(ship.keep(goal, BESIDE), |plank| plank.landing()),
        })),
        (false, false) => None,
    }
}

/// Where a body on the ground with footprint `feet` standing at `at` is
/// pushed to so it is clear of everything built. For what walks but never
/// rides, `now` is `None` and every shaft is closed.
pub fn clear_of_structures(at: Vec2, feet: f32, now: Option<WorldTime>) -> Vec2 {
    clear_on(at, feet, now, Storey::GROUND)
}

/// What is solid on each settlement's open ground, in the world: its
/// fences, wells, stalls and carts, its walls and its water. Kept by
/// settlement so what is near one is asked of it alone: a box round two
/// settlements far apart takes in the open field between them.
struct Laid {
    areas: Vec<Vec<Area>>,
    /// The square round each settlement's, so a step far from one asks none
    /// of them.
    rounds: Vec<Area>,
}

impl Laid {
    /// As `estate` stands, each settlement nothing of which is changed kept
    /// from `rows`.
    fn of(estate: &Estate, rows: Option<&Laid>) -> Laid {
        let areas: Vec<Vec<Area>> = crate::settlement::settlements()
            .iter()
            .enumerate()
            .map(|(at, settlement)| match rows {
                Some(rows) if !estate.changes(Town::Row(settlement.id)) => rows.areas[at].clone(),
                _ => settlement
                    .solids_in(estate)
                    .into_iter()
                    .map(|(low, high)| Area {
                        low: low * TILE_SIZE as f32,
                        high: high * TILE_SIZE as f32,
                    })
                    .collect(),
            })
            .collect();
        let rounds = areas
            .iter()
            .map(|areas| {
                areas.iter().fold(
                    Area {
                        low: Vec2::splat(f32::INFINITY),
                        high: Vec2::splat(f32::NEG_INFINITY),
                    },
                    |round, area| Area {
                        low: round.low.min(area.low),
                        high: round.high.max(area.high),
                    },
                )
            })
            .collect();
        Laid { areas, rounds }
    }
}

use crate::memo::{Held, Kept};

thread_local! {
    static LAID_HELD: RefCell<Held<Laid>> = const { RefCell::new((None, None)) };
}

/// The rows' solids and the estate's, as the houses are raised.
static LAID: Kept<Laid> = Kept::new(&LAID_HELD);

/// A generated place's solids, by its region and the estate they were made of.
type Solids = crate::memo::TileMap<(IVec2, Stamp), Arc<[Area]>>;

thread_local! {
    static GENERATED_LAID: RefCell<Solids> = RefCell::new(crate::memo::TileMap::default());
}

/// What is solid on each generated place's open ground, in the world, by
/// region and the estate it was made of, for every thread: a bridge swapped
/// there moves its rails.
static GENERATED_LAID_SHARED: crate::memo::Shared<(IVec2, Stamp), Arc<[Area]>> =
    crate::memo::Shared::new(GENERATED_KEPT * 8);

/// How many generated places' solids a thread keeps.
const GENERATED_KEPT: usize = 16;

/// `out` pushed off what is solid on the open ground of each generated place
/// whose bounds hold it.
fn clear_of_generated(out: Vec2, feet: f32) -> Vec2 {
    let mut out = out;
    let stamp = estate::stamp();
    crate::generated::find::<()>(world_to_tile(out), |place| {
        let areas = GENERATED_LAID_SHARED.recall(
            &GENERATED_LAID,
            GENERATED_KEPT,
            (place.region, stamp),
            || {
                place
                    .row
                    .solids()
                    .into_iter()
                    .map(|(low, high)| Area {
                        low: low * TILE_SIZE as f32,
                        high: high * TILE_SIZE as f32,
                    })
                    .collect()
            },
        );
        out = areas
            .iter()
            .fold(out, |out, area| area.grown(feet).push_out(out));
        None
    });
    out
}

/// `ask` put to what is solid on open ground, settlement by settlement.
fn laid<T>(ask: impl FnOnce(&Laid) -> T) -> T {
    let laid = LAID.get(
        || Laid::of(&Estate::rows(), None),
        |rows, estate| Laid::of(estate, Some(rows)),
    );
    ask(&laid)
}

/// [`clear_of_structures`] for a body on `storey`, kept by that storey's
/// walls in a house.
fn clear_on(at: Vec2, feet: f32, now: Option<WorldTime>, storey: Storey) -> Vec2 {
    let mut out = at;
    if storey == Storey::GROUND {
        out = laid(|laid| {
            laid.areas
                .iter()
                .zip(&laid.rounds)
                .filter(|(_, round)| round.grown(feet + 1.0).holds(out))
                .flat_map(|(areas, _)| areas)
                .fold(out, |out, area| area.grown(feet).push_out(out))
        });
        out = clear_of_generated(out, feet);
        out = crate::bridge::clear(out, feet, now);
        out = crate::great_doors::shut()
            .map(|(low, high)| Area { low, high })
            .fold(out, |out, door| door.grown(feet).push_out(out));
    }
    // A house's door shut is its doorway walled, on its own storey.
    out = crate::great_doors::shut_on(storey.0)
        .map(|(low, high)| Area { low, high })
        .fold(out, |out, door| door.grown(feet).push_out(out));
    // A core is its house's, walked in by its door. A shaft is shut to what
    // never rides; to what does, `step_on` shuts its gate.
    if now.is_none() {
        for structure in all() {
            for which in 0..CARS {
                out = structure.shaft(which).grown(feet).push_out(out);
            }
        }
    }
    house::clear_of_walls(out, storey, feet)
}

/// Whether a body on `storey` at `at` walks straight at where it is going
/// rather than by a route: a route is laid over the ground, and a body on a
/// stair or a house's upper floor is not on it. A house's floor is one room,
/// and its walls slide a body along them.
pub fn walks_straight(at: Vec2, storey: Storey) -> bool {
    // In a car the walk rule knows which side is open when, and the router,
    // which has no clock, walls them all but the mouth: a rider at the top
    // was routed back toward the mouth and pressed in the corner until the
    // car went down again.
    matches!(tower_at(at), Some(Kind::Shaft(..)))
        || storey == Storey::DECK
        || storey == Storey::ABOARD
        || house::on_a_stair(at, storey)
        || (storey != Storey::GROUND
            && house::standing(at, storey).is_some_and(|on| on != Storey::GROUND))
        || curtain::on_walk(at, storey)
}

/// The ground, in tiles, a body aboard a ship at `at` is raised from: the
/// ship's own [`airship::Course::floor`], which eases between its towers
/// where the ground under it steps a level at a time. `None` on a gangway,
/// or far from every deck, for [`footing`] to answer.
pub fn floor(at: Vec2, now: WorldTime) -> Option<f32> {
    if plank_under(at, now).is_some() {
        return None;
    }
    airship::nearest(at, now).map(|ship| airship::course(ship, now).floor)
}

/// Whose ground a body aboard at `at` is raised from: a gangway's is its
/// tower's, which the plank is built level with, and the ship's is the ground
/// under its middle, which the hull is drawn over. Never the ground under the
/// body itself, which rises and falls under a plank or a hull that does not.
pub fn footing(at: Vec2, now: WorldTime) -> Vec2 {
    plank_under(at, now).map_or_else(
        || airship::nearest(at, now).map_or(at, |ship| airship::deck(ship, now).middle),
        |tower| tower.stands,
    )
}

/// The storey a body drawn at `at` stands on, of the two a tower's deck and
/// the ship tied to it make one walk of. A body drawn on the interpolation
/// timeline has its place a tick or two behind its storey.
pub fn drawn_on(at: Vec2, storey: Storey, now: WorldTime) -> Storey {
    let in_core = || matches!(tower_at(at), Some(Kind::Core(_)));
    match storey {
        Storey::DECK
            if !in_core()
                && (plank_under(at, now).is_some() || airship::aboard(at, now).is_some()) =>
        {
            Storey::ABOARD
        }
        Storey::ABOARD if in_core() => Storey::DECK,
        _ => storey,
    }
}

/// The tower whose gangway a body aboard at `at` stands on. Not one a ship
/// flies over: that deck's body is carried at the ship's height.
fn plank_under(at: Vec2, now: WorldTime) -> Option<Structure> {
    all().enumerate().find_map(|(i, tower)| {
        BERTHS
            .into_iter()
            .any(|berth| {
                tower.gangway(berth).holds(at) && !passing_over(at, tied_at(i, berth, now), now)
            })
            .then_some(tower)
    })
}

/// The ship tied up at tower `i`'s `berth` at `now`.
fn tied_at(i: usize, berth: Vec2, now: WorldTime) -> Option<airship::Ship> {
    airship::tied(i, now)
        .find(|(_, at)| at.face == berth)
        .map(|(ship, _)| ship)
}

/// Whether the deck over `at` is a ship's other than `tied`'s, risen off
/// the gangway's level: one flying past it, which a body there is aboard
/// rather than on the plank below.
fn passing_over(at: Vec2, tied: Option<airship::Ship>, now: WorldTime) -> bool {
    airship::aboard(at, now).is_some_and(|ship| {
        Some(ship) != tied && airship::course(ship, now).up > airship::LEVEL_WITH_A_GANGWAY
    })
}

/// Where a body on `storey` at `then` has been carried to by `now`: on the
/// hull, with it, the end of a gangway over it as well; anywhere else nowhere.
/// Asked every tick, standing still or not, before the body's own step.
pub fn ride(at: Vec2, storey: Storey, then: WorldTime, now: WorldTime) -> Vec2 {
    if storey != Storey::ABOARD {
        return at;
    }
    match airship::aboard(at, then) {
        Some(ship) => airship::carried(ship, at, then, now),
        None => at,
    }
}

/// A step by a body on the ship or its gangway. The gangway is the tower's,
/// and leads back onto its deck; the ship is crossed to and from it only while
/// tied up at that tower.
fn aboard(from: Vec2, to: Vec2, feet: f32, now: WorldTime) -> (Vec2, Storey) {
    for (i, structure) in all().enumerate() {
        let core = structure.core();
        for berth in BERTHS {
            let gangway = structure.gangway(berth);
            let tied = tied_at(i, berth, now);
            // The deck of whichever ship lies at this berth now.
            let moored = tied.map(|ship| airship::deck(ship, now));
            if gangway.holds(from) && !passing_over(from, tied, now) {
                if core.holds(to) {
                    return (to, Storey::DECK);
                }
                if gangway.holds(to) || moored.is_some_and(|ship| ship.holds(to)) {
                    return (to, Storey::ABOARD);
                }
                return (gangway.keep(to, feet), Storey::ABOARD);
            }
            if moored.is_some() && gangway.holds(to) && !passing_over(from, tied, now) {
                return (to, Storey::ABOARD);
            }
        }
    }
    match airship::nearest(from, now) {
        Some(ship) => (airship::deck(ship, now).keep(to, feet), Storey::ABOARD),
        None => (from, Storey::ABOARD),
    }
}

/// A plank out from a tower's deck, from `from` and `length` along `across`.
#[derive(Clone, Copy)]
struct Gangway {
    from: Vec2,
    across: Vec2,
    length: f32,
}

impl Gangway {
    fn holds(self, at: Vec2) -> bool {
        let d = at - self.from;
        let out = d.dot(self.across);
        (0.0..=self.length).contains(&out) && d.dot(self.across.perp()).abs() < GANGWAY_HALF
    }

    /// Where it ends, out over the hull.
    fn end(self) -> Vec2 {
        self.from + self.across * self.length
    }

    /// Its last stretch before the hull, where a body coming off the ship
    /// steps onto it.
    fn landing(self) -> Vec2 {
        self.end() - self.across * GANGWAY_OVER * 2.0
    }

    /// Whether `at` is square on to it, near enough its middle line to walk
    /// straight out along it rather than into its rail.
    fn lined_up(self, at: Vec2) -> bool {
        (at - self.from).dot(self.across.perp()).abs() < GANGWAY_HALF / 2.0
    }

    fn keep(self, at: Vec2, feet: f32) -> Vec2 {
        let d = at - self.from;
        let out = d.dot(self.across).clamp(0.0, self.length - feet);
        let side = d
            .dot(self.across.perp())
            .clamp(feet - GANGWAY_HALF, GANGWAY_HALF - feet);
        self.from + self.across * out + self.across.perp() * side
    }
}

/// A square of ground, in the world.
#[derive(Clone, Copy)]
pub(crate) struct Area {
    low: Vec2,
    high: Vec2,
}

impl Area {
    fn spanning(middle: Vec2, half_tiles: Vec2) -> Self {
        let half = half_tiles * TILE_SIZE as f32;
        Area {
            low: middle - half,
            high: middle + half,
        }
    }

    fn around(middle: Vec2, half_tiles: f32) -> Self {
        let half = Vec2::splat(half_tiles * TILE_SIZE as f32);
        Area {
            low: middle - half,
            high: middle + half,
        }
    }

    fn holds(self, at: Vec2) -> bool {
        at.cmpge(self.low).all() && at.cmplt(self.high).all()
    }

    fn grown(self, by: f32) -> Self {
        Area {
            low: self.low - Vec2::splat(by),
            high: self.high + Vec2::splat(by),
        }
    }

    /// Out the nearest side, or `at` where it is already out.
    fn push_out(self, at: Vec2) -> Vec2 {
        if !at.cmpgt(self.low).all() || !at.cmplt(self.high).all() {
            return at;
        }
        [
            (at.x - self.low.x, Vec2::new(self.low.x, at.y)),
            (self.high.x - at.x, Vec2::new(self.high.x, at.y)),
            (at.y - self.low.y, Vec2::new(at.x, self.low.y)),
            (self.high.y - at.y, Vec2::new(at.x, self.high.y)),
        ]
        .into_iter()
        .min_by(|a, b| a.0.total_cmp(&b.0))
        .map_or(at, |(_, side)| side)
    }

    /// How far `at` is from the square, nought inside it.
    fn distance(self, at: Vec2) -> f32 {
        (self.low - at).max(at - self.high).max(Vec2::ZERO).length()
    }

    /// Held inside, `feet` from every side.
    fn keep(self, at: Vec2, feet: f32) -> Vec2 {
        at.clamp(self.low + Vec2::splat(feet), self.high - Vec2::splat(feet))
    }

    /// How far in `at` is from its nearest side: nought outside.
    fn depth(self, at: Vec2) -> f32 {
        if !at.cmpgt(self.low).all() || !at.cmplt(self.high).all() {
            return 0.0;
        }
        (at - self.low).min(self.high - at).min_element()
    }

    /// Where a step from `from` toward `to` ends that may go no deeper in than
    /// `from` was: all of it, sliding along a side, or stopped at the side on
    /// its way. Never back past `from`.
    fn refuse(self, from: Vec2, to: Vec2) -> Vec2 {
        let was = self.depth(from);
        if self.depth(to) <= was {
            return to;
        }
        let stopped = |toward: Vec2| {
            let (mut kept, mut over) = (0.0_f32, 1.0_f32);
            for _ in 0..16 {
                let half = (kept + over) / 2.0;
                match self.depth(from.lerp(toward, half)) <= was {
                    true => kept = half,
                    false => over = half,
                }
            }
            from.lerp(toward, kept)
        };
        let way = to - from;
        [
            stopped(to),
            stopped(Vec2::new(to.x, from.y)),
            stopped(Vec2::new(from.x, to.y)),
        ]
        .into_iter()
        .max_by(|a, b| (*a - from).dot(way).total_cmp(&(*b - from).dot(way)))
        .unwrap_or(from)
    }

    /// [`Self::keep`], but a body already nearer a side than `feet` is let
    /// stay there rather than put back in, and not let nearer.
    fn keep_from(self, from: Vec2, at: Vec2, feet: f32) -> Vec2 {
        let low = (self.low + Vec2::splat(feet)).min(from);
        let high = (self.high - Vec2::splat(feet)).max(from);
        at.clamp(low, high)
    }

    /// [`Self::keep`] but up to the very edge it shares with `beside`, so a
    /// body may step across into it.
    fn keep_open_to(self, at: Vec2, feet: f32, beside: Area) -> Vec2 {
        let (mut low, mut high) = (self.low + Vec2::splat(feet), self.high - Vec2::splat(feet));
        let meet = |a: f32, b: f32| (a - b).abs() < 0.01;
        if meet(beside.high.x, self.low.x) {
            low.x = self.low.x;
        }
        if meet(beside.low.x, self.high.x) {
            high.x = self.high.x;
        }
        if meet(beside.high.y, self.low.y) {
            low.y = self.low.y;
        }
        if meet(beside.low.y, self.high.y) {
            high.y = self.high.y;
        }
        at.clamp(low, high)
    }
}

#[cfg(feature = "bevy")]
pub use ecs::*;

#[cfg(feature = "bevy")]
mod ecs {
    use bevy_ecs::prelude::*;
    use bevy_math::Vec2;

    use super::{Run, Structure, all, runs};

    /// A dock tower, on its own entity.
    #[derive(Component, Debug, Clone, Copy, PartialEq)]
    pub struct Tower {
        /// Which of [`all`] and of the docks it is.
        pub dock: usize,
        /// Its ground origin in the world.
        pub stands: Vec2,
    }

    impl Tower {
        /// What it is built of.
        pub fn structure(&self) -> Structure {
            all().nth(self.dock).expect("a tower is one of all()")
        }
    }

    /// A run of curtain wall, on its own entity.
    #[derive(Component, Debug, Clone, Copy, PartialEq, Eq)]
    pub struct Wall {
        /// Its [`Run::id`].
        pub run: u16,
    }

    impl Wall {
        /// The run it is.
        pub fn run(&self) -> Run {
            runs()
                .nth(usize::from(self.run))
                .expect("a wall is one of runs()")
        }
    }

    #[derive(Resource)]
    struct Spawned;

    /// Every dock tower and every run of curtain wall on its own entity.
    /// Each end adds this at `Startup` and a client hosting its own world has
    /// both in one `World`, so it is exclusive and marked, as
    /// `settlement::spawn` is.
    pub fn spawn(world: &mut World) {
        if world.contains_resource::<Spawned>() {
            return;
        }
        world.insert_resource(Spawned);
        for (dock, structure) in all().enumerate() {
            world.spawn(Tower {
                dock,
                stands: structure.stands,
            });
        }
        for run in runs() {
            world.spawn(Wall { run: run.id });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FEET: f32 = 4.0;

    /// Drawn a tick behind its storey, a body stepping off a tied ship onto
    /// the tower is still drawn on the ship, and one stepping aboard still in
    /// the core: each stands where it is drawn, not on the ground below.
    #[test]
    fn a_body_drawn_behind_its_storey_stands_where_it_is_drawn() {
        let ship = airship::Ship { route: 0, nth: 0 };
        let mut now = WorldTime { elapsed: 0.0 };
        let dock = loop {
            if let Some(dock) = airship::course(ship, now).docked {
                break dock;
            }
            now.elapsed += 1.0;
        };
        let tower = all().nth(dock).unwrap();
        let hull = airship::deck(ship, now).middle;
        assert_eq!(drawn_on(hull, Storey::DECK, now), Storey::ABOARD);
        assert_eq!(drawn_on(tower.stands, Storey::ABOARD, now), Storey::DECK);
        for plank in tower.gangways() {
            let middle = plank.from + plank.across * plank.length / 2.0;
            assert_eq!(drawn_on(middle, Storey::DECK, now), Storey::ABOARD);
        }
        let field = tower.stands + Vec2::splat(4000.0);
        assert_eq!(drawn_on(field, Storey::GROUND, now), Storey::GROUND);
    }

    /// Crossing, the storey turns from the tower's deck to the ship's a frame
    /// or two apart from the place: either way the plank is the plank.
    #[test]
    fn a_plank_is_the_decks_height_under_either_storey() {
        let now = WorldTime { elapsed: 0.0 };
        for tower in all() {
            for plank in tower.gangways() {
                let middle = plank.from + plank.across * plank.length / 2.0;
                for storey in [Storey::DECK, Storey::ABOARD] {
                    assert_eq!(elevation(middle, storey, now), deck_height(), "{storey:?}");
                }
            }
        }
    }

    fn at_time(seconds: f64) -> WorldTime {
        WorldTime { elapsed: seconds }
    }

    fn down() -> WorldTime {
        at_time(1.0)
    }

    fn riding() -> WorldTime {
        at_time(CAR_WAITS + CAR_RIDES / 2.0)
    }

    fn up() -> WorldTime {
        at_time(CAR_WAITS + CAR_RIDES + 1.0)
    }

    /// `tiles` west of `t`'s core's west edge, on its middle line: negative
    /// is in on the core.
    fn west_of(t: &Structure, tiles: f32) -> Vec2 {
        let core = t.core();
        Vec2::new(
            core.low.x - tiles * TILE_SIZE as f32,
            (core.low.y + core.high.y) / 2.0,
        )
    }

    fn tower() -> Structure {
        all().next().unwrap()
    }

    /// A body upstairs and one on the floor under it are out of every reach
    /// by the storeys they keep, where a guess off the ground puts them side
    /// by side.
    #[test]
    fn a_floor_between_two_kept_storeys_is_out_of_reach() {
        let house = houses()
            .find(|house| house.plan.storeys() > 1)
            .expect("a house with an upstairs");
        let tile = TILE_SIZE as f32;
        let up = house.origin() + Vec2::new(1.5, 1.5) * tile;
        let below = up + Vec2::X * 4.0;
        let now = WorldTime::default();
        assert_eq!(
            apart_kept(up, Some(Storey(1)), below, Some(Storey::GROUND), now),
            f32::INFINITY
        );
        assert!(apart(up, below, now) < tile, "the guess is what was wrong");
        assert!(
            apart_kept(
                up,
                Some(Storey(1)),
                below + Vec2::ZERO,
                Some(Storey(1)),
                now
            ) < tile
        );
    }

    #[test]
    fn a_tower_stands_at_every_dock() {
        assert_eq!(all().count(), docks().len());
        for (structure, dock) in all().zip(docks()) {
            assert_eq!(structure.stands, dock.stands);
        }
    }

    #[test]
    fn the_car_keeps_its_timetable() {
        assert_eq!(car(down()), Car::Down);
        assert_eq!(car_floor(down()), 0.0);
        assert_eq!(car(riding()), Car::Riding);
        let halfway = car_floor(riding());
        assert!(halfway > 0.0 && halfway < deck_height());
        assert_eq!(car(up()), Car::Up);
        assert_eq!(car_floor(up()), deck_height());
    }

    /// One rope: while one car waits at the bottom the other waits at the
    /// top, and they pass each other riding.
    #[test]
    fn the_two_cars_are_at_opposite_ends() {
        let mut seconds = 0.0;
        while seconds < 2.0 * (CAR_WAITS + CAR_RIDES) {
            let now = at_time(seconds);
            match car_of(now, 0) {
                Car::Down => assert_eq!(car_of(now, 1), Car::Up, "at {seconds}"),
                Car::Up => assert_eq!(car_of(now, 1), Car::Down, "at {seconds}"),
                Car::Riding => assert_eq!(car_of(now, 1), Car::Riding, "at {seconds}"),
            }
            let floors = car_floor_of(now, 0) + car_floor_of(now, 1);
            assert!((floors - deck_height()).abs() < 1e-3, "at {seconds}");
            seconds += 0.25;
        }
    }

    /// A body in the second car is as high as that car, not the first.
    #[test]
    fn a_rider_in_the_second_car_rises_with_it() {
        let t = tower();
        let now = at_time(CAR_WAITS + CAR_RIDES / 3.0);
        let second = elevation(t.car_of(1), Storey::GROUND, now);
        assert!((second - car_floor_of(now, 1)).abs() < 1e-4);
        assert!((second - car_floor_of(now, 0)).abs() > 1.0);
    }

    #[test]
    fn a_body_in_a_shaft_is_in_that_car() {
        let t = tower();
        for which in 0..CARS {
            assert_eq!(shaft_car(t.car_of(which)), Some(which));
            assert_eq!(shaft_car(t.boarding_of(which)), None);
        }
    }

    /// From the ground, the car that is down is the one walked into.
    #[test]
    fn the_car_at_the_bottom_is_the_one_boarded() {
        let t = tower();
        for now in [down(), up()] {
            let open = (0..CARS)
                .find(|which| car_of(now, *which) == Car::Down)
                .unwrap();
            let door = t.boarding_of(open);
            let (ended, _) = step_on(door, t.car_of(open), Storey::GROUND, FEET, now);
            assert!(
                t.shaft(open).holds(ended),
                "kept out of the car down at {now:?}"
            );
        }
    }

    #[test]
    fn the_car_never_jumps() {
        let mut was = car_floor(at_time(0.0));
        let mut seconds = 0.0;
        while seconds < 4.0 * (CAR_WAITS + CAR_RIDES) {
            seconds += 0.05;
            let now = car_floor(at_time(seconds));
            assert!((now - was).abs() < 0.2, "jumped at {seconds}");
            was = now;
        }
    }

    #[test]
    fn nobody_on_the_ground_gets_into_the_core() {
        let t = tower();
        // Below its west door, where the wall is whole.
        let along = Vec2::new(
            0.0,
            t.core().low.y + 1.5 * TILE_SIZE as f32 - west_of(&t, 0.0).y,
        );
        let outside = west_of(&t, 0.5) + along;
        let inside = west_of(&t, -0.5) + along;
        for now in [down(), riding(), up()] {
            let ended = step(outside, inside, FEET, now);
            assert!(!t.core().holds(ended), "walked into the core at {now:?}");
        }
    }

    #[test]
    fn the_car_is_boarded_only_while_it_is_down() {
        let t = tower();
        let below = t.car() + Vec2::new(0.0, -2.0) * TILE_SIZE as f32;
        let aboard = t.car();
        assert_eq!(step(below, aboard, FEET, down()), aboard);
        assert!(!t.shaft(0).holds(step(below, aboard, FEET, riding())));
        assert!(!t.shaft(0).holds(step(below, aboard, FEET, up())));
    }

    /// The car down is not left for the one beside it, which is up at the
    /// deck: across the wall between them, a body stood at once at the top.
    #[test]
    fn the_car_down_is_not_left_for_the_car_up_beside_it() {
        let t = tower();
        let now = down();
        let (down_car, up_car) = (0, 1);
        assert_eq!(car_of(now, up_car), Car::Up);
        let (ended, storey) = step_on(
            t.car_of(down_car),
            t.car_of(up_car),
            Storey::GROUND,
            FEET,
            now,
        );
        assert!(!t.shaft(up_car).holds(ended), "walked into the car up");
        assert!(elevation(ended, storey, now) < 1.0, "stood at the top");
    }

    /// Down at the bottom, each car is walked out of by its mouth and by no
    /// other side, and walked into by no other side either.
    #[test]
    fn a_car_down_is_left_only_by_its_mouth() {
        let t = tower();
        let tile = TILE_SIZE as f32;
        for which in 0..CARS {
            let now = [down(), up()]
                .into_iter()
                .find(|now| car_of(*now, which) == Car::Down)
                .unwrap();
            let sides = sides(which);
            for side in [Side::North, Side::East, Side::South, Side::West] {
                let out = side.out().as_vec2() * tile;
                let mut on = (t.car_of(which), Storey::GROUND);
                for _ in 0..40 {
                    on = step_on(on.0, on.0 + out / 4.0, on.1, FEET, now);
                }
                assert_eq!(
                    t.shaft(which).holds(on.0),
                    side != sides.mouth,
                    "car {which} walked out {side:?} to {:?}",
                    on.0
                );
                if side == sides.mouth || side == sides.top {
                    continue;
                }
                let beyond = t.car_of(which) + out * (CAR_HALF + 1.0);
                let mut at = beyond;
                for _ in 0..40 {
                    at = step(at, at - out / 4.0, FEET, now);
                }
                assert!(
                    !t.shaft(which).holds(at),
                    "car {which} walked into from {side:?}, to {at:?}"
                );
            }
        }
    }

    /// Each car is railed along its walled sides and no others, and gated
    /// across its mouth and its top.
    #[test]
    fn a_cars_rails_are_its_walls() {
        let side_of = |at: Vec2| match (at.x.abs() > 1.0, at.x > 0.0, at.y > 0.0) {
            (true, true, _) => Side::East,
            (true, false, _) => Side::West,
            (false, _, true) => Side::North,
            (false, _, false) => Side::South,
        };
        for which in 0..CARS {
            let sides = sides(which);
            let mut railed: Vec<Side> = car_pieces(which)
                .iter()
                .filter(|placed| placed.piece != "car")
                .map(|placed| side_of(placed.at))
                .collect();
            assert_eq!(railed.len(), 6, "car {which}: {railed:?}");
            railed.dedup();
            assert_eq!(railed, sides.walled.to_vec(), "car {which}");
            for (placed, top) in gate_pieces(which) {
                let side = side_of(placed.at);
                assert_eq!(side, if top { sides.top } else { sides.mouth });
            }
            assert_eq!(gate_pieces(which).len(), 6);
        }
    }

    #[test]
    fn a_rider_is_held_in_the_car_on_the_way() {
        let t = tower();
        let off = t.car() + Vec2::new(0.0, -3.0) * TILE_SIZE as f32;
        assert!(t.shaft(0).holds(step(t.car(), off, FEET, riding())));
    }

    #[test]
    fn at_the_top_the_rider_steps_onto_the_deck_and_back() {
        let t = tower();
        let deck = t.stands + Vec2::new(1.0, -1.0) * TILE_SIZE as f32;
        assert_eq!(
            step_on(t.car(), deck, Storey::GROUND, FEET, up()),
            (deck, Storey::DECK)
        );
        assert_eq!(elevation(deck, Storey::DECK, up()), deck_height());
        assert_eq!(step_on(deck, t.car(), Storey::DECK, FEET, up()).0, t.car());
    }

    #[test]
    fn a_rider_walks_off_the_deck_into_the_car_at_the_top() {
        let t = tower();
        let mut on = (
            t.stands + Vec2::new(1.0, -1.0) * TILE_SIZE as f32,
            Storey::DECK,
        );
        for _ in 0..60 {
            on = step_on(on.0, on.0 + Vec2::X * 3.0, on.1, FEET, up());
        }
        assert!(t.shaft(0).holds(on.0), "stuck on the deck at {:?}", on.0);
        // And down it goes with the car, and off at the bottom.
        let mut at = t.car();
        for _ in 0..40 {
            at = step(at, at - Vec2::Y * 3.0, FEET, down());
        }
        assert!(
            !t.shaft(0).holds(at) && !t.core().holds(at),
            "stuck in the car at {at:?}"
        );
    }

    /// Pressed at a rail at the top, a rider stands still in the car; pressed
    /// west, it is off onto the deck.
    #[test]
    fn a_rider_pressing_at_the_top_holds_one_place() {
        let t = tower();
        let now = up();
        let stride = crate::sheet::WALK_SPEED / 30.0;
        for way in [Vec2::X, Vec2::Y, Vec2::NEG_Y] {
            let mut on = (t.car(), Storey::GROUND);
            let mut held = Vec::new();
            for tick in 0..300 {
                on = step_on(on.0, on.0 + way * stride, on.1, FEET, now);
                if tick >= 60 {
                    held.push(on);
                }
            }
            assert!(
                held.iter().all(|at| *at == held[0]),
                "pressing {way} moved: {held:?}"
            );
            assert!(t.shaft(0).holds(held[0].0), "pressing {way} left the car");
            assert_eq!(held[0].1, Storey::GROUND);
        }
        let mut on = (t.car(), Storey::GROUND);
        for _ in 0..30 {
            on = step_on(on.0, on.0 - Vec2::X * stride, on.1, FEET, now);
        }
        assert_eq!(on.1, Storey::DECK, "pressing west stayed in the car");
    }

    /// Each mouth opens as its car arrives, calls last, shuts before the car
    /// leaves, and says how long until it opens again.
    #[test]
    fn a_mouth_keeps_its_cars_timetable() {
        let shuts = CAR_WAITS - GATE_SWINGS;
        for which in 0..CARS {
            for (top, arrives) in [(false, 0.0), (true, CAR_WAITS + CAR_RIDES)] {
                let offset = which as f64 * (CAR_WAITS + CAR_RIDES);
                let at =
                    |into: f64| at_time(arrives + into - offset + 4.0 * (CAR_WAITS + CAR_RIDES));
                assert!(matches!(mouth(at(0.1), which, top), Mouth::Open { .. }));
                assert_eq!(next(at(0.1), which, top), 0.0);
                assert!(matches!(
                    mouth(at(shuts - 1.0), which, top),
                    Mouth::LastCall { .. }
                ));
                let shut = mouth(at(shuts + 0.1), which, top);
                assert!(!shut.open(), "{which} {top}: {shut:?}");
                let left = next(at(shuts + 0.1), which, top);
                let round = 2.0 * (CAR_WAITS + CAR_RIDES);
                assert!((left - (round - shuts - 0.1)).abs() < 1e-6, "{left}");
                assert_eq!(gate_open(at(CAR_WAITS / 2.0), which, top), 1.0);
                assert_eq!(gate_open(at(CAR_WAITS + 0.1), which, top), 0.0);
                let swinging = gate_open(at(shuts + GATE_SWINGS / 2.0), which, top);
                assert!(swinging > 0.0 && swinging < 1.0);
                // A car open at the bottom is the car its mouth says.
                if !top {
                    assert_eq!(car_of(at(0.1), which), Car::Down);
                }
            }
        }
    }

    /// The count of mouths turned moves when, and only when, a mouth opens
    /// or shuts.
    #[test]
    fn the_lift_turns_when_a_mouth_does() {
        let open = |now| {
            (0..CARS)
                .flat_map(|which| [false, true].map(|top| mouth(now, which, top).open()))
                .collect::<Vec<_>>()
        };
        let mut seconds = 0.05;
        while seconds < 3.0 * (CAR_WAITS + CAR_RIDES) {
            let (was, now) = (at_time(seconds - 0.1), at_time(seconds));
            assert_eq!(
                turned(was) != turned(now),
                open(was) != open(now),
                "at {seconds}"
            );
            seconds += 0.1;
        }
    }

    /// Walked in from where a body waits, setting off at the last call, it
    /// is in the car when the car goes.
    #[test]
    fn a_walker_setting_off_on_the_last_call_boards() {
        let t = tower();
        let stride = crate::sheet::WALK_SPEED / 30.0;
        for which in 0..CARS {
            let inward = -sides(which).mouth.out().as_vec2();
            let call = CAR_WAITS - GATE_SWINGS - LAST_CALL + 0.05;
            let mut on = (t.boarding_of(which), Storey::GROUND);
            let mut now = at_time(call + which as f64 * (CAR_WAITS + CAR_RIDES));
            assert!(matches!(mouth(now, which, false), Mouth::LastCall { .. }));
            for tick in 0..240 {
                if tick < 30 {
                    on = step_on(on.0, on.0 + inward * stride, on.1, FEET, now);
                }
                now.elapsed += 1.0 / 30.0;
            }
            assert_eq!(car_of(now, which), Car::Riding);
            assert!(
                t.shaft(which).holds(on.0),
                "car {which}: left behind at {:?}",
                on.0
            );
            assert!(elevation(on.0, on.1, now) > 0.5);
        }
    }

    /// Walking in as the gate shuts, a body is in if it was in when it shut;
    /// otherwise stopped at the gate where it meets it, or where the gate
    /// caught it halfway: never pushed back past where it was or aside.
    #[test]
    fn a_step_too_late_stops_at_the_gate() {
        let t = tower();
        let stride = crate::sheet::WALK_SPEED / 30.0;
        for which in 0..CARS {
            let out = sides(which).mouth.out().as_vec2();
            let (inward, aside) = (-out, out.perp());
            let mouth_in = (t.car_of(which) + out * CAR_HALF * TILE_SIZE as f32).dot(inward);
            let shuts = CAR_WAITS - GATE_SWINGS + which as f64 * (CAR_WAITS + CAR_RIDES);
            for ahead in [0.6, 0.45, 0.35, 0.3, 0.2, 0.05, 0.0] {
                let mut now = at_time(shuts - ahead);
                let mut at = t.boarding_of(which);
                let mut storey = Storey::GROUND;
                let mut caught = None;
                for _ in 0..90 {
                    if caught.is_none() && !mouth(now, which, false).open() {
                        caught = Some(at);
                    }
                    let (to, on) = step_on(at, at + inward * stride, storey, FEET, now);
                    assert!(
                        to.dot(inward) >= at.dot(inward) - 1e-4,
                        "pushed back from {at} to {to}"
                    );
                    assert!(
                        (to - at).dot(aside).abs() < 1e-4,
                        "pushed aside from {at} to {to}"
                    );
                    (at, storey) = (to, on);
                    now.elapsed += 1.0 / 30.0;
                }
                let caught = caught.expect("the gate shut");
                match t.shaft(which).holds(caught) {
                    true => assert!(
                        t.shaft(which).holds(at),
                        "car {which}: left behind {ahead}s ahead"
                    ),
                    false => {
                        assert!(
                            !t.shaft(which).holds(at),
                            "car {which}: let in {ahead}s ahead"
                        );
                        let gate = (mouth_in - FEET).max(caught.dot(inward));
                        assert!(
                            (at.dot(inward) - gate).abs() < 0.05,
                            "car {which}, {ahead}s ahead: stopped at {at} not {gate}"
                        );
                    }
                }
                assert_eq!(elevation(at, storey, now) > 0.5, t.shaft(which).holds(at));
            }
        }
    }

    /// Half in the mouth when the gate shuts, a body is left standing there,
    /// let back out, and not let further in.
    #[test]
    fn a_gate_shut_on_a_body_halfway_leaves_it_standing() {
        let t = tower();
        let mouth_y = t.car().y - CAR_HALF * TILE_SIZE as f32;
        let halfway = Vec2::new(t.car().x, mouth_y - FEET / 2.0);
        let shut = at_time(CAR_WAITS - GATE_SWINGS / 2.0);
        assert!(!mouth(shut, 0, false).open());
        let (deeper, _) = step_on(halfway, halfway + Vec2::Y * 1.4, Storey::GROUND, FEET, shut);
        assert_eq!(deeper, halfway);
        let (back, _) = step_on(halfway, halfway - Vec2::Y * 1.4, Storey::GROUND, FEET, shut);
        assert_eq!(back, halfway - Vec2::Y * 1.4);
        let (along, _) = step_on(halfway, halfway + Vec2::X * 1.4, Storey::GROUND, FEET, shut);
        assert_eq!(along, halfway + Vec2::X * 1.4);
    }

    #[test]
    fn the_deck_is_not_left_but_by_the_car() {
        let t = tower();
        let deck = t.stands;
        let over = t.stands + Vec2::new(-4.0, 0.0) * TILE_SIZE as f32;
        assert!(t.core().holds(step(deck, over, FEET, up())));
        assert!(t.core().holds(step(deck, t.car(), FEET, riding())));
    }

    #[test]
    fn a_deck_is_out_of_reach_of_the_ground_under_it() {
        let t = tower();
        let edge = west_of(&t, -0.1);
        let under = west_of(&t, 0.3);
        assert!(
            apart_on(edge, Storey::DECK, under, Storey::GROUND, up())
                > deck_height() * TILE_SIZE as f32
        );
        let beside = under + Vec2::new(-1.0, 0.0) * TILE_SIZE as f32;
        assert_eq!(apart(under, beside, up()), under.distance(beside));
    }

    #[test]
    fn a_rider_rises_with_the_car() {
        let t = tower();
        for storey in [Storey::GROUND, Storey::DECK] {
            assert_eq!(elevation(t.car(), storey, down()), 0.0);
            assert_eq!(elevation(t.car(), storey, up()), deck_height());
        }
        let below = t.stands - Vec2::Y * (t.half.y + 2.0) * TILE_SIZE as f32;
        assert_eq!(elevation(below, Storey::GROUND, up()), 0.0);
        // A storey arriving before the step that earned it stands nobody on air.
        assert_eq!(elevation(below, Storey::DECK, up()), 0.0);
    }

    /// A storey is carried across the timetable: up from the ground in the
    /// car, off onto the deck at the top, back into the car and down, and off
    /// onto the ground at the bottom.
    #[test]
    fn a_body_changes_storey_only_off_the_car() {
        let t = tower();
        let below = t.car() + Vec2::new(0.0, -2.0) * TILE_SIZE as f32;
        let deck = t.stands + Vec2::new(1.0, -1.0) * TILE_SIZE as f32;
        // Boarding at the bottom, it is still on the ground's storey.
        let (aboard, storey) = step_on(below, t.car(), Storey::GROUND, FEET, down());
        assert_eq!((aboard, storey), (t.car(), Storey::GROUND));
        // Riding, it neither leaves nor changes floor.
        let (riding_at, storey) = step_on(aboard, deck, storey, FEET, riding());
        assert!(t.shaft(0).holds(riding_at));
        assert_eq!(storey, Storey::GROUND);
        // Off at the top, onto the deck's storey.
        let (on_deck, storey) = step_on(riding_at, deck, storey, FEET, up());
        assert_eq!((on_deck, storey), (deck, Storey::DECK));
        assert_eq!(elevation(on_deck, storey, up()), deck_height());
        // Back into the car, still the deck's, and off at the bottom onto the
        // ground's.
        let (aboard, storey) = step_on(on_deck, t.car(), storey, FEET, up());
        assert_eq!((aboard, storey), (t.car(), Storey::DECK));
        let mut at = aboard;
        let mut storey = storey;
        for _ in 0..40 {
            (at, storey) = step_on(at, at - Vec2::Y * 3.0, storey, FEET, down());
        }
        assert!(!t.shaft(0).holds(at), "stuck in the car at {at:?}");
        assert_eq!(storey, Storey::GROUND);
    }

    /// The storey and not the spot says which floor of the tower a body is
    /// on: the ground floor of its house, or the deck over it.
    #[test]
    fn the_storey_and_not_the_spot_decides_the_deck() {
        let t = tower();
        let west = t.stands - Vec2::X * TILE_SIZE as f32;
        for storey in [Storey::GROUND, Storey::DECK] {
            let (kept, on) = step_on(west, west - Vec2::X, storey, FEET, up());
            assert!(t.core().holds(kept), "{kept:?}");
            assert_eq!(on, storey);
        }
        assert_eq!(elevation(west, Storey::GROUND, up()), 0.0);
        assert_eq!(elevation(west, Storey::DECK, up()), deck_height());
    }

    /// Nobody picks a fight up or down a tower, nor across a ship's rail, but
    /// two on one level do, whatever storey each was left to `storey_at` for.
    #[test]
    fn a_fight_is_only_ever_taken_up_on_ones_own_level() {
        let t = tower();
        let edge = west_of(&t, -0.1);
        let under = west_of(&t, 0.3);
        let beside = under + Vec2::new(-1.0, 0.0) * TILE_SIZE as f32;
        assert!(!can_fight(
            edge,
            Some(Storey::DECK),
            under,
            Some(Storey::GROUND),
            up()
        ));
        assert!(can_fight(under, None, beside, Some(Storey::GROUND), up()));
        assert!(!can_fight(under, Some(Storey::ABOARD), beside, None, up()));
    }

    /// A deed is measured as a blow is: a tree under the deck is out of reach
    /// of the body standing over it.
    #[test]
    fn nothing_on_the_ground_is_reached_from_the_deck() {
        let t = tower();
        let edge = west_of(&t, -0.1);
        let tree = west_of(&t, 1.0);
        assert!(edge.distance(tree) < 48.0);
        assert!(!within_on(
            edge,
            Storey::DECK,
            tree,
            Storey::GROUND,
            48.0,
            up()
        ));
        let beside = tree + Vec2::new(-1.0, 0.0) * TILE_SIZE as f32;
        assert!(within(beside, tree, 48.0, up()));
    }

    /// What has no storey of its own is taken to stand where [`storey_at`]
    /// says, so the walk it takes is the walk it took before storeys.
    #[test]
    fn a_step_without_a_storey_is_the_step_with_the_one_it_stands_on() {
        let t = tower();
        let deck = t.stands + Vec2::new(1.0, -1.0) * TILE_SIZE as f32;
        let below = t.car() + Vec2::new(0.0, -2.0) * TILE_SIZE as f32;
        for now in [down(), riding(), up()] {
            for (from, to) in [(deck, t.car()), (below, t.car()), (t.car(), deck)] {
                assert_eq!(
                    step(from, to, FEET, now),
                    step_on(from, to, storey_at(from), FEET, now).0
                );
            }
        }
    }

    #[test]
    fn a_follower_goes_up_by_the_car_and_comes_down_by_it() {
        let t = tower();
        let below = t.stands + Vec2::new(0.0, -8.0) * TILE_SIZE as f32;
        let deck = t.stands;
        let way = |from, on, goal, leader, leads_on, now| {
            way_to_on(from, on, goal, leader, leads_on, now)
        };
        // Its leader up on the deck, on foot it climbs the tower's stair: it
        // is not sent to stand at a car.
        let climbing = way(below, Storey::GROUND, deck, deck, Storey::DECK, down());
        assert!((0..CARS).all(|car| !t.shaft(car).grown(FEET).holds(climbing)));
        // At the foot of the shafts it takes the car instead: up by the lift
        // its leader rode, not round to the stair.
        for which in 0..CARS {
            let foot = t.boarding_of(which);
            let boarding = way(foot, Storey::GROUND, deck, deck, Storey::DECK, down());
            let lift = (0..CARS).any(|car| {
                t.shaft(car).grown(FEET).holds(boarding) || boarding == t.boarding_of(car)
            });
            assert!(lift, "from car {which}'s mouth it went for {boarding:?}");
        }
        // In a car it rides it out, and at the top steps off toward the leader.
        assert_eq!(
            way(t.car(), Storey::GROUND, deck, deck, Storey::DECK, riding()),
            t.car()
        );
        assert_eq!(
            way(t.car(), Storey::GROUND, deck, deck, Storey::DECK, up()),
            deck
        );
        // And down: held in the car while it rides, off at the bottom.
        assert_eq!(
            way(
                t.car(),
                Storey::DECK,
                below,
                below,
                Storey::GROUND,
                riding()
            ),
            t.car()
        );
        assert_eq!(
            way(t.car(), Storey::DECK, below, below, Storey::GROUND, down()),
            below
        );
        // Its leader waiting in the second car, it boards that one, not the
        // first: up at the deck then, and the one a soonest-down car picks.
        let now = up();
        assert_eq!(car_of(now, 1), Car::Down);
        let into = way(
            below,
            Storey::GROUND,
            t.car_of(1),
            t.car_of(1),
            Storey::GROUND,
            now,
        );
        assert!(t.shaft(1).holds(into), "{into:?}");
        // From the deck, likewise into the leader's car at the top.
        let off = way(
            deck,
            Storey::DECK,
            t.car_of(0),
            t.car_of(0),
            Storey::GROUND,
            now,
        );
        assert!(t.shaft(0).holds(off), "{off:?}");
        // Nothing built between them, the goal is the way.
        let near = below + Vec2::X * 20.0;
        assert_eq!(way_to(below, near, below, up()), near);
    }

    #[test]
    fn a_place_just_off_the_leaders_car_is_on_it() {
        let t = tower();
        let beside = t.car() + Vec2::new(0.0, -2.0) * TILE_SIZE as f32;
        // The leader waiting in the car, the follower boards with them.
        let way = way_to(beside, beside, t.car(), down());
        assert!(t.shaft(0).holds(way), "{way:?}");
        // The leader on the ground at the mouth, a place that fell in the
        // shaft is no reason to board.
        for now in [down(), up()] {
            let at_mouth = t.boarding_of(0);
            let way = way_to_on(
                at_mouth,
                Storey::GROUND,
                t.car(),
                at_mouth,
                Storey::GROUND,
                now,
            );
            assert_eq!(way, t.car(), "{now:?}");
            let stood = way_to_on(
                at_mouth - Vec2::Y * 30.0,
                Storey::GROUND,
                at_mouth,
                at_mouth,
                Storey::GROUND,
                now,
            );
            assert_eq!(stood, at_mouth, "{now:?}");
        }
        // The leader on the deck, a place off its edge is drawn back onto it.
        let off = t.stands + Vec2::new(-4.0, 0.0) * TILE_SIZE as f32;
        let up_there = way_to_on(t.car(), Storey::GROUND, off, t.stands, Storey::DECK, up());
        assert!(t.core().holds(up_there), "{up_there:?}");
    }

    #[test]
    fn what_never_rides_keeps_out_of_the_shaft() {
        let t = tower();
        assert!(!t.shaft(0).holds(clear_of_structures(t.car(), FEET, None)));
    }

    #[test]
    fn the_ground_is_worn_at_the_walls_and_not_far_off() {
        let afield = &docks()[airship::dock("tower-dock-long-field")];
        let middle = crate::world_to_tile(afield.stands);
        let far = afield.half.x as i32 + 6;
        assert_eq!(worn(middle + IVec2::new(-3, 0)), 1.0);
        // South, off the side Long Field's own trodden ground reaches.
        assert_eq!(worn(middle + IVec2::new(0, -far)), 0.0);
        assert!(crate::is_dirt(middle + IVec2::new(-3, 0)));
    }

    #[test]
    fn nothing_grows_where_the_tower_stands() {
        let afield = all().nth(airship::dock("tower-dock-long-field")).unwrap();
        let middle = crate::world_to_tile(afield.stands);
        assert!(covers(middle));
        assert!(covers(middle + IVec2::new(2, 2)));
        assert!(covers(crate::world_to_tile(afield.car())));
        // Past its house's ring and its dock's site, the ground is open.
        assert!(!covers(crate::world_to_tile(west_of(&afield, 2.5))));
    }

    /// A leader indoors on the ground whose follower's place in the line
    /// falls outside the house: the follower is sent to a place on the
    /// leader's floor, not out of the door to stand outside, and never onto a
    /// stair.
    #[test]
    fn a_followers_place_outside_the_house_is_drawn_onto_its_leaders_floor() {
        let now = WorldTime::default();
        let tile = TILE_SIZE as f32;
        let mut drawn = 0;
        for house in houses() {
            let Some(room) = house.plan.rooms.iter().find(|room| room.storey == 0) else {
                continue;
            };
            let world = |at: IVec2| house.origin() + (at.as_vec2() + Vec2::splat(0.5)) * tile;
            let leader = world(room.low);
            let follower = world(room.low + room.size / 2);
            if stands_on(leader, Storey::GROUND) != Storey::GROUND
                || house::inside(leader) != Some(house.id)
                || house::inside(follower) != Some(house.id)
            {
                continue;
            }
            let outside = house.origin() - Vec2::splat(3.0 * tile);
            let to = way_to_on(
                follower,
                Storey::GROUND,
                outside,
                leader,
                Storey::GROUND,
                now,
            );
            assert_eq!(
                house::inside(to),
                Some(house.id),
                "house {}: sent out to {to} rather than kept on its leader's floor",
                house.id
            );
            assert_eq!(
                elevation(to, Storey::GROUND, now),
                0.0,
                "house {}: onto a stair",
                house.id
            );
            drawn += 1;
        }
        assert!(drawn > 0, "no house to stand a leader in");
    }

    /// A body walking in at a house's door gets in while it stands open,
    /// and is held on the doorstep while it is shut.
    #[test]
    fn a_shut_door_holds_a_body_out_and_an_open_one_lets_it_in() {
        let now = WorldTime::default();
        let tile = TILE_SIZE as f32;
        let (house, door, way) = houses()
            .find_map(|house| {
                let way = house.plan.ways_out().find(|way| way.gap == Gap::Door)?;
                let door =
                    crate::access::doors(house.id, house.corner, house.plan).find(|door| {
                        door.storey == 0 && door.tile == way.tile && door.side == way.side
                    })?;
                Some((house, door, way))
            })
            .expect("a house with a front door");
        let within = house.origin() + (way.tile.as_vec2() + Vec2::splat(0.5)) * tile;
        let outside = within + way.side.out().as_vec2() * 2.0 * tile;
        let walk = || {
            let (mut at, mut storey) = (outside, Storey::GROUND);
            for _ in 0..120 {
                let toward = (within - at).clamp_length_max(2.0);
                (at, storey) = step_on(at, at + toward, storey, 4.0, now);
            }
            at
        };
        assert!(walk().distance(within) < 2.0, "the open door let nobody in");
        crate::great_doors::set_closed([door.hung]);
        let held = walk();
        crate::great_doors::set_closed([]);
        assert_eq!(inside(held), None, "the shut door let a body in, to {held}");
        assert!(
            held.distance(door.hung.middle()) < 1.5 * tile,
            "held at {held}, not the door"
        );
    }

    /// A body standing in the middle of a room is in that room, on its own
    /// storey, as the room is laid in the world.
    #[test]
    fn a_body_is_in_the_room_it_stands_in() {
        let tile = TILE_SIZE as f32;
        let mut found = 0;
        for house in houses() {
            for room in house.plan.rooms.iter().filter(|room| room.storey == 0) {
                let middle = house.corner + room.low + room.size / 2;
                let at = (middle.as_vec2() + Vec2::splat(0.5)) * tile;
                if house::inside(at) != Some(house.id)
                    || stands_on(at, Storey::GROUND) != Storey::GROUND
                    || elevation(at, Storey::GROUND, WorldTime::default()) != 0.0
                {
                    continue;
                }
                assert_eq!(
                    room_at(at, Storey::GROUND),
                    Some((house.corner + room.low, house.corner + room.low + room.size)),
                    "house {}",
                    house.id
                );
                found += 1;
            }
        }
        assert!(found > 0, "no room to stand in");
    }

    /// A body walking across a ground floor, through a stair from its side,
    /// is kept off it: a stair is climbed from its foot, and one stepped onto
    /// from the side lifted whoever crossed it up and over.
    #[test]
    fn a_body_crossing_beside_a_stair_is_not_lifted_onto_it() {
        let now = WorldTime::default();
        let tile = TILE_SIZE as f32;
        let mut crossed = 0;
        for house in houses() {
            for stair in house.plan.stairs.iter().filter(|stair| stair.from == 0) {
                let climbs = stair.climbs.out();
                let across = IVec2::new(-climbs.y, climbs.x);
                let middle = stair.foot + climbs * (FLIGHT / 2);
                let (start, end) = (middle - across * 2, middle + across * 2);
                let in_room = |at: IVec2| {
                    house.plan.rooms.iter().any(|room| {
                        room.storey == 0
                            && at.cmpge(room.low).all()
                            && at.cmplt(room.low + room.size).all()
                    })
                };
                let floored = |at: IVec2| {
                    (0..=4).all(|step| {
                        let on = start + across * step;
                        on == middle || in_room(on)
                    }) && in_room(at)
                };
                if !floored(start) || !floored(end) {
                    continue;
                }
                let world = |at: IVec2| house.origin() + (at.as_vec2() + Vec2::splat(0.5)) * tile;
                let (mut at, mut storey) = (world(start), Storey::GROUND);
                let toward = (world(end) - at).normalize();
                for _ in 0..200 {
                    (at, storey) = step_on(at, at + toward, storey, 4.0, now);
                    assert_eq!(
                        elevation(at, storey, now),
                        0.0,
                        "house {} lifted a body crossing its stair at {at}",
                        house.id
                    );
                }
                crossed += 1;
            }
        }
        assert!(crossed > 0, "no stair with floor on both sides to cross");
    }

    #[cfg(feature = "bevy")]
    #[test]
    fn every_tower_and_wall_is_spawned_once_however_many_ends_ask() {
        use bevy_ecs::prelude::*;

        let mut world = World::new();
        spawn(&mut world);
        spawn(&mut world);
        let walls: Vec<Wall> = world.query::<&Wall>().iter(&world).copied().collect();
        assert_eq!(walls.len(), runs().count());
        for wall in walls {
            assert_eq!(wall.run().id, wall.run);
        }
        let mut towers: Vec<Tower> = world.query::<&Tower>().iter(&world).copied().collect();
        towers.sort_by_key(|tower| tower.dock);
        assert_eq!(towers.len(), docks().len());
        for (tower, dock) in towers.iter().zip(docks()) {
            assert_eq!(tower.stands, dock.stands);
            assert_eq!(tower.structure().stands, dock.stands);
        }
    }
}
