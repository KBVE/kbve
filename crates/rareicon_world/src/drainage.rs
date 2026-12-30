//! Where the water goes: the realm's ground on a coarse grid, its mountain
//! ranges, every hollow filled until it spills, and the rivers the rain makes
//! running downhill from the ranges to an outlet.
//!
//! The rest of the world is a function of the coordinate, and a river cannot
//! be: whether water runs here depends on all the ground above it. So this is
//! the one piece of the world worked out as a whole -- over the realm, once a
//! process, on a worker -- and every answer after is a read of what it made.
//!
//! [`crate::height`] lays its terraces from what lies here, and
//! [`crate::river`] and [`crate::terrain`] their water. The ground is fixed
//! for the process: a chunk's levels and a walker's regions are kept by
//! where they are, never by what the ground was when they were worked out.
//!
//! A cell is [`CELL`] tiles. Six, because the widest river is about that
//! across, so a course traced cell to cell bends no more sharply than a river
//! of the width it carries; four made two and a quarter times the cells for
//! detail finer than the terraces it is cut into, and eight let a narrow
//! river's zigzag swing wider than the river.

use std::cmp::Ordering;
use std::collections::{BinaryHeap, VecDeque};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering as Atomic};

use bevy_math::{IVec2, Vec2};

use crate::memo::PerRealm;
use crate::noise::{field, hash, smoothstep, unit};

#[cfg(test)]
mod map;
mod sea;

pub use sea::{Harbour, SEA_FAR};

/// Tiles along a cell's side.
pub const CELL: i32 = 6;

/// The default realm's seed. The rest of the world has none and is its
/// hashes; this is one more input to them, so a second realm is a second
/// number rather than a second set of offsets. Read through
/// [`crate::realm::current`], never directly, so a picked realm reaches it.
pub const SEED: u32 = 0x5EED_0001;

/// What a drainage is built from.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Params {
    /// See [`SEED`].
    pub seed: u32,
    /// Tiles out from the origin the grid reaches each way.
    pub half: i32,
    /// Ground below this is sea, and a river reaching it has arrived. `None`
    /// until the realm has a sea: then rivers leave by its edge.
    pub sea_level: Option<f32>,
    /// Whether the hand-placed settlements are held: rivers kept out of them,
    /// and led through the water a row lays at its edge.
    pub rows: bool,
}

impl Params {
    /// The realm round the spawn the docks are placed in.
    pub fn realm() -> Params {
        Params {
            seed: crate::realm::current().seed,
            half: crate::transport::stations::REALM as i32,
            sea_level: Some(sea::SEA_LEVEL),
            rows: true,
        }
    }
}

/// What lies on a cell.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Water {
    /// Dry ground, or a river's.
    Land,
    /// A hollow filled to where it spills, which a river runs out of again.
    Lake,
    /// A hollow too deep to fill, where the rivers into it end.
    Terminal,
    /// The sea.
    Sea,
}

/// Ground below its surface by more than this, in levels, is a lake's floor.
const LAKE_DEPTH: f32 = 0.04;
/// Cells a lake needs, or it is a flat the river runs across.
const LAKE_CELLS: usize = 20;
/// Levels a hollow is deep at its deepest before it holds a lake. A shallower
/// one is ground silted up to its spill, which the river runs across: the
/// fine roll leaves hundreds of them, and a lake in each was a fen.
const LAKE_DEEP: f32 = 0.6;
/// Cells a lake covers at the most: a way round one wider was further than a
/// road between two towns looks, and it waded.
const LAKE_MOST: usize = 300;
/// A hollow this deep, in levels, never fills: a dry basin's lake.
const TERMINAL_DEPTH: f32 = 0.7;
/// How far up from its floor towards its spill a terminal lake stands.
const TERMINAL_SHARE: f32 = 0.45;
/// What a filled flat rises by a cell, so it still runs one way.
const EPSILON: f32 = 1.0e-4;

/// The broad roll of the country, in tiles: no hollow smaller than a few
/// screens, since the terraces cut from this add their own hills.
const COUNTRY_SCALE: f32 = 520.0;
const COUNTRY_SPREAD: f32 = 0.12;
/// Levels the lowland spans, from its floor up.
const COUNTRY_FLOOR: f32 = 0.4;
const COUNTRY_RISE: f32 = 0.9;
/// Levels the realm falls by across its width, one way the seed picks: the way
/// the sea will lie, so most rivers already run to it.
const TILT: f32 = 3.0;
/// A fine roll over the broad one, in tiles and levels. Without it a slope
/// is a plane, and rain on a plane runs down it in parallel lines that never
/// meet.
const ROUGH_SCALE: f32 = 70.0;
const ROUGH: f32 = 0.35;

/// How many ranges, at the least and the most.
const RANGES: (u32, u32) = (3, 5);
/// Tiles a range's spine runs, at the least and the most.
const SPINE_LENGTH: (f32, f32) = (900.0, 1700.0);
/// Tiles between a spine's points, and how far its heading wanders a point.
const SPINE_STEP: f32 = 24.0;
const SPINE_BEND: f32 = 0.5;
/// Tiles from a spine its foothills reach, at the least and the most.
const RANGE_WIDTH: (f32, f32) = (130.0, 210.0);
/// Levels a range stands above the lowland at its spine.
const RANGE_RISE: (f32, f32) = (2.4, 3.4);
/// Tiles at each end over which a range dies away.
const RANGE_TAPER: f32 = 180.0;
/// The ridged field a range's crests are cut from, in tiles along and across
/// its spine: long and narrow, so the ridges run with the range.
const RIDGE_ALONG: f32 = 260.0;
const RIDGE_ACROSS: f32 = 70.0;
const RIDGE_SPREAD: f32 = 0.18;

/// Cells draining through one before it is a river: as much of the realm
/// under rivers as the contour rivers before them put there, about one tile
/// in a hundred. A fifth of this ran three times as many, and a town had no
/// room between them.
const RIVER_FROM: f32 = 1400.0;
/// Half a river's width in tiles where it rises and where it is widest, as
/// [`crate::river`] draws them, and the flow at which it is widest.
pub const NARROW: f32 = 1.5;
/// See [`NARROW`].
pub const WIDE: f32 = 3.5;
const WIDEST_FROM: f32 = RIVER_FROM * 50.0;
/// How far a cell's point on a river's course sits from its middle, in cells.
const JITTER: f32 = 0.3;

/// Tiles out from a river's edge [`Drainage::edge`] measures, as
/// [`crate::river::REACH`].
pub const REACH: f32 = crate::river::REACH;

/// Levels of range under a hollow, on average, past which it holds no lake:
/// a lake on a crest read as a puddle left on a roof. The hollow is ground
/// silted up to its spill instead, which its river runs across.
const CREST: f32 = 1.0;

/// Straight pieces each bend of a course is drawn in: one bend a cell.
const BEND_PIECES: usize = 4;
/// Share of its width a river has where it rises, so it starts from a spring
/// rather than a blunt end.
const SPRING: f32 = 0.35;
/// Tiles along each side of the squares [`Drainage::edge`] files the river's
/// pieces in: a piece is filed in every square it could reach, so a tile asks
/// only its own.
const BUCKET: i32 = 2 * CELL;
/// Tiles a shore wanders off the line between cells, and over how far.
const SHORE_WANDER: f32 = 1.6;
const SHORE_SCALE: f32 = 11.0;
/// Tiles from a river past which [`Drainage::river_distance`] stops counting.
const FAR: f32 = 120.0;
/// Passes of a three-cell blur the level a cell's water stands at is given,
/// so ground draining two ways at a divide does not step between them.
const BASE_BLUR: usize = 3;

/// Tiles a hand-placed settlement's ground is held as it was past its edge, and
/// over how many more it comes back to the country's.
pub const HOLD: f32 = 16.0;
const HOLD_BLEND: f32 = 24.0;
/// Levels a held settlement stands proud of the country in the model, so
/// rain runs round it rather than through its streets.
const MOUND: f32 = 0.5;
/// Tiles about a settlement's edge its seeded channel looks for a river to
/// draw from and to give to.
const CHANNEL_REACH: f32 = 320.0;
/// Levels the cells beside a channel are held over it, so what runs in it
/// stays in it.
const LEVEE: f32 = 0.02;
/// Cells draining through a river, at the least, for it to take a channel's
/// water on: a trunk rather than a brook.
const TRUNK: f32 = RIVER_FROM * 4.0;

/// Cells draining through a narrow river at the most for it to be forded,
/// and levels its banks rise within two cells of it at the most.
const FORD_FLOW: f32 = RIVER_FROM * 3.0;
const FORD_BANKS: f32 = 0.3;

const NONE: u32 = u32::MAX;

/// A straight piece of a river's course, in tiles, and its half-width at each
/// end: a course is these laid end to end, bending a little at each.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Piece {
    a: Vec2,
    b: Vec2,
    wa: f32,
    wb: f32,
}

