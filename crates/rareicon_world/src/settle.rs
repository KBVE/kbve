//! Where people settled, and the ways between them.
//!
//! The world has no map to put a town on, so settlements are generated the way
//! everything else is: from the coordinate. It is cut into [`REGION`]-tile
//! squares, and each square holds exactly one [`Node`] -- a town, a village, a
//! hamlet, or only a crossroads -- at a spot hashed out of it.
//!
//! The ways between them are [`network`]'s: highways from town to town, and
//! roads and lanes forking off them to the places aside, each ending at a
//! place's door rather than running through it. Whether a tile is road is a
//! question about the few provinces round it and nothing further off: nothing
//! is routed across the world, nothing is stored, and the server and every
//! client draw the same roads without being told.

use std::cell::RefCell;

use bevy_math::{IVec2, Vec2};

use crate::bridge::Span;
use crate::chunk::TILE_SIZE;
use crate::gates::{ARRIVE, MOUND, POSTS};
use crate::height::is_face_by_ground;
use crate::memo::Shared;
use crate::noise::{hash, unit};
use crate::terrain::{is_damp, is_water};

pub mod network;

pub use network::{
    Door, Grade, PROVINCE, Stop, What, hub, links, province_bounds, province_of, roads_in,
    stop_where, stops, way_in, with_stop_where,
};

/// Tiles along each side of the square that holds one node. About three
/// screens, so walking out of a village the next one is a short way off
/// rather than always in sight.
pub const REGION: i32 = 128;

/// What stands at a node.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Kind {
    /// Roads meet here and nobody lives.
    Crossroads,
    /// A few houses.
    Hamlet,
    /// A proper village.
    Village,
    /// A town, which the gates always lead to.
    Town,
}

/// The one settlement in a square.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Node {
    /// Where its middle is, in tiles.
    pub at: Vec2,
    /// What stands there.
    pub kind: Kind,
}

/// A stretch of way: a bent line between two points, in tiles.
#[derive(Clone, Debug, PartialEq)]
pub struct Road {
    /// The line itself, as points close enough together to read as a curve.
    pub points: Vec<Vec2>,
    /// How much it carries, and so how wide it is.
    pub grade: Grade,
    /// Where it crosses water, each a bridge's deck.
    pub bridges: Vec<Span>,
    low: Vec2,
    high: Vec2,
}

impl Road {
    fn new(points: Vec<Vec2>, grade: Grade, bridges: Vec<Span>) -> Road {
        let reach = Vec2::splat(grade.half_width());
        let first = points.first().copied().unwrap_or_default();
        let low = points.iter().copied().fold(first, Vec2::min) - reach;
        let high = points.iter().copied().fold(first, Vec2::max) + reach;
        Road {
            points,
            grade,
            bridges,
            low,
            high,
        }
    }
}

/// Share of a square left clear of a node along each side, so two neighbours'
/// nodes are never a stride apart across the line between their squares.
const MARGIN: f32 = 0.2;

/// Whole tiles a node always stands inside its square's edge.
pub(crate) const NODE_INSET: i32 = (REGION as f32 * MARGIN) as i32;

/// Spots a square tries before settling for its middle.
const TRIES: i32 = 12;

/// Tiles a node keeps from a gate, so a town does not grow over the mound.
const CLEAR_OF_GATE: f32 = 24.0;

/// Tiles two towns stand apart at the least: a journey rather than a stroll,
/// and the reason to take the airship between them.
const TOWNS_APART: f32 = 300.0;

/// Share of provinces whose seat may hold a town; the rest go without, and
/// their biggest place is the hub.
const TOWNS: f32 = 0.85;

/// Shares of the other squares holding each kind, rarest first; the rest are
/// crossroads.
const VILLAGES: f32 = 0.25;
const HAMLETS: f32 = 0.33;

/// Tiles from a town's seat within which no village or hamlet stands: past
/// its fields, so the country round a town is its own.
const NEAR_TOWN: f32 = 170.0;

/// Tiles from every town past which the country fills in, and the share more
/// of its squares that hold a hamlet there.
const FAR_FROM_TOWNS: f32 = 230.0;
const FILLS_IN: f32 = 0.4;

// Salts keep each decision off the others' hashes, the way the noise fields
// keep off each other's lattices.
const SITE: IVec2 = IVec2::new(7_919, -104_729);
const KIND: IVec2 = IVec2::new(-65_537, 2_147);
const SEAT: IVec2 = IVec2::new(48_271, -16_807);
const STANDING: IVec2 = IVec2::new(-69_621, 40_503);

/// The paving round a gate, as an ellipse offset from its post in world
/// units: out past the rock on every side, and down over where a traveller
/// arrives, so a road meets a forecourt instead of running on under the mound.
const APRON_AT: Vec2 = Vec2::new(0.0, 12.0);
const APRON_HALF: Vec2 = Vec2::new(116.0, 72.0);

/// How far past the rock the ground under a gate reaches, in world units: the
/// sprite's grass fringe hangs a little over its footings.
const UNDER_ROCK: f32 = 6.0;

/// The stairs between the outcrops, as a box offset from the post. Open to
/// walk on, so no footing covers them, but drawn over all the same.
const STAIRS_LOW: Vec2 = Vec2::new(-30.0, -16.0);
const STAIRS_HIGH: Vec2 = Vec2::new(30.0, 16.0);

/// Memo size past which a thread's caches are thrown away and started again.
/// Squares are big, so this is a long walk's worth.
const REMEMBERED: usize = 4_096;

thread_local! {
    static NODES: RefCell<crate::memo::TileMap<IVec2, Node>> = RefCell::new(crate::memo::TileMap::default());
    static SEATS: RefCell<crate::memo::TileMap<IVec2, Option<Seat>>> = RefCell::new(crate::memo::TileMap::default());
}

