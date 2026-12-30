//! A settlement's ways as its own: its streets, lanes, alleys, squares and
//! bridges, the graph they make, and the walk along it. See `estate`'s
//! `# Streets` for the design.

use std::borrow::Cow;
use std::cell::RefCell;
use std::cmp::Reverse;
use std::collections::{BinaryHeap, HashMap, VecDeque};
use std::sync::Arc;

use bevy_math::{IVec2, Vec2};

use crate::chunk::{TILE_SIZE, world_to_tile};
use crate::estate::{Estate, Stamp, Town};
use crate::settlement::{Ground, Lay, SettlementRow};
use crate::structures::{Plan, Side};

/// Points a way's line may have.
pub const MOST_POINTS: usize = 8;

/// Bytes of a way's name.
pub const NAME_BYTES: usize = 32;

/// Tiles across a way may be at most: a through road with two wagons
/// passing, and its verges, and some.
pub const MOST_WIDE: u8 = 24;

/// How many ways past its row's own a town may be given.
pub const MOST_ADDED: u16 = 16;

/// Tiles a door or a settlement door off the ways looks across open ground
/// for one.
const SPUR: u32 = 24;

/// Tiles a settlement door may stand off its ways: the highway ends where
/// a street begins, not across a field from it.
const GATE_SPUR: u32 = 3;

/// Tiles a walker may stand off a way and still be on it, for the walk.
const ON_WAY: i32 = 4;

/// Tiles short of which a walk is left to the tile router: a step across a
/// street is no errand.
const ERRAND: f32 = 12.0;

/// Tiles of its site round a settlement a walker is still in it.
const ABOUT: i32 = 4;

/// What a way is to the place it is in.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum WayKind {
    /// A way buildings front, wide enough for carts.
    Street,
    /// A narrower way buildings front.
    Lane,
    /// A back way between or behind buildings.
    Alley,
    /// Open paved ground ways meet at.
    Square,
    /// A deck over water.
    Bridge,
}

/// What a way is laid with.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Paving {
    /// Setts with a gutter down the middle.
    Setts,
    /// Cobbles.
    Cobble,
    /// Trodden earth.
    Earth,
    /// A bridge's planks.
    Deck,
    /// A drawbridge's leaf, hinged at one end and drawn up by night.
    Drawn,
}

/// A way's name, held inline so a way is a few bytes to send.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct Name {
    len: u8,
    bytes: [u8; NAME_BYTES],
}

impl Name {
    /// `text`, cut at a character to fit.
    pub fn new(text: &str) -> Name {
        let mut len = text.len().min(NAME_BYTES);
        while !text.is_char_boundary(len) {
            len -= 1;
        }
        let mut bytes = [0; NAME_BYTES];
        bytes[..len].copy_from_slice(&text.as_bytes()[..len]);
        Name {
            len: len as u8,
            bytes,
        }
    }

    /// It as text.
    pub fn as_str(&self) -> &str {
        std::str::from_utf8(&self.bytes[..usize::from(self.len).min(NAME_BYTES)]).unwrap_or("")
    }
}

impl std::fmt::Debug for Name {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{:?}", self.as_str())
    }
}

/// A way's middle line, or a square's outline, in half tiles: a point is on
/// a tile's edge or its middle.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct Line {
    len: u8,
    points: [IVec2; MOST_POINTS],
}

impl Line {
    /// `points`, if there are no more than [`MOST_POINTS`].
    pub fn new(points: &[IVec2]) -> Option<Line> {
        if points.len() > MOST_POINTS {
            return None;
        }
        let mut held = [IVec2::ZERO; MOST_POINTS];
        held[..points.len()].copy_from_slice(points);
        Some(Line {
            len: points.len() as u8,
            points: held,
        })
    }

    /// Its points.
    pub fn points(&self) -> &[IVec2] {
        &self.points[..usize::from(self.len).min(MOST_POINTS)]
    }
}

impl std::fmt::Debug for Line {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_list().entries(self.points()).finish()
    }
}

/// A street, lane, alley, square or bridge: what it is, what it is laid
/// with, how many tiles across, where its middle runs (a square's outline),
/// and what it is called. Ids and a few points: every tile of it is worked
/// out from these by the rules here.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Way {
    /// What it is.
    pub kind: WayKind,
    /// What it is laid with.
    pub paving: Paving,
    /// Tiles across; nought for a square.
    pub wide: u8,
    /// Its middle line, or a square's outline.
    pub line: Line,
    /// What it is called.
    pub name: Option<Name>,
}

/// A way of a town, by its index among the ways of the town's row: past them
/// for one a swap added.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct WayRef {
    /// Its town.
    pub town: Town,
    /// Its index.
    pub way: u16,
}

/// A change asked of a town's ways, and what is sent of one: a way laid as
/// `to`, or taken up.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct WaySwap {
    /// The way.
    pub way: WayRef,
    /// What it is laid as, or nothing.
    pub to: Option<Way>,
}

impl WaySwap {
    /// The swap that puts `way` back as its row has it.
    pub fn undoing(way: WayRef) -> WaySwap {
        WaySwap {
            way,
            to: seeded(way),
        }
    }

    /// Whether it is what the row already says.
    pub fn is_rows(self) -> bool {
        self.to == seeded(self.way)
    }
}

/// Why a way is refused.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WayRefused {
    /// No town of the estate's is the one named.
    NoTown(Town),
    /// The town has no such way to take up, or none so far past its own.
    NoWay(WayRef),
    /// It is no shape a way can be.
    Shape(&'static str),
    /// It runs off its settlement's site at this tile.
    OffSite(IVec2),
    /// It runs on a highway at this tile, away from the settlement's doors.
    Highway(IVec2),
    /// It cuts through what is built here: a building, a wall, a garden.
    Cuts(IVec2, Cut),
    /// It lays a way on water, or a bridge off it, here.
    Water(IVec2),
    /// It is a bridge this many tiles long, past what its kind is built to.
    Span(u16),
    /// A building's door it reached is left with no way to a settlement door.
    Stranded(u16),
    /// A settlement door the highway ends at, by its index, is left off the
    /// ways.
    Gate(u8),
    /// The town's ways, joined before, would be in two.
    Splits,
    /// It lays, moves or takes up a bridge, which is a bridge's swap to
    /// make: see [`crate::bridge::BridgeSwap`].
    Bridge,
}

/// What a way would cut through.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cut {
    /// A building's footprint.
    Building,
    /// A run of curtain wall.
    Wall,
    /// A garden.
    Garden,
}

impl Way {
    /// The way a row's ground is, if it is one: a street of setts, a lane or
    /// an alley of earth, a square of cobbles, a bridge's deck. A rectangle
    /// becomes a line down its long middle -- a bridge's, along its span --
    /// as wide as it is across, which lays every tile it did.
    pub fn of_ground(ground: &Ground) -> Option<Way> {
        let (kind, paving) = match ground.kind {
            // A street along the water: laid again, it is one.
            Lay::Street | Lay::Quay => (WayKind::Street, Paving::Setts),
            Lay::Lane => (WayKind::Lane, Paving::Earth),
            Lay::Alley => (WayKind::Alley, Paving::Earth),
            Lay::Paving => (WayKind::Square, Paving::Cobble),
            Lay::Bridge(_) => (WayKind::Bridge, Paving::Deck),
            Lay::Garden | Lay::Grass | Lay::Water | Lay::Pit(_) | Lay::Ramp(..) | Lay::Pier(_) => {
                return None;
            }
        };
        let (low, size) = (ground.low * 2, ground.size * 2);
        let name = ground.name.as_deref().map(Name::new);
        if kind == WayKind::Square {
            let line = Line::new(&[
                low,
                low + IVec2::new(size.x, 0),
                low + size,
                low + IVec2::new(0, size.y),
            ])?;
            return Some(Way {
                kind,
                paving,
                wide: 0,
                line,
                name,
            });
        }
        let along_x = match ground.kind {
            Lay::Bridge(span) => matches!(span, Side::East | Side::West),
            _ => ground.size.x >= ground.size.y,
        };
        let (points, wide) = match along_x {
            true => {
                let y = low.y + ground.size.y;
                (
                    [IVec2::new(low.x, y), IVec2::new(low.x + size.x, y)],
                    ground.size.y,
                )
            }
            false => {
                let x = low.x + ground.size.x;
                (
                    [IVec2::new(x, low.y), IVec2::new(x, low.y + size.y)],
                    ground.size.x,
                )
            }
        };
        Some(Way {
            kind,
            paving,
            wide: u8::try_from(wide).ok()?,
            line: Line::new(&points)?,
            name,
        })
    }

    /// What it is laid as, as open ground is.
    pub fn lay(&self) -> Lay {
        match self.paving {
            Paving::Deck | Paving::Drawn => {
                let points = self.line.points();
                let along_x = points.len() >= 2 && points[0].y == points[1].y;
                Lay::Bridge(if along_x { Side::East } else { Side::North })
            }
            Paving::Setts => Lay::Street,
            Paving::Cobble => Lay::Paving,
            Paving::Earth if self.kind == WayKind::Alley => Lay::Alley,
            Paving::Earth => Lay::Lane,
        }
    }

    /// It as open ground: its bounds, and itself for what it holds.
    pub fn ground(&self) -> Ground {
        let (low, high) = self.bounds();
        Ground {
            kind: self.lay(),
            low,
            size: high - low,
            name: self.name.map(|name| name.as_str().to_string()),
            fence: None,
            way: Some(*self),
            farm: None,
        }
    }

    /// Its south-west tile and the one past its north-east.
    pub fn bounds(&self) -> (IVec2, IVec2) {
        let tiles = self.tiles();
        let first = tiles.first().copied().unwrap_or_default();
        let (low, high) = tiles.iter().fold((first, first), |(low, high), tile| {
            (low.min(*tile), high.max(*tile))
        });
        (low, high + IVec2::ONE)
    }

    /// A rectangle every tile it takes is inside.
    fn reach(&self) -> (IVec2, IVec2) {
        let points = self.line.points();
        let reach = IVec2::splat(i32::from(self.wide));
        let first = points.first().copied().unwrap_or_default();
        let low = points.iter().copied().fold(first, IVec2::min) - reach;
        let high = points.iter().copied().fold(first, IVec2::max) + reach;
        (
            low.div_euclid(IVec2::splat(2)),
            (high + IVec2::ONE).div_euclid(IVec2::splat(2)),
        )
    }

    /// Whether it takes `tile`.
    pub fn holds(&self, tile: IVec2) -> bool {
        match self.kind {
            WayKind::Square => inside(self.line.points(), tile * 2 + IVec2::ONE),
            _ => self.across(tile).is_some(),
        }
    }

    /// Every tile it takes, south-west first, row by row.
    pub fn tiles(&self) -> Vec<IVec2> {
        let (low, high) = self.reach();
        (low.y..high.y)
            .flat_map(|y| (low.x..high.x).map(move |x| IVec2::new(x, y)))
            .filter(|tile| self.holds(*tile))
            .collect()
    }