impl Piece {
    /// Signed tiles from its edge, and the share along it nearest `at`.
    fn edge(&self, at: Vec2) -> f32 {
        let run = self.b - self.a;
        let t = ((at - self.a).dot(run) / run.length_squared().max(1e-6)).clamp(0.0, 1.0);
        self.wa + (self.wb - self.wa) * t - at.distance(self.a + run * t)
    }
}

/// Where a river may be crossed or met: what a town is built beside.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Crossing {
    /// Two rivers or more run on as one.
    Confluence,
    /// A narrow river between level banks.
    Ford,
}

/// A hand-placed settlement's footprint, in tiles, and the water it lays
/// that reaches its edge: what a channel is led through.
struct Held {
    low: Vec2,
    high: Vec2,
    openings: Vec<Opening>,
    /// Each terrace's corners and the middle of its level, so the plateaus
    /// cut from it never round it to the next.
    terraces: Vec<(Vec2, Vec2, f32)>,
}

/// Water a settlement lays that reaches its edge: along its length from the
/// end at the edge, and half as wide.
#[derive(Clone, Copy)]
struct Opening {
    from: Vec2,
    to: Vec2,
    half: f32,
}

impl Opening {
    /// Tiles out from the settlement's edge along its line, and tiles off
    /// that line.
    fn out_and_across(&self, at: Vec2) -> (f32, f32) {
        let out = (self.from - self.to).normalize_or_zero();
        let off = at - self.from;
        (off.dot(out), off.perp_dot(out).abs())
    }
}

impl Held {
    fn rows() -> Vec<Held> {
        crate::settlement::settlements()
            .iter()
            .map(|row| {
                let (low, high) = (row.origin, row.origin + row.extent);
                // A port's quays open on the sea, and no river is led to
                // them; a river it lets in at a landward edge still is.
                let quayside: Vec<(Vec2, Vec2)> = crate::coast::ports()
                    .iter()
                    .filter(|port| port.low == low.as_vec2() && port.high == high.as_vec2())
                    .flat_map(|port| port.quays.iter().flat_map(|(_, waters)| waters))
                    .copied()
                    .collect();
                let openings = row
                    .grounds
                    .iter()
                    .filter(|ground| ground.kind == crate::settlement::Lay::Water)
                    .filter(|ground| {
                        let rect = (ground.low.as_vec2(), (ground.low + ground.size).as_vec2());
                        !quayside.contains(&rect)
                    })
                    .filter_map(|ground| {
                        let (gl, gh) = (ground.low, ground.low + ground.size);
                        let middle = (gl + gh).as_vec2() / 2.0;
                        let half = ground.size.min_element() as f32 / 2.0;
                        // Along its length, from the end at the settlement's edge.
                        let line = match ground.size.x >= ground.size.y {
                            true if gl.x == low.x => Some((
                                Vec2::new(gl.x as f32, middle.y),
                                Vec2::new(gh.x as f32, middle.y),
                            )),
                            true if gh.x == high.x => Some((
                                Vec2::new(gh.x as f32, middle.y),
                                Vec2::new(gl.x as f32, middle.y),
                            )),
                            false if gl.y == low.y => Some((
                                Vec2::new(middle.x, gl.y as f32),
                                Vec2::new(middle.x, gh.y as f32),
                            )),
                            false if gh.y == high.y => Some((
                                Vec2::new(middle.x, gh.y as f32),
                                Vec2::new(middle.x, gl.y as f32),
                            )),
                            _ => None,
                        };
                        line.map(|(from, to)| Opening { from, to, half })
                    })
                    .collect();
                Held {
                    low: low.as_vec2(),
                    high: high.as_vec2(),
                    openings,
                    terraces: row
                        .terraces
                        .iter()
                        .map(|t| {
                            let low = t.low.as_vec2();
                            (low, low + t.size.as_vec2(), t.level as f32 + 0.5)
                        })
                        .collect(),
                }
            })
            .collect()
    }

    fn port(port: &crate::coast::Port) -> Held {
        Held {
            low: port.low,
            high: port.high,
            openings: Vec::new(),
            terraces: Vec::new(),
        }
    }

    /// Tiles `at` is outside the footprint, nought within it.
    fn outside(&self, at: Vec2) -> f32 {
        (self.low - at).max(at - self.high).max(Vec2::ZERO).length()
    }

    /// One within [`HOLD`] of the footprint, falling to nought over
    /// [`HOLD_BLEND`] more.
    fn weight(&self, at: Vec2) -> f32 {
        1.0 - smoothstep(HOLD, HOLD + HOLD_BLEND, self.outside(at))
    }
}

/// A range's spine: the line its crest follows.
#[derive(Clone, Debug, PartialEq)]
pub struct Spine {
    /// Its points, in tiles.
    pub points: Vec<Vec2>,
    /// Tiles along it to each point.
    along: Vec<f32>,
    width: f32,
    rise: f32,
    offset: Vec2,
    low: Vec2,
    high: Vec2,
}

impl Spine {
    fn length(&self) -> f32 {
        self.along.last().copied().unwrap_or(0.0)
    }

    /// Tiles along the spine to the point nearest `at`, and tiles across it.
    fn nearest(&self, at: Vec2) -> (f32, f32) {
        let mut best = (f32::INFINITY, 0.0, 0.0);
        for (k, pair) in self.points.windows(2).enumerate() {
            let (a, b) = (pair[0], pair[1]);
            let run = b - a;
            let t = ((at - a).dot(run) / run.length_squared()).clamp(0.0, 1.0);
            let off = at - (a + run * t);
            let near = off.length_squared();
            if near < best.0 {
                let side = if run.perp_dot(off) < 0.0 { -1.0 } else { 1.0 };
                best = (near, self.along[k] + run.length() * t, side * near.sqrt());
            }
        }
        (best.1, best.2)
    }

    /// Levels the range raises `at` by.
    fn raise(&self, at: Vec2) -> f32 {
        let reach = Vec2::splat(self.width * 1.3);
        if at.cmplt(self.low - reach).any() || at.cmpgt(self.high + reach).any() {
            return 0.0;
        }
        let (s, d) = self.nearest(at);
        let wide = self.width * (0.75 + 0.5 * field(Vec2::new(s / 300.0, 0.0) + self.offset));
        let body = 1.0 - smoothstep(0.0, 1.0, d.abs() / wide);
        let taper =
            smoothstep(0.0, RANGE_TAPER, s) * smoothstep(0.0, RANGE_TAPER, self.length() - s);
        let crest = field(Vec2::new(s / RIDGE_ALONG, d / RIDGE_ACROSS) + self.offset * 2.0);
        let ridged = 1.0 - ((crest - 0.5) / RIDGE_SPREAD).abs().min(1.0);
        self.rise * taper * body * (0.55 + 0.45 * ridged * ridged)
    }
}

/// The realm's drainage. See the module.
#[derive(Clone, Debug, PartialEq)]
pub struct Drainage {
    params: Params,
    side: i32,
    low: IVec2,
    elevation: Vec<f32>,
    surface: Vec<f32>,
    relief: Vec<f32>,
    down: Vec<u32>,
    flow: Vec<f32>,
    water: Vec<Water>,
    spines: Vec<Spine>,
    /// Course points a channel holds to its line, by cell index, in order.
    pinned: Vec<(u32, Vec2)>,
    /// Cells a hand-placed settlement holds, where no river rises or runs
    /// but a channel cut through it.
    held: Vec<bool>,
    channelled: Vec<bool>,
    /// Cells open to the sea that lie below its level.
    ocean: Vec<bool>,
    rise: Vec<f32>,
    shore: Vec<f32>,
    sea: Vec<f32>,
    mouth: Vec<f32>,
    harbours: Vec<Harbour>,
    ports: Vec<crate::coast::Port>,
    mainland: Vec<bool>,
    near: Vec<f32>,
    pieces: Vec<Piece>,
    buckets: i32,
    filed_from: Vec<u32>,
    filed: Vec<u32>,
}

#[derive(PartialEq)]
struct Lowest(f32, u32);

impl Eq for Lowest {}

impl Ord for Lowest {
    fn cmp(&self, other: &Self) -> Ordering {
        other.0.total_cmp(&self.0).then(other.1.cmp(&self.1))
    }
}