/// Every thread's nodes and seats: a node asks the ground where it stands.
static SHARED_NODES: Shared<IVec2, Node> = Shared::new(REMEMBERED * 16);
static SHARED_SEATS: Shared<IVec2, Option<Seat>> = Shared::new(REMEMBERED * 16);

/// Where a province's town would stand, before its neighbours have a say.
#[derive(Clone, Copy)]
struct Seat {
    region: IVec2,
    at: Vec2,
    /// A gate's town outranks any other; then the lower roll.
    rank: (bool, u32),
}

/// The square a tile is in.
pub fn region_of(tile: IVec2) -> IVec2 {
    tile.div_euclid(IVec2::splat(REGION))
}

/// Where a gate's traveller stands, in tiles: where a road to it ends.
fn gate_tile(which: usize) -> Vec2 {
    (POSTS[which].stands + ARRIVE) / TILE_SIZE as f32
}

/// The node in a square. Worked out once per thread and remembered, since
/// every tile near a road asks about nine of them.
pub fn node(region: IVec2) -> Node {
    SHARED_NODES.recall(&NODES, REMEMBERED, region, || Node {
        at: site(region),
        kind: kind(region),
    })
}

/// What stands at a square's node, without working out where: a hash, where
/// the node's place on the ground asks the ground.
pub fn kind(region: IVec2) -> Kind {
    if (0..POSTS.len()).any(|which| region_of(gate_tile(which).floor().as_ivec2()) == region) {
        return Kind::Town;
    }
    let province = region.div_euclid(IVec2::splat(network::PROVINCE));
    if let Some(here) = seat(province).filter(|seat| seat.region == region) {
        // Any square of its province, so towns do not stand on a grid; and
        // never within a journey of a town that outranks it, whichever
        // province that is in.
        let crowded = (-1..=1)
            .flat_map(|y| (-1..=1).map(move |x| IVec2::new(x, y)))
            .filter(|step| *step != IVec2::ZERO)
            .filter_map(|step| seat(province + step))
            .any(|other| other.rank > here.rank && other.at.distance(here.at) < TOWNS_APART);
        // Up on a range's terraces a town has no ground for its dock: a village stands there.
        let high = !here.rank.0 && crate::height::massif(here.at) > TOWN_MASSIF;
        if (!crowded && !high) || here.rank.0 {
            return Kind::Town;
        }
        return Kind::Village;
    }
    // A town's own country is its fields and the roads out of it, and a
    // village up against it was a suburb nobody would sail to; past a day's
    // walk from any town the country fills in again, as the airships make the
    // distance nothing.
    let middle = (region * REGION + IVec2::splat(REGION / 2)).as_vec2();
    let nearest = (-1..=1)
        .flat_map(|y| (-1..=1).map(move |x| IVec2::new(x, y)))
        .filter_map(|step| seat(province + step))
        .filter(|seat| kind(seat.region) == Kind::Town)
        .map(|seat| seat.at.distance(middle))
        .fold(f32::MAX, f32::min);
    if nearest < NEAR_TOWN {
        return Kind::Crossroads;
    }
    // Up in the mountains a hamlet would stand on a terrace the road cannot
    // climb to, and be cut off from it: there the country is left open.
    let lowland = || crate::height::massif(middle) <= TOWN_MASSIF;
    let far = match nearest > FAR_FROM_TOWNS && lowland() {
        true => FILLS_IN,
        false => 0.0,
    };
    let roll = unit(hash(region + KIND));
    if roll < VILLAGES {
        Kind::Village
    } else if roll < VILLAGES + HAMLETS + far {
        Kind::Hamlet
    } else {
        Kind::Crossroads
    }
}

/// The square a province's town would stand in, and where: its gate's, where
/// one of the gates stands in it, or one hashed out of its nine. Worked out
/// from the spot alone, never the node, so asking a neighbour does not ask
/// its neighbours in turn.
fn seat(province: IVec2) -> Option<Seat> {
    SHARED_SEATS.recall(&SEATS, REMEMBERED, province, || seat_of(province))
}

fn seat_of(province: IVec2) -> Option<Seat> {
    let roll = hash(province + STANDING);
    seat_region(province).map(|(region, gated)| Seat {
        region,
        at: site(region),
        rank: (gated, u32::MAX - roll),
    })
}

/// The square a province's seat stands in, and whether it is a gate's, from the hashes alone.
fn seat_region(province: IVec2) -> Option<(IVec2, bool)> {
    let gate = (0..POSTS.len())
        .map(|which| region_of(gate_tile(which).floor().as_ivec2()))
        .find(|gate| gate.div_euclid(IVec2::splat(network::PROVINCE)) == province);
    let roll = hash(province + STANDING);
    match gate {
        Some(region) => Some((region, true)),
        None => {
            let pick = hash(province + SEAT);
            let within = IVec2::new(
                (pick % network::PROVINCE as u32) as i32,
                ((pick / network::PROVINCE as u32) % network::PROVINCE as u32) as i32,
            );
            (unit(roll) < TOWNS).then_some((province * network::PROVINCE + within, false))
        }
    }
}