    /// The gutter piece down the middle of a street of setts on `tile`, if
    /// one is: where it runs straight along a grid line.
    pub fn gutter(&self, tile: IVec2) -> Option<&'static str> {
        if self.paving != Paving::Setts || self.kind == WayKind::Square {
            return None;
        }
        let (along_x, across) = self.across(tile)?;
        (across == i32::from(self.wide) / 2).then_some(match along_x? {
            true => "street_gutter_x",
            false => "street_gutter_y",
        })
    }

    /// For `tile` on a line way: whether the stretch it is on runs along x
    /// (`None` for a slant), and how many tiles across from its low side.
    fn across(&self, tile: IVec2) -> Option<(Option<bool>, i32)> {
        let centre = tile * 2 + IVec2::ONE;
        let wide = i32::from(self.wide);
        let points = self.line.points();
        let last = points.len().saturating_sub(1);
        for (k, pair) in points.windows(2).enumerate() {
            let (a, b) = (pair[0], pair[1]);
            if a == b {
                continue;
            }
            if a.x != b.x && a.y != b.y {
                if near_segment(a, b, centre, wide) {
                    return Some((None, 0));
                }
                continue;
            }
            let along_x = a.y == b.y;
            let pick = |at: IVec2| if along_x { (at.x, at.y) } else { (at.y, at.x) };
            let ((from, middle), (to, _)) = (pick(a), pick(b));
            let (along, off) = pick(centre);
            let (mut low, mut high) = (from.min(to), from.max(to));
            if k > 0 {
                match from <= to {
                    true => low -= wide,
                    false => high += wide,
                }
            }
            if k + 1 < last {
                match to >= from {
                    true => high += wide,
                    false => low -= wide,
                }
            }
            if along >= low && along < high && off >= middle - wide && off < middle + wide {
                return Some((Some(along_x), (off - (middle - wide)) / 2));
            }
        }
        None
    }

    /// How far along its line `tile` is, in half tiles: for putting what is
    /// on it in order.
    fn along(&self, tile: IVec2) -> i64 {
        let centre = tile * 2 + IVec2::ONE;
        let points = self.line.points();
        let mut walked = 0i64;
        let mut best = (i64::MAX, 0i64);
        for pair in points.windows(2) {
            let (a, b) = (pair[0], pair[1]);
            let ab = (b - a).as_i64vec2();
            let span = ab.length_squared().max(1);
            let t = (centre - a).as_i64vec2().dot(ab).clamp(0, span);
            let foot = a.as_i64vec2() * span + ab * t;
            let gap = (centre.as_i64vec2() * span - foot).length_squared() / span;
            let length = ab.x.abs() + ab.y.abs();
            let at = walked + length * t / span;
            if gap < best.0 {
                best = (gap, at);
            }
            walked += length;
        }
        best.1
    }

    /// Why it is no shape a way can be, if it is not.
    fn misshapen(&self) -> Option<&'static str> {
        let points = self.line.points();
        match self.kind {
            WayKind::Square if points.len() < 3 => Some("a square wants three corners"),
            WayKind::Square => None,
            _ if points.len() < 2 => Some("a way wants two points"),
            _ if self.wide == 0 || self.wide > MOST_WIDE => Some("a way is 1 to 24 tiles across"),
            _ if points.windows(2).any(|pair| pair[0] == pair[1]) => {
                Some("a way's line doubles back on a point")
            }
            WayKind::Bridge
                if points.len() != 2
                    || (points[0].x != points[1].x && points[0].y != points[1].y) =>
            {
                Some("a bridge runs straight along a grid line")
            }
            _ => None,
        }
        .or_else(|| {
            ((self.kind == WayKind::Bridge) != matches!(self.paving, Paving::Deck | Paving::Drawn))
                .then_some("a deck is a bridge's and only a bridge's")
        })
    }
}

/// Whether `point` is inside the polygon `corners`, all in half tiles.
fn inside(corners: &[IVec2], point: IVec2) -> bool {
    let mut held = false;
    let mut last = corners.last().copied().unwrap_or_default();
    for corner in corners {
        let (p, q) = (last, *corner);
        last = q;
        if (p.y > point.y) == (q.y > point.y) {
            continue;
        }
        let cross = i64::from(q.x - p.x) * i64::from(point.y - p.y)
            - i64::from(point.x - p.x) * i64::from(q.y - p.y);
        if (q.y > p.y) == (cross > 0) {
            held = !held;
        }
    }
    held
}

/// Whether `point` is nearer than `reach` to the segment from `a` to `b`,
/// all in half tiles: exact in integers, so every end lays the same tiles.
fn near_segment(a: IVec2, b: IVec2, point: IVec2, reach: i32) -> bool {
    let (ab, ap) = ((b - a).as_i64vec2(), (point - a).as_i64vec2());
    let span = ab.length_squared();
    let dot = ap.dot(ab);
    let reach = i64::from(reach) * i64::from(reach);
    if dot <= 0 {
        return ap.length_squared() < reach;
    }
    if dot >= span {
        return (point - b).as_i64vec2().length_squared() < reach;
    }
    let cross = ab.x * ap.y - ab.y * ap.x;
    cross * cross < reach * span
}

/// The row a town is laid out as, and the houses standing in it: a baked
/// row's as `estate` stands them, a generated place's as it was laid out.
fn town_of<T>(
    town: Town,
    estate: &Estate,
    then: impl FnOnce(&SettlementRow, &[(u16, IVec2, &'static Plan)]) -> T,
) -> Option<T> {
    match town {
        Town::Row(id) => {
            let row = crate::settlement::settlements()
                .iter()
                .find(|row| row.id == id)?;
            let houses: Vec<(u16, IVec2, &'static Plan)> = estate
                .standing()
                .iter()
                .filter(|house| house.at.town == town)
                .map(|house| (house.house, house.lot.corner, house.plan))
                .collect();
            Some(then(row, &houses))
        }
        Town::Region(region) => {
            let place = crate::generated::place(region)?;
            // Its own houses: its dock tower stands off by the road, reached
            // from there and not from the town's streets.
            let houses: Vec<(u16, IVec2, &'static Plan)> = place
                .houses
                .iter()
                .filter(|raised| raised.key.lot != crate::generated::DOCK_LOT)
                .map(|raised| (raised.house.id, raised.house.corner, raised.house.plan))
                .collect();
            Some(then(&place.row, &houses))
        }
    }
}

/// The ways a row lays, in its order.
pub fn row_ways(row: &SettlementRow) -> impl Iterator<Item = Way> + '_ {
    row.grounds.iter().filter_map(|ground| ground.way)
}

/// What `way` is as its row lays it, if it is one of the row's.
pub fn seeded(way: WayRef) -> Option<Way> {
    let Town::Row(id) = way.town else {
        let place = crate::generated::place(match way.town {
            Town::Region(region) => region,
            Town::Row(_) => return None,
        })?;
        return row_ways(&place.row).nth(usize::from(way.way));
    };
    let row = crate::settlement::settlements()
        .iter()
        .find(|row| row.id == id)?;
    row_ways(row).nth(usize::from(way.way))
}

/// The open ground `row` lays as `estate` has its ways: each the row's but
/// where one is laid again or taken up, and those added after.
pub fn grounds<'a>(
    row: &'a SettlementRow,
    town: Town,
    changed: &HashMap<WayRef, Option<Way>>,
) -> Cow<'a, [Ground]> {
    if !changed.keys().any(|at| at.town == town) {
        return Cow::Borrowed(&row.grounds);
    }
    let mut nth = 0u16;
    let mut laid = Vec::with_capacity(row.grounds.len());
    for ground in &row.grounds {
        if ground.way.is_none() {
            laid.push(ground.clone());
            continue;
        }
        let at = WayRef { town, way: nth };
        nth += 1;
        match changed.get(&at) {
            None => laid.push(ground.clone()),
            Some(None) => {}
            Some(Some(way)) => laid.push(way.ground()),
        }
    }
    let mut added: Vec<(u16, Way)> = changed
        .iter()
        .filter(|(at, _)| at.town == town && at.way >= nth)
        .filter_map(|(at, to)| Some((at.way, (*to)?)))
        .collect();
    added.sort_by_key(|(at, _)| *at);
    laid.extend(added.into_iter().map(|(_, way)| way.ground()));
    Cow::Owned(laid)
}

/// What a node of a street graph is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Joins {
    /// Where two ways meet, by their indices.
    Meet(u16, u16),
    /// The middle of a square.
    Square(u16),
    /// Where a door's way across open ground reaches a way.
    Spur(u16),
    /// A building's door, by its house and which of its ways out.
    Door {
        /// The house.
        house: u16,
        /// Which way out of it.
        door: u8,
    },
    /// A settlement door, where a highway ends: which of its doors.
    Gate(u8),
}

/// A node of a street graph.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Node {
    /// The tile it is on.
    pub tile: IVec2,
    /// What it is.
    pub joins: Joins,
}

impl Node {
    /// Its middle, in world units.
    pub fn at(&self) -> Vec2 {
        (self.tile.as_vec2() + Vec2::splat(0.5)) * TILE_SIZE as f32
    }
}

/// A stretch between two nodes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Segment {
    /// One end, as a node's index.
    pub from: u32,
    /// The other.
    pub to: u32,
    /// Tiles walked along it.
    pub length: u32,
    /// The way it runs along, by its index among the town's; `None` across
    /// open ground, or through a building between its doors.
    pub way: Option<u16>,
}

/// A town's ways as a graph: where they meet, the doors on them, and the
/// stretches between.
#[derive(Clone, Debug, Default)]
pub struct Graph {
    /// Its nodes.
    pub nodes: Vec<Node>,
    /// Its stretches.
    pub segments: Vec<Segment>,
    /// The ways, by index among the town's.
    pub ways: Vec<(u16, Way)>,
    links: Vec<Vec<(u32, u32)>>,
    owner: HashMap<IVec2, Vec<u16>>,
    on_way: Vec<Vec<u32>>,
    /// The site's south-west tile and the one past its north-east.
    pub site: (IVec2, IVec2),
    /// The way back from every node to each goal walked to.
    towards: Towards,
}

/// Every node's way to one goal tile: how far, and the next node on. One
/// spread from the goal answers every walker going there, where one from
/// each walker every tick was a spread over the town per walker.
#[derive(Debug)]
struct Toward {
    /// The ways the goal is on, where it is not at a door: a walker on one
    /// of them is there already.
    end_on: Option<Vec<u16>>,
    cost: Vec<u32>,
    on: Vec<Option<u32>>,
}

/// Goals kept for a graph before they are let go together.
const TOWARDS_KEPT: usize = 256;

/// Each goal's [`Toward`], kept with its graph. Shared by every thread that
/// holds the graph; one that finds it held works its goal out uncached
/// rather than wait.
#[derive(Debug, Default)]
struct Towards(std::sync::Mutex<HashMap<IVec2, Option<Arc<Toward>>>>);

impl Clone for Towards {
    fn clone(&self) -> Self {
        Towards::default()
    }
}

/// What blocks a way or the ground between: kept apart so a door's way
/// across a garden is let through where a street through it is not.
struct Blocked {
    built: HashMap<IVec2, Cut>,
    props: std::collections::HashSet<IVec2>,
    water: Vec<(IVec2, IVec2)>,
    gardens: Vec<(IVec2, IVec2)>,
    bridges: Vec<(IVec2, IVec2)>,
}