impl PartialOrd for Lowest {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

const AROUND: [IVec2; 8] = [
    IVec2::new(1, 0),
    IVec2::new(1, 1),
    IVec2::new(0, 1),
    IVec2::new(-1, 1),
    IVec2::new(-1, 0),
    IVec2::new(-1, -1),
    IVec2::new(0, -1),
    IVec2::new(1, -1),
];

fn roll(seed: u32, stream: u32, k: u32) -> f32 {
    unit(hash(IVec2::new(
        seed as i32,
        (stream ^ k.wrapping_mul(0x9E37_79B9)) as i32,
    )))
}

pub(crate) fn offset(seed: u32, stream: u32) -> Vec2 {
    Vec2::new(roll(seed, stream, 0), roll(seed, stream, 1)) * 4096.0
}

/// The way the realm falls, and its sea lies: the default realm's whatever
/// the seed, since Rare Port is laid facing that sea and most other falls
/// leave it a harbour in a field.
pub(crate) fn fall() -> Vec2 {
    heading(SEED, 0x11)
}

fn heading(seed: u32, stream: u32) -> Vec2 {
    (0..)
        .map(|k| {
            Vec2::new(
                roll(seed, stream, 2 * k) - 0.5,
                roll(seed, stream, 2 * k + 1) - 0.5,
            )
        })
        .find(|way| way.length_squared() > 0.04)
        .unwrap_or(Vec2::X)
        .normalize()
}

fn spines(params: &Params) -> Vec<Spine> {
    let seed = params.seed;
    let count = RANGES.0 + hash(IVec2::new(seed as i32, 77)) % (RANGES.1 - RANGES.0 + 1);
    let half = params.half as f32;
    (0..count)
        .map(|k| {
            let stream = 0x1000 + k * 16;
            let pick = |n: u32| roll(seed, stream, n);
            let length = SPINE_LENGTH.0 + (SPINE_LENGTH.1 - SPINE_LENGTH.0) * pick(0);
            let middle = (Vec2::new(pick(1), pick(2)) * 2.0 - Vec2::ONE) * half * 0.7;
            let mut way = heading(seed, stream + 1);
            let bend = offset(seed, stream + 2);
            let steps = (length / SPINE_STEP) as usize;
            let mut at = middle - way * length * 0.5;
            let mut points = vec![at];
            for step in 0..steps {
                let turn = (field(Vec2::new(step as f32 / 9.0, 0.0) + bend) - 0.5) * SPINE_BEND;
                way = (way + way.perp() * turn).normalize();
                at += way * SPINE_STEP;
                points.push(at);
            }
            let mut along = vec![0.0];
            for pair in points.windows(2) {
                along.push(along.last().copied().unwrap_or(0.0) + pair[0].distance(pair[1]));
            }
            let low = points.iter().copied().fold(points[0], Vec2::min);
            let high = points.iter().copied().fold(points[0], Vec2::max);
            Spine {
                points,
                along,
                width: RANGE_WIDTH.0 + (RANGE_WIDTH.1 - RANGE_WIDTH.0) * pick(3),
                rise: RANGE_RISE.0 + (RANGE_RISE.1 - RANGE_RISE.0) * pick(4),
                offset: offset(seed, stream + 3),
                low,
                high,
            }
        })
        .collect()
}

impl Drainage {
    /// The drainage `params` makes. Seconds of work over the realm: see
    /// [`build`] for the one a process shares.
    pub fn new(params: &Params) -> Drainage {
        Drainage::with_ports(params, &[])
    }

    /// [`Drainage::new`] with `more` ports held beside the hand-placed
    /// settlements' own.
    pub(crate) fn with_ports(params: &Params, more: &[crate::coast::Port]) -> Drainage {
        let side = 2 * params.half.div_euclid(CELL);
        let low = IVec2::splat(-side / 2 * CELL);
        let spines = spines(params);
        let country = offset(params.seed, 0x10);
        let rough = offset(params.seed, 0x12);
        let fall = fall();
        let half = params.half as f32;
        let cells = (side * side) as usize;
        let mut held = match params.rows {
            true => Held::rows(),
            false => Vec::new(),
        };
        let mut ports = match params.rows {
            true => crate::coast::ports().to_vec(),
            false => Vec::new(),
        };
        held.extend(more.iter().map(Held::port));
        ports.extend_from_slice(more);
        let mut basins = vec![false; cells];
        let (mut elevation, mut relief) = (Vec::with_capacity(cells), Vec::with_capacity(cells));
        let mut holding = Vec::with_capacity(cells);
        for y in 0..side {
            for x in 0..side {
                let at = (low + IVec2::new(x, y) * CELL).as_vec2() + Vec2::splat(CELL as f32 / 2.0);
                let roll = ((field(at / COUNTRY_SCALE + country) - 0.5) / COUNTRY_SPREAD)
                    .clamp(-1.0, 1.0)
                    * 0.5
                    + 0.5;
                let tilt = TILT * 0.5 * (1.0 - (at.dot(fall) / half).clamp(-1.0, 1.0));
                let raise = spines
                    .iter()
                    .map(|spine| spine.raise(at))
                    .fold(0.0, f32::max);
                let rough = (field(at / ROUGH_SCALE + rough) - 0.5) * ROUGH / COUNTRY_SPREAD * 0.5;
                let hold = held.iter().map(|h| h.weight(at)).fold(0.0, f32::max);
                let mound = hold * MOUND;
                let sunk = match params.sea_level {
                    Some(_) => sea::sunk(at),
                    None => 0.0,
                };
                let ground =
                    COUNTRY_FLOOR + COUNTRY_RISE * roll + tilt + rough + raise + mound - sunk;
                match params.sea_level {
                    Some(sea) if ports.iter().any(|port| sea::before_the_quay(port, at)) => {
                        basins[(y * side + x) as usize] = true;
                        holding.push(false);
                        elevation.push(ground.min(sea - sea::BERTH_DEEP));
                    }
                    Some(sea) => {
                        let down = ports
                            .iter()
                            .map(|port| sea::toward_the_basin(port, at))
                            .fold(0.0, f32::max);
                        holding.push(hold > 0.5);
                        elevation
                            .push(ground + (ground.min(sea - sea::BERTH_DEEP) - ground) * down);
                    }
                    None => {
                        holding.push(hold > 0.5);
                        elevation.push(ground);
                    }
                }
                relief.push(raise);
            }
        }
        let mut drainage = Drainage {
            params: *params,
            side,
            low,
            elevation,
            surface: Vec::new(),
            relief,
            down: Vec::new(),
            flow: Vec::new(),
            water: vec![Water::Land; cells],
            spines,
            pinned: Vec::new(),
            held: holding,
            channelled: vec![false; cells],
            ocean: Vec::new(),
            rise: Vec::new(),
            shore: Vec::new(),
            sea: Vec::new(),
            mouth: Vec::new(),
            harbours: Vec::new(),
            ports,
            mainland: Vec::new(),
            near: Vec::new(),
            pieces: Vec::new(),
            buckets: 0,
            filed_from: Vec::new(),
            filed: Vec::new(),
        };
        drainage.ocean = match params.sea_level {
            Some(sea) => drainage.ocean(sea, &basins),
            None => vec![false; cells],
        };
        if params.sea_level.is_some() {
            drainage.sink_slivers();
        }
        drainage.drain();
        // A channel is cut where the rivers already run, so it is drawn from
        // and given to a river rather than to wherever the ground first falls.
        let channels: Vec<Vec<Vec2>> = held
            .iter()
            .flat_map(|h| h.openings.iter().map(move |opening| (h, *opening)))
            .filter_map(|(h, opening)| drainage.channel(h, (opening.from, opening.to)))
            .collect();
        if !channels.is_empty() {
            for channel in &channels {
                drainage.carve(channel);
            }
            drainage.water = vec![Water::Land; cells];
            drainage.drain();
        }
        drainage.settle_in();
        drainage
    }

    /// The line a channel through `opening` runs: from the nearest river
    /// beyond the end at the footprint's edge, along the opening and straight
    /// on out of the footprint, to the nearest trunk lower down.
    fn channel(&self, held: &Held, (from, to): (Vec2, Vec2)) -> Option<Vec<Vec2>> {
        let way = (to - from).normalize_or_zero();
        let out_of = |at: Vec2, way: Vec2| {
            let mut at = at;
            while held.outside(at) <= HOLD + HOLD_BLEND {
                at += way * CELL as f32;
            }
            at
        };
        let (entry, exit) = (out_of(from, -way), out_of(to, way));
        let rivers = |near: Vec2| {
            (0..self.elevation.len())
                .map(|at| self.cell(at))
                .filter(|cell| self.is_river(*cell))
                .map(move |cell| (cell, self.middle(cell).distance(near)))
                .filter(|(_, far)| *far < CHANNEL_REACH)
        };
        let source = rivers(entry)
            .filter(|(cell, _)| (self.middle(*cell) - entry).dot(way) < 0.0)
            .min_by(|a, b| a.1.total_cmp(&b.1))?
            .0;
        let top = self.surface(source);
        let mouth = rivers(exit)
            .filter(|(cell, _)| {
                self.flow(*cell) >= TRUNK
                    && self.surface(*cell) < top - 0.2
                    && (self.middle(*cell) - exit).dot(way) > -(CELL as f32)
            })
            .min_by(|a, b| a.1.total_cmp(&b.1))?
            .0;
        Some(vec![
            self.middle(source),
            entry,
            from,
            to,
            exit,
            self.middle(mouth),
        ])
    }