/// Where a square's node stands. A town's beside a confluence or a ford in its
/// square, if it has one, a little back from the water so its lots stay dry,
/// on the lowest roomy ground there or failing that among the hashed spots;
/// a village's or a hamlet's on the first hashed spot along a river, then on
/// any hashed spot of dry, level ground clear of the gates; the middle of the
/// square if none of them is.
fn site(region: IVec2) -> Vec2 {
    let origin = (region * REGION).as_vec2();
    let seed = hash(region + SITE) as i32;
    let span = REGION as f32 * (1.0 - 2.0 * MARGIN);
    let tries = (0..TRIES).map(|attempt| {
        let across = unit(hash(IVec2::new(seed, attempt)));
        let down = unit(hash(IVec2::new(attempt, seed)));
        origin + Vec2::splat(REGION as f32 * MARGIN) + Vec2::new(across, down) * span
    });
    let province = region.div_euclid(IVec2::splat(network::PROVINCE));
    let town = seat_region(province).is_some_and(|(seat, _)| seat == region);
    if town && let Some(at) = town_site(region, tries.clone()) {
        return at;
    }
    let (room, highest) = match town {
        true => (TOWN_RIVER_ROOM, TOWN_MASSIF),
        false => (RIVER_ROOM, 1.0),
    };
    let riverside = |at: Vec2| {
        town || (crate::river::clear_of(at, RIVERSIDE.0)
            && !crate::river::clear_of(at, RIVERSIDE.1))
    };
    // `settles` and `roomy` last: they lay out the levels round a spot, the rest reads a field.
    tries
        .clone()
        .find(|at| {
            crate::river::clear_of(*at, room)
                && riverside(*at)
                && crate::height::massif(*at) <= highest
                && settles(*at)
                && (town || roomy(*at))
        })
        .or_else(|| {
            tries.clone().find(|at| {
                crate::river::clear_of(*at, room)
                    && crate::height::massif(*at) <= highest
                    && settles(*at)
                    && (town || roomy(*at))
            })
        })
        .or_else(|| {
            tries
                .clone()
                .find(|at| settles(*at) && (town || roomy(*at)))
        })
        .or_else(|| tries.clone().find(|at| settles(*at)))
        .unwrap_or(origin + Vec2::splat(REGION as f32 / 2.0))
}

/// A town's middle on the lowest roomy, dry lowland ground in its square: a
/// little back from where a river may be met or crossed -- a confluence before
/// a ford, then by hash -- if that is low enough, or else on a hashed spot.
/// Low, because a town on a hill was laid out down its terraces and its gate
/// stood a flight of stairs from its streets.
fn town_site(region: IVec2, tries: impl Iterator<Item = Vec2>) -> Option<Vec2> {
    let fits = |room: f32| {
        move |at: &Vec2| {
            crate::river::clear_of(*at, room)
                && crate::height::massif(*at) <= TOWN_MASSIF
                && settles(*at)
        }
    };
    let mut best: Option<(i32, Vec2)> = None;
    for at in by_crossings(region).filter(fits(TOWN_DRY)) {
        let Some(level) = roomy_level(at) else {
            continue;
        };
        if level == 0 {
            return Some(at);
        }
        if best.is_none_or(|(least, _)| level < least) {
            best = Some((level, at));
        }
    }
    if let Some((level, at)) = best
        && level <= TOWN_LEVEL
    {
        return Some(at);
    }
    for at in tries.filter(fits(TOWN_DRY)) {
        let Some(level) = roomy_level(at) else {
            continue;
        };
        if best.is_none_or(|(least, _)| level < least) {
            best = Some((level, at));
        }
    }
    best.map(|(_, at)| at)
}

/// Spots a little back from each place in a square a river may be met or
/// crossed at, best first; none past the realm's rivers.
fn by_crossings(region: IVec2) -> impl Iterator<Item = Vec2> {
    let low = (region * REGION).as_vec2() + Vec2::splat(REGION as f32 * MARGIN);
    let high = ((region + IVec2::ONE) * REGION).as_vec2() - Vec2::splat(REGION as f32 * MARGIN);
    let drainage = (crate::drainage::inside(low) >= 1.0 && crate::drainage::inside(high) >= 1.0)
        .then(crate::drainage::realm);
    let mut crossings: Vec<(crate::drainage::Crossing, u32, IVec2)> = drainage
        .and_then(|d| Some((d, d.cell_at(low.as_ivec2())?, d.cell_at(high.as_ivec2())?)))
        .map(|(d, first, last)| {
            (first.y..=last.y)
                .flat_map(|y| (first.x..=last.x).map(move |x| IVec2::new(x, y)))
                .filter_map(|cell| Some((d.crossing(cell)?, hash(cell + SITE), cell)))
                .collect()
        })
        .unwrap_or_default();
    crossings
        .sort_by_key(|(kind, roll, _)| (*kind != crate::drainage::Crossing::Confluence, *roll));
    let inner = move |at: &Vec2| at.cmpge(low).all() && at.cmple(high).all();
    crossings
        .into_iter()
        .flat_map(move |(_, roll, cell)| {
            let water = drainage.map_or(Vec2::ZERO, |d| d.course_point(cell));
            (0..8).map(move |k| {
                let turn = (k as f32 + unit(roll)) * std::f32::consts::TAU / 8.0;
                water + Vec2::from_angle(turn) * TOWN_BACK
            })
        })
        .filter(inner)
}

/// Whether most of the ground round `at` is on its level: a village whose
/// middle stood on a terrace a few tiles wide had its streets run along it
/// between the cliffs, and no room left beside them for a house.
fn roomy(at: Vec2) -> bool {
    roomy_level(at).is_some()
}

/// The level `at` stands on, if [`roomy`].
fn roomy_level(at: Vec2) -> Option<i32> {
    let middle = at.floor().as_ivec2();
    let level = crate::plateau::bare_level;
    let home = level(middle);
    let steps = -ROOMY_REACH / ROOMY_STEP..=ROOMY_REACH / ROOMY_STEP;
    let level_with = steps
        .clone()
        .flat_map(|y| {
            steps
                .clone()
                .map(move |x| middle + IVec2::new(x, y) * ROOMY_STEP)
        })
        .filter(|tile| level(*tile) == home)
        .count();
    let all = steps.count().pow(2);
    (level_with as f32 >= all as f32 * ROOMY_SHARE).then_some(home)
}

const ROOMY_REACH: i32 = 16;
const ROOMY_STEP: i32 = 4;
const ROOMY_SHARE: f32 = 0.6;