impl Blocked {
    fn of(row: &SettlementRow, grounds: &[Ground], houses: &[(u16, IVec2, &'static Plan)]) -> Self {
        let mut built = HashMap::new();
        for wall in &row.walls {
            for y in wall.low.y..wall.low.y + wall.size.y {
                for x in wall.low.x..wall.low.x + wall.size.x {
                    built.insert(IVec2::new(x, y), Cut::Wall);
                }
            }
        }
        for (_, corner, plan) in houses {
            let size = plan.size();
            for y in corner.y..corner.y + size.y {
                for x in corner.x..corner.x + size.x {
                    built.insert(IVec2::new(x, y), Cut::Building);
                }
            }
        }
        let rects = |lay: fn(Lay) -> bool| -> Vec<(IVec2, IVec2)> {
            grounds
                .iter()
                .filter(|ground| lay(ground.kind))
                .map(|ground| (ground.low, ground.low + ground.size))
                .collect()
        };
        Blocked {
            built,
            props: row
                .props
                .iter()
                .filter(|prop| crate::settlement::solid(&prop.piece).is_some())
                .map(|prop| prop.at.floor().as_ivec2())
                .collect(),
            water: rects(|lay| lay == Lay::Water),
            gardens: rects(|lay| lay == Lay::Garden),
            bridges: rects(|lay| matches!(lay, Lay::Bridge(_) | Lay::Pier(_))),
        }
    }

    fn wet(&self, tile: IVec2) -> bool {
        let held = |(low, high): &(IVec2, IVec2)| tile.cmpge(*low).all() && tile.cmplt(*high).all();
        self.water.iter().any(held) && !self.bridges.iter().any(held)
    }

    fn garden(&self, tile: IVec2) -> bool {
        self.gardens
            .iter()
            .any(|(low, high)| tile.cmpge(*low).all() && tile.cmplt(*high).all())
    }

    fn open(&self, tile: IVec2) -> bool {
        !self.built.contains_key(&tile) && !self.props.contains(&tile) && !self.wet(tile)
    }
}

/// Every building door of `houses`: its house, which of its ways out, and
/// the tile outside it. A great arch is one door on each face, at the middle
/// of its run: a door at every bay gave a walker as many equal ways through,
/// and it turned between two of them a tick at a time.
fn doors(houses: &[(u16, IVec2, &'static Plan)]) -> Vec<(u16, u8, IVec2)> {
    houses
        .iter()
        .flat_map(|(house, corner, plan)| {
            let out: Vec<crate::structures::Opening> = plan.ways_out().collect();
            out.iter()
                .enumerate()
                .filter(|(nth, _)| mid_arch(&out, *nth))
                .map(|(nth, opening)| {
                    (
                        *house,
                        nth as u8,
                        *corner + opening.tile + opening.side.out(),
                    )
                })
                .collect::<Vec<_>>()
        })
        .collect()
}

/// Whether the way out `nth` of `out` stands for its gap: anything but a
/// great arch's bay, or the middle bay of its run along one face.
fn mid_arch(out: &[crate::structures::Opening], nth: usize) -> bool {
    let this = out[nth];
    if this.gap != crate::structures::Gap::GreatArch {
        return true;
    }
    let along = this.side.out().perp().abs();
    let bay = |tile: IVec2| {
        out.iter()
            .any(|other| other.gap == this.gap && other.side == this.side && other.tile == tile)
    };
    let before = (1..).take_while(|k| bay(this.tile - along * *k)).count();
    let after = (1..).take_while(|k| bay(this.tile + along * *k)).count();
    let bays = before + after + 1;
    before == bays / 2
}

/// The doors the ways between places end at, for `town`'s row: a baked
/// one's by its streets, a generated one's by its way in.
pub fn settlement_doors(town: Town, row: &SettlementRow) -> Vec<crate::settle::Door> {
    match town {
        Town::Row(_) => crate::settle::network::baked_doors(row),
        Town::Region(region) => crate::settle::way_in(region).into_iter().collect(),
    }
}

/// The tile a settlement door stands on inside its site.
fn gate_tile(door: &crate::settle::Door) -> IVec2 {
    (door.at - door.out.as_vec2() * 0.5).floor().as_ivec2()
}

impl Graph {
    /// `town`'s ways as `estate` has them, and the doors on them.
    pub fn of(town: Town, estate: &Estate) -> Graph {
        town_of(town, estate, |row, houses| {
            let grounds = estate.grounds_in(row, town);
            let ways = estate.ways(town);
            Graph::made(town, row, &grounds, &ways, houses)
        })
        .unwrap_or_default()
    }

    fn made(
        town: Town,
        row: &SettlementRow,
        grounds: &[Ground],
        ways: &[(u16, Way)],
        houses: &[(u16, IVec2, &'static Plan)],
    ) -> Graph {
        let blocked = Blocked::of(row, grounds, houses);
        let site = (row.origin, row.origin + row.extent);
        let mut graph = Graph {
            ways: ways.to_vec(),
            on_way: vec![Vec::new(); ways.len()],
            site,
            ..Graph::default()
        };
        let mut tiles: Vec<Vec<IVec2>> = Vec::with_capacity(ways.len());
        for (slot, (_, way)) in ways.iter().enumerate() {
            let open: Vec<IVec2> = way
                .tiles()
                .into_iter()
                .filter(|tile| !blocked.built.contains_key(tile))
                .collect();
            for tile in &open {
                graph.owner.entry(*tile).or_default().push(slot as u16);
            }
            tiles.push(open);
        }

        let mut meets: HashMap<(u16, u16), Vec<IVec2>> = HashMap::new();
        for (slot, open) in tiles.iter().enumerate() {
            let slot = slot as u16;
            for tile in open {
                for side in [IVec2::ZERO, IVec2::X, IVec2::Y, IVec2::NEG_X, IVec2::NEG_Y] {
                    for other in graph.owner.get(&(*tile + side)).into_iter().flatten() {
                        if *other > slot {
                            meets.entry((slot, *other)).or_default().push(*tile);
                        }
                    }
                }
            }
        }
        let mut meets: Vec<((u16, u16), Vec<IVec2>)> = meets.into_iter().collect();
        meets.sort_by_key(|(pair, _)| *pair);
        for ((one, two), mut touching) in meets {
            touching.sort_by_key(|tile| (tile.y, tile.x));
            touching.dedup();
            let tile = middlemost(&clear_of(&touching, &blocked));
            let node = graph.node(Node {
                tile,
                joins: Joins::Meet(ways[usize::from(one)].0, ways[usize::from(two)].0),
            });
            graph.on_way[usize::from(one)].push(node);
            graph.on_way[usize::from(two)].push(node);
        }
        for (slot, (index, way)) in ways.iter().enumerate() {
            if way.kind == WayKind::Square && !tiles[slot].is_empty() {
                let node = graph.node(Node {
                    tile: middlemost(&clear_of(&tiles[slot], &blocked)),
                    joins: Joins::Square(*index),
                });
                graph.on_way[slot].push(node);
            }
        }

        let gates: Vec<(Joins, IVec2)> = settlement_doors(town, row)
            .iter()
            .enumerate()
            .map(|(nth, door)| (Joins::Gate(nth as u8), gate_tile(door)))
            .collect();
        let entries: Vec<(Joins, IVec2)> = gates
            .into_iter()
            .chain(
                doors(houses)
                    .into_iter()
                    .map(|(house, door, step)| (Joins::Door { house, door }, step)),
            )
            .collect();
        let mut by_house: HashMap<u16, Vec<u32>> = HashMap::new();
        for (joins, step) in entries {
            let node = graph.node(Node { tile: step, joins });
            if let Joins::Door { house, .. } = joins {
                by_house.entry(house).or_default().push(node);
            }
            if graph.owner.contains_key(&step) {
                let mut slots: Vec<u16> =
                    [IVec2::ZERO, IVec2::X, IVec2::Y, IVec2::NEG_X, IVec2::NEG_Y]
                        .iter()
                        .filter_map(|side| graph.owner.get(&(step + *side)))
                        .flatten()
                        .copied()
                        .collect();
                slots.sort_unstable();
                slots.dedup();
                for slot in slots {
                    graph.on_way[usize::from(slot)].push(node);
                }
                continue;
            }
            let reach = match joins {
                Joins::Gate(_) => GATE_SPUR,
                _ => SPUR,
            };
            let Some((reached, walked)) = graph.spur(step, &blocked, reach) else {
                continue;
            };
            let slots = graph.owner.get(&reached).cloned().unwrap_or_default();
            let spur = graph.node(Node {
                tile: reached,
                joins: Joins::Spur(ways[usize::from(slots[0])].0),
            });
            for slot in slots {
                graph.on_way[usize::from(slot)].push(spur);
            }
            graph.join(node, spur, walked, None);
        }
        let mut houses_joined: Vec<(u16, Vec<u32>)> = by_house.into_iter().collect();
        houses_joined.sort_by_key(|(house, _)| *house);
        for (_, nodes) in houses_joined {
            for pair in nodes.windows(2) {
                let (a, b) = (graph.nodes[pair[0] as usize], graph.nodes[pair[1] as usize]);
                let walked = (a.tile - b.tile).abs();
                graph.join(pair[0], pair[1], (walked.x + walked.y) as u32, None);
            }
        }

        let open: std::collections::HashSet<IVec2> = graph
            .owner
            .keys()
            .copied()
            .chain(graph.nodes.iter().map(|node| node.tile))
            .collect();
        for (slot, (index, way)) in ways.iter().enumerate() {
            let mut on = std::mem::take(&mut graph.on_way[slot]);
            on.sort_unstable();
            on.dedup();
            let reach = |a: usize, b: usize| {
                walk_within(
                    graph.nodes[on[a] as usize].tile,
                    graph.nodes[on[b] as usize].tile,
                    &open,
                )
            };
            let mut pairs: Vec<(usize, usize)> = Vec::new();
            match way.kind {
                WayKind::Square => {
                    if let Some(hub) = on
                        .iter()
                        .position(|node| graph.nodes[*node as usize].joins == Joins::Square(*index))
                    {
                        pairs.extend((0..on.len()).filter(|k| *k != hub).map(|k| (hub, k)));
                    }
                }
                _ => {
                    let mut order: Vec<usize> = (0..on.len()).collect();
                    order.sort_by_key(|k| {
                        let tile = graph.nodes[on[*k] as usize].tile;
                        (way.along(tile), tile.y, tile.x)
                    });
                    pairs.extend(order.windows(2).map(|pair| (pair[0], pair[1])));
                }
            }
            let mut joined: Vec<(u32, u32, u32)> = Vec::new();
            for (a, b) in pairs {
                if let Some(walked) = reach(a, b) {
                    joined.push((on[a], on[b], walked));
                }
            }
            for (a, b, walked) in joined {
                graph.join(a, b, walked, Some(*index));
            }
            graph.on_way[slot] = on;
        }
        graph
    }

    fn node(&mut self, node: Node) -> u32 {
        self.nodes.push(node);
        self.links.push(Vec::new());
        (self.nodes.len() - 1) as u32
    }

    fn join(&mut self, from: u32, to: u32, length: u32, way: Option<u16>) {
        if from == to {
            return;
        }
        self.segments.push(Segment {
            from,
            to,
            length,
            way,
        });
        self.links[from as usize].push((to, length));
        self.links[to as usize].push((from, length));
    }

    /// The nearest way tile from `step` across open ground, and how far.
    fn spur(&self, step: IVec2, blocked: &Blocked, reach: u32) -> Option<(IVec2, u32)> {
        let (low, high) = (self.site.0 - IVec2::ONE, self.site.1 + IVec2::ONE);
        let mut seen: HashMap<IVec2, u32> = HashMap::from([(step, 0)]);
        let mut frontier = VecDeque::from([step]);
        while let Some(at) = frontier.pop_front() {
            let far = seen[&at];
            if self.owner.contains_key(&at) {
                return Some((at, far));
            }
            if far >= reach {
                continue;
            }
            for side in [IVec2::X, IVec2::Y, IVec2::NEG_X, IVec2::NEG_Y] {
                let next = at + side;
                if seen.contains_key(&next)
                    || next.cmplt(low).any()
                    || next.cmpge(high).any()
                    || !blocked.open(next)
                {
                    continue;
                }
                seen.insert(next, far + 1);
                frontier.push_back(next);
            }
        }
        None
    }

    /// Each node's index, by what it joins.
    pub fn find(&self, joins: Joins) -> Option<u32> {
        self.nodes
            .iter()
            .position(|node| node.joins == joins)
            .map(|at| at as u32)
    }

    /// Every node reached from `from` along the graph, with how far.
    pub fn reached(&self, from: &[(u32, u32)]) -> (Vec<u32>, Vec<Option<u32>>) {
        let mut cost = vec![u32::MAX; self.nodes.len()];
        let mut came: Vec<Option<u32>> = vec![None; self.nodes.len()];
        let mut edge = BinaryHeap::new();
        for (node, start) in from {
            if *start < cost[*node as usize] {
                cost[*node as usize] = *start;
                edge.push(Reverse((*start, *node)));
            }
        }
        while let Some(Reverse((so_far, at))) = edge.pop() {
            if so_far > cost[at as usize] {
                continue;
            }
            for (next, length) in &self.links[at as usize] {
                let total = so_far + length;
                if total < cost[*next as usize] {
                    cost[*next as usize] = total;
                    came[*next as usize] = Some(at);
                    edge.push(Reverse((total, *next)));
                }
            }
        }
        (cost, came)
    }

    /// Whether every node is reached from every other.
    pub fn connected(&self) -> bool {
        if self.nodes.is_empty() {
            return true;
        }
        self.reached(&[(0, 0)])
            .0
            .iter()
            .all(|cost| *cost != u32::MAX)
    }

    /// Each door reached from a settlement door, by house and way out.
    pub fn doors_reached(&self) -> Vec<(u16, u8)> {
        let gates: Vec<(u32, u32)> = self
            .nodes
            .iter()
            .enumerate()
            .filter(|(_, node)| matches!(node.joins, Joins::Gate(_)))
            .map(|(at, _)| (at as u32, 0))
            .collect();
        let (cost, _) = self.reached(&gates);
        self.nodes
            .iter()
            .zip(cost)
            .filter_map(|(node, cost)| match node.joins {
                Joins::Door { house, door } if cost != u32::MAX => Some((house, door)),
                _ => None,
            })
            .collect()
    }

    /// The settlement doors on a way, or joined to one.
    pub fn gates_on(&self) -> Vec<u8> {
        self.nodes
            .iter()
            .enumerate()
            .filter_map(|(at, node)| match node.joins {
                Joins::Gate(nth)
                    if !self.links[at].is_empty() || self.owner.contains_key(&node.tile) =>
                {
                    Some(nth)
                }
                _ => None,
            })
            .collect()
    }

    /// The way taking `tile`, nearest first within `reach` tiles of it.
    fn way_near(&self, tile: IVec2, reach: i32) -> Option<(IVec2, &[u16])> {
        for ring in 0..=reach {
            let mut best: Option<(i32, IVec2)> = None;
            for y in -ring..=ring {
                for x in -ring..=ring {
                    if x.abs().max(y.abs()) != ring {
                        continue;
                    }
                    let at = tile + IVec2::new(x, y);
                    if self.owner.contains_key(&at) {
                        let far = x * x + y * y;
                        if best.is_none_or(|(most, was)| (far, at.y, at.x) < (most, was.y, was.x)) {
                            best = Some((far, at));
                        }
                    }
                }
            }
            if let Some((_, at)) = best {
                return Some((at, self.owner[&at].as_slice()));
            }
        }
        None
    }

    /// The nodes along the walk from `from` to `to`, both tiles, by the
    /// ways nearest each, or `None` where either is off the ways.
    pub fn walk(&self, from: IVec2, to: IVec2) -> Option<Vec<u32>> {
        let mut path = Vec::new();
        self.walk_into(from, to, &mut path)?;
        Some(path)
    }

    /// [`Graph::walk`] into `path`, cleared first, so a walker asking every
    /// tick reuses one buffer.
    fn walk_into(&self, from: IVec2, to: IVec2, path: &mut Vec<u32>) -> Option<()> {
        path.clear();
        let (start, start_on) = self.way_near(from, ON_WAY)?;
        let toward = self.toward(to)?;
        if let Some(end_on) = &toward.end_on
            && start_on.iter().any(|slot| end_on.contains(slot))
        {
            return Some(());
        }
        let (first, _) = start_on
            .iter()
            .flat_map(|slot| self.on_way[usize::from(*slot)].iter())
            .filter(|node| toward.cost[**node as usize] != u32::MAX)
            .map(|node| {
                let extra = manhattan(self.nodes[*node as usize].tile, start);
                (*node, toward.cost[*node as usize] + extra)
            })
            .min_by_key(|(node, total)| (*total, *node))?;
        path.push(first);
        while let Some(next) = toward.on[*path.last()? as usize] {
            path.push(next);
        }
        Some(())
    }

    /// Every node's way to `to`, kept for the next walker going there.
    fn toward(&self, to: IVec2) -> Option<Arc<Toward>> {
        if let Ok(kept) = self.towards.0.try_lock()
            && let Some(known) = kept.get(&to)
        {
            return known.clone();
        }
        let toward = self.spread_toward(to).map(Arc::new);
        if let Ok(mut kept) = self.towards.0.try_lock() {
            if kept.len() >= TOWARDS_KEPT {
                kept.clear();
            }
            kept.insert(to, toward.clone());
        }
        toward
    }

    fn spread_toward(&self, to: IVec2) -> Option<Toward> {
        let (ends, end_on): (Vec<(u32, u32)>, Option<Vec<u16>>) =
            match self.nodes.iter().enumerate().find(|(_, node)| {
                matches!(node.joins, Joins::Door { .. })
                    && (node.tile - to).abs().max_element() <= 1
            }) {
                Some((at, _)) => (vec![(at as u32, 0)], None),
                None => {
                    let (end, end_on) = self.way_near(to, ON_WAY)?;
                    let ends = end_on
                        .iter()
                        .flat_map(|slot| self.on_way[usize::from(*slot)].iter())
                        .map(|node| (*node, manhattan(self.nodes[*node as usize].tile, end)))
                        .collect();
                    (ends, Some(end_on.to_vec()))
                }
            };
        let (cost, on) = self.reached(&ends);
        Some(Toward { end_on, cost, on })
    }
}

fn manhattan(a: IVec2, b: IVec2) -> u32 {
    let gap = (a - b).abs();
    (gap.x + gap.y) as u32
}

/// The tile of `tiles` nearest their middle, south-west first among equals.
fn middlemost(tiles: &[IVec2]) -> IVec2 {
    let sum = tiles
        .iter()
        .fold(IVec2::ZERO, |sum, tile| sum + *tile * 2 + IVec2::ONE);
    let count = tiles.len().max(1) as i32;
    tiles
        .iter()
        .copied()
        .min_by_key(|tile| {
            let gap = (*tile * 2 + IVec2::ONE) * count - sum;
            (
                i64::from(gap.x).pow(2) + i64::from(gap.y).pow(2),
                tile.y,
                tile.x,
            )
        })
        .unwrap_or_default()
}

/// Those of `tiles` no prop stands on, or all of them where every one has.
fn clear_of(tiles: &[IVec2], blocked: &Blocked) -> Vec<IVec2> {
    let clear: Vec<IVec2> = tiles
        .iter()
        .copied()
        .filter(|tile| !blocked.props.contains(tile))
        .collect();
    match clear.is_empty() {
        true => tiles.to_vec(),
        false => clear,
    }
}

/// Tiles walked from `from` to `to` over `open`, four ways, if it can be.
fn walk_within(from: IVec2, to: IVec2, open: &std::collections::HashSet<IVec2>) -> Option<u32> {
    let mut seen: HashMap<IVec2, u32> = HashMap::from([(from, 0)]);
    let mut frontier = VecDeque::from([from]);
    while let Some(at) = frontier.pop_front() {
        let far = seen[&at];
        if at == to {
            return Some(far);
        }
        for side in [IVec2::X, IVec2::Y, IVec2::NEG_X, IVec2::NEG_Y] {
            let next = at + side;
            if open.contains(&next) && !seen.contains_key(&next) {
                seen.insert(next, far + 1);
                frontier.push_back(next);
            }
        }
    }
    None
}

thread_local! {
    /// Each town's graph, by the stamp it was made for: the rows' kept for
    /// as long as the thread runs, a changed town's until it changes again.
    static GRAPHS: RefCell<Graphs> = RefCell::new(crate::memo::TileMap::default());
}

/// Every graph any thread has made: a town's graph is milliseconds to make.
static MADE: crate::memo::Shared<(Town, Stamp), Arc<Graph>> = crate::memo::Shared::new(GRAPHS_KEPT);

type Graphs = crate::memo::TileMap<(Town, Stamp), Arc<Graph>>;

/// Graphs a thread, or all of them, keep before starting again.
const GRAPHS_KEPT: usize = 64;

/// `town`'s graph as the estate this thread reads has it.
pub fn graph(town: Town) -> Arc<Graph> {
    let estate = crate::estate::current();
    let stamp = drawn_for(&estate, town);
    MADE.recall(&GRAPHS, GRAPHS_KEPT, (town, stamp), || {
        Arc::new(match stamp.is_rows() {
            true => crate::estate::scoped(Estate::rows(), || Graph::of(town, &Estate::rows())),
            false => Graph::of(town, &estate),
        })
    })
}

fn drawn_for(estate: &Estate, town: Town) -> Stamp {
    match estate.changes(town) {
        true => estate.stamp(),
        false => Stamp::ROWS,
    }
}

/// [`graph`], where some thread has made it.
fn graph_made(town: Town) -> Option<Arc<Graph>> {
    let stamp = drawn_for(&crate::estate::current(), town);
    MADE.known_so_far(&GRAPHS, GRAPHS_KEPT, (town, stamp))
}

/// The town whose site, and a little round it, holds both tiles.
fn town_holding(a: IVec2, b: IVec2) -> Option<Town> {
    let holds = |origin: IVec2, extent: IVec2| {
        let (low, high) = (
            origin - IVec2::splat(ABOUT),
            origin + extent + IVec2::splat(ABOUT),
        );
        [a, b]
            .iter()
            .all(|tile| tile.cmpge(low).all() && tile.cmplt(high).all())
    };
    if let Some(row) = crate::settlement::settlements()
        .iter()
        .find(|row| holds(row.origin, row.extent))
    {
        return Some(Town::Row(row.id));
    }
    crate::generated::find(a, |place| {
        holds(place.row.origin, place.row.extent).then_some(Town::Region(place.region))
    })
}

/// Where a walker at `at` going to `goal`, both in world units, heads next
/// to keep to the streets: the next node along the street graph between
/// them, while both are on its ways or at its doors and the errand is more
/// than a step. `None` off the ways, or once the goal's way is reached,
/// where the tile router takes it on. The one rule every end walks by.
pub fn waypoint(at: Vec2, goal: Vec2) -> Option<Vec2> {
    waypoint_on(&graph(errand_in(at, goal)?), at, goal)
}

/// [`waypoint`] without making the town's graph, which is more than a tick
/// has: the town, where no thread has made it yet.
pub fn waypoint_made(at: Vec2, goal: Vec2) -> Result<Option<Vec2>, Town> {
    let Some(town) = errand_in(at, goal) else {
        return Ok(None);
    };
    let graph = graph_made(town).ok_or(town)?;
    Ok(waypoint_on(&graph, at, goal))
}

/// The town a walk from `at` to `goal` is an errand in.
fn errand_in(at: Vec2, goal: Vec2) -> Option<Town> {
    if at.distance(goal) < ERRAND * TILE_SIZE as f32 {
        return None;
    }
    town_holding(world_to_tile(at), world_to_tile(goal))
}

fn waypoint_on(graph: &Graph, at: Vec2, goal: Vec2) -> Option<Vec2> {
    let (from, to) = (world_to_tile(at), world_to_tile(goal));
    thread_local! {
        static WALKED: RefCell<(Vec<u32>, Vec<Vec2>)> = const { RefCell::new((Vec::new(), Vec::new())) };
    }
    WALKED.with_borrow_mut(|(walked, path)| {
        graph.walk_into(from, to, walked)?;
        next_on(graph, walked, path, at)
    })
}

/// Of the nodes `walked`, the next a walker at `at` heads for, `path` the
/// buffer the points they stand at are laid into.
fn next_on(graph: &Graph, walked: &[u32], path: &mut Vec<Vec2>, at: Vec2) -> Option<Vec2> {
    let tile = TILE_SIZE as f32;
    let nodes = |k: usize| walked.get(k).map(|node| &graph.nodes[*node as usize]);
    let house = |node: Option<&Node>| match node?.joins {
        Joins::Door { house, .. } => Some(house),
        _ => None,
    };
    path.clear();
    path.extend(
        (0..walked.len())
            .map(|k| (k, &graph.nodes[walked[k] as usize]))
            .filter(|(k, node)| {
                let last = *k + 1 == walked.len();
                match node.joins {
                    Joins::Spur(_) => last,
                    Joins::Door { house: own, .. } => {
                        last || [k.checked_sub(1).and_then(nodes), nodes(k + 1)]
                            .into_iter()
                            .any(|beside| house(beside) == Some(own))
                    }
                    _ => true,
                }
            })
            .map(|(_, node)| node.at()),
    );
    let passed = |k: usize| {
        at.distance(path[k]) <= tile * 0.75
            || path
                .get(k + 1)
                .is_some_and(|next| at.distance(*next) + tile * 0.5 <= path[k].distance(*next))
    };
    // Past a node a walker can be short of the one before it, inside a turn
    // where two nodes stand close: headed back to that one, it was past the
    // next again a tick later, and stood flipping between the two at a gate.
    let first = (0..path.len()).find(|k| !passed(*k))?;
    match (first + 1..path.len()).take_while(|k| passed(*k)).last() {
        Some(past) => path.get(past + 1).copied(),
        None => Some(path[first]),
    }
}

/// Why `swap` cannot be made of `estate`, if it cannot. A bridge is laid,
/// moved and taken up by its own swap, never a way's, so the walk rule it is
/// built to is asked of it whichever way it is changed.
pub fn check(estate: &Estate, swap: WaySwap) -> Result<(), WayRefused> {
    let bridge = |way: Option<Way>| way.is_some_and(|way| way.kind == WayKind::Bridge);
    if bridge(swap.to) || bridge(estate.way(swap.way)) {
        return Err(WayRefused::Bridge);
    }
    check_laid(estate, swap)
}

/// [`check`] without asking whether it is a bridge's: what a bridge's swap
/// asks of the town it is in.
pub(crate) fn check_laid(estate: &Estate, swap: WaySwap) -> Result<(), WayRefused> {
    let town = swap.way.town;
    let Town::Row(id) = town else {
        return Err(WayRefused::NoTown(town));
    };
    let row = crate::settlement::settlements()
        .iter()
        .find(|row| row.id == id)
        .ok_or(WayRefused::NoTown(town))?;
    let own = row_ways(row).count() as u16;
    let past = swap.way.way >= own;
    if swap.way.way >= own + MOST_ADDED
        || (past && swap.to.is_none() && estate.way(swap.way).is_none())
    {
        return Err(WayRefused::NoWay(swap.way));
    }
    let was = estate.way(swap.way);
    if let Some(way) = swap.to {
        if let Some(why) = way.misshapen() {
            return Err(WayRefused::Shape(why));
        }
        let houses: Vec<(u16, IVec2, &'static Plan)> = estate
            .standing()
            .iter()
            .filter(|house| house.at.town == town)
            .map(|house| (house.house, house.lot.corner, house.plan))
            .collect();
        let grounds = estate.grounds_in(row, town);
        let blocked = Blocked::of(row, &grounds, &houses);
        let doors: Vec<IVec2> = settlement_doors(town, row).iter().map(gate_tile).collect();
        let old: std::collections::HashSet<IVec2> = was
            .map(|was| was.tiles().into_iter().collect())
            .unwrap_or_default();
        let (low, high) = (row.origin, row.origin + row.extent);
        for tile in way.tiles().into_iter().filter(|tile| !old.contains(tile)) {
            let middle = tile.as_vec2() + Vec2::splat(0.5);
            let by_a_door = doors
                .iter()
                .any(|door| (*door - tile).abs().max_element() <= 3);
            if !by_a_door && crate::settle::road_at(middle) > 0.0 {
                return Err(WayRefused::Highway(tile));
            }
            if tile.cmplt(low).any() || tile.cmpge(high).any() {
                return Err(WayRefused::OffSite(tile));
            }
            if let Some(cut) = blocked.built.get(&tile) {
                return Err(WayRefused::Cuts(tile, *cut));
            }
            if blocked.garden(tile) {
                return Err(WayRefused::Cuts(tile, Cut::Garden));
            }
        }
        let on_water = |tile: &IVec2| {
            blocked
                .water
                .iter()
                .any(|(low, high)| tile.cmpge(*low).all() && tile.cmplt(*high).all())
        };
        let tiles = way.tiles();
        let wrong = match way.kind {
            WayKind::Bridge => tiles.iter().find(|tile| !on_water(tile)),
            _ => tiles
                .iter()
                .find(|tile| on_water(tile) && !old.contains(tile)),
        };
        if let Some(tile) = wrong {
            return Err(WayRefused::Water(*tile));
        }
        if way.kind == WayKind::Bridge
            && let Some(span) = crate::bridge::Span::of_way(&way)
            && span
                .kind()
                .is_none_or(|kind| i32::from(span.length) > kind.max_span)
        {
            return Err(WayRefused::Span(span.length));
        }
    }
    let before = Graph::of(town, estate);
    let mut after_estate = estate.clone();
    after_estate.apply_way(swap);
    let after = Graph::of(town, &after_estate);
    let gates_after = after.gates_on();
    for nth in before.gates_on() {
        if !gates_after.contains(&nth) {
            return Err(WayRefused::Gate(nth));
        }
    }
    let reached = after.doors_reached();
    if let Some((house, _)) = before
        .doors_reached()
        .into_iter()
        .find(|door| !reached.contains(door))
    {
        return Err(WayRefused::Stranded(house));
    }
    if before.connected() && !after.connected() {
        return Err(WayRefused::Splits);
    }
    Ok(())
}

impl WaySwap {
    /// The way swaps a line of text asks for, as [`crate::estate::Swap::parse`]
    /// reads a lot's, `;` between them:
    ///
    /// - `long-field-village/way:the_store_alley=-` -- a way, by its name
    ///   with `_` for each space or by its index, taken up;
    /// - `...=cobble` -- paved again: `setts`, `cobble`, `earth`, `deck`;
    /// - `...=wide:3` -- made 3 tiles across about its middle;
    /// - `...=name:Bread_Lane` -- called something else;
    /// - `...=alley` -- made another kind: `street`, `lane`, `alley`,
    ///   `square`, `bridge`;
    /// - `...=route:-17,3/-17,12/-12,12` -- run along a line of world tiles,
    ///   a half for a tile's middle;
    /// - `long-field-village/way:12=lane+earth+wide:2+route:...` -- a way of
    ///   its own past the row's, which wants its kind, width and line;
    ///
    /// each change with `+` between, made of the way as it is now.
    pub fn parse(text: &str) -> Result<Vec<WaySwap>, String> {
        text.split(';')
            .map(str::trim)
            .filter(|one| !one.is_empty())
            .map(WaySwap::parse_one)
            .collect()
    }

    fn parse_one(text: &str) -> Result<WaySwap, String> {
        let (place, said) = text
            .split_once('=')
            .ok_or_else(|| format!("{text}: no `=`"))?;
        let (slug, named) = place
            .split_once("/way:")
            .ok_or_else(|| format!("{place}: not a town's way"))?;
        let row = crate::settlement::settlements()
            .iter()
            .find(|row| row.slug == slug)
            .ok_or_else(|| format!("{slug}: no such settlement"))?;
        let town = Town::Row(row.id);
        let index = match named.parse::<u16>() {
            Ok(index) => index,
            Err(_) => {
                let wanted = named.replace('_', " ").to_lowercase();
                row_ways(row)
                    .position(|way| {
                        way.name
                            .is_some_and(|name| name.as_str().to_lowercase() == wanted)
                    })
                    .ok_or_else(|| format!("{place}: no such way"))? as u16
            }
        };
        let at = WayRef { town, way: index };
        if said == "-" {
            return Ok(WaySwap { way: at, to: None });
        }
        let now = crate::estate::current().way(at);
        let mut kind = now.map(|way| way.kind);
        let mut paving = now.map(|way| way.paving);
        let mut wide = now.map(|way| way.wide);
        let mut line = now.map(|way| way.line);
        let mut name = now.and_then(|way| way.name);
        for token in said.split('+').map(str::trim) {
            let (key, value) = token.split_once(':').unwrap_or((token, ""));
            match key {
                "street" => kind = Some(WayKind::Street),
                "lane" => kind = Some(WayKind::Lane),
                "alley" => kind = Some(WayKind::Alley),
                "square" => kind = Some(WayKind::Square),
                "bridge" => kind = Some(WayKind::Bridge),
                "setts" => paving = Some(Paving::Setts),
                "cobble" => paving = Some(Paving::Cobble),
                "earth" => paving = Some(Paving::Earth),
                "deck" => paving = Some(Paving::Deck),
                "drawn" => paving = Some(Paving::Drawn),
                "wide" => {
                    wide = Some(
                        value
                            .parse::<u8>()
                            .map_err(|_| format!("{token}: not a width"))?,
                    );
                }
                "name" => name = Some(Name::new(&value.replace('_', " "))),
                "route" => {
                    let points = value
                        .split('/')
                        .map(|point| {
                            let (x, y) = point
                                .split_once(',')
                                .ok_or_else(|| format!("{point}: not x,y"))?;
                            let half = |at: &str| {
                                at.trim()
                                    .parse::<f32>()
                                    .map(|at| (at * 2.0).round() as i32)
                                    .map_err(|_| format!("{point}: not x,y"))
                            };
                            Ok(IVec2::new(half(x)?, half(y)?))
                        })
                        .collect::<Result<Vec<IVec2>, String>>()?;
                    line = Some(
                        Line::new(&points)
                            .ok_or_else(|| format!("{value}: more than {MOST_POINTS} points"))?,
                    );
                }
                _ => return Err(format!("{token}: not a change to a way")),
            }
        }
        let kind = kind.ok_or_else(|| format!("{place}: a way of its own wants its kind"))?;
        let paving = paving.unwrap_or(match kind {
            WayKind::Street => Paving::Setts,
            WayKind::Square => Paving::Cobble,
            WayKind::Bridge => Paving::Deck,
            WayKind::Lane | WayKind::Alley => Paving::Earth,
        });
        let line = line.ok_or_else(|| format!("{place}: a way of its own wants a route"))?;
        let wide = match kind {
            WayKind::Square => 0,
            _ => wide.ok_or_else(|| format!("{place}: a way of its own wants a width"))?,
        };
        let to = Way {
            kind,
            paving,
            wide,
            line,
            name,
        };
        Ok(WaySwap {
            way: at,
            to: Some(to),
        })
    }
}

/// Both kinds of swap a line of text asks for: a way's where it names one
/// (`/way:`), and a lot's or a town's everywhere else.
pub fn parse_all(text: &str) -> Result<(Vec<crate::estate::Swap>, Vec<WaySwap>), String> {
    let (ways, lots): (Vec<&str>, Vec<&str>) = text
        .split(';')
        .map(str::trim)
        .filter(|one| !one.is_empty())
        .partition(|one| one.contains("/way:"));
    Ok((
        crate::estate::Swap::parse(&lots.join(";"))?,
        WaySwap::parse(&ways.join(";"))?,
    ))
}

#[cfg(feature = "bevy")]
pub use ecs::*;

#[cfg(feature = "bevy")]
mod ecs {
    use bevy_ecs::prelude::*;

    use super::{Way, WayRef};
    use crate::estate::{Estate, Town};

    /// A street, lane, alley, square or bridge of a settlement, on its own
    /// entity.
    #[derive(Component, Debug, Clone, Copy, PartialEq, Eq)]
    pub struct Street {
        /// Which of its town's ways.
        pub at: WayRef,
        /// What it is laid as.
        pub way: Way,
    }

    /// The settlement a way is of.
    #[derive(Component, Debug, PartialEq, Eq)]
    #[relationship(relationship_target = Streets)]
    pub struct OnStreetOf(pub Entity);

    /// The ways of a settlement, which go with it.
    #[derive(Component, Debug, Default, PartialEq, Eq)]
    #[relationship_target(relationship = OnStreetOf, linked_spawn)]
    pub struct Streets(Vec<Entity>);

    impl Streets {
        /// Each way's entity.
        pub fn iter(&self) -> impl Iterator<Item = Entity> + '_ {
            self.0.iter().copied()
        }
    }

    /// A `Street` for each way `town` has in `estate`, under `settlement`.
    pub fn spawn_streets(world: &mut World, estate: &Estate, town: Town, settlement: Entity) {
        for (way, laid) in estate.ways(town) {
            world.spawn((
                Street {
                    at: WayRef { town, way },
                    way: laid,
                },
                OnStreetOf(settlement),
            ));
        }
    }

    /// The `Street` entities of `town` stood as `estate` has its ways: kept
    /// where unchanged, laid again where changed, spawned where added and
    /// gone where taken up.
    pub(crate) fn restreet(
        commands: &mut Commands,
        estate: &Estate,
        town: Town,
        settlement: Entity,
        streets: &[(Entity, Street)],
    ) {
        let mut stood: std::collections::HashMap<WayRef, (Entity, Way)> = streets
            .iter()
            .filter(|(_, street)| street.at.town == town)
            .map(|(entity, street)| (street.at, (*entity, street.way)))
            .collect();
        for (way, laid) in estate.ways(town) {
            let at = WayRef { town, way };
            let now = Street { at, way: laid };
            match stood.remove(&at) {
                Some((_, was)) if was == laid => {}
                Some((entity, _)) => {
                    commands.entity(entity).insert(now);
                }
                None => {
                    commands.spawn((now, OnStreetOf(settlement)));
                }
            }
        }
        for (entity, _) in stood.into_values() {
            commands.entity(entity).despawn();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn town(slug: &str) -> Town {
        let row = crate::settlement::settlements()
            .iter()
            .find(|row| row.slug == slug)
            .expect("no such settlement");
        Town::Row(row.id)
    }

    fn row(town: Town) -> &'static SettlementRow {
        let Town::Row(id) = town else {
            panic!("a row's town")
        };
        crate::settlement::settlements()
            .iter()
            .find(|row| row.id == id)
            .unwrap()
    }

    /// A few generated places near spawn, laid out.
    fn generated() -> Vec<Town> {
        crate::settle_gen::sites_near(IVec2::ZERO, 2)
            .into_iter()
            .filter_map(|site| crate::generated::place(site.seed))
            .map(|place| Town::Region(place.region))
            .take(6)
            .collect()
    }

    fn every_town() -> Vec<Town> {
        let mut towns: Vec<Town> = crate::settlement::settlements()
            .iter()
            .map(|row| Town::Row(row.id))
            .collect();
        towns.extend(generated());
        towns
    }

    #[test]
    fn a_seeded_way_takes_every_tile_its_ground_did() {
        for town in every_town() {
            let estate = Estate::rows();
            town_of(town, &estate, |row, _| {
                for ground in &row.grounds {
                    let Some(way) = ground.way else { continue };
                    let rect: Vec<IVec2> = (0..ground.size.y)
                        .flat_map(|y| (0..ground.size.x).map(move |x| IVec2::new(x, y)))
                        .map(|at| ground.low + at)
                        .collect();
                    assert_eq!(way.tiles(), rect, "{} {:?}", row.slug, ground.name);
                    assert_eq!(way.bounds(), (ground.low, ground.low + ground.size));
                    let relaid = match ground.kind {
                        Lay::Quay => Lay::Street,
                        kind => kind,
                    };
                    assert_eq!(way.lay(), relaid, "{:?}", ground.name);
                }
            });
        }
    }

    #[test]
    fn every_town_has_its_ways_as_streets_lanes_alleys_squares_and_bridges() {
        let field = row(town("long-field-village"));
        let kinds: Vec<(WayKind, String)> = row_ways(field)
            .map(|way| (way.kind, way.name.unwrap().as_str().to_string()))
            .collect();
        assert!(kinds.contains(&(WayKind::Square, "the square".into())));
        assert!(kinds.contains(&(WayKind::Alley, "the bakery alley".into())));
        assert!(kinds.contains(&(WayKind::Lane, "Church Lane".into())));
        let city = row(town("rareford"));
        let city: Vec<WayKind> = row_ways(city).map(|way| way.kind).collect();
        for kind in [
            WayKind::Street,
            WayKind::Lane,
            WayKind::Square,
            WayKind::Bridge,
        ] {
            assert!(city.contains(&kind), "{kind:?}");
        }
    }

    /// Every node of every town's graph is reached from every other: no
    /// door, square or gate is an island.
    #[test]
    fn every_towns_street_graph_is_connected() {
        for town in every_town() {
            let graph = Graph::of(town, &Estate::rows());
            assert!(!graph.nodes.is_empty(), "{town:?}");
            let (cost, _) = graph.reached(&[(0, 0)]);
            let cut: Vec<&Node> = graph
                .nodes
                .iter()
                .zip(&cost)
                .filter(|(_, cost)| **cost == u32::MAX)
                .map(|(node, _)| node)
                .collect();
            assert!(cut.is_empty(), "{town:?}: {cut:?}");
        }
    }

    /// Every building door of every town is joined to a way, and along the
    /// ways to a door the highway ends at.
    #[test]
    fn every_building_door_reaches_a_street() {
        for town in every_town() {
            let estate = Estate::rows();
            let graph = Graph::of(town, &estate);
            let reached = graph.doors_reached();
            let all = town_of(town, &estate, |_, houses| doors(houses)).unwrap();
            assert!(!all.is_empty(), "{town:?}");
            for (house, door, step) in all {
                assert!(
                    reached.contains(&(house, door)),
                    "{town:?}: house {house}'s door {door} at {step}"
                );
            }
        }
    }

    /// Every door a highway ends at is on a town's ways, and the highway
    /// net does end there: from the country, to the gate, onto the streets.
    #[test]
    fn every_settlement_door_joins_its_highway_end() {
        for town in every_town() {
            let estate = Estate::rows();
            let graph = Graph::of(town, &estate);
            let doors = town_of(town, &estate, |row, _| settlement_doors(town, row)).unwrap();
            assert!(!doors.is_empty(), "{town:?}");
            let on = graph.gates_on();
            for (nth, door) in doors.iter().enumerate() {
                assert!(
                    on.contains(&(nth as u8)),
                    "{town:?}: door {nth} at {}",
                    door.at
                );
                let province = crate::settle::province_of(door.at.floor().as_ivec2());
                let ends = (-1..=1)
                    .flat_map(|y| (-1..=1).map(move |x| province + IVec2::new(x, y)))
                    .flat_map(|province| crate::settle::roads_in(province).to_vec())
                    .any(|road| {
                        [road.points.first(), road.points.last()]
                            .into_iter()
                            .flatten()
                            .any(|end| {
                                end.distance(door.at) < 1.5 || end.distance(door.front) < 1.5
                            })
                    });
                assert!(
                    ends,
                    "{town:?}: no highway ends at door {nth} at {}",
                    door.at
                );
            }
        }
    }

    /// Two threads make the same graph of the same town, node for node.
    #[test]
    fn a_street_graph_is_made_alike_everywhere() {
        let made = |town: Town| {
            std::thread::spawn(move || {
                let graph = Graph::of(town, &Estate::rows());
                (graph.nodes, graph.segments)
            })
            .join()
            .unwrap()
        };
        for town in [town("long-field-village"), town("rareford")] {
            assert_eq!(made(town), made(town));
        }
    }

    /// Rareford's high street runs from the south gate up to the market
    /// square, and the walk between them is along it.
    #[test]
    fn rareford_walks_from_its_gate_up_the_high_street_to_the_square() {
        let rareford = town("rareford");
        let graph = Graph::of(rareford, &Estate::rows());
        let city = row(rareford);
        let gate = city.origin + IVec2::new(92, 33);
        let square = city.origin + IVec2::new(67, 92);
        let path = graph.walk(gate, square).expect("a walk");
        let high = row_ways(city)
            .position(|way| way.name.is_some_and(|name| name.as_str() == "High Street"))
            .unwrap() as u16;
        let along = path.windows(2).any(|pair| {
            graph.segments.iter().any(|segment| {
                segment.way == Some(high)
                    && [segment.from, segment.to].contains(&pair[0])
                    && [segment.from, segment.to].contains(&pair[1])
            })
        });
        assert!(along, "{path:?}");
    }

    #[cfg(feature = "bevy")]
    #[test]
    fn a_settlement_spawns_with_its_ways_on_entities_of_their_own() {
        use bevy_ecs::prelude::*;
        crate::estate::scoped(Estate::rows(), || {
            let mut world = World::new();
            crate::settlement::spawn(&mut world);
            let field = town("long-field-village");
            let mut settled = world.query::<(Entity, &crate::settlement::Settlement, &Streets)>();
            let (entity, _, streets) = settled
                .iter(&world)
                .find(|(_, settlement, _)| settlement.town == field)
                .expect("Long Field is spawned with its ways");
            let ways: Vec<Way> = streets
                .iter()
                .map(|street| world.get::<Street>(street).unwrap().way)
                .collect();
            assert_eq!(ways, row_ways(row(field)).collect::<Vec<_>>());
            for street in streets.iter() {
                assert_eq!(world.get::<OnStreetOf>(street), Some(&OnStreetOf(entity)));
            }
        });
    }

    fn way_of(slug: &str, name: &str) -> WayRef {
        let town = town(slug);
        let way = row_ways(row(town))
            .position(|way| way.name.is_some_and(|named| named.as_str() == name))
            .unwrap_or_else(|| panic!("{slug} has no {name}")) as u16;
        WayRef { town, way }
    }

    fn laid(at: WayRef) -> Way {
        Estate::rows().way(at).unwrap()
    }

    fn half(points: &[(f32, f32)]) -> Line {
        let points: Vec<IVec2> = points
            .iter()
            .map(|(x, y)| IVec2::new((x * 2.0) as i32, (y * 2.0) as i32))
            .collect();
        Line::new(&points).unwrap()
    }

    fn field(name: &str) -> WayRef {
        way_of("long-field-village", name)
    }

    fn with(at: WayRef, change: impl Fn(Way) -> Way) -> WaySwap {
        WaySwap {
            way: at,
            to: Some(change(laid(at))),
        }
    }

    fn added(town: Town, past: u16, way: Way) -> WaySwap {
        let own = row_ways(row(town)).count() as u16;
        WaySwap {
            way: WayRef {
                town,
                way: own + past,
            },
            to: Some(way),
        }
    }

    fn east_lane() -> Way {
        Way {
            kind: WayKind::Lane,
            paving: Paving::Earth,
            wide: 2,
            line: half(&[(2.0, 30.0), (2.0, 42.0)]),
            name: Some(Name::new("East Lane")),
        }
    }

    /// Long Field's ways changed every way a way can be, each checked and
    /// made in turn: re-paved, renamed, widened, narrowed, re-routed, added
    /// and taken up.
    fn long_field_relaid() -> Vec<WaySwap> {
        let field_town = town("long-field-village");
        vec![
            with(field("the store alley"), |way| Way {
                paving: Paving::Cobble,
                name: Some(Name::new("Bread Lane")),
                wide: 3,
                ..way
            }),
            with(field("the cottage lane"), |way| Way { wide: 6, ..way }),
            with(field("the townhouse alley"), |way| Way {
                line: half(&[(-21.0, 36.0), (-21.0, 39.0), (-24.0, 39.0), (-21.0, 42.0)]),
                ..way
            }),
            added(field_town, 0, east_lane()),
            added(
                field_town,
                1,
                Way {
                    kind: WayKind::Square,
                    paving: Paving::Cobble,
                    wide: 0,
                    line: half(&[(-3.0, 30.0), (5.0, 30.0), (5.0, 40.0), (-3.0, 40.0)]),
                    name: Some(Name::new("the east green")),
                },
            ),
            WaySwap {
                way: field("the inn's forecourt"),
                to: None,
            },
        ]
    }

    fn laid_pieces(town: Town) -> Vec<(String, IVec2)> {
        let mut laid: Vec<(String, IVec2)> = row(town)
            .laid_up_in(&crate::estate::current())
            .into_iter()
            .map(|(piece, at, _)| (piece.to_string(), at.floor().as_ivec2()))
            .collect();
        laid.sort_by_key(|(piece, at)| (at.y, at.x, piece.clone()));
        laid
    }

    #[test]
    fn a_way_is_relaid_every_way_and_undone_back_to_its_row() {
        let field_town = town("long-field-village");
        crate::estate::scoped(Estate::rows(), || {
            let rows_laid = laid_pieces(field_town);
            let rows_graph = Graph::of(field_town, &Estate::rows());
            for swap in long_field_relaid() {
                assert_eq!(crate::estate::current().check_way(swap), Ok(()), "{swap:?}");
                crate::estate::change_way(swap);
                let graph = graph(field_town);
                let (cost, _) = graph.reached(&[(0, 0)]);
                let cut: Vec<(Node, Vec<(u32, u32)>)> = graph
                    .nodes
                    .iter()
                    .enumerate()
                    .filter(|(at, _)| cost[*at] == u32::MAX)
                    .map(|(at, node)| (*node, graph.links[at].clone()))
                    .collect();
                assert!(cut.is_empty(), "after {swap:?}: {cut:?}");
            }
            let estate = crate::estate::current();
            let alley = estate.way(field("the store alley")).unwrap();
            assert_eq!(alley.name.unwrap().as_str(), "Bread Lane");
            let laid = laid_pieces(field_town);
            let built = estate.footprints(row(field_town));
            let under = |tile: &IVec2| {
                built.iter().any(|(corner, size)| {
                    tile.cmpge(*corner).all() && tile.cmplt(*corner + *size).all()
                })
            };
            for tile in alley.tiles().into_iter().filter(|tile| !under(tile)) {
                assert!(laid.contains(&("cobble".to_string(), tile)), "{tile}");
            }
            assert_eq!(alley.tiles().len(), 3 * 25);
            let grounds = estate.grounds(row(field_town));
            assert!(
                grounds
                    .iter()
                    .any(|ground| ground.name.as_deref() == Some("East Lane"))
            );
            assert!(
                !grounds
                    .iter()
                    .any(|ground| ground.name.as_deref() == Some("the inn's forecourt"))
            );
            let ways = estate.ways(field_town);
            assert_eq!(ways.len(), row_ways(row(field_town)).count() + 1);
            let reached = graph(field_town).doors_reached();
            assert_eq!(reached.len(), rows_graph.doors_reached().len());

            for swap in estate.way_swaps() {
                crate::estate::change_way(WaySwap::undoing(swap.way));
            }
            assert!(crate::estate::current().way_swaps().is_empty());
            assert_eq!(laid_pieces(field_town), rows_laid);
            assert_eq!(
                crate::estate::current().grounds(row(field_town)).as_ref(),
                row(field_town).grounds.as_slice()
            );
            let back = graph(field_town);
            assert_eq!(
                (&back.nodes, &back.segments),
                (&rows_graph.nodes, &rows_graph.segments)
            );
        });
    }

    /// What would cut through a building, a wall or a garden, flood, leave
    /// the site, run on the highway, or strand a door is refused, and
    /// asking changes nothing.
    #[test]
    fn a_way_that_cuts_strands_or_floods_is_refused() {
        let estate = Estate::rows();
        let city = town("rareford");
        let field_town = town("long-field-village");
        let refused = |swap: WaySwap| estate.check_way(swap).unwrap_err();
        assert_eq!(
            refused(with(field("the store alley"), |way| Way {
                line: half(&[(-25.0, 9.0), (-25.0, 28.0)]),
                ..way
            })),
            WayRefused::Cuts(IVec2::new(-26, 22), Cut::Building)
        );
        assert_eq!(
            refused(added(
                city,
                0,
                Way {
                    kind: WayKind::Lane,
                    paving: Paving::Earth,
                    wide: 2,
                    line: half(&[(65.5, 120.0), (65.5, 135.0)]),
                    name: None,
                }
            )),
            WayRefused::Cuts(IVec2::new(64, 125), Cut::Wall)
        );
        assert_eq!(
            refused(with(field("the cottage lane"), |way| Way {
                wide: 2,
                line: half(&[(-39.5, 7.0), (-39.5, 20.0)]),
                ..way
            })),
            WayRefused::Cuts(IVec2::new(-41, 7), Cut::Garden)
        );
        assert_eq!(
            refused(with(way_of("rareford", "the river bridge"), |way| Way {
                line: half(&[(128.5, 97.0), (128.5, 119.0)]),
                ..way
            })),
            WayRefused::Bridge
        );
        assert_eq!(
            refused(added(
                city,
                0,
                Way {
                    kind: WayKind::Lane,
                    paving: Paving::Earth,
                    wide: 1,
                    line: half(&[(70.5, 111.0), (70.5, 116.0)]),
                    name: None,
                }
            )),
            WayRefused::Water(IVec2::new(70, 111))
        );
        let onto = refused(with(field("the way in"), |way| Way {
            line: half(&[(-23.0, 2.0), (-23.0, -12.0)]),
            ..way
        }));
        assert!(matches!(onto, WayRefused::Highway(_)), "{onto:?}");
        let off = refused(with(field("the way in"), |way| Way {
            line: half(&[(-39.0, 2.0), (-55.0, 2.0)]),
            ..way
        }));
        assert!(matches!(off, WayRefused::OffSite(_)), "{off:?}");
        assert_eq!(
            refused(with(field("behind the inn"), |way| Way { wide: 1, ..way })),
            WayRefused::Splits
        );
        let tower = crate::settlement::standing()
            .find(|house| house.settlement.slug == "rareford" && house.lot.id == "tower_nw")
            .expect("rareford's north-west tower")
            .house;
        assert_eq!(
            refused(WaySwap {
                way: way_of("rareford", "the bailey"),
                to: None
            }),
            WayRefused::Stranded(tower)
        );
        assert!(matches!(
            refused(WaySwap {
                way: field("Church Lane"),
                to: None
            }),
            WayRefused::Gate(_)
        ));
        assert!(matches!(
            refused(with(field("the store alley"), |way| Way { wide: 0, ..way })),
            WayRefused::Shape(_)
        ));
        assert!(matches!(
            refused(with(field("the store alley"), |way| Way {
                paving: Paving::Deck,
                ..way
            })),
            WayRefused::Shape(_)
        ));
        let past = WaySwap {
            way: WayRef {
                town: field_town,
                way: row_ways(row(field_town)).count() as u16 + 3,
            },
            to: None,
        };
        assert_eq!(refused(past), WayRefused::NoWay(past.way));
        assert!(matches!(
            refused(WaySwap {
                way: WayRef {
                    town: Town::Region(IVec2::ZERO),
                    way: 0
                },
                to: None
            }),
            WayRefused::NoTown(_)
        ));
        assert!(estate.stamp().is_rows());
    }

    #[test]
    fn a_way_swap_is_read_as_a_dev_writes_it() {
        let swaps = WaySwap::parse(
            "long-field-village/way:the_store_alley=cobble+wide:3+name:Bread_Lane;\
             long-field-village/way:the_inn's_forecourt=-;\
             long-field-village/way:13=lane+wide:2+route:2,30/2,42+name:East_Lane",
        )
        .unwrap();
        assert_eq!(
            swaps,
            [
                long_field_relaid()[0],
                long_field_relaid()[5],
                WaySwap {
                    way: WayRef {
                        town: town("long-field-village"),
                        way: 13
                    },
                    to: Some(east_lane()),
                },
            ]
        );
        assert!(WaySwap::parse("long-field-village/way:nowhere=cobble").is_err());
        assert!(WaySwap::parse("long-field-village/way:14=cobble").is_err());
        let (lots, ways) =
            parse_all("long-field-village/inn=bakery; long-field-village/way:the_store_alley=-")
                .unwrap();
        assert_eq!((lots.len(), ways.len()), (1, 1));
    }

    #[cfg(feature = "bevy")]
    fn an_end(authority: bool) -> bevy_app::App {
        use bevy_ecs::prelude::*;
        use bevy_ecs::schedule::SingleThreadedExecutor;
        let mut app = bevy_app::App::new();
        app.add_plugins(crate::estate::EstatePlugin)
            .add_systems(bevy_app::Startup, crate::settlement::spawn);
        if authority {
            app.add_systems(
                bevy_app::Update,
                crate::estate::rebuild_ways.before(crate::estate::Following),
            );
        }
        app.edit_schedule(bevy_app::Update, |schedule| {
            schedule.set_executor(SingleThreadedExecutor::new());
        });
        app.update();
        app
    }

    #[cfg(feature = "bevy")]
    fn streets_of(
        app: &mut bevy_app::App,
        town: Town,
    ) -> Vec<(bevy_ecs::entity::Entity, u16, Way)> {
        let mut streets: Vec<(bevy_ecs::entity::Entity, u16, Way)> = app
            .world_mut()
            .query::<(bevy_ecs::entity::Entity, &Street)>()
            .iter(app.world())
            .filter(|(_, street)| street.at.town == town)
            .map(|(entity, street)| (entity, street.at.way, street.way))
            .collect();
        streets.sort_by_key(|(_, way, _)| *way);
        streets
    }

    #[cfg(feature = "bevy")]
    fn ask_way(app: &mut bevy_app::App, swap: WaySwap) {
        app.world_mut()
            .write_message(crate::estate::RebuildWay(swap));
        app.update();
    }

    /// Asked, a way swap is checked, made a `WaySwapped`, followed into the
    /// estate and the town's `Street` entities, and said with what it
    /// touched; one that does not fit is refused; asked back to the rows,
    /// all of it is undone.
    #[cfg(feature = "bevy")]
    #[test]
    fn a_way_swap_asked_is_made_followed_said_and_undone() {
        use crate::estate::{WayRebuilt, WayRefusal, WaySwapped};
        use bevy_ecs::prelude::*;
        let field_town = town("long-field-village");
        crate::estate::scoped(Estate::rows(), || {
            let mut app = an_end(true);
            let rows = streets_of(&mut app, field_town);
            let relaid = long_field_relaid();
            let mut said: Vec<WayRebuilt> = Vec::new();
            for swap in &relaid {
                ask_way(&mut app, *swap);
                said.extend(
                    app.world_mut()
                        .resource_mut::<Messages<WayRebuilt>>()
                        .drain(),
                );
            }
            let made: Vec<WaySwapped> = app
                .world_mut()
                .query::<&WaySwapped>()
                .iter(app.world())
                .copied()
                .collect();
            assert_eq!(made.len(), relaid.len());
            assert_eq!(said.len(), relaid.len());
            let now = streets_of(&mut app, field_town);
            let alley = field("the store alley").way;
            let (kept, _, way) = now.iter().find(|(_, at, _)| *at == alley).unwrap();
            assert_eq!(
                *kept,
                rows.iter().find(|(_, at, _)| *at == alley).unwrap().0
            );
            assert_eq!(way.paving, Paving::Cobble);
            assert!(
                !now.iter()
                    .any(|(_, at, _)| *at == field("the inn's forecourt").way)
            );
            assert_eq!(now.len(), rows.len() + 1);
            let church = field("Church Lane");
            ask_way(
                &mut app,
                WaySwap {
                    way: church,
                    to: None,
                },
            );
            let refused: Vec<WayRefusal> = app
                .world_mut()
                .resource_mut::<Messages<WayRefusal>>()
                .drain()
                .collect();
            assert!(matches!(
                refused[..],
                [WayRefusal {
                    why: WayRefused::Gate(_),
                    ..
                }]
            ));

            for swap in relaid.iter().rev() {
                ask_way(&mut app, WaySwap::undoing(swap.way));
            }
            assert_eq!(
                app.world_mut()
                    .query::<&WaySwapped>()
                    .iter(app.world())
                    .count(),
                0
            );
            assert!(crate::estate::current().way_swaps().is_empty());
            let back: Vec<(u16, Way)> = streets_of(&mut app, field_town)
                .into_iter()
                .map(|(_, at, way)| (at, way))
                .collect();
            let rows: Vec<(u16, Way)> = rows.into_iter().map(|(_, at, way)| (at, way)).collect();
            assert_eq!(back, rows);
        });
    }

    /// The server lays ways again and a client is sent only its
    /// `WaySwapped`s: the two stand the same streets, lay the same ground,
    /// cover the same tiles and walk the same graph.
    #[cfg(feature = "bevy")]
    #[test]
    fn a_client_sent_the_servers_way_swaps_lays_what_the_server_does() {
        use crate::estate::WaySwapped;
        let field_town = town("long-field-village");
        let probe = move |app: &mut bevy_app::App| {
            let streets: Vec<(u16, Way)> = streets_of(app, field_town)
                .into_iter()
                .map(|(_, at, way)| (at, way))
                .collect();
            let field = row(field_town);
            let covered: Vec<bool> = (field.origin.y..field.origin.y + field.extent.y)
                .flat_map(|y| {
                    (field.origin.x..field.origin.x + field.extent.x).map(move |x| IVec2::new(x, y))
                })
                .map(crate::structures::covers)
                .collect();
            let graph = graph(field_town);
            (
                streets,
                laid_pieces(field_town),
                covered,
                graph.nodes.clone(),
                graph.segments.clone(),
            )
        };
        let (sent, server) = std::thread::spawn(move || {
            crate::estate::scoped(Estate::rows(), || {
                let mut app = an_end(true);
                for swap in long_field_relaid() {
                    ask_way(&mut app, swap);
                }
                let sent: Vec<WaySwapped> = app
                    .world_mut()
                    .query::<&WaySwapped>()
                    .iter(app.world())
                    .copied()
                    .collect();
                (sent, probe(&mut app))
            })
        })
        .join()
        .unwrap();
        assert_eq!(sent.len(), long_field_relaid().len());
        let client = std::thread::spawn(move || {
            crate::estate::scoped(Estate::rows(), || {
                let mut app = an_end(false);
                for swapped in sent {
                    app.world_mut().spawn(swapped);
                }
                app.update();
                probe(&mut app)
            })
        })
        .join()
        .unwrap();
        assert_eq!(client, server);
        let rows = std::thread::spawn(move || {
            crate::estate::scoped(Estate::rows(), || probe(&mut an_end(false)))
        })
        .join()
        .unwrap();
        assert_ne!(client.1, rows.1);
    }

    fn tile_middle(tile: IVec2) -> Vec2 {
        (tile.as_vec2() + Vec2::splat(0.5)) * TILE_SIZE as f32
    }

    /// Walked from waypoint to waypoint, the way from `from` to `to`.
    fn led(from: Vec2, to: Vec2) -> Vec<Vec2> {
        let mut at = from;
        let mut been = vec![at];
        while let Some(next) = waypoint(at, to) {
            assert!(been.len() < 64, "led round in circles: {been:?}");
            at = next;
            been.push(at);
        }
        been
    }

    /// From the way into Long Field to the smithy at the far end of Church
    /// Lane, a walker is led along the lanes rather than across the field,
    /// every step of it on a way or at a door, and let go once on the
    /// smithy's own lane.
    #[test]
    fn a_walker_is_led_along_the_streets_between_doors() {
        let field_town = town("long-field-village");
        let graph = Graph::of(field_town, &Estate::rows());
        let smithy = graph
            .nodes
            .iter()
            .find(|node| node.joins == Joins::Door { house: 9, door: 0 })
            .unwrap();
        let from = tile_middle(IVec2::new(-33, 0));
        let walk = led(from, smithy.at());
        assert!(walk.len() > 2, "{walk:?}");
        for at in &walk[1..] {
            let tile = world_to_tile(*at);
            assert!(
                graph.owner.contains_key(&tile) || graph.nodes.iter().any(|node| node.tile == tile),
                "{tile} is off the ways"
            );
        }
        assert!(waypoint(tile_middle(IVec2::new(-100, -100)), smithy.at()).is_none());
        assert!(waypoint(from, from + Vec2::X * TILE_SIZE as f32 * 3.0).is_none());
    }

    /// In from the south road, over the river bridge and along the quay, a
    /// walker goes in at a door of the south gatehouse and out at another
    /// onto Wall Street, and up the High Street to the market square.
    #[test]
    fn a_walled_citys_streets_join_through_its_gatehouse() {
        let rareford = town("rareford");
        let graph = Graph::of(rareford, &Estate::rows());
        let city = row(rareford);
        let gate = graph.find(Joins::Gate(0)).unwrap();
        let square = row_ways(city)
            .position(|way| {
                way.name
                    .is_some_and(|name| name.as_str() == "the market square")
            })
            .unwrap() as u16;
        let square = graph.find(Joins::Square(square)).unwrap();
        let path = graph
            .walk(
                graph.nodes[gate as usize].tile,
                graph.nodes[square as usize].tile,
            )
            .unwrap();
        let gatehouse = Estate::rows()
            .standing()
            .iter()
            .find(|house| house.settlement.id == city.id && house.lot.id == "south_gate")
            .unwrap()
            .house;
        let through: Vec<Joins> = path
            .iter()
            .map(|node| graph.nodes[*node as usize].joins)
            .filter(|joins| matches!(joins, Joins::Door { house, .. } if *house == gatehouse))
            .collect();
        assert!(through.len() >= 2, "{path:?}");
        let along = |name: &str| {
            let way = row_ways(city)
                .position(|way| way.name.is_some_and(|named| named.as_str() == name))
                .unwrap() as u16;
            path.windows(2).any(|pair| {
                graph.segments.iter().any(|segment| {
                    segment.way == Some(way)
                        && [segment.from, segment.to].contains(&pair[0])
                        && [segment.from, segment.to].contains(&pair[1])
                })
            })
        };
        for name in ["the river bridge", "the quay", "High Street"] {
            assert!(along(name), "not along {name}: {path:?}");
        }
    }

    /// Every thread leads a walker the same way.
    #[test]
    fn a_walker_is_led_alike_everywhere() {
        let from = tile_middle(IVec2::new(-33, 0));
        let to = tile_middle(IVec2::new(-4, 31));
        let there = std::thread::spawn(move || led(from, to)).join().unwrap();
        assert_eq!(led(from, to), there);
    }

    /// The street graph of Long Field and of Rareford drawn over their
    /// ground, side by side, to `RAREICON_STREET_MAP`: ways by kind, what is
    /// built in grey, the highway in red, segments along ways in black and
    /// across open ground or through a building in orange, and nodes -- a
    /// meeting white, a square yellow, a door red, a settlement door magenta.
    #[test]
    #[ignore]
    fn the_street_graph_drawn() {
        let Ok(to) = std::env::var("RAREICON_STREET_MAP") else {
            return;
        };
        const PX: i32 = 5;
        const MARGIN: i32 = 8;
        let towns = [town("long-field-village"), town("rareford")];
        let estate = Estate::rows();
        let sizes: Vec<IVec2> = towns
            .iter()
            .map(|town| row(*town).extent + IVec2::splat(MARGIN * 2))
            .collect();
        let width = sizes.iter().map(|size| size.x).sum::<i32>() * PX;
        let height = sizes.iter().map(|size| size.y).max().unwrap() * PX;
        let mut rgb: Vec<u8> = [36u8, 40, 34].repeat((width * height) as usize);
        let mut put = |x: i32, y: i32, colour: [u8; 3]| {
            if (0..width).contains(&x) && (0..height).contains(&y) {
                let at = ((y * width + x) * 3) as usize;
                rgb[at..at + 3].copy_from_slice(&colour);
            }
        };
        let mut left = 0;
        for (town, size) in towns.iter().zip(&sizes) {
            let city = row(*town);
            let graph = Graph::of(*town, &estate);
            let low = city.origin - IVec2::splat(MARGIN);
            let grounds = estate.grounds(city);
            let houses: Vec<(u16, IVec2, &'static Plan)> = estate
                .standing()
                .iter()
                .filter(|house| house.at.town == *town)
                .map(|house| (house.house, house.lot.corner, house.plan))
                .collect();
            let blocked = Blocked::of(city, &grounds, &houses);
            let pixel = |tile: Vec2| {
                let at = (tile - low.as_vec2()) * PX as f32;
                (left + at.x as i32, height - 1 - at.y as i32)
            };
            for ty in 0..size.y {
                for tx in 0..size.x {
                    let tile = low + IVec2::new(tx, ty);
                    let middle = tile.as_vec2() + Vec2::splat(0.5);
                    let way = graph
                        .owner
                        .get(&tile)
                        .map(|slots| graph.ways[usize::from(slots[0])].1);
                    let colour = match (blocked.built.get(&tile), way) {
                        (Some(Cut::Wall), _) => [70, 66, 62],
                        (Some(Cut::Building), _) => [120, 112, 104],
                        (None, Some(way)) => match way.kind {
                            WayKind::Street => [214, 190, 140],
                            WayKind::Lane => [170, 130, 84],
                            WayKind::Alley => [130, 96, 60],
                            WayKind::Square => [205, 205, 196],
                            WayKind::Bridge => [150, 104, 62],
                        },
                        _ if blocked.wet(tile) => [64, 104, 170],
                        _ if blocked.garden(tile) => [96, 140, 70],
                        _ if crate::settle::road_at(middle) > 0.0 => [168, 52, 40],
                        _ => [124, 160, 92],
                    };
                    let (x, y) = pixel(tile.as_vec2());
                    for dy in 0..PX {
                        for dx in 0..PX {
                            put(x + dx, y - dy, colour);
                        }
                    }
                }
            }
            for segment in &graph.segments {
                let (a, b) = (
                    graph.nodes[segment.from as usize],
                    graph.nodes[segment.to as usize],
                );
                let colour = match segment.way {
                    Some(_) => [20, 20, 20],
                    None => [235, 140, 20],
                };
                let (a, b) = (
                    a.tile.as_vec2() + Vec2::splat(0.5),
                    b.tile.as_vec2() + Vec2::splat(0.5),
                );
                let steps = (a.distance(b) * PX as f32).ceil().max(1.0) as i32;
                for step in 0..=steps {
                    let (x, y) = pixel(a.lerp(b, step as f32 / steps as f32));
                    put(x, y, colour);
                }
            }
            for node in &graph.nodes {
                let colour = match node.joins {
                    Joins::Meet(..) => [255, 255, 255],
                    Joins::Square(_) => [250, 220, 40],
                    Joins::Spur(_) => [235, 140, 20],
                    Joins::Door { .. } => [220, 30, 30],
                    Joins::Gate(_) => [230, 40, 230],
                };
                let reach = if matches!(node.joins, Joins::Gate(_) | Joins::Square(_)) {
                    3
                } else {
                    1
                };
                let (x, y) = pixel(node.tile.as_vec2() + Vec2::splat(0.5));
                for dy in -reach..=reach {
                    for dx in -reach..=reach {
                        put(x + dx, y + dy, colour);
                    }
                }
            }
            left += size.x * PX;
        }
        std::fs::write(&to, crate::png::encode(width as u32, height as u32, &rgb)).unwrap();
    }
}