    /// Cuts `line` into the ground falling evenly from its first cell to its
    /// last, walls it in, and holds the course points of its straight middle
    /// to the line, so the river lies along the settlement's own water.
    fn carve(&mut self, line: &[Vec2]) {
        let mut cells: Vec<(usize, f32, Option<Vec2>)> = Vec::new();
        let mut along = 0.0;
        for (k, pair) in line.windows(2).enumerate() {
            let (a, b) = (pair[0], pair[1]);
            let steps = (a.distance(b) / 2.0).ceil().max(1.0) as usize;
            for step in 0..steps {
                let at = a + (b - a) * (step as f32 / steps as f32);
                let Some(cell) = self.cell_at(at.floor().as_ivec2()) else {
                    continue;
                };
                let index = self.at(cell);
                let held_on = (1..=3).contains(&k).then_some(at);
                match cells.last_mut() {
                    Some(last) if last.0 == index => {
                        last.2 = last.2.or(held_on);
                    }
                    _ => cells.push((index, along + a.distance(at), held_on)),
                }
            }
            along += a.distance(b);
        }
        let (Some(first), Some(last)) = (cells.first(), cells.last()) else {
            return;
        };
        let (top, bottom) = (self.surface[first.0], self.surface[last.0] + 0.05);
        let fall = |s: f32| top + (bottom - top) * (s / along.max(1.0));
        let on: std::collections::HashSet<usize> = cells.iter().map(|c| c.0).collect();
        // The river it is drawn from is dammed below the channel's head, and
        // no other river is: one it crosses runs in, and the trunk it gives to
        // runs on.
        let dammed = self.down[first.0] as usize;
        for (index, s, _) in &cells {
            self.channelled[*index] = true;
            let z = fall(*s);
            self.elevation[*index] = self.elevation[*index].min(z);
            let cell = self.cell(*index);
            for step in AROUND {
                if let Some(next) = self.index(cell + step)
                    && !on.contains(&next)
                    && (next == dammed || !self.is_river(self.cell(next)))
                {
                    self.elevation[next] = self.elevation[next].max(z + LEVEE);
                }
            }
        }
        // The two ends are the rivers' own, and their cells are left to them.
        for (index, _, at) in &cells[1..cells.len() - 1] {
            if let Some(at) = at {
                self.pinned.push((*index as u32, *at));
            }
        }
        self.pinned.sort_by_key(|(index, _)| *index);
        self.pinned.dedup_by_key(|(index, _)| *index);
    }

    fn index(&self, cell: IVec2) -> Option<usize> {
        (cell.cmpge(IVec2::ZERO).all() && cell.cmplt(IVec2::splat(self.side)).all())
            .then(|| (cell.y * self.side + cell.x) as usize)
    }

    fn cell(&self, index: usize) -> IVec2 {
        IVec2::new(index as i32 % self.side, index as i32 / self.side)
    }

    fn on_edge(&self, cell: IVec2) -> bool {
        cell.x == 0 || cell.y == 0 || cell.x == self.side - 1 || cell.y == self.side - 1
    }

    /// Every cell filled from `outlets` up: what it spills at, and the order
    /// it was reached in, lowest first.
    fn flood(&self, outlets: &[(usize, f32)]) -> (Vec<f32>, Vec<u32>) {
        let cells = self.elevation.len();
        let mut surface = vec![f32::INFINITY; cells];
        let mut queue = BinaryHeap::new();
        for (at, level) in outlets {
            if *level < surface[*at] {
                surface[*at] = *level;
                queue.push(Lowest(*level, *at as u32));
            }
        }
        let mut order = Vec::with_capacity(cells);
        let mut done = vec![false; cells];
        while let Some(Lowest(level, at)) = queue.pop() {
            if done[at as usize] {
                continue;
            }
            done[at as usize] = true;
            order.push(at);
            let cell = self.cell(at as usize);
            for step in AROUND {
                let Some(next) = self.index(cell + step) else {
                    continue;
                };
                let rises = self.elevation[next].max(level + EPSILON);
                if !done[next] && rises < surface[next] {
                    surface[next] = rises;
                    queue.push(Lowest(rises, next as u32));
                }
            }
        }
        (surface, order)
    }

    fn drain(&mut self) {
        let mut outlets: Vec<(usize, f32)> = Vec::new();
        for at in 0..self.elevation.len() {
            let height = self.elevation[at];
            match self.params.sea_level {
                Some(sea) if self.ocean[at] => {
                    self.water[at] = Water::Sea;
                    outlets.push((at, sea));
                }
                _ if self.on_edge(self.cell(at)) => outlets.push((at, height)),
                _ => {}
            }
        }
        let (surface, _) = self.flood(&outlets);
        for hollow in self.hollows(&surface) {
            let (floor, deepest) = hollow
                .iter()
                .map(|at| (self.elevation[*at], *at))
                .fold((f32::INFINITY, 0), |a, b| if b.0 < a.0 { b } else { a });
            let spill = hollow.iter().map(|at| surface[*at]).fold(0.0, f32::max);
            if spill - floor < TERMINAL_DEPTH || self.on_a_crest(&hollow) {
                continue;
            }
            let mut level = floor + (spill - floor) * TERMINAL_SHARE;
            let mut reached = self.reach_below(deepest, level);
            if reached.len() > LAKE_MOST {
                let mut grounds: Vec<f32> = reached.iter().map(|at| self.elevation[*at]).collect();
                grounds.sort_by(f32::total_cmp);
                level = grounds[LAKE_MOST];
                reached = self.reach_below(deepest, level);
            }
            for at in reached {
                self.water[at] = Water::Terminal;
                outlets.push((at, level));
            }
        }
        let (surface, order) = self.flood(&outlets);
        self.surface = surface;
        for hollow in self.hollows(&self.surface) {
            let deep = hollow
                .iter()
                .map(|at| self.surface[*at] - self.elevation[*at])
                .fold(0.0, f32::max);
            if hollow.len() >= LAKE_CELLS && deep >= LAKE_DEEP && !self.on_a_crest(&hollow) {
                // A hollow too wide to fill stands its water in its deepest part, and the
                // rest is the flat its rivers run across to it and out.
                let mut depths: Vec<f32> = hollow
                    .iter()
                    .map(|at| self.surface[*at] - self.elevation[*at])
                    .collect();
                depths.sort_by(|a, b| b.total_cmp(a));
                let shallowest = depths.get(LAKE_MOST).copied().unwrap_or(f32::MIN);
                for at in hollow {
                    if self.surface[at] - self.elevation[at] > shallowest {
                        self.water[at] = Water::Lake;
                    }
                }
            }
        }
        self.down = (0..self.elevation.len())
            .map(|at| self.steepest(at))
            .collect();
        self.gather(&order);
        // Steepest descent runs two rivers down one valley side by side, a
        // cell apart, for a long way: they drew as one twice as wide. The
        // lesser runs into the greater beside it wherever that is lower.
        let joins: Vec<(usize, u32)> = (0..self.elevation.len())
            .filter(|at| self.is_river(self.cell(*at)))
            .filter_map(|at| {
                let cell = self.cell(at);
                AROUND
                    .into_iter()
                    .filter_map(|step| self.index(cell + step))
                    .filter(|next| {
                        *next as u32 != self.down[at]
                            && self.down[*next] != at as u32
                            && self.is_river(self.cell(*next))
                            && self.flow[*next] > self.flow[at]
                            && self.surface[*next] < self.surface[at]
                    })
                    .max_by(|a, b| self.flow[*a].total_cmp(&self.flow[*b]))
                    .map(|next| (at, next as u32))
            })
            .collect();
        for (at, to) in joins {
            self.down[at] = to;
        }
        self.gather(&order);
    }

    /// Cells draining through each, from the cells in the order the flood
    /// reached them, lowest first.
    fn gather(&mut self, order: &[u32]) {
        let mut flow = vec![1.0f32; self.elevation.len()];
        for at in order.iter().rev() {
            let to = self.down[*at as usize];
            if to != NONE {
                flow[to as usize] += flow[*at as usize];
            }
        }
        self.flow = flow;
    }

    /// The way down from a cell: the neighbour its surface falls to most
    /// steeply. Nowhere from an outlet, and only there.
    fn steepest(&self, at: usize) -> u32 {
        if matches!(self.water[at], Water::Sea | Water::Terminal) {
            return NONE;
        }
        let cell = self.cell(at);
        let mut best = (0.0, NONE);
        for step in AROUND {
            let Some(next) = self.index(cell + step) else {
                continue;
            };
            let run = if step.x != 0 && step.y != 0 {
                std::f32::consts::SQRT_2
            } else {
                1.0
            };
            let fall = (self.surface[at] - self.surface[next]) / run;
            if fall > best.0 {
                best = (fall, next as u32);
            }
        }
        best.1
    }

    /// Each set of touching cells whose surface stands over their ground: a
    /// filled hollow, in the order its lowest index is met.
    fn hollows(&self, surface: &[f32]) -> Vec<Vec<usize>> {
        let wet = |at: usize| {
            self.water[at] == Water::Land && surface[at] - self.elevation[at] > LAKE_DEPTH
        };
        let mut seen = vec![false; surface.len()];
        let mut out = Vec::new();
        for first in 0..surface.len() {
            if seen[first] || !wet(first) {
                continue;
            }
            seen[first] = true;
            let mut hollow = vec![first];
            let mut queue = VecDeque::from([first]);
            while let Some(at) = queue.pop_front() {
                let cell = self.cell(at);
                for step in AROUND {
                    if let Some(next) = self.index(cell + step)
                        && !seen[next]
                        && wet(next)
                    {
                        seen[next] = true;
                        hollow.push(next);
                        queue.push_back(next);
                    }
                }
            }
            out.push(hollow);
        }
        out
    }