/// Tiles a node keeps from a river, so the middle of the place built on it is
/// dry: a river through a hamlet's middle left it no ground for a house. Its
/// edges may still reach the water, and bridge it as a pond's are.
const RIVER_ROOM: f32 = 16.0;
const TOWN_RIVER_ROOM: f32 = 48.0;

/// Tiles from a river's edge between which a village or a hamlet is by it:
/// where it goes first, for the water and the mill, its edge on the bank.
const RIVERSIDE: (f32, f32) = (RIVER_ROOM, 40.0);

/// Tiles a town's middle stands from the confluence or ford it is built by,
/// and from any river's edge at the least: back enough that its streets stand
/// dry and the water runs by their end, near enough that its fields run down
/// to it.
const TOWN_BACK: f32 = 44.0;
const TOWN_DRY: f32 = 36.0;
/// The highest level a town by a crossing stands on before the hashed spots
/// are looked at for lower ground.
const TOWN_LEVEL: i32 = 1;

/// How far up into the mountains a town stands, as a share of
/// [`crate::height::massif`]: a town on a range's terraces had no ground
/// level enough for its dock.
const TOWN_MASSIF: f32 = 0.15;

/// Whether a node may stand here. Never asks about roads: the ground under a
/// road is decided with this, and asking would be a question about itself.
fn settles(at: Vec2) -> bool {
    let tile = at.floor().as_ivec2();
    let ground_holds = || {
        [IVec2::ZERO, IVec2::X, IVec2::Y, IVec2::ONE]
            .iter()
            .all(|corner| !is_water(tile + *corner) && !is_damp(tile + *corner))
    };
    (0..POSTS.len()).all(|which| at.distance(gate_tile(which)) >= CLEAR_OF_GATE)
        && crate::coast::sea_edge(at) < -SEA_ROOM
        && crate::built_index::as_made(ground_holds)
        && !is_face_by_ground(tile)
}

/// Tiles a node keeps back from the sea's shore: a spit or a strand between
/// the sea and a river's mouth is no ground to build a place on.
const SEA_ROOM: f32 = 16.0;

/// Whether a point, in tiles, is ground a gate's sprite is drawn over.
pub fn under_gate(at: Vec2) -> bool {
    let world = at * TILE_SIZE as f32;
    POSTS.iter().any(|post| {
        let off = world - post.stands;
        off.cmpge(STAIRS_LOW).all() && off.cmple(STAIRS_HIGH).all()
            || MOUND.iter().any(|footing| {
                ((off - footing.at) / (footing.half + UNDER_ROCK)).length_squared() < 1.0
            })
    })
}

/// How far inside the paving round the nearest gate a point is, in tiles;
/// negative outside it.
fn in_apron(at: Vec2) -> f32 {
    let world = at * TILE_SIZE as f32;
    POSTS
        .iter()
        .map(|post| {
            let away = ((world - post.stands - APRON_AT) / APRON_HALF).length();
            (1.0 - away) * APRON_HALF.min_element() / TILE_SIZE as f32
        })
        .fold(f32::MIN, f32::max)
}

/// How near the middle of a road a point is: one on the line, nought at its
/// edge and anywhere off it. The widest answer where two roads meet.
pub fn road_at(at: Vec2) -> f32 {
    if under_gate(at) {
        return 0.0;
    }
    let mut best = (in_apron(at) / Grade::Highway.half_width()).clamp(0.0, 1.0);
    near(at, 0.0, |gap, half| {
        best = best.max(1.0 - gap / half);
    });
    best
}

/// [`road_at`] for a point among `roads`, read once with [`roads_round`] for
/// every point of an area.
pub fn road_among(roads: &[Road], at: Vec2) -> f32 {
    if under_gate(at) {
        return 0.0;
    }
    let mut best = (in_apron(at) / Grade::Highway.half_width()).clamp(0.0, 1.0);
    for road in roads {
        if at.cmplt(road.low).any() || at.cmpgt(road.high).any() {
            continue;
        }
        let half = road.grade.half_width();
        let gap = gap(road, at, half, true);
        if gap < half {
            best = best.max(1.0 - gap / half);
        }
    }
    best
}

/// Whether a point is on a road or within `verge` tiles of one: what keeps a
/// tree from standing in the way, or a stone from lying in the ruts.
pub fn beside_road(at: Vec2, verge: f32) -> bool {
    let mut beside = in_apron(at) > -verge;
    near(at, verge, |_, _| beside = true);
    beside
}

/// How far each road's middle is from a point, and how far its edge is from
/// its middle, for every road whose edge is within `verge` of it.
///
/// Only the provinces whose ways could reach the point are worked out.
fn near(at: Vec2, verge: f32, mut found: impl FnMut(f32, f32)) {
    for province in network::reaching(at, verge) {
        for road in roads_in(province).iter() {
            if at.cmplt(road.low - verge).any() || at.cmpgt(road.high + verge).any() {
                continue;
            }
            let half = road.grade.half_width();
            let reach = half + verge;
            let gap = gap(road, at, reach, verge == 0.0);
            if gap < reach {
                found(gap, half);
            }
        }
    }
}

/// Every road whose bounds come within `reach` tiles of `at`.
pub fn roads_round(at: Vec2, reach: f32) -> Vec<Road> {
    let mut found = Vec::new();
    for province in network::reaching(at, reach) {
        found.extend(
            roads_in(province)
                .iter()
                .filter(|road| {
                    at.cmpge(road.low - reach).all() && at.cmple(road.high + reach).all()
                })
                .cloned(),
        );
    }
    found
}

