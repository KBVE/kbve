//! Routes past what one [`crate::route::Field`] can reach: the world cut into
//! chunk-sized regions, each knowing its walkable parts and where they open
//! onto the next region, and an A* over those openings.
//!
//! A field is spread tile by tile from its goal and is capped at
//! [`crate::route::ROUTE_CAP`], so a goal past it was walked at in a straight
//! line until something stopped the walker. A course here is a handful of
//! waypoints, each one a local field's distance from the last.
//!
//! A region is the same for everyone who asks with the same walker and the
//! same estate, so it is worked out once per process and shared.

use std::cell::RefCell;
use std::collections::{BinaryHeap, HashMap, VecDeque};
use std::sync::Arc;

use bevy_math::{IVec2, Vec2};

use crate::chunk::{CHUNK_TILES, ChunkCoord, TILE_SIZE, world_to_tile};
use crate::estate::{self, Stamp};
use crate::gates::covers;
use crate::height::Patch;
use crate::route::{STEP, Unknown, Walker, blocked, crossing, passable};

/// The longest stretch of open border one portal stands for. Longer and a
/// route bends to the middle of a wide opening it could have gone straight
/// through.
const SPAN: i32 = 8;

/// Regions kept for every thread, and by each thread for itself.
const KEPT: usize = 4096;
const KEPT_HERE: usize = 256;

/// What a step onto the middle of a road costs, against [`STEP`] off one.
pub const ROAD_STEP: u32 = STEP * 3 / 4;

const WAYS: [(IVec2, u32); 8] = [
    (IVec2::new(1, 0), 100),
    (IVec2::new(-1, 0), 100),
    (IVec2::new(0, 1), 100),
    (IVec2::new(0, -1), 100),
    (IVec2::new(1, 1), 141),
    (IVec2::new(1, -1), 141),
    (IVec2::new(-1, 1), 141),
    (IVec2::new(-1, -1), 141),
];

/// Each side of a chunk: the step out of it, and the way along its edge.
const SIDES: [(IVec2, IVec2); 4] = [
    (IVec2::new(1, 0), IVec2::new(0, 1)),
    (IVec2::new(-1, 0), IVec2::new(0, 1)),
    (IVec2::new(0, 1), IVec2::new(1, 0)),
    (IVec2::new(0, -1), IVec2::new(1, 0)),
];

/// A way out of a region: a tile on its edge and the tile across it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Portal {
    /// The tile inside.
    pub tile: IVec2,
    /// The tile across the border, in the next region.
    pub out: IVec2,
    part: u8,
}

/// One chunk's walkable parts and its ways out.
#[derive(Debug, PartialEq)]
pub struct Region {
    chunk: ChunkCoord,
    /// Per tile, row by row: the part it belongs to, or nought for none.
    part: Box<[u8]>,
    /// Per tile, row by row: a bit for each of [`WAYS`] it can step.
    ways: Box<[u8]>,
    portals: Vec<Portal>,
    /// Per tile, row by row: what stepping onto it costs.
    price: Box<[u32]>,
    /// Cost between each pair of portals of one part, row by row; `u32::MAX`
    /// for none.
    between: Vec<u32>,
}