    fn on_a_crest(&self, hollow: &[usize]) -> bool {
        let relief: f32 = hollow.iter().map(|at| self.relief[*at]).sum();
        relief / hollow.len().max(1) as f32 > CREST
    }

    /// What every read is made from, worked out once the water has run.
    fn settle_in(&mut self) {
        self.rise = self.rise_over_water();
        self.shore = self.signed(|at| self.water[at] != Water::Land, REACH + CELL as f32);
        self.sea = self.signed(|at| self.water[at] == Water::Sea, SEA_FAR);
        self.mouth = self.mouths();
        self.mainland = self.mainland();
        self.harbours = self.find_harbours();
        let near = self.signed(|at| self.is_river(self.cell(at)), FAR);
        self.near = near
            .iter()
            .map(|d| (CELL as f32 / 2.0 - d).max(0.0))
            .collect();
        self.lay_pieces();
    }

    /// How far a cell's ground stands over the water it drains to, blurred
    /// across divides: the levels are cut from this, and water is their floor
    /// wherever it lies, so a river high in the hills runs at the foot of its
    /// own valley rather than in a gorge cut down to the plain's.
    fn rise_over_water(&self) -> Vec<f32> {
        let cells = self.surface.len();
        let mut base = vec![0.0f32; cells];
        let mut order: Vec<usize> = (0..cells).collect();
        order.sort_by(|a, b| self.surface[*a].total_cmp(&self.surface[*b]));
        for at in order {
            let to = self.down[at];
            let water = self.water[at] != Water::Land || self.is_river(self.cell(at));
            base[at] = match water || to == NONE {
                true => self.surface[at],
                false => base[to as usize],
            };
        }
        for _ in 0..BASE_BLUR {
            base = (0..cells)
                .map(|at| {
                    let cell = self.cell(at);
                    let (sum, n) = AROUND
                        .into_iter()
                        .chain([IVec2::ZERO])
                        .filter_map(|step| self.index(cell + step))
                        .fold((0.0, 0.0), |(sum, n), next| (sum + base[next], n + 1.0));
                    sum / n
                })
                .collect();
        }
        (0..cells)
            .map(|at| match self.water[at] {
                Water::Land => (self.surface[at] - base[at]).max(0.0),
                _ => 0.0,
            })
            .collect()
    }

    /// Tiles from each cell's middle to the edge of the cells `inside` picks,
    /// as a cell between one of them and one not is halfway: positive inside,
    /// held within `reach` either way.
    fn signed(&self, inside: impl Fn(usize) -> bool, reach: f32) -> Vec<f32> {
        let cells = self.surface.len();
        let is: Vec<bool> = (0..cells).map(&inside).collect();
        let distance = |from: bool| {
            let mut d: Vec<f32> = is
                .iter()
                .map(|here| if *here == from { 0.0 } else { f32::INFINITY })
                .collect();
            let (straight, slant) = (CELL as f32, CELL as f32 * std::f32::consts::SQRT_2);
            let side = self.side;
            let pass =
                |d: &mut Vec<f32>, steps: &[(IVec2, f32)], ys: &mut dyn Iterator<Item = i32>| {
                    for y in ys {
                        let xs: Vec<i32> = match steps[0].0.x < 0 || steps[0].0.y < 0 {
                            true => (0..side).collect(),
                            false => (0..side).rev().collect(),
                        };
                        for x in xs {
                            let here = (y * side + x) as usize;
                            for (step, cost) in steps {
                                if let Some(next) = self.index(IVec2::new(x, y) + *step) {
                                    d[here] = d[here].min(d[next] + cost);
                                }
                            }
                        }
                    }
                };
            let back = [
                (IVec2::new(-1, 0), straight),
                (IVec2::new(-1, -1), slant),
                (IVec2::new(0, -1), straight),
                (IVec2::new(1, -1), slant),
            ];
            let ahead = [
                (IVec2::new(1, 0), straight),
                (IVec2::new(1, 1), slant),
                (IVec2::new(0, 1), straight),
                (IVec2::new(-1, 1), slant),
            ];
            pass(&mut d, &back, &mut (0..side));
            pass(&mut d, &ahead, &mut (0..side).rev());
            d
        };
        let (to_inside, to_outside) = (distance(true), distance(false));
        (0..cells)
            .map(|at| {
                let d = match is[at] {
                    true => to_outside[at] - CELL as f32 / 2.0,
                    false => CELL as f32 / 2.0 - to_inside[at],
                };
                d.clamp(-reach, reach)
            })
            .collect()
    }

    /// Lays every river's course as pieces bending through each cell's point,
    /// and files each piece in every bucket it could be measured from.
    fn lay_pieces(&mut self) {
        let wide = |cell: IVec2, or: f32| match self.is_river(cell) {
            true => self.half_width(cell),
            false => or,
        };
        let mut pieces = Vec::new();
        let mut bend = |p0: Vec2, p1: Vec2, p2: Vec2, w0: f32, w1: f32, w2: f32| {
            let point = |t: f32| {
                let s = 1.0 - t;
                (
                    p0 * s * s + p1 * 2.0 * s * t + p2 * t * t,
                    w0 * s * s + w1 * 2.0 * s * t + w2 * t * t,
                )
            };
            for k in 0..BEND_PIECES {
                let (a, wa) = point(k as f32 / BEND_PIECES as f32);
                let (b, wb) = point((k + 1) as f32 / BEND_PIECES as f32);
                pieces.push(Piece { a, b, wa, wb });
            }
        };
        let mut straight = Vec::new();
        for at in 0..self.surface.len() {
            let cell = self.cell(at);
            if !self.is_river(cell) {
                continue;
            }
            let here = self.course_point(cell);
            let w = self.half_width(cell);
            let feeders: Vec<IVec2> = AROUND
                .into_iter()
                .map(|step| cell + step)
                .filter(|from| {
                    self.index(*from).is_some()
                        && self.downstream(*from) == Some(cell)
                        && (self.is_river(*from) || self.water(*from) == Water::Lake)
                })
                .collect();
            let Some(to) = self.downstream(cell) else {
                for from in feeders {
                    let back = self.course_point(from);
                    let middle = (back + here) / 2.0;
                    straight.push(Piece {
                        a: middle,
                        b: here + (here - back) * 0.5,
                        wa: (wide(from, w) + w) / 2.0,
                        wb: w,
                    });
                }
                continue;
            };
            let next = self.course_point(to);
            let out = (here + next) / 2.0;
            let w_out = (w + wide(to, w)) / 2.0;
            if feeders.is_empty() {
                straight.push(Piece {
                    a: here,
                    b: out,
                    wa: w * SPRING,
                    wb: w_out,
                });
            }
            for from in feeders {
                let back = self.course_point(from);
                bend(
                    (back + here) / 2.0,
                    here,
                    out,
                    (wide(from, w) + w) / 2.0,
                    w,
                    w_out,
                );
            }
            if !self.is_river(to) {
                straight.push(Piece {
                    a: out,
                    b: next,
                    wa: w_out,
                    wb: w,
                });
            }
        }
        pieces.extend(straight);
        let buckets = (self.side * CELL + BUCKET - 1) / BUCKET;
        let reach_of = |piece: &Piece| REACH + piece.wa.max(piece.wb);
        let filing = |piece: &Piece, mut file: Box<dyn FnMut(usize) + '_>| {
            let reach = reach_of(piece);
            let low = ((piece.a.min(piece.b) - Vec2::splat(reach) - self.low.as_vec2())
                / BUCKET as f32)
                .floor()
                .as_ivec2()
                .max(IVec2::ZERO);
            let high = ((piece.a.max(piece.b) + Vec2::splat(reach) - self.low.as_vec2())
                / BUCKET as f32)
                .floor()
                .as_ivec2()
                .min(IVec2::splat(buckets - 1));
            let corner = BUCKET as f32 * std::f32::consts::FRAC_1_SQRT_2;
            for y in low.y..=high.y {
                for x in low.x..=high.x {
                    let middle = self.low.as_vec2()
                        + (IVec2::new(x, y).as_vec2() + Vec2::splat(0.5)) * BUCKET as f32;
                    let flat = Piece {
                        wa: 0.0,
                        wb: 0.0,
                        ..*piece
                    };
                    if -flat.edge(middle) <= reach + corner {
                        file((y * buckets + x) as usize);
                    }
                }
            }
        };
        let mut count = vec![0u32; (buckets * buckets) as usize + 1];
        for piece in &pieces {
            filing(piece, Box::new(|b| count[b + 1] += 1));
        }
        for k in 1..count.len() {
            count[k] += count[k - 1];
        }
        let mut filed = vec![0u32; *count.last().unwrap_or(&0) as usize];
        let mut next = count.clone();
        for (k, piece) in pieces.iter().enumerate() {
            filing(
                piece,
                Box::new(|b| {
                    filed[next[b] as usize] = k as u32;
                    next[b] += 1;
                }),
            );
        }
        self.pieces = pieces;
        self.buckets = buckets;
        self.filed_from = count;
        self.filed = filed;
    }