/// Every bridge the net crosses water on whose deck comes within `reach`
/// tiles of `at`, each once.
pub fn bridges_round(at: Vec2, reach: f32) -> Vec<Span> {
    let mut found: Vec<Span> = Vec::new();
    for province in network::reaching(at, reach) {
        for road in roads_in(province).iter() {
            for span in &road.bridges {
                let (low, high) = (span.low.as_vec2(), span.high().as_vec2());
                let near = at.cmpge(low - reach).all() && at.cmple(high + reach).all();
                if near && !found.contains(span) {
                    found.push(*span);
                }
            }
        }
    }
    found
}

/// How far a point is from a road's middle, for any point within `reach`;
/// past that the answer is only known to be further.
///
/// With `square`, a road's ends are cut square rather than rounded, so one
/// that ends at a place's edge is drawn stopping there instead of reaching on
/// into it. What keeps clear of a road keeps clear of its end all round.
fn gap(road: &Road, at: Vec2, reach: f32, square: bool) -> f32 {
    let mut nearest = f32::MAX;
    let last = road.points.len().saturating_sub(2);
    for (index, pair) in road.points.windows(2).enumerate() {
        let (a, b) = (pair[0], pair[1]);
        // A segment's own box first: most of a road is nowhere near the point.
        if at.x < a.x.min(b.x) - reach
            || at.x > a.x.max(b.x) + reach
            || at.y < a.y.min(b.y) - reach
            || at.y > a.y.max(b.y) + reach
        {
            continue;
        }
        let ab = b - a;
        let t = (at - a).dot(ab) / ab.length_squared().max(f32::EPSILON);
        if square && ((index == 0 && t < 0.0) || (index == last && t > 1.0)) {
            continue;
        }
        nearest = nearest.min(at.distance(a + ab * t.clamp(0.0, 1.0)));
    }
    nearest
}

#[cfg(test)]
mod tests {
    use std::collections::{HashMap, HashSet};

    use super::*;

    /// Every thread's nodes and seats forgotten, and this thread's.
    fn forget_nodes() {
        NODES.with_borrow_mut(crate::memo::TileMap::clear);
        SEATS.with_borrow_mut(crate::memo::TileMap::clear);
        SHARED_NODES.forget();
        SHARED_SEATS.forget();
    }

    fn squares() -> impl Iterator<Item = IVec2> {
        (-6..6).flat_map(|y| (-6..6).map(move |x| IVec2::new(x, y)))
    }

    /// The provinces round the spawn the net is held to.
    fn provinces() -> impl Iterator<Item = IVec2> {
        (-2..2).flat_map(|y| (-2..2).map(move |x| IVec2::new(x, y)))
    }

    fn roads_of(provinces: impl Iterator<Item = IVec2>) -> Vec<Road> {
        provinces
            .flat_map(|province| roads_in(province).iter().cloned().collect::<Vec<_>>())
            .collect()
    }

    fn roads() -> Vec<Road> {
        roads_of(provinces())
    }

    /// The provinces a little further out, for what is rarer than a road.
    fn wider() -> Vec<Road> {
        roads_of((-3..3).flat_map(|y| (-3..3).map(move |x| IVec2::new(x, y))))
    }