#[cfg(test)]
thread_local! {
    /// Every region on this thread asking each tile's bridges of its own,
    /// as it did before it read its patch once: for a test to hold the two
    /// to the same region.
    static PER_TILE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

impl Region {
    /// Every tile of `chunk` sorted into parts, and the ways between them.
    pub fn of(chunk: ChunkCoord, walker: Walker) -> Region {
        let patch = Patch::of(chunk);
        let origin = chunk.origin_tile();
        let span = CHUNK_TILES as i32;
        let index = |tile: IVec2| {
            let inside = tile - origin;
            ((0..span).contains(&inside.x) && (0..span).contains(&inside.y))
                .then(|| (inside.y * span + inside.x) as usize)
        };
        let mut beyond: HashMap<IVec2, bool> = HashMap::new();
        let mut walkable = |tile: IVec2| {
            !covers(tile)
                && patch.walkable(tile).unwrap_or_else(|| {
                    *beyond
                        .entry(tile)
                        .or_insert_with(|| crate::height::walkable(tile))
                })
        };
        // Asked once a tile and a way, in passes that each hold one thing of
        // the world's: the router's own rule, a step at a time, was most of
        // the cost of a region.
        let tiles: Vec<IVec2> = (0..span * span)
            .map(|at| origin + IVec2::new(at % span, at / span))
            .collect();
        // A chunk is one of the bridges' patches, so every tile of it asks
        // the same patch: read once, where every tile and way read it again.
        const _: () = assert!(CHUNK_TILES as i32 == crate::bridge::PATCH);
        let bridges = crate::bridge::near(origin);
        let lets = |here: IVec2, way: IVec2| {
            #[cfg(test)]
            if PER_TILE.get() {
                return crate::bridge::lets(here, way);
            }
            crate::bridge::lets_in(&bridges, here, way)
        };
        let mut ways: Box<[u8]> = tiles
            .iter()
            .map(|here| {
                WAYS.iter().enumerate().fold(0u8, |bits, (bit, (way, _))| {
                    let ground = walkable(*here + *way)
                        && (way.x == 0
                            || way.y == 0
                            || (walkable(*here + IVec2::new(way.x, 0))
                                && walkable(*here + IVec2::new(0, way.y))));
                    match ground && lets(*here, *way) {
                        true => bits | 1 << bit,
                        false => bits,
                    }
                })
            })
            .collect();
        let stood: Vec<bool> = crate::structures::House::built(|built| {
            for (bits, here) in ways.iter_mut().zip(&tiles) {
                for (bit, (way, _)) in WAYS.iter().enumerate() {
                    if *bits & 1 << bit != 0 && !built.lets(*here, *way, walker) {
                        *bits &= !(1 << bit);
                    }
                }
            }
            tiles.iter().map(|here| built.open(*here, walker)).collect()
        });
        let walkable = |tile: IVec2| {
            index(tile).is_some_and(|_| patch.walkable(tile) == Some(true)) && !covers(tile)
        };

        // A solid tile is in no part: each would be one of its own, and a
        // town's river would use up every number before its far bank.
        let mut part = vec![0u8; (span * span) as usize].into_boxed_slice();
        let mut parts = 0u8;
        for row in 0..span {
            for column in 0..span {
                let start = origin + IVec2::new(column, row);
                let at = index(start).unwrap_or_default();
                if part[at] != 0 || !stood[at] || !walkable(start) || parts == u8::MAX {
                    continue;
                }
                parts += 1;
                part[at] = parts;
                let mut open = VecDeque::from([start]);
                while let Some(here) = open.pop_front() {
                    let bits = ways[index(here).unwrap_or_default()];
                    for (bit, (way, _)) in WAYS.iter().enumerate() {
                        let there = here + *way;
                        let Some(slot) = index(there) else {
                            continue;
                        };
                        if part[slot] == 0 && bits & 1 << bit != 0 {
                            part[slot] = parts;
                            open.push_back(there);
                        }
                    }
                }
            }
        }

        let mut portals = Vec::new();
        for (out, along) in SIDES {
            let first = match (out.x, out.y) {
                (1, _) => origin + IVec2::new(span - 1, 0),
                (_, 1) => origin + IVec2::new(0, span - 1),
                _ => origin,
            };
            let mut run: Vec<IVec2> = Vec::new();
            let mut close = |run: &mut Vec<IVec2>| {
                for piece in run.chunks(SPAN as usize) {
                    let tile = piece[piece.len() / 2];
                    let at = index(tile).unwrap_or_default();
                    portals.push(Portal {
                        tile,
                        out: tile + out,
                        part: part[at],
                    });
                }
                run.clear();
            };
            for step in 0..span {
                let tile = first + along * step;
                let at = index(tile).unwrap_or_default();
                let open = part[at] != 0
                    && ways[at] & 1 << way_bit(out) != 0
                    && passable(tile + out, -out, walker);
                // Split where either side cannot be walked along: both sides
                // then cut the border alike, and a portal's piece is one part
                // here and one part across.
                let parted = |last: IVec2| {
                    ways[index(last).unwrap_or_default()] & 1 << way_bit(along) == 0
                        || !passable(last + out, along, walker)
                };
                if !open || run.last().is_some_and(|last| parted(*last)) {
                    close(&mut run);
                }
                if open {
                    run.push(tile);
                }
            }
            close(&mut run);
        }

        let roads = crate::settle::roads_round(
            origin.as_vec2() + Vec2::splat(span as f32 / 2.0),
            span as f32 / 2.0,
        );
        let price: Box<[u32]> = tiles.iter().map(|tile| step_cost(*tile, &roads)).collect();

        let mut between = vec![u32::MAX; portals.len() * portals.len()];
        for (from, portal) in portals.iter().enumerate() {
            let costs = spread_within(portal.tile, &part, &ways, &price, origin);
            for (to, other) in portals.iter().enumerate() {
                if other.part == portal.part
                    && let Some(cost) = costs.get(&other.tile, origin)
                {
                    between[from * portals.len() + to] = cost;
                }
            }
        }

        Region {
            chunk,
            part,
            ways,
            portals,
            price,
            between,
        }
    }

    /// Its ways out.
    pub fn portals(&self) -> &[Portal] {
        &self.portals
    }

    fn part_of(&self, tile: IVec2) -> u8 {
        let inside = tile - self.chunk.origin_tile();
        let span = CHUNK_TILES as i32;
        if !((0..span).contains(&inside.x) && (0..span).contains(&inside.y)) {
            return 0;
        }
        self.part[(inside.y * span + inside.x) as usize]
    }

    fn cost(&self, from: usize, to: usize) -> Option<u32> {
        match self.between[from * self.portals.len() + to] {
            u32::MAX => None,
            cost => Some(cost),
        }
    }

    /// Cost from `tile` to each portal of its part, walking inside the region.
    fn to_portals(&self, tile: IVec2) -> Vec<(usize, u32)> {
        let part = self.part_of(tile);
        if part == 0 {
            return Vec::new();
        }
        let costs = spread_within(
            tile,
            &self.part,
            &self.ways,
            &self.price,
            self.chunk.origin_tile(),
        );
        self.portals
            .iter()
            .enumerate()
            .filter(|(_, portal)| portal.part == part)
            .filter_map(|(at, portal)| {
                costs
                    .get(&portal.tile, self.chunk.origin_tile())
                    .map(|cost| (at, cost))
            })
            .collect()
    }
}

/// What stepping onto `tile` costs a course: [`crossing`], less on a road.
fn step_cost(tile: IVec2, roads: &[crate::settle::Road]) -> u32 {
    let road = crate::settle::road_among(roads, tile.as_vec2() + Vec2::splat(0.5));
    crossing(tile) - ((STEP - ROAD_STEP) as f32 * road) as u32
}

/// A region's tile at `tile`, row by row, if it is in the region at `origin`.
fn index_in(tile: IVec2, origin: IVec2) -> Option<usize> {
    let span = CHUNK_TILES as i32;
    let inside = tile - origin;
    ((0..span).contains(&inside.x) && (0..span).contains(&inside.y))
        .then(|| (inside.y * span + inside.x) as usize)
}

/// Costs from one tile to each of its region's, row by row; `u32::MAX` for
/// those out of reach.
struct Spread(Vec<u32>);

impl Spread {
    fn get(&self, tile: &IVec2, origin: IVec2) -> Option<u32> {
        index_in(*tile, origin)
            .and_then(|at| self.0.get(at).copied())
            .filter(|cost| *cost != u32::MAX)
    }
}

/// Dijkstra from `from` over the tiles of its own part of one region.
fn spread_within(from: IVec2, part: &[u8], ways: &[u8], price: &[u32], origin: IVec2) -> Spread {
    let Some(start) = index_in(from, origin) else {
        return Spread(Vec::new());
    };
    let mine = part[start];
    let mut cost = vec![u32::MAX; part.len()];
    cost[start] = 0;
    let mut edge = BinaryHeap::from([std::cmp::Reverse((0u32, from.x, from.y))]);
    while let Some(std::cmp::Reverse((so_far, x, y))) = edge.pop() {
        let here = IVec2::new(x, y);
        let Some(at) = index_in(here, origin) else {
            continue;
        };
        if so_far > cost[at] {
            continue;
        }
        let bits = ways[at];
        for (bit, (way, share)) in WAYS.into_iter().enumerate() {
            let there = here + way;
            let Some(next) = index_in(there, origin).filter(|next| part[*next] == mine) else {
                continue;
            };
            if bits & 1 << bit == 0 {
                continue;
            }
            let total = so_far + price[next] * share / 100;
            if total < cost[next] {
                cost[next] = total;
                edge.push(std::cmp::Reverse((total, there.x, there.y)));
            }
        }
    }
    Spread(cost)
}

type Key = (IVec2, Walker, Stamp);

static REGIONS: crate::memo::Shared<Key, Arc<Region>> = crate::memo::Shared::new(KEPT);

thread_local! {
    static REGIONS_HERE: RefCell<crate::memo::TileMap<Key, Arc<Region>>> = RefCell::new(crate::memo::TileMap::default());
}

/// `chunk`'s region for `walker` as the world stands now.
pub fn region(chunk: ChunkCoord, walker: Walker) -> Arc<Region> {
    REGIONS.recall(
        &REGIONS_HERE,
        KEPT_HERE,
        (chunk.0, walker, estate::stamp()),
        || Arc::new(Region::of(chunk, walker)),
    )
}

/// The way from one place to another a region at a time: the places to walk
/// at in turn, each in a local field's reach of the last, ending at the goal.
#[derive(Clone, Debug, PartialEq)]
pub struct Course {
    /// In order; the last is the goal.
    pub through: Vec<Vec2>,
    /// What it costs, in [`crate::route::STEP`]s a tile and [`ROAD_STEP`]s a
    /// tile of road.
    pub cost: u32,
}

/// A* over the regions' portals from `from` to `to`, looking at no more than
/// `most` regions. `None` where there is no way, or none found inside `most`.
///
/// A goal in the walker's own part of its own region is a course of one: the
/// local field is the whole of the route.
pub fn course(from: Vec2, to: Vec2, walker: Walker, most: usize) -> Option<Course> {
    let (tiles, cost) = portals_between(from, to, walker, most)?;
    let mut through: Vec<Vec2> = tiles.into_iter().map(middle).collect();
    through.push(to);
    Some(Course {
        through: straightened(from, through),
        cost,
    })
}

/// The portal tiles a course goes through in turn, none where the goal is in
/// the walker's own part, and what it costs.
fn portals_between(from: Vec2, to: Vec2, walker: Walker, most: usize) -> Option<(Vec<IVec2>, u32)> {
    let (start, goal) = (world_to_tile(from), world_to_tile(to));
    let mut regions: HashMap<IVec2, Arc<Region>> = HashMap::new();
    let fetch = |chunk: ChunkCoord, regions: &mut HashMap<IVec2, Arc<Region>>| {
        if !regions.contains_key(&chunk.0) {
            if regions.len() >= most {
                return None;
            }
            regions.insert(chunk.0, region(chunk, walker));
        }
        regions.get(&chunk.0).cloned()
    };
    // A tile in no part, such as the high half of a cut corner, stands for the
    // first passable neighbour that is in one.
    let settle = |tile: IVec2, regions: &mut HashMap<IVec2, Arc<Region>>| {
        let own = fetch(ChunkCoord::from_tile(tile), regions)?;
        if own.part_of(tile) != 0 {
            return Some((tile, own));
        }
        WAYS.iter()
            .filter(|(way, _)| passable(tile, *way, walker))
            .find_map(|(way, _)| {
                let next = tile + *way;
                let across = fetch(ChunkCoord::from_tile(next), regions)?;
                (across.part_of(next) != 0).then_some((next, across))
            })
    };
    let (start, home) = settle(start, &mut regions)?;
    let (goal, there) = settle(goal, &mut regions)?;
    let home_part = home.part_of(start);
    let goal_part = there.part_of(goal);
    if home.chunk == there.chunk && home_part == goal_part {
        return Some((Vec::new(), 0));
    }
    let finish: HashMap<usize, u32> = there.to_portals(goal).into_iter().collect();
    if finish.is_empty() {
        return None;
    }

    let guess = |tile: IVec2| {
        let gap = (goal - tile).abs();
        let (long, short) = (gap.x.max(gap.y) as u32, gap.x.min(gap.y) as u32);
        (long * 100 + short * 41) * ROAD_STEP / 100
    };
    type Node = (IVec2, usize);
    let mut best: HashMap<Node, u32> = HashMap::new();
    let mut came: HashMap<Node, Node> = HashMap::new();
    let mut edge = BinaryHeap::new();
    for (at, cost) in home.to_portals(start) {
        let node = (home.chunk.0, at);
        best.insert(node, cost);
        let tile = home.portals[at].tile;
        edge.push(std::cmp::Reverse((
            cost + guess(tile),
            cost,
            node.0.x,
            node.0.y,
            at,
        )));
    }
    let mut found: Option<(Node, u32)> = None;
    while let Some(std::cmp::Reverse((_, so_far, cx, cy, at))) = edge.pop() {
        let node = (IVec2::new(cx, cy), at);
        if best.get(&node).is_some_and(|known| so_far > *known) {
            continue;
        }
        if found.is_some_and(|(_, total)| so_far >= total) {
            break;
        }
        let Some(here) = fetch(ChunkCoord(node.0), &mut regions) else {
            continue;
        };
        if here.chunk == there.chunk
            && let Some(last) = finish.get(&at)
        {
            let total = so_far + last;
            if found.is_none_or(|(_, known)| total < known) {
                found = Some((node, total));
            }
        }
        let mut reach = |next: Node, cost: u32, tile: IVec2, edge: &mut BinaryHeap<_>| {
            if best.get(&next).is_none_or(|known| cost < *known) {
                best.insert(next, cost);
                came.insert(next, node);
                edge.push(std::cmp::Reverse((
                    cost + guess(tile),
                    cost,
                    next.0.x,
                    next.0.y,
                    next.1,
                )));
            }
        };
        for other in 0..here.portals.len() {
            if let Some(cost) = here.cost(at, other).filter(|_| other != at) {
                reach(
                    (node.0, other),
                    so_far + cost,
                    here.portals[other].tile,
                    &mut edge,
                );
            }
        }
        let portal = here.portals[at];
        let Some(across) = fetch(ChunkCoord::from_tile(portal.out), &mut regions) else {
            continue;
        };
        let entered = so_far
            + index_in(portal.out, across.chunk.origin_tile())
                .map_or(crossing(portal.out), |at| across.price[at]);
        if let Some(back) = across
            .portals
            .iter()
            .position(|them| them.tile == portal.out)
        {
            reach((across.chunk.0, back), entered, portal.out, &mut edge);
        }
    }

    let (mut node, cost) = found?;
    let mut tiles = vec![regions[&node.0].portals[node.1].tile];
    while let Some(previous) = came.get(&node) {
        node = *previous;
        tiles.push(regions[&node.0].portals[node.1].tile);
    }
    tiles.reverse();
    Some((tiles, cost))
}

/// Waypoints a straight walk can skip left out: from each kept point, on to the
/// furthest that can be walked to in a straight line.
fn straightened(from: Vec2, through: Vec<Vec2>) -> Vec<Vec2> {
    let mut kept = Vec::new();
    let mut at = from;
    let mut next = 0;
    while next < through.len() {
        let furthest = (next..through.len())
            .rev()
            .find(|ahead| !blocked(at, through[*ahead], &Unknown))
            .unwrap_or(next);
        kept.push(through[furthest]);
        at = through[furthest];
        next = furthest + 1;
    }
    kept
}

fn way_bit(way: IVec2) -> usize {
    WAYS.iter()
        .position(|(each, _)| *each == way)
        .unwrap_or_default()
}

fn middle(tile: IVec2) -> Vec2 {
    (tile.as_vec2() + Vec2::splat(0.5)) * TILE_SIZE as f32
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A region reading its bridges' patch once is the region asking it for
    /// every tile and way, for folk and for beasts, round baked towns with
    /// bridges, a port, and a generated place, as the rows stand and after a
    /// swap.
    #[test]
    fn a_region_reading_its_patch_once_is_the_one_asked_tile_by_tile() {
        use crate::estate::{Estate, LotRef, Stand, Swap, Town};
        fn alike(low: IVec2, high: IVec2) {
            let span = CHUNK_TILES as i32;
            let (from, to) = (
                low.div_euclid(IVec2::splat(span)),
                high.div_euclid(IVec2::splat(span)),
            );
            for y in from.y..=to.y {
                for x in from.x..=to.x {
                    let chunk = ChunkCoord(IVec2::new(x, y));
                    for walker in [Walker::Folk, Walker::Beast] {
                        let once = Region::of(chunk, walker);
                        let was = PER_TILE.replace(true);
                        let each = Region::of(chunk, walker);
                        PER_TILE.set(was);
                        assert_eq!(once, each, "{chunk:?} {walker:?}");
                    }
                }
            }
        }
        let bounds = |slug: &str| {
            let row = crate::settlement::settlements()
                .iter()
                .find(|row| row.slug == slug)
                .unwrap_or_else(|| panic!("{slug}"));
            (row.origin - IVec2::splat(8), row.origin + row.extent + 8)
        };
        estate::scoped(Estate::rows(), || {
            for slug in ["rareford", "rare-port", "long-field-village"] {
                let (low, high) = bounds(slug);
                alike(low, high);
            }
        });
        let place = (0..8)
            .flat_map(|y| (0..8).map(move |x| IVec2::new(x, y)))
            .find_map(crate::generated::place)
            .expect("a generated place");
        alike(
            place.row.origin - 8,
            place.row.origin + place.row.extent + 8,
        );
        let field = crate::settlement::settlements()
            .iter()
            .find(|row| row.slug == "long-field-village")
            .unwrap();
        let lot = LotRef {
            town: Town::Row(field.id),
            lot: 2,
        };
        let inn = Estate::rows().stand(lot).unwrap();
        estate::scoped(Estate::rows(), || {
            estate::change(Swap::Lot {
                lot,
                to: Some(Stand {
                    building: crate::settlement::RowId::of("bakery"),
                    ..inn
                }),
            });
            let (low, high) = bounds("long-field-village");
            alike(low, high);
        });
    }

    /// Two regions side by side see one border: every portal one has out of
    /// it is a portal the other has back.
    #[test]
    fn a_border_is_the_same_seen_from_either_side() {
        for chunk in [IVec2::new(0, 0), IVec2::new(3, -2), IVec2::new(-5, 7)] {
            let here = region(ChunkCoord(chunk), Walker::Folk);
            for portal in here.portals() {
                let across = region(ChunkCoord::from_tile(portal.out), Walker::Folk);
                assert!(
                    across
                        .portals()
                        .iter()
                        .any(|them| them.tile == portal.out && them.out == portal.tile),
                    "{portal:?} has no way back from {:?}",
                    across.chunk
                );
            }
        }
    }

    /// Wherever a town's border can be stepped over, a portal joins the two
    /// parts stepped between and has its twin across, though a house over the
    /// border parts one side and, by its door, not the other.
    #[test]
    fn a_house_over_a_border_is_entered_from_either_side() {
        use crate::estate::Estate;
        let span = CHUNK_TILES as i32;
        let walker = Walker::Folk;
        estate::scoped(Estate::rows(), || {
            let mut split = 0;
            for slug in ["rareford", "rare-port", "long-field-village"] {
                let row = crate::settlement::settlements()
                    .iter()
                    .find(|row| row.slug == slug)
                    .unwrap_or_else(|| panic!("{slug}"));
                let low = (row.origin - IVec2::splat(8)).div_euclid(IVec2::splat(span));
                let high = (row.origin + row.extent + 8).div_euclid(IVec2::splat(span));
                let chunks = (low.y..=high.y)
                    .flat_map(|y| (low.x..=high.x).map(move |x| ChunkCoord(IVec2::new(x, y))));
                for (chunk, (out, along)) in
                    chunks.flat_map(|chunk| SIDES.map(|side| (chunk, side)))
                {
                    let here = region(chunk, walker);
                    let across = region(ChunkCoord(chunk.0 + out), walker);
                    let over: Vec<Portal> = here
                        .portals()
                        .iter()
                        .copied()
                        .filter(|portal| portal.out - portal.tile == out)
                        .collect();
                    for portal in &over {
                        assert!(
                            across
                                .portals()
                                .iter()
                                .any(|them| them.tile == portal.out && them.out == portal.tile),
                            "{slug}: {portal:?} has no way back"
                        );
                    }
                    let first = chunk.origin_tile() + out.max(IVec2::ZERO) * (span - 1);
                    let mut last: Option<(u8, u8)> = None;
                    for tile in (0..span).map(|step| first + along * step) {
                        if !passable(tile, out, walker) || !passable(tile + out, -out, walker) {
                            last = None;
                            continue;
                        }
                        let parts = (here.part_of(tile), across.part_of(tile + out));
                        assert!(
                            over.iter().any(|portal| {
                                (portal.part, across.part_of(portal.out)) == parts
                            }),
                            "{slug}: no portal from {tile} over {out}, parts {parts:?}"
                        );
                        if last.is_some_and(|last| last.0 == parts.0 && last.1 != parts.1) {
                            split += 1;
                            let (from, to) = (middle(tile), middle(tile + out));
                            assert!(
                                course(from, to, walker, 4).is_some(),
                                "{slug}: {tile} is not left over {out}"
                            );
                            assert!(
                                course(to, from, walker, 4).is_some(),
                                "{slug}: {tile} is not entered over {out}"
                            );
                        }
                        last = Some(parts);
                    }
                }
            }
            assert!(split > 0, "no border is parted on one side alone here");
        });
    }

    /// Where a bridge's deck runs over a border, it is crossed there both
    /// ways. A country bridge or a town's, whichever the seed lays so.
    #[test]
    fn a_deck_over_a_border_is_crossed_from_either_side() {
        use crate::estate::{Estate, Town};
        let walker = Walker::Folk;
        estate::scoped(Estate::rows(), || {
            let towns = crate::settlement::settlements()
                .iter()
                .flat_map(|row| crate::bridge::town_seeded(Town::Row(row.id)))
                .map(|(_, span)| span);
            let country = (-4..4)
                .flat_map(|y| (-4..4).map(move |x| IVec2::new(x, y)))
                .flat_map(crate::bridge::seeded_in);
            let mut crossed = 0;
            for span in towns.chain(country) {
                let out = if span.along_x { IVec2::X } else { IVec2::Y };
                for tile in span.tiles().filter(|tile| {
                    span.holds(*tile + out)
                        && ChunkCoord::from_tile(*tile) != ChunkCoord::from_tile(*tile + out)
                }) {
                    assert!(
                        passable(tile, out, walker) && passable(tile + out, -out, walker),
                        "{span:?}: its deck is not walked at {tile}"
                    );
                    let here = region(ChunkCoord::from_tile(tile), walker);
                    let across = region(ChunkCoord::from_tile(tile + out), walker);
                    let parts = (here.part_of(tile), across.part_of(tile + out));
                    let joined = |from: &Region, to: &Region, way: IVec2, parts: (u8, u8)| {
                        from.portals().iter().any(|portal| {
                            portal.out - portal.tile == way
                                && (portal.part, to.part_of(portal.out)) == parts
                        })
                    };
                    assert!(
                        joined(&here, &across, out, parts)
                            && joined(&across, &here, -out, (parts.1, parts.0)),
                        "{span:?}: no portals join its deck at {tile}"
                    );
                    let (from, to) = (middle(tile), middle(tile + out));
                    assert!(
                        course(from, to, walker, 4).is_some()
                            && course(to, from, walker, 4).is_some(),
                        "{span:?}: no course over {tile}"
                    );
                    crossed += 1;
                }
                if crossed >= 8 {
                    break;
                }
            }
            assert!(crossed > 0, "no bridge's deck runs over a border here");
        });
    }

    /// Every tile of a town that can be stood on is in a part, and none solid
    /// is: a river a town keeps folk out of has more solid tiles in a chunk than
    /// there are numbers for.
    #[test]
    fn every_tile_stood_on_is_in_a_part_and_no_solid_one_is() {
        use crate::estate::Estate;
        let span = CHUNK_TILES as i32;
        estate::scoped(Estate::rows(), || {
            let mut most_solid = 0;
            for slug in ["rareford", "rare-port", "long-field-village"] {
                let row = crate::settlement::settlements()
                    .iter()
                    .find(|row| row.slug == slug)
                    .unwrap_or_else(|| panic!("{slug}"));
                let low = row.origin.div_euclid(IVec2::splat(span));
                let high = (row.origin + row.extent).div_euclid(IVec2::splat(span));
                for y in low.y..=high.y {
                    for x in low.x..=high.x {
                        let chunk = ChunkCoord(IVec2::new(x, y));
                        let here = region(chunk, Walker::Folk);
                        let mut solid = 0;
                        for at in 0..span * span {
                            let tile = chunk.origin_tile() + IVec2::new(at % span, at / span);
                            let ground = crate::height::walkable(tile) && !covers(tile);
                            let open = crate::structures::House::built(|built| {
                                built.open(tile, Walker::Folk)
                            });
                            solid += usize::from(ground && !open);
                            assert_eq!(here.part_of(tile) != 0, ground && open, "{slug}: {tile}");
                        }
                        most_solid = most_solid.max(solid);
                    }
                }
            }
            assert!(most_solid > 0, "nothing solid stands here");
        });
    }

    /// A course reaches its goal, each stretch within a field's reach and on
    /// one level or by a way the field can find.
    #[test]
    fn a_course_crosses_many_regions_to_its_goal() {
        let from = middle(IVec2::new(4, 4));
        let open = |tile: IVec2| crate::height::walkable(tile);
        let goal_tile = (0..200)
            .map(|step| IVec2::new(150 + step, 30))
            .find(|tile| open(*tile))
            .expect("open ground to the east");
        assert!(open(world_to_tile(from)), "the start is in rock");
        let to = middle(goal_tile);
        let course = course(from, to, Walker::Folk, 256).expect("no course found");
        assert_eq!(course.through.last(), Some(&to));
        assert!(course.cost >= (from.distance(to) / TILE_SIZE as f32) as u32 * ROAD_STEP);
        let mut at = from;
        for next in &course.through {
            let budget = crate::route::ROUTE_CAP * 3;
            let field = crate::route::Field::spread(world_to_tile(*next), budget, &Unknown);
            assert!(
                !blocked(at, *next, &Unknown) || field.reach(at).is_some(),
                "{next} is out of a field's reach of {at}: {course:?}"
            );
            at = *next;
        }
    }

    /// Courses between the ends of the bending roads round the middle of the
    /// world keep to the roads rather than cutting across country.
    #[test]
    fn courses_between_the_ends_of_a_road_keep_to_it() {
        let off = |points: &[Vec2], at: Vec2| {
            points
                .windows(2)
                .map(|pair| {
                    let (a, b) = (pair[0], pair[1]);
                    let ab = b - a;
                    let t =
                        ((at - a).dot(ab) / ab.length_squared().max(f32::EPSILON)).clamp(0.0, 1.0);
                    at.distance(a + ab * t)
                })
                .fold(f32::MAX, f32::min)
        };
        let (mut near, mut all) = (0, 0);
        for road in (-2..=2)
            .flat_map(|y| (-2..=2).map(move |x| IVec2::new(x, y)))
            .flat_map(|province| crate::settle::roads_in(province).to_vec())
        {
            let (first, last) = (road.points[0], road.points[road.points.len() - 1]);
            let bend = road
                .points
                .iter()
                .map(|point| off(&[first, last], *point))
                .fold(0.0, f32::max);
            if !(48.0..200.0).contains(&first.distance(last)) || bend < 8.0 {
                continue;
            }
            let tile = |at: Vec2| middle(at.floor().as_ivec2());
            let (tiles, _) = portals_between(tile(first), tile(last), Walker::Folk, 256)
                .unwrap_or_else(|| panic!("no course along the road from {first}"));
            all += tiles.len();
            near += tiles
                .iter()
                .filter(|at| off(&road.points, at.as_vec2() + Vec2::splat(0.5)) <= 4.0)
                .count();
        }
        assert!(all > 100, "only {all} portals on courses along roads");
        assert!(
            near * 100 >= all * 60,
            "{near} of {all} portals by the road"
        );
    }

    /// A walker on a tile in no part, with a way onto one beside it, gets a
    /// course from there and to there.
    #[test]
    fn a_course_starts_and_ends_on_a_tile_in_no_part() {
        let walker = Walker::Folk;
        let in_no_part = |tile: IVec2| {
            (!crate::height::walkable(tile) || covers(tile))
                && region(ChunkCoord::from_tile(tile), walker).part_of(tile) == 0
                && WAYS.iter().any(|(way, _)| {
                    let next = tile + *way;
                    passable(tile, *way, walker)
                        && region(ChunkCoord::from_tile(next), walker).part_of(next) != 0
                })
        };
        let corner = (-96..96)
            .flat_map(|y| (-96..96).map(move |x| IVec2::new(x, y)))
            .find(|tile| in_no_part(*tile))
            .expect("a tile in no part with a way onto one");
        let open = (0..200)
            .map(|step| IVec2::new(150 + step, 30))
            .find(|tile| crate::height::walkable(*tile))
            .expect("open ground to the east");
        assert!(course(middle(corner), middle(open), walker, 256).is_some());
        assert!(course(middle(open), middle(corner), walker, 256).is_some());
    }
}