    fn reach_below(&self, from: usize, level: f32) -> Vec<usize> {
        let mut seen = vec![false; self.elevation.len()];
        seen[from] = true;
        let mut out = vec![from];
        let mut queue = VecDeque::from([from]);
        while let Some(at) = queue.pop_front() {
            let cell = self.cell(at);
            for step in AROUND {
                if let Some(next) = self.index(cell + step)
                    && !seen[next]
                    && self.elevation[next] < level
                {
                    seen[next] = true;
                    out.push(next);
                    queue.push_back(next);
                }
            }
        }
        out
    }

    /// What it was built from.
    pub fn params(&self) -> &Params {
        &self.params
    }

    /// The ranges' spines.
    pub fn spines(&self) -> &[Spine] {
        &self.spines
    }

    /// Cells along each side.
    pub fn side(&self) -> i32 {
        self.side
    }

    /// The cell a tile is in, if the grid reaches it.
    pub fn cell_at(&self, tile: IVec2) -> Option<IVec2> {
        let cell = (tile - self.low).div_euclid(IVec2::splat(CELL));
        self.index(cell).map(|_| cell)
    }

    /// The middle of a cell, in tiles.
    pub fn middle(&self, cell: IVec2) -> Vec2 {
        (self.low + cell * CELL).as_vec2() + Vec2::splat(CELL as f32 / 2.0)
    }

    /// Where a river's course passes through a cell, in tiles: off its middle
    /// by a hash, or every course runs on the grid.
    pub fn course_point(&self, cell: IVec2) -> Vec2 {
        let index = self.at(cell) as u32;
        if let Ok(k) = self.pinned.binary_search_by_key(&index, |(at, _)| *at) {
            return self.pinned[k].1;
        }
        let h = hash(cell + IVec2::new(self.params.seed as i32, 4111));
        let off = Vec2::new(unit(h), unit(h.rotate_left(16))) - Vec2::splat(0.5);
        self.middle(cell) + off * (2.0 * JITTER * CELL as f32)
    }

    fn at(&self, cell: IVec2) -> usize {
        (cell.y * self.side + cell.x) as usize
    }

    /// The ground's height in a cell, in levels.
    pub fn elevation(&self, cell: IVec2) -> f32 {
        self.elevation[self.at(cell)]
    }

    /// What a cell's water stands at, or its ground where it has none.
    pub fn surface(&self, cell: IVec2) -> f32 {
        self.surface[self.at(cell)]
    }

    /// Levels a range raises a cell by.
    pub fn relief(&self, cell: IVec2) -> f32 {
        self.relief[self.at(cell)]
    }

    /// What lies on a cell.
    pub fn water(&self, cell: IVec2) -> Water {
        self.water[self.at(cell)]
    }

    /// The cell a cell drains into; `None` at an outlet.
    pub fn downstream(&self, cell: IVec2) -> Option<IVec2> {
        let to = self.down[self.at(cell)];
        (to != NONE).then(|| self.cell(to as usize))
    }

    /// Cells draining through a cell, itself among them.
    pub fn flow(&self, cell: IVec2) -> f32 {
        self.flow[self.at(cell)]
    }

    /// Whether a river runs through a cell.
    pub fn is_river(&self, cell: IVec2) -> bool {
        let at = self.at(cell);
        self.water[at] == Water::Land
            && self.flow[at] >= RIVER_FROM
            && (!self.held[at] || self.channelled[at])
    }

    /// Half a river's width through a cell, in tiles; nought off one.
    pub fn half_width(&self, cell: IVec2) -> f32 {
        if !self.is_river(cell) {
            return 0.0;
        }
        let wide = (self.flow(cell) / RIVER_FROM).sqrt() - 1.0;
        let widest = (WIDEST_FROM / RIVER_FROM).sqrt() - 1.0;
        let mouth = self.mouth.get(self.at(cell)).copied().unwrap_or(1.0);
        (NARROW + (WIDE - NARROW) * (wide / widest).min(1.0)) * mouth
    }

    /// The rivers running into a cell.
    pub fn upstream(&self, cell: IVec2) -> impl Iterator<Item = IVec2> + '_ {
        AROUND.into_iter().filter_map(move |step| {
            let from = cell + step;
            self.index(from)?;
            (self.is_river(from) && self.downstream(from) == Some(cell)).then_some(from)
        })
    }

    /// Where two rivers or more meet: the cell they run on in as one.
    pub fn confluences(&self) -> impl Iterator<Item = IVec2> + '_ {
        (0..self.elevation.len())
            .map(|at| self.cell(at))
            .filter(|cell| self.upstream(*cell).count() >= 2)
    }

    /// The ground's height at a point, in levels, read between cell middles.
    pub fn elevation_at(&self, at: Vec2) -> f32 {
        self.between(&self.elevation, at)
    }

    fn between(&self, values: &[f32], at: Vec2) -> f32 {
        let q = (at - self.low.as_vec2()) / CELL as f32 - Vec2::splat(0.5);
        let base = q.floor();
        let f = q - base;
        let base = base.as_ivec2();
        let get = |dx: i32, dy: i32| {
            let cell = (base + IVec2::new(dx, dy)).clamp(IVec2::ZERO, IVec2::splat(self.side - 1));
            values[self.at(cell)]
        };
        let south = get(0, 0) + (get(1, 0) - get(0, 0)) * f.x;
        let north = get(0, 1) + (get(1, 1) - get(0, 1)) * f.x;
        south + (north - south) * f.y
    }

    /// Signed tiles from the shore of the still water nearest a point: a
    /// lake's, a dry basin's or the sea's, positive on the water, held within
    /// `-REACH` and a cell past it. Read between cells and wandered a little
    /// off that line, so a shore is drawn neither in squares nor ruled.
    pub fn shore_at(&self, at: Vec2) -> f32 {
        let between = self.between(&self.shore, at);
        if between < -REACH {
            return between;
        }
        let wander = field(at / SHORE_SCALE + offset(self.params.seed, 0x51)) - 0.5;
        between + wander * 2.0 * SHORE_WANDER
    }

    /// Signed tiles from the sea's shore, as [`Self::shore_at`] measures any
    /// still water's, out to [`SEA_FAR`] either way.
    pub fn sea_at(&self, at: Vec2) -> f32 {
        let between = self.between(&self.sea, at);
        if between.abs() > REACH {
            return between;
        }
        let wander = field(at / SHORE_SCALE + offset(self.params.seed, 0x51)) - 0.5;
        between + wander * 2.0 * SHORE_WANDER
    }

    /// Whether the cell `at` is in is land reached from the realm's edge
    /// without crossing the sea.
    pub fn on_mainland(&self, at: Vec2) -> bool {
        self.cell_at(at.floor().as_ivec2())
            .is_none_or(|cell| self.mainland[self.at(cell)])
    }

    /// The realm's harbour sites, best first: see [`Harbour`].
    pub fn harbours(&self) -> &[Harbour] {
        &self.harbours
    }

    /// The still water at a point, if any: see [`Self::shore_at`].
    pub fn water_at(&self, at: Vec2) -> Water {
        if self.shore_at(at) <= 0.0 {
            return Water::Land;
        }
        let Some(cell) = self.cell_at(at.floor().as_ivec2()) else {
            return Water::Land;
        };
        [IVec2::ZERO]
            .into_iter()
            .chain(AROUND)
            .filter_map(|step| self.index(cell + step))
            .map(|at| self.water[at])
            .find(|water| *water != Water::Land)
            .unwrap_or(Water::Land)
    }

    /// How far a point's ground stands over the water it drains to, in the
    /// model's levels: nought on the water, and most on a range's crests.
    pub fn rise_at(&self, at: Vec2) -> f32 {
        self.between(&self.rise, at)
    }

    /// How far a range raises a point, in the model's levels.
    pub fn relief_at(&self, at: Vec2) -> f32 {
        self.between(&self.relief, at)
    }

    /// Roughly how many tiles a point is from a river, cell to cell, counted
    /// out to a little over a hundred: for choosing where to build, not for
    /// drawing the bank.
    pub fn river_distance(&self, at: Vec2) -> f32 {
        self.between(&self.near, at)
    }

    /// Whether a river cell is one a town is built beside, and why.
    pub fn crossing(&self, cell: IVec2) -> Option<Crossing> {
        if self.index(cell).is_none() || !self.is_river(cell) {
            return None;
        }
        if self.upstream(cell).count() >= 2 {
            return Some(Crossing::Confluence);
        }
        let level = (-2..=2)
            .flat_map(|y| (-2..=2).map(move |x| cell + IVec2::new(x, y)))
            .filter_map(|near| self.index(near))
            .all(|near| self.rise[near] <= FORD_BANKS);
        (self.flow(cell) <= FORD_FLOW && level).then_some(Crossing::Ford)
    }

    fn pieces_near(&self, at: Vec2) -> &[u32] {
        let bucket = ((at - self.low.as_vec2()) / BUCKET as f32)
            .floor()
            .as_ivec2();
        if bucket.cmplt(IVec2::ZERO).any() || bucket.cmpge(IVec2::splat(self.buckets)).any() {
            return &[];
        }
        let k = (bucket.y * self.buckets + bucket.x) as usize;
        &self.filed[self.filed_from[k] as usize..self.filed_from[k + 1] as usize]
    }

    /// Signed tiles from the nearest river's edge, as [`crate::river::edge`]
    /// measures it: positive in the water, `-REACH` everywhere further out.
    pub fn edge(&self, at: Vec2) -> f32 {
        self.pieces_near(at)
            .iter()
            .map(|k| self.pieces[*k as usize].edge(at))
            .fold(-REACH, f32::max)
    }

    /// Which way the river at a point runs, a unit downstream; `None` off
    /// every river.
    pub fn flow_at(&self, at: Vec2) -> Option<Vec2> {
        let (edge, piece) = self
            .pieces_near(at)
            .iter()
            .map(|k| &self.pieces[*k as usize])
            .map(|piece| (piece.edge(at), piece))
            .max_by(|a, b| a.0.total_cmp(&b.0))?;
        (edge > 0.0)
            .then(|| (piece.b - piece.a).try_normalize())
            .flatten()
    }
}