    /// Every eighth of the way along each stretch of a road's line.
    fn along(road: &Road) -> impl Iterator<Item = Vec2> + '_ {
        road.points
            .windows(2)
            .flat_map(|pair| (0..=8).map(move |step| pair[0].lerp(pair[1], step as f32 / 8.0)))
    }

    fn distance_to(road: &Road, at: Vec2) -> f32 {
        road.points
            .windows(2)
            .map(|pair| {
                let ab = pair[1] - pair[0];
                let t = ((at - pair[0]).dot(ab) / ab.length_squared().max(f32::EPSILON))
                    .clamp(0.0, 1.0);
                at.distance(pair[0] + ab * t)
            })
            .fold(f32::MAX, f32::min)
    }

    #[test]
    fn a_node_is_the_same_node_however_it_is_asked() {
        for region in squares() {
            let first = node(region);
            forget_nodes();
            assert_eq!(node(region), first, "{region} moved");
        }
    }

    /// Towns are a journey apart: never neighbours, a province from each
    /// other, and one to a province however its gate falls.
    #[test]
    fn towns_are_a_journey_apart() {
        let towns: Vec<(IVec2, Vec2)> = (-12..12)
            .flat_map(|y| (-12..12).map(move |x| IVec2::new(x, y)))
            .filter(|region| kind(*region) == Kind::Town)
            .map(|region| (region, node(region).at))
            .collect();
        assert!(
            towns.len() > 20,
            "only {} towns in the ground looked at",
            towns.len()
        );
        let gated = |region: IVec2| {
            (0..POSTS.len()).any(|which| region_of(gate_tile(which).floor().as_ivec2()) == region)
        };
        for (at, (one, here)) in towns.iter().enumerate() {
            for (other, there) in &towns[at + 1..] {
                let apart = here.distance(*there);
                let least = match gated(*one) || gated(*other) {
                    true => 170.0,
                    false => 300.0,
                };
                assert!(
                    apart >= least,
                    "towns at {one} and {other} are {apart} tiles apart"
                );
                assert_ne!(
                    one.div_euclid(IVec2::splat(network::PROVINCE)),
                    other.div_euclid(IVec2::splat(network::PROVINCE)),
                    "two towns in one province"
                );
            }
        }
    }

    #[test]
    fn a_node_stands_in_its_own_square_on_dry_level_ground() {
        for region in squares() {
            let at = node(region).at;
            // Out at sea, where nothing is built.
            if crate::coast::at_sea(at) {
                continue;
            }
            assert_eq!(
                region_of(at.floor().as_ivec2()),
                region,
                "{region}'s node wandered"
            );
            assert!(
                settles(at),
                "{region}'s node is in water, on a cliff or at a gate"
            );
        }
    }

    /// The gates are where a player starts, so the road out has to begin
    /// under their feet, and be a highway.
    #[test]
    fn a_highway_leads_from_every_gate() {
        for which in 0..POSTS.len() {
            let gate = gate_tile(which);
            assert!(road_at(gate) > 0.9, "no road under the gate at {gate}");
            let province = province_of(gate.floor().as_ivec2());
            let leaves = roads_in(province)
                .iter()
                .any(|road| road.grade == Grade::Highway && road.points[0] == gate);
            assert!(leaves, "no highway out of the gate at {gate}");
        }
    }

    #[test]
    fn no_road_runs_under_a_gate() {
        for road in roads() {
            for at in along(&road) {
                assert!(!under_gate(at), "a road under a gate at {at}");
            }
        }
    }

    /// Paving on every side of the rock, and none drawn over by it.
    #[test]
    fn a_gate_stands_in_its_paving() {
        for post in &POSTS {
            let tile = |world: Vec2| (post.stands + world) / TILE_SIZE as f32;
            for side in [
                Vec2::new(-96.0, 8.0),
                Vec2::new(96.0, 8.0),
                Vec2::new(0.0, -30.0),
                Vec2::new(0.0, 64.0),
            ] {
                assert!(road_at(tile(side)) > 0.0, "no paving at {side} from a gate");
            }
            for footing in &MOUND {
                assert_eq!(road_at(tile(footing.at)), 0.0, "paving under the rock");
            }
            assert_eq!(road_at(tile(Vec2::ZERO)), 0.0, "paving on the stairs");
        }
    }

    /// The roads round an area, read once, say of each tile in it what asking
    /// each tile says, by a gate's apron and on and off every road.
    #[test]
    fn roads_read_once_for_an_area_are_the_roads_asked_tile_by_tile() {
        let mut on = 0;
        for road in roads().into_iter().take(12) {
            let corner = road.points[road.points.len() / 2].floor() - Vec2::splat(16.0);
            let roads = roads_round(corner + Vec2::splat(16.0), 16.0);
            for y in 0..32 {
                for x in 0..32 {
                    let at = corner + Vec2::new(x as f32, y as f32) + Vec2::splat(0.5);
                    assert_eq!(road_among(&roads, at), road_at(at), "{at}");
                    on += usize::from(road_at(at) > 0.0);
                }
            }
        }
        for gate in POSTS.iter().map(|post| post.stands / TILE_SIZE as f32) {
            let roads = roads_round(gate, 16.0);
            for y in -16..16 {
                for x in -16..16 {
                    let at = gate + Vec2::new(x as f32, y as f32) + Vec2::splat(0.5);
                    assert_eq!(road_among(&roads, at), road_at(at), "{at}");
                }
            }
        }
        assert!(on > 0, "no road in any area asked");
    }

    /// Walked along its middle, a road never breaks: every step of the way is
    /// road, wherever it crosses from one region or province into the next.
    #[test]
    fn a_road_is_unbroken_from_end_to_end() {
        let mut crossings = 0;
        for road in roads() {
            for pair in road.points.windows(2) {
                if province_of(pair[0].floor().as_ivec2())
                    != province_of(pair[1].floor().as_ivec2())
                {
                    crossings += 1;
                }
            }
            for at in along(&road) {
                assert!(road_at(at) > 0.9, "a gap in the road at {at}");
            }
        }
        assert!(
            crossings > 4,
            "only {crossings} roads cross a province's edge"
        );
    }

    /// A road goes to a place's door and stops: its line is in no place's
    /// site but on the way in at a door.
    #[test]
    fn no_road_enters_a_place_but_at_its_door() {
        let places: Vec<Stop> = provinces()
            .flat_map(stops)
            .filter(|stop| !matches!(stop.what, What::Gate | What::Crossroads))
            .collect();
        let gates: Vec<Vec2> = (0..POSTS.len()).map(gate_tile).collect();
        for road in roads() {
            for at in along(&road) {
                for place in places.iter().filter(|place| place.holds(at)) {
                    let at_door = place.doors.iter().any(|door| door.at.distance(at) < 6.0)
                        || gates.iter().any(|gate| gate.distance(at) < 6.0);
                    assert!(at_door, "a road into {:?} at {at}", place.what);
                }
            }
        }
    }

    /// Every place round the spawn is reached from every other along roads:
    /// two roads are one way where one ends on the other.
    #[test]
    fn every_place_can_be_walked_to() {
        let roads = roads_of((-3..3).flat_map(|y| (-3..3).map(move |x| IVec2::new(x, y))));
        let mut joined: Vec<usize> = (0..roads.len()).collect();
        fn root(joined: &mut [usize], mut at: usize) -> usize {
            while joined[at] != at {
                joined[at] = joined[joined[at]];
                at = joined[at];
            }
            at
        }
        for (one, road) in roads.iter().enumerate() {
            for end in [road.points[0], road.points[road.points.len() - 1]] {
                for (other, them) in roads.iter().enumerate() {
                    if one != other && distance_to(them, end) < 0.05 {
                        let (a, b) = (root(&mut joined, one), root(&mut joined, other));
                        joined[a] = b;
                    }
                }
            }
        }
        // A place's doors are joined by its own streets: a highway that ends
        // at one gate of a town goes on from another.
        let mut reached = HashSet::new();
        for place in provinces().flat_map(stops) {
            let mut through = None;
            for door in &place.doors {
                let on = roads
                    .iter()
                    .position(|road| distance_to(road, door.at) < 0.05)
                    .unwrap_or_else(|| panic!("no road to {:?}'s door at {}", place.what, door.at));
                let on = root(&mut joined, on);
                if let Some(other) = through.replace(on) {
                    let other = root(&mut joined, other);
                    joined[other] = on;
                }
            }
        }
        for place in provinces().flat_map(stops) {
            for door in &place.doors {
                let on = roads
                    .iter()
                    .position(|road| distance_to(road, door.at) < 0.05)
                    .expect("found above");
                reached.insert(root(&mut joined, on));
            }
        }
        assert_eq!(reached.len(), 1, "the places are on {} nets", reached.len());
    }

    /// The net branches: ways fork off ways, a third road meeting one partway
    /// along rather than every road running end to end.
    #[test]
    fn roads_fork_off_roads() {
        let roads = roads();
        let forks = roads
            .iter()
            .enumerate()
            .filter(|(one, road)| {
                let end = road.points[road.points.len() - 1];
                roads.iter().enumerate().any(|(other, them)| {
                    *one != other
                        && distance_to(them, end) < 0.05
                        && them.points[0].distance(end) > 1.0
                        && them.points[them.points.len() - 1].distance(end) > 1.0
                })
            })
            .count();
        assert!(forks >= 16, "only {forks} forks round the spawn");
    }

    /// A highway goes where it is going, near enough: round a pond or a town,
    /// not back and forth across the country. In the mountains it winds up
    /// their terraces, as a way over a range does.
    #[test]
    fn highways_run_fairly_straight() {
        let mut highways = 0;
        for province in provinces() {
            for north in [false, true] {
                let Some(road) = network::trunk(province, north) else {
                    continue;
                };
                highways += 1;
                let length: f32 = road
                    .points
                    .windows(2)
                    .map(|pair| pair[0].distance(pair[1]))
                    .sum();
                let straight = road.points[0].distance(road.points[road.points.len() - 1]);
                if road
                    .points
                    .iter()
                    .any(|at| crate::height::massif(*at) > 0.0)
                {
                    continue;
                }
                assert!(
                    length < straight * 1.8 + 40.0,
                    "a highway from {province} runs {length} for {straight}"
                );
                for three in road.points.windows(3) {
                    let (a, b) = (three[1] - three[0], three[2] - three[1]);
                    assert!(
                        a.dot(b) > -0.5 * a.length() * b.length(),
                        "a highway from {province} doubles back at {}",
                        three[1]
                    );
                }
            }
        }
        assert!(highways >= 16, "only {highways} highways");
    }

    /// The net is a function of the ground: worked out again from nothing,
    /// it is the same net.
    #[test]
    fn the_net_is_the_same_however_it_is_asked() {
        let first = roads();
        network::forget();
        forget_nodes();
        let backwards: Vec<IVec2> = provinces().collect::<Vec<_>>().into_iter().rev().collect();
        let again: Vec<Road> = backwards
            .into_iter()
            .flat_map(|province| roads_in(province).iter().cloned().collect::<Vec<_>>())
            .collect();
        let mut again = again;
        let mut first = first;
        let key = |road: &Road| (road.points[0].x.to_bits(), road.points[0].y.to_bits());
        first.sort_by_key(key);
        again.sort_by_key(key);
        assert_eq!(first, again);
    }

    /// A road is walked down, not round: no stone lies in it and no tree has
    /// its roots in it.
    #[test]
    fn nothing_stands_in_the_road() {
        use crate::props::{GROVE, roots_at, stone_at, tree_at};

        for y in -256..256 {
            for x in -256..256 {
                let tile = IVec2::new(x, y);
                if road_at(tile.as_vec2() + Vec2::splat(0.5)) > 0.0 {
                    assert!(stone_at(tile).is_none(), "a stone in the road at {tile}");
                }
            }
        }
        let cells = 256 / GROVE;
        for y in -cells..cells {
            for x in -cells..cells {
                let cell = IVec2::new(x, y);
                if tree_at(cell).is_some() {
                    let roots = roots_at(cell) / TILE_SIZE as f32;
                    assert_eq!(road_at(roots), 0.0, "a tree in the road at {roots}");
                }
            }
        }
    }

    /// Every quarter tile along a road's line.
    fn finely(road: &Road) -> impl Iterator<Item = Vec2> + '_ {
        road.points.windows(2).flat_map(|pair| {
            let steps = (pair[0].distance(pair[1]) * 4.0).ceil().max(1.0) as i32;
            (0..=steps).map(move |step| pair[0].lerp(pair[1], step as f32 / steps as f32))
        })
    }

    /// A road never fords: wherever its line is over water, it is on one of
    /// its own bridges.
    #[test]
    fn no_road_enters_water_except_on_a_bridge() {
        let mut over = 0;
        for road in wider() {
            for at in finely(&road) {
                let tile = at.floor().as_ivec2();
                if is_water(tile) {
                    over += 1;
                    assert!(
                        road.bridges.iter().any(|span| span.holds(tile)),
                        "a {:?} fords at {at}",
                        road.grade
                    );
                }
            }
        }
        assert!(over > 0, "no road round the spawn crosses water");
    }

    /// A bridge runs straight across, as wide as its way, no longer than its
    /// kind is built to, with dry ground under each end and the way coming
    /// onto it square for a stretch either side.
    #[test]
    fn a_bridge_is_straight_and_within_its_span() {
        let mut bridges = 0;
        for road in wider() {
            for span in &road.bridges {
                bridges += 1;
                let kind = span.kind().expect("a bridge of a known kind");
                assert!(
                    i32::from(span.length) <= kind.max_span,
                    "a {}-tile {} past its {}",
                    span.length,
                    kind.slug,
                    kind.max_span
                );
                assert!(kind.carries.contains(&road.grade.carries()));
                assert_eq!(span.width, road.grade.deck_width());
                let (start, end) = span.ends();
                let out = (end - start).normalize();
                for (at, away) in [(start, -out), (end, out)] {
                    let land = (at + away * 0.5).floor().as_ivec2();
                    assert!(!is_water(land), "a bridge ends in the water at {land}");
                }
                for at in finely(&road) {
                    let along = (at - start).dot(out);
                    let off = (at - start - out * along).length();
                    // Within a quarter tile: a way that ends at a door just past a deck
                    // turns to it on the last tile of its approach.
                    if (-2.0..=f32::from(span.length) + 2.0).contains(&along) && off < 4.0 {
                        assert!(off < 0.25, "a bend {off} off a bridge's line at {at}");
                    }
                }
            }
        }
        assert!(bridges > 0, "no bridges round the spawn");
    }

    /// Every grade of way crosses water somewhere round the spawn, each on its
    /// own kind -- a highway on stone, a road on timber, a lane on planks --
    /// and bridges stay a rarity: fewer than four a province near it, where
    /// the drainage runs two or three rivers and their brooks through most
    /// provinces. Looked
    /// for a ring of provinces at a time, since towns a province apart leave
    /// few lanes near water close in.
    #[test]
    fn every_grade_bridges_water_on_its_own_kind_and_seldom() {
        let ring = |r: i32| {
            (-r..=r)
                .flat_map(move |y| (-r..=r).map(move |x| IVec2::new(x, y)))
                .filter(move |at| at.abs().max_element() == r)
        };
        let mut by_grade: HashMap<Grade, usize> = HashMap::new();
        let mut near = 0;
        for r in 0..=10 {
            for road in roads_of(ring(r)) {
                let kind = crate::bridge::kind_for(road.grade.carries()).expect("a kind");
                for span in &road.bridges {
                    assert_eq!(span.kind, kind.id, "a {:?} on a {}", road.grade, kind.slug);
                    *by_grade.entry(road.grade).or_default() += 1;
                    if r <= 4 {
                        near += 1;
                    }
                }
            }
            if r >= 4 && by_grade.len() == 3 {
                break;
            }
        }
        for grade in [Grade::Lane, Grade::Road, Grade::Highway] {
            assert!(
                by_grade.get(&grade).is_some_and(|n| *n > 0),
                "no {grade:?} bridges water: {by_grade:?}"
            );
        }
        assert!(
            near < 81 * 4,
            "{near} bridges in the 81 provinces round the spawn"
        );
    }

    /// A bridge is the net's, so it is the same however its region is come
    /// to, belongs to the one region its deck starts in, and is the one
    /// bridge asked of from any tile of it; `bridge` lays one across a
    /// region's edge.
    #[test]
    fn a_bridge_is_the_same_however_its_region_is_come_to() {
        let spans: Vec<Span> = wider()
            .iter()
            .flat_map(|road| road.bridges.clone())
            .collect();
        assert!(!spans.is_empty(), "no bridges round the spawn");
        for span in &spans {
            for tile in span.tiles() {
                assert_eq!(
                    crate::bridge::deck(tile).map(|on| on.low),
                    Some(span.low),
                    "{tile} of the bridge at {} is not on it",
                    span.low
                );
            }
            let (start, end) = span.ends();
            for step in 0..=i32::from(span.length) * 4 {
                let at = start.lerp(end, step as f32 / (f32::from(span.length) * 4.0));
                assert!(road_at(at) > 0.9, "the way breaks on a bridge at {at}");
            }
            assert!(
                crate::bridge::seeded_in(region_of(span.low)).contains(span),
                "the bridge at {} is not its region's",
                span.low
            );
        }
        let first: Vec<Vec<Span>> = squares().map(crate::bridge::seeded_in).collect();
        network::forget();
        forget_nodes();
        let again: Vec<Vec<Span>> = squares()
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .map(crate::bridge::seeded_in)
            .rev()
            .collect();
        assert_eq!(first, again, "the bridges moved when asked again");
    }

    /// And never meets a wall: where it crosses a cliff, it is the way up.
    #[test]
    fn a_road_is_walked_through_any_cliff_it_crosses() {
        use crate::height::walkable;

        for road in roads() {
            for at in along(&road) {
                assert!(
                    walkable(at.floor().as_ivec2()),
                    "rock across the road at {at}"
                );
            }
        }
    }

    /// Roads are a net across the world rather than the world itself.
    #[test]
    fn roads_are_a_small_share_of_the_ground() {
        let mut road = 0;
        let mut total = 0;
        for y in (-384..384).step_by(2) {
            for x in (-384..384).step_by(2) {
                total += 1;
                road += usize::from(road_at(Vec2::new(x as f32, y as f32)) > 0.0);
            }
        }
        let share = road as f32 / total as f32;
        assert!(
            (0.005..0.06).contains(&share),
            "roads are {share:.4} of the world"
        );
    }

    /// Whatever is built or taken down in a hand-made town, every road and
    /// generated place is where it was: neither asks after a corner whose damp
    /// what is built there could decide.
    #[test]
    fn no_road_or_place_asks_where_a_town_decides_the_damp() {
        let decided = crate::terrain::tests::damp_if_worn();
        assert!(!decided.is_empty(), "nothing to be asked after");
        let mut regions: Vec<IVec2> = decided
            .iter()
            .map(|corner| region_of(*corner))
            .flat_map(|home| {
                (-2..=2).flat_map(move |y| (-2..=2).map(move |x| home + IVec2::new(x, y)))
            })
            .collect();
        regions.sort_by_key(|region| (region.y, region.x));
        regions.dedup();
        let mut places = 0;
        let asked = crate::terrain::tests::damp_asked(|| {
            let _blind = crate::generated::blind();
            for region in regions {
                site(region);
                if let Some(site) = crate::generated::site_as_made(region) {
                    crate::settle_gen::generate(&site);
                    places += 1;
                }
            }
        });
        assert!(places > 0 && asked.len() > 1_000);
        let found: Vec<&IVec2> = decided.iter().filter(|at| asked.contains(at)).collect();
        assert!(found.is_empty(), "asked after {found:?}");
    }
}