/// Tiles inside the realm's edge over which the ground comes back from the
/// drainage's to the country's laid past it.
const REALM_BLEND: f32 = 64.0;

/// How far `at` is the drainage's to lay: one inside the realm, nought past
/// its edge, and between across the last [`REALM_BLEND`] tiles before it,
/// short of the outlets on its very edge.
pub fn inside(at: Vec2) -> f32 {
    let edge = Params::realm().half as f32 - 2.0 * CELL as f32;
    1.0 - smoothstep(edge - REALM_BLEND, edge, at.abs().max_element())
}

/// How far `at` is held to a hand-placed settlement's ground: one on and round
/// its footprint, falling to nought a little way out. See [`HOLD`].
pub fn held(at: Vec2) -> f32 {
    held_rows().iter().map(|h| h.weight(at)).fold(0.0, f32::max)
}

/// The level the settlement holding `at` holds its ground at, if a terrace
/// of its row is there: the most held of them, where two holds meet. Past
/// the footprint, the terrace at the nearest point of its edge: a terrace
/// reaching the edge holds the ground beyond it as the row's [`HOLD`] does.
/// A terrace written later stands on those before it.
pub fn held_level(at: Vec2) -> Option<f32> {
    let (_, h) = held_rows()
        .iter()
        .map(|h| (h.weight(at), h))
        .filter(|(weight, _)| *weight > 0.0)
        .max_by(|a, b| a.0.total_cmp(&b.0))?;
    let edge = at.clamp(h.low, h.high);
    h.terraces
        .iter()
        .rev()
        .find(|(low, high, _)| edge.cmpge(*low).all() && edge.cmple(*high).all())
        .map(|(_, _, level)| *level)
}

/// Whether the country's river gives way at `at` to a hand-placed
/// settlement, which draws its own water: on its footprint and within
/// [`HOLD`] of it. The town stands on its ground as it was, levels over the
/// river's floor, and a river drawn up to its edge cut its valley into the
/// lots along it. Its channel is drawn again past the hold.
pub fn kept_dry(at: Vec2) -> bool {
    held_rows().iter().any(|h| h.outside(at) <= HOLD)
}

/// Tiles past [`HOLD`] over which a river running at a settlement narrows
/// away to nothing, rather than ending on the hold's straight edge.
pub const TAPER: f32 = 24.0;

/// [`Drainage::edge`] of the realm's rivers as the hand-placed settlements
/// leave them: none on a footprint or within [`HOLD`] of it, narrowing away
/// over [`TAPER`] before that, but where a settlement's own water reaches its
/// edge. There the channel runs on through the hold, widening to that water,
/// and is the river the town's water is fed by.
pub fn river_edge(at: Vec2) -> f32 {
    let mut edge = None;
    let mut narrowed = 0.0f32;
    for held in held_rows() {
        let outside = held.outside(at);
        if outside > HOLD + TAPER {
            continue;
        }
        let opening = held.openings.iter().find_map(|opening| {
            let (out, across) = opening.out_and_across(at);
            (out > 0.0 && out <= HOLD + TAPER && across <= opening.half + REACH)
                .then_some((opening, out, across))
        });
        match opening {
            Some((opening, out, across)) => {
                let wide = opening.half * (1.0 - smoothstep(0.0, HOLD, out));
                let river = *edge.get_or_insert_with(|| realm().edge(at));
                edge = Some(river.max(wide - across));
            }
            None if outside <= HOLD => return -REACH,
            None => narrowed = narrowed.max(1.0 - smoothstep(HOLD, HOLD + TAPER, outside)),
        }
    }
    let edge = edge.unwrap_or_else(|| realm().edge(at));
    (edge - narrowed * (WIDE + REACH / 2.0)).max(-REACH)
}

/// [`river_edge`] as the levels round the hand-placed settlements were laid
/// out by: every river cut off square at the hold. A settlement's streets
/// were set on those levels, which reach in past its edge.
pub(crate) fn river_edge_as_laid(at: Vec2) -> f32 {
    match kept_dry(at) {
        true => -REACH,
        false => realm().edge(at),
    }
}

/// Whether `at` is near enough a hand-placed settlement that [`river_edge`]
/// and [`river_edge_as_laid`] may differ.
pub(crate) fn beside_a_row(at: Vec2) -> bool {
    held_rows()
        .iter()
        .any(|held| held.outside(at) <= HOLD + TAPER)
}

fn held_rows() -> &'static [Held] {
    static HELD: PerRealm<Vec<Held>> = PerRealm::new();
    HELD.get_or_init(crate::realm::current(), Held::rows)
}

static BUILT: PerRealm<Drainage> = PerRealm::new();
static BUILDING: [AtomicBool; crate::realm::SLOTS] =
    [const { AtomicBool::new(false) }; crate::realm::SLOTS];
static BUILDS: AtomicUsize = AtomicUsize::new(0);
static ON_A_FRAME: AtomicBool = AtomicBool::new(false);

/// The realm's drainage if it has been built, without building it: what a
/// loading screen asks before it lets the ground be streamed.
pub fn built() -> Option<&'static Drainage> {
    BUILT.get(crate::realm::current())
}

/// The realm's drainage, built on the first ask. Each end asks first from a
/// worker or its own thread, and lays no ground before it is [`built`];
/// anything that asks sooner waits for that, or in a browser, whose page
/// cannot wait, builds it too -- a fifth of a second, raced -- rather than
/// answer for a world the rest will not stand on. A frame never asks before:
/// what it runs that stands on the ground waits on [`built`] instead, and
/// one that waits here anyway is told of by [`builds`].
pub fn realm() -> &'static Drainage {
    let realm = crate::realm::current();
    if let Some(done) = BUILT.get(realm) {
        return done;
    }
    if cfg!(not(target_arch = "wasm32")) {
        if on_a_frame() {
            ON_A_FRAME.store(true, Atomic::Relaxed);
        }
        return realm_waiting();
    }
    BUILDING[realm.slot()].store(true, Atomic::Release);
    build_now(realm, true)
}

/// [`realm`], waiting on another thread already building it rather than
/// building it again: for a worker's or a server's thread, never a browser
/// page's.
pub fn realm_waiting() -> &'static Drainage {
    let realm = crate::realm::current();
    loop {
        if let Some(done) = BUILT.get(realm) {
            return done;
        }
        if !BUILDING[realm.slot()].swap(true, Atomic::AcqRel) {
            return build_now(realm, false);
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
}

fn build_now(realm: crate::realm::Realm, on_a_frame: bool) -> &'static Drainage {
    BUILT.get_or_init(realm, || {
        BUILDS.fetch_add(1, Atomic::Relaxed);
        if on_a_frame {
            ON_A_FRAME.store(true, Atomic::Relaxed);
        }
        Drainage::new(&Params::realm())
    })
}

/// Bevy's own threads, which its schedules run on; a worker or a server's
/// thread is named otherwise.
fn on_a_frame() -> bool {
    std::thread::current()
        .name()
        .is_none_or(|name| name == "main" || name.starts_with("Compute Task Pool"))
}

/// How many times this process has built the realm's drainage, and whether a
/// thread that may not wait -- a frame -- built it or waited on it: once and
/// no, unless something asked about the ground before its builder was done.
pub fn builds() -> (usize, bool) {
    (
        BUILDS.load(Atomic::Relaxed),
        ON_A_FRAME.load(Atomic::Relaxed),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_a_frame_asks_does_not_wait_on_the_build() {
        let builder = std::thread::spawn(realm_waiting);
        while !BUILDING[crate::realm::Realm::DEFAULT.slot()].load(Atomic::Acquire) {
            std::thread::yield_now();
        }
        let asked = std::time::Instant::now();
        let _ = built();
        assert!(asked.elapsed() < std::time::Duration::from_millis(200));
        builder.join().expect("the build finishes");
        assert!(built().is_some());
    }

    fn small() -> Drainage {
        Drainage::new(&Params {
            half: 720,
            ..Params::realm()
        })
    }

    #[test]
    fn every_cell_runs_down_to_an_outlet() {
        let drainage = small();
        let cells = (drainage.side * drainage.side) as usize;
        for at in 0..cells {
            let mut cell = drainage.cell(at);
            let mut steps = 0;
            while let Some(next) = drainage.downstream(cell) {
                assert!(
                    drainage.surface(next) < drainage.surface(cell),
                    "{cell} runs uphill to {next}"
                );
                cell = next;
                steps += 1;
                assert!(steps <= cells, "{} goes round", drainage.cell(at));
            }
            assert!(
                drainage.on_edge(cell)
                    || matches!(drainage.water(cell), Water::Sea | Water::Terminal),
                "{} ends at {cell}, which is no outlet",
                drainage.cell(at)
            );
        }
    }

    #[test]
    fn what_drains_through_an_outlet_is_every_cell() {
        let drainage = small();
        let out: f32 = (0..drainage.flow.len())
            .filter(|at| drainage.down[*at] == NONE)
            .map(|at| drainage.flow[at])
            .sum();
        assert_eq!(out as usize, drainage.flow.len());
    }

    #[test]
    fn rivers_join_and_widen_downstream() {
        let drainage = small();
        let rivers = (0..drainage.flow.len())
            .filter(|at| drainage.is_river(drainage.cell(*at)))
            .count();
        let share = rivers as f32 / drainage.flow.len() as f32;
        assert!(
            (0.004..0.12).contains(&share),
            "rivers are {share:.3} of the cells"
        );
        let meet = drainage.confluences().count();
        assert!(meet >= 3, "rivers meet only {meet} times");
        for at in 0..drainage.flow.len() {
            let cell = drainage.cell(at);
            if let Some(to) = drainage.downstream(cell)
                && drainage.is_river(cell)
                && drainage.is_river(to)
            {
                assert!(drainage.half_width(to) >= drainage.half_width(cell));
            }
        }
    }

    #[test]
    fn the_same_seed_drains_alike_on_every_thread() {
        let params = Params {
            half: 240,
            ..Params::realm()
        };
        let there = std::thread::spawn(move || Drainage::new(&params))
            .join()
            .unwrap();
        assert_eq!(Drainage::new(&params), there);
        let other = Drainage::new(&Params {
            seed: SEED + 1,
            ..params
        });
        assert_ne!(other.elevation, there.elevation);
    }

    #[test]
    fn a_sea_takes_the_rivers_in() {
        let drainage = Drainage::new(&Params {
            half: 240,
            sea_level: Some(1.6),
            ..Params::realm()
        });
        let sea = drainage.water.iter().filter(|w| **w == Water::Sea).count();
        assert!(sea > 0, "no sea below 1.6");
        assert!(
            drainage
                .down
                .iter()
                .zip(&drainage.water)
                .all(|(down, water)| { *water != Water::Sea || *down == NONE })
        );
    }

    /// The realm's rivers run down to its sea and open out where they meet it.
    #[test]
    fn rivers_run_out_into_the_sea() {
        let drainage = realm();
        let mouths: Vec<IVec2> = (0..drainage.flow.len())
            .map(|at| drainage.cell(at))
            .filter(|cell| {
                drainage.is_river(*cell)
                    && drainage
                        .downstream(*cell)
                        .is_some_and(|to| drainage.water(to) == Water::Sea)
            })
            .collect();
        assert!(
            mouths.len() >= 3,
            "only {} rivers reach the sea",
            mouths.len()
        );
        let to_sea: f32 = mouths.iter().map(|cell| drainage.flow(*cell)).sum();
        let at_edge: f32 = (0..drainage.flow.len())
            .filter(|at| drainage.down[*at] == NONE && drainage.water[*at] == Water::Land)
            .map(|at| drainage.flow[at])
            .sum();
        assert!(
            to_sea > at_edge,
            "{to_sea} cells drain to the sea and {at_edge} off the realm's edge"
        );
        for cell in mouths {
            assert!(
                drainage.half_width(cell) > WIDE,
                "the mouth at {cell} no wider than a river"
            );
        }
    }

    #[test]
    fn two_seeds_drain_apart() {
        // The coast is one realm's still: shaped under the default before
        // another seed can reach it.
        crate::coast::ports();
        let mouths = |drainage: &Drainage| -> Vec<IVec2> {
            (0..drainage.flow.len())
                .map(|at| drainage.cell(at))
                .filter(|cell| {
                    drainage.is_river(*cell)
                        && drainage
                            .downstream(*cell)
                            .is_some_and(|to| drainage.water(to) == Water::Sea)
                })
                .collect()
        };
        let default = realm();
        let other = crate::realm::Realm::of(SEED + 1);
        let theirs = crate::realm::scoped(other, || {
            assert_eq!(Params::realm().seed, SEED + 1);
            realm()
        });
        assert!(crate::realm::built(other));
        assert!(std::ptr::eq(realm(), default));
        assert_ne!(mouths(theirs), mouths(default));
        assert_eq!(*default, Drainage::new(&Params::realm()));
    }

    /// A range is a range, long and narrow, not a round massif.
    #[test]
    fn mountains_run_in_ranges() {
        let drainage = Drainage::new(&Params::realm());
        let high = |at: usize| drainage.relief[at] > 1.5;
        let mut seen = vec![false; drainage.relief.len()];
        let mut ranges = 0;
        for first in 0..seen.len() {
            if seen[first] || !high(first) {
                continue;
            }
            seen[first] = true;
            let mut cells = vec![drainage.cell(first).as_vec2()];
            let mut queue = VecDeque::from([first]);
            while let Some(at) = queue.pop_front() {
                for step in AROUND {
                    if let Some(next) = drainage.index(drainage.cell(at) + step)
                        && !seen[next]
                        && high(next)
                    {
                        seen[next] = true;
                        cells.push(drainage.cell(next).as_vec2());
                        queue.push_back(next);
                    }
                }
            }
            if cells.len() < 200 {
                continue;
            }
            let n = cells.len() as f32;
            let mean = cells.iter().copied().sum::<Vec2>() / n;
            let (mut xx, mut yy, mut xy) = (0.0, 0.0, 0.0);
            for c in &cells {
                let d = *c - mean;
                xx += d.x * d.x / n;
                yy += d.y * d.y / n;
                xy += d.x * d.y / n;
            }
            let mid = (xx + yy) / 2.0;
            let spread = ((xx - yy) * (xx - yy) / 4.0 + xy * xy).sqrt();
            let ratio = (mid + spread) / (mid - spread).max(1e-3);
            assert!(
                ratio > 4.0,
                "a range of {n} cells only {ratio:.1} times as long as wide"
            );
            ranges += 1;
        }
        assert!(ranges >= 1, "no range in the middle of the realm");
    }

    /// Nothing stands alone in the sea that is not an isle: three cells
    /// across somewhere, or a small round rock, never a speck or a bar.
    #[test]
    fn no_sliver_of_land_stands_in_the_sea() {
        let drainage = realm();
        let sea: Vec<bool> = drainage.water.iter().map(|w| *w == Water::Sea).collect();
        let isles = drainage.isles(&sea);
        assert!(isles.len() >= 5, "only {} isles", isles.len());
        for body in &isles {
            assert!(
                !drainage.sliver(body, &sea),
                "a sliver of {} cells stands in the sea at {}",
                body.len(),
                drainage.middle(drainage.cell(body[0]))
            );
        }
        for x in (279..=303).step_by(CELL as usize) {
            let cell = drainage.cell_at(IVec2::new(x, 897)).unwrap();
            assert_eq!(
                drainage.water(cell),
                Water::Sea,
                "the crest west of Rare Port at {cell}"
            );
        }
    }

    /// The realm's, timed: `cargo test --release -p rareicon_world --lib --
    /// --ignored drainage_is_built_in`.
    #[test]
    #[ignore]
    fn drainage_is_built_in() {
        let started = std::time::Instant::now();
        let drainage = Drainage::new(&Params::realm());
        let took = started.elapsed();
        let cells = drainage.elevation.len();
        let bytes = cells * (8 * size_of::<f32>() + size_of::<Water>() + 2 * size_of::<bool>())
            + drainage.pieces.len() * size_of::<Piece>()
            + (drainage.filed.len() + drainage.filed_from.len()) * size_of::<u32>();
        println!(
            "{} cells ({}x{}) in {took:?}, {:.1} MB held",
            cells,
            drainage.side,
            drainage.side,
            bytes as f32 / 1.0e6
        );
        let share = |of: &dyn Fn(usize) -> bool| {
            (0..cells).filter(|at| of(*at)).count() as f32 / cells as f32 * 100.0
        };
        println!(
            "{} ranges; rivers {:.1}%, lakes {:.1}%, terminal {:.1}% of cells; {} confluences",
            drainage.spines.len(),
            share(&|at| drainage.is_river(drainage.cell(at))),
            share(&|at| drainage.water[at] == Water::Lake),
            share(&|at| drainage.water[at] == Water::Terminal),
            drainage.confluences().count(),
        );
    }
}
