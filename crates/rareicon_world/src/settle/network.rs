//! The ways between places, as a medieval country has them: highways from
//! town to town, and roads and lanes forking off them to whatever lies aside.
//!
//! Regions are grouped into [`PROVINCE`]-square provinces. A province's
//! biggest place is its hub, and a highway joins each hub to its neighbours'.
//! Every other place in a province joins the net by the shortest way to what
//! is already built there, biggest first, so a hamlet's lane forks off the
//! village road it is near and the road off the highway. A way ends at a
//! place's door and never crosses a place: past the door it is the place's
//! own street.
//!
//! Everything is a function of the places in a province and its neighbours
//! and of the ground, so a province's ways are worked out wherever they are
//! asked for, alike, and never sent.

use std::cell::{Cell, RefCell};
use std::cmp::Reverse;
use std::collections::{BinaryHeap, HashMap, HashSet};
use std::sync::Arc;

use dashmap::DashMap;
use dashmap::try_result::TryResult;
use once_cell::race::OnceBox;

use bevy_math::{IVec2, Vec2};

use super::{REGION, Road, gate_tile, node, region_of, under_gate};
use crate::bridge::{Carries, KindId, Span};
use crate::chunk::TILE_SIZE;
use crate::coast::is_sea;
use crate::gates::POSTS;
use crate::generated::{blind, site_as_made};
use crate::height::level_value;
use crate::noise::{field, hash, unit};
use crate::settle_gen::{Tier, tier_of};
use crate::settlement::{Lay, SettlementRow, settlements};
use crate::terrain::is_water;

/// Regions along each side of a province: a highway every few screens' walk,
/// and room in each for a handful of places to fork off it.
pub const PROVINCE: i32 = 3;

/// Tiles along each side of a routing cell. A road is wider than a lane of
/// cells, and its corners are rounded after, so a coarser grid only costs
/// detail nobody would see.
const CELL: i32 = 4;

/// How far outside a place's edge its door's roads meet, in tiles.
const FRONT: f32 = 3.0;

/// How far inside a generated place's edge its road ends: far enough in for
/// its way-in lane to find it, which is looked for inside the site alone.
const INSET: f32 = 2.0;

/// Tiles round a place's site that a way keeps off as if they were in it.
const KEEP_CLEAR: f32 = 6.0;

/// Tiles of room round what a search is between, past which a way does not
/// go looking for a way round.
const ROOM: i32 = 96;

/// What a step into a cell costs, before the ground is asked.
const BASE: u32 = 10;
/// The most the slow bump adds, so a way wanders rather than rules.
const BUMP: f32 = 8.0;
const BUMP_SCALE: f32 = 48.0;
const BUMP_OFFSET: Vec2 = Vec2::new(-377.1, 913.7);
/// What a step is reckoned to cost on the way to a point: a cell's cost with
/// an average bump, so a search heads for its end rather than spreading out
/// evenly round where it started.
const AIM: u32 = BASE + 4;
/// Water is crossed by a bridge or gone round; this is only what keeps a
/// search that has nothing else from failing. Water in a cell itself is
/// dearer than a place, and water only near it cheaper.
const WET: u32 = 6_000;
const DAMP: u32 = 1_500;
/// What raising a bridge costs over walking its length, in cells: a deck is
/// priced as the ground, so a way bridges water it would otherwise go well
/// round, and goes a little round rather than bridge the tip of a pond.
const RAISE: u32 = 2;
/// Dry tiles a deck runs on past the water at each end, onto its abutment.
const FOOTING: i32 = 1;
/// Tiles of straight approach a way keeps before a deck, so rounding the
/// corner before it never bends the deck.
const APPROACH: f32 = 2.0;
/// What turning onto a deck from the cell before it, or off one onto the
/// cell after, costs on top of the step: a few cells' way round.
const TURN_AT_DECK: u32 = 600;
/// Tiles round a cell that must be dry for it to be: a way's line strays up
/// to half a cell off the cells it was routed through.
const DRY_BY: i32 = 2;
/// Tiles round a cell within which water makes it dearer: a way is wider
/// than its line, and keeps off a bank where it can.
const SHORE_BY: i32 = 4;
const SHORE: u32 = 30;
/// Inside a place or under a gate's rock: never, while there is a way round.
const INSIDE: u32 = 3_000;
/// A climb between levels, on top of the step: a cutting is a way up where it
/// saves going round, not where the straight line happens to run.
const CLIMB: u32 = 800;

/// Cells a way is pulled straight across at most at once.
const PULL: usize = 48;

/// Tiles over which a corner is rounded, at most.
const ROUND: f32 = 5.0;

/// Chance of a highway north to the next province. Every one east is built,
/// so each row of provinces is one line; these tie the rows together.
const NORTH: f32 = 0.5;
/// Columns in which at least one highway north is always built, so two rows
/// are never joined only a long way round.
const TIE_EVERY: i32 = 3;

const NORTH_SALT: IVec2 = IVec2::new(31_337, 8_191);
const TIE: IVec2 = IVec2::new(-12_289, -49_157);

/// Provinces, trunks and cells a thread keeps before starting again.
const REMEMBERED: usize = 1_024;
const CELLS_REMEMBERED: usize = 1 << 20;

/// How much a way carries, which is how wide it is built.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Grade {
    /// Out to a hamlet.
    Lane,
    /// Out to a village.
    Road,
    /// Between towns, and out to a town, a city or a gate.
    Highway,
}

impl Grade {
    /// How far either side of its line a way of this grade reaches, in tiles.
    pub fn half_width(self) -> f32 {
        match self {
            Grade::Lane => 1.0,
            Grade::Road => 1.5,
            Grade::Highway => 2.25,
        }
    }

    /// Tiles across a bridge that carries it: the whole of its width.
    pub fn deck_width(self) -> u8 {
        2 * self.half_width().ceil() as u8
    }

    /// What a bridge built for it carries.
    pub fn carries(self) -> Carries {
        match self {
            Grade::Lane => Carries::Lane,
            Grade::Road => Carries::Road,
            Grade::Highway => Carries::Highway,
        }
    }
}

/// What a way goes to, smallest first: the order a province's hub is chosen
/// by, and its places joined in.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum What {
    /// Ways meet here and nobody lives: a province with no place in it.
    Crossroads,
    /// A generated hamlet.
    Hamlet,
    /// A generated village.
    Village,
    /// A portal gate.
    Gate,
    /// A generated town.
    Town,
    /// A generated city.
    City,
    /// A settlement written by hand.
    Baked,
}

impl What {
    fn of(tier: Tier) -> What {
        match tier {
            Tier::Hamlet => What::Hamlet,
            Tier::Village => What::Village,
            Tier::Town => What::Town,
            Tier::City => What::City,
        }
    }

    fn generated(self) -> bool {
        matches!(self, What::Hamlet | What::Village | What::Town | What::City)
    }

    /// The grade of the way out to it.
    pub fn grade(self) -> Grade {
        match self {
            What::Crossroads | What::Hamlet => Grade::Lane,
            What::Village => Grade::Road,
            What::Gate | What::Town | What::City | What::Baked => Grade::Highway,
        }
    }
}

/// Where ways go into a place.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Door {
    /// Where its ways end, in tiles: on a baked place's edge, a little inside
    /// a generated one's, where a gate's traveller arrives.
    pub at: Vec2,
    /// Out of the place, one tile.
    pub out: IVec2,
    /// Outside, where the ways serving it meet.
    pub front: Vec2,
}

/// A place a way goes to.
#[derive(Clone, Debug, PartialEq)]
pub struct Stop {
    /// What it is.
    pub what: What,
    /// The region it belongs to: a generated place's own, the one a baked
    /// place's middle is in, the one a gate's traveller arrives in.
    pub region: IVec2,
    /// Its site's south-west tile, and the tile past its north-east one; one
    /// tile for a gate or a crossroads.
    pub low: IVec2,
    /// See [`Self::low`].
    pub high: IVec2,
    /// Its doors. A generated place has one, on the side toward the net.
    pub doors: Vec<Door>,
}

impl Stop {
    /// The middle of its site, in tiles.
    pub fn centre(&self) -> Vec2 {
        (self.low + self.high).as_vec2() / 2.0
    }

    /// Whether `at` is inside its site.
    pub fn holds(&self, at: Vec2) -> bool {
        at.cmpge(self.low.as_vec2()).all() && at.cmplt(self.high.as_vec2()).all()
    }
}

/// A province and what was worked out for it.
struct Province {
    stops: Vec<Stop>,
    roads: Arc<[Road]>,
}

/// A routing cell's cost to step into and its rough level.
#[derive(Clone, Copy)]
struct Ground {
    cost: u16,
    level: i8,
    wet: bool,
    inside: bool,
    /// Under the sea, which no way wades or bridges.
    sea: bool,
}

/// A kept site's bounds and tier.
type Site = (IVec2, IVec2, Tier);

/// A highway by the province it leaves and whether it goes north.
type Trunk = (IVec2, bool);

thread_local! {
    static KEPT: RefCell<HashMap<IVec2, Option<Site>>> = RefCell::new(HashMap::new());
    static STOPS: RefCell<HashMap<IVec2, Arc<[Stop]>>> = RefCell::new(HashMap::new());
    static HUBS: RefCell<HashMap<IVec2, Stop>> = RefCell::new(HashMap::new());
    static TRUNKS: RefCell<HashMap<Trunk, Option<Arc<Road>>>> = RefCell::new(HashMap::new());
    static PROVINCES: RefCell<HashMap<IVec2, Arc<Province>>> = RefCell::new(HashMap::new());
    static CELLS: RefCell<HashMap<IVec2, Ground>> = RefCell::new(HashMap::new());
}

fn remember<K: std::hash::Hash + Eq, V>(
    memo: &'static std::thread::LocalKey<RefCell<HashMap<K, V>>>,
    most: usize,
    key: K,
    value: V,
) {
    memo.with_borrow_mut(|memo| {
        if memo.len() >= most {
            memo.clear();
        }
        memo.insert(key, value);
    });
}

/// What every thread has worked out, so a province is routed once a process
/// rather than once a thread: a thread's own memo is asked first, and this
/// only on a miss.
type Store<K, V> = OnceBox<DashMap<K, V>>;

static SHARED_PROVINCES: Store<IVec2, Arc<Province>> = OnceBox::new();
static SHARED_TRUNKS: Store<Trunk, Option<Arc<Road>>> = OnceBox::new();
static SHARED_KEPT: Store<IVec2, Option<Site>> = OnceBox::new();
static SHARED_STOPS: Store<IVec2, Arc<[Stop]>> = OnceBox::new();
static SHARED_HUBS: Store<IVec2, Stop> = OnceBox::new();
static SHARED_CELLS: Store<IVec2, Ground> = OnceBox::new();

fn store<K: std::hash::Hash + Eq, V>(store: &Store<K, V>) -> &DashMap<K, V> {
    store.get_or_init(|| Box::new(DashMap::new()))
}

/// Tries at a busy shard before going without it: a shard is held only for
/// an insert, and the frame may not wait on a lock at all.
const TRIES: usize = 64;

fn shared<K: std::hash::Hash + Eq, V: Clone>(held: &Store<K, V>, key: K) -> Option<V> {
    let held = store(held);
    for _ in 0..TRIES {
        match held.try_get(&key) {
            TryResult::Present(value) => return Some(value.clone()),
            TryResult::Absent => return None,
            TryResult::Locked => std::thread::yield_now(),
        }
    }
    None
}

/// Kept for every thread. Only a thread building asks this, never a frame,
/// so it may wait on a shard.
fn share<K: std::hash::Hash + Eq, V>(held: &Store<K, V>, key: K, value: V) {
    share_up_to(held, REMEMBERED, key, value);
}

fn share_up_to<K: std::hash::Hash + Eq, V>(held: &Store<K, V>, most: usize, key: K, value: V) {
    let held = store(held);
    if held.len() >= most {
        held.clear();
    }
    held.insert(key, value);
}

/// This thread's memo, then every thread's, and only then `make`: what one
/// thread laying a province worked out of its neighbours, the next one
/// laying a neighbour reads rather than works out again. A building thread's
/// alone, so it may wait on a shard.
fn recall<K: std::hash::Hash + Eq + Copy, V: Clone>(
    memo: &'static std::thread::LocalKey<RefCell<HashMap<K, V>>>,
    held: &Store<K, V>,
    most: usize,
    key: K,
    make: impl FnOnce() -> V,
) -> V {
    if let Some(known) = memo.with_borrow(|memo| memo.get(&key).cloned()) {
        return known;
    }
    let value = shared(held, key).unwrap_or_else(|| {
        let made = make();
        share_up_to(held, most, key, made.clone());
        made
    });
    remember(memo, most, key, value.clone());
    value
}

/// Provinces some thread is laying out. Another thread asking for one does
/// not wait and does not lay it again -- the costliest work in the world,
/// done twice whenever a chunk's job and a streamer met at one province --
/// but goes without it and says so: see [`building_whole`].
static LAYING: OnceBox<DashMap<IVec2, ()>> = OnceBox::new();

/// This thread's hold on laying out a province, let go however it ends.
struct Claim(IVec2);

impl Drop for Claim {
    fn drop(&mut self) {
        store(&LAYING).remove(&self.0);
    }
}

/// This thread's claim to lay the province out, `None` while another thread
/// is. Only a thread building asks, so it may wait on a shard.
fn claim(at: IVec2) -> Option<Claim> {
    store(&LAYING).insert(at, ()).is_none().then_some(Claim(at))
}

/// How far past its own region a place can reach, in tiles: the furthest any
/// tier reaches from its node, less how far inside its square a node stands.
const PAST_REGION: i32 = crate::settle_gen::MOST_REACH - super::NODE_INSET;

/// How far past its own bounds a province's ways can reach, in tiles: a
/// search's room, a place's reach past its region and its front, and a cell
/// and a road's width for the grid and the line.
const SPILL: i32 = ROOM + PAST_REGION + FRONT as i32 + 2 * CELL;

/// Whether any way a province owns could come within `verge` of `at`,
/// asked of its bounds alone: it owns its highways east and north, and
/// nothing it owns strays further than [`SPILL`] past them.
pub fn may_reach(province: IVec2, at: Vec2, verge: f32) -> bool {
    let (low, high) = province_bounds(province);
    let span = PROVINCE * REGION;
    let low = (low - IVec2::splat(SPILL)).as_vec2() - Vec2::splat(verge);
    let high = (high + IVec2::splat(span + SPILL)).as_vec2() + Vec2::splat(verge);
    at.cmpge(low).all() && at.cmplt(high).all()
}

/// Every province whose ways could come within `verge` of `at`. Not only
/// the ones round its own: a highway runs to the far side of the next
/// province where that one's hub stands at its far edge, and on into the one
/// past it by up to [`SPILL`].
pub fn reaching(at: Vec2, verge: f32) -> impl Iterator<Item = IVec2> {
    let span = (PROVINCE * REGION) as f32;
    let back = Vec2::splat(2.0 * span + SPILL as f32 + verge);
    let ahead = Vec2::splat(SPILL as f32 + verge);
    let (low, high) = (
        province_of((at - back).floor().as_ivec2()),
        province_of((at + ahead).floor().as_ivec2()),
    );
    (low.y..=high.y)
        .flat_map(move |y| (low.x..=high.x).map(move |x| IVec2::new(x, y)))
        .filter(move |province| may_reach(*province, at, verge))
}

/// Every memo here thrown away, so a test can ask again from nothing.
#[cfg(test)]
pub(super) fn forget() {
    KEPT.with_borrow_mut(HashMap::clear);
    STOPS.with_borrow_mut(HashMap::clear);
    HUBS.with_borrow_mut(HashMap::clear);
    TRUNKS.with_borrow_mut(HashMap::clear);
    PROVINCES.with_borrow_mut(HashMap::clear);
    CELLS.with_borrow_mut(HashMap::clear);
    store(&SHARED_PROVINCES).clear();
    store(&SHARED_TRUNKS).clear();
    store(&SHARED_KEPT).clear();
    store(&SHARED_STOPS).clear();
    store(&SHARED_HUBS).clear();
    store(&SHARED_CELLS).clear();
}

/// The province a tile is in.
pub fn province_of(tile: IVec2) -> IVec2 {
    region_of(tile).div_euclid(IVec2::splat(PROVINCE))
}

fn province_of_region(region: IVec2) -> IVec2 {
    region.div_euclid(IVec2::splat(PROVINCE))
}

/// The south-west tile of a province, and the tile past its north-east one.
pub fn province_bounds(province: IVec2) -> (IVec2, IVec2) {
    let low = province * PROVINCE * REGION;
    (low, low + IVec2::splat(PROVINCE * REGION))
}

/// A region's kept site as the world was made, as its bounds and tier.
fn kept(region: IVec2) -> Option<Site> {
    recall(&KEPT, &SHARED_KEPT, REMEMBERED * 16, region, || {
        site_as_made(region).map(|site| {
            let (low, high) = site.streets();
            (low, high, site.tier)
        })
    })
}

/// Where a place a province may hold comes from.
#[derive(Clone, Copy)]
enum Source {
    Generated,
    Baked(usize),
    Gate(usize),
}

/// Every place a province could hold, biggest first, ranked before the
/// ground is asked whether a generated one is built: what a place is, and so
/// where it ranks, is a hash, and where it stands is not.
fn candidates(province: IVec2) -> Vec<(What, IVec2, IVec2, Source)> {
    let first = province * PROVINCE;
    let mut found = Vec::new();
    for y in 0..PROVINCE {
        for x in 0..PROVINCE {
            let region = first + IVec2::new(x, y);
            if let Some(tier) = tier_of(region) {
                found.push((What::of(tier), region, region, Source::Generated));
            }
        }
    }
    for (which, row) in settlements().iter().enumerate() {
        let region = region_of(row.origin + row.extent / 2);
        if province_of_region(region) == province {
            found.push((What::Baked, region, row.origin, Source::Baked(which)));
        }
    }
    for which in 0..POSTS.len() {
        let tile = gate_tile(which).floor().as_ivec2();
        if province_of(tile) == province {
            found.push((What::Gate, region_of(tile), tile, Source::Gate(which)));
        }
    }
    found.sort_by_key(|(what, region, low, _)| (Reverse(*what), region.y, region.x, low.y, low.x));
    found
}

/// The place a candidate is, if it is built.
fn stop_of(what: What, region: IVec2, source: Source) -> Option<Stop> {
    match source {
        Source::Generated => kept(region).map(|(low, high, _)| Stop {
            what,
            region,
            low,
            high,
            doors: Vec::new(),
        }),
        Source::Baked(which) => {
            let row = &settlements()[which];
            Some(Stop {
                what,
                region,
                low: row.origin,
                high: row.origin + row.extent,
                doors: baked_doors(row),
            })
        }
        Source::Gate(which) => {
            let at = gate_tile(which);
            let tile = at.floor().as_ivec2();
            Some(Stop {
                what,
                region,
                low: tile,
                high: tile + IVec2::ONE,
                doors: vec![Door {
                    at,
                    out: IVec2::NEG_Y,
                    front: at - Vec2::Y * (FRONT + 1.0),
                }],
            })
        }
    }
}

/// The places in a province, biggest first, a generated one's door not yet
/// chosen: that depends on the net.
fn stops_in(province: IVec2) -> Arc<[Stop]> {
    recall(&STOPS, &SHARED_STOPS, REMEMBERED, province, || {
        let _blind = blind();
        candidates(province)
            .into_iter()
            .filter_map(|(what, region, _, source)| stop_of(what, region, source))
            .collect()
    })
}

/// A baked place's doors: its streets that reach its edge, which are the
/// ways out through its gates; or, with none, its lanes that do. One door
/// for each edge each touches, in the middle of where it touches.
pub(crate) fn baked_doors(row: &SettlementRow) -> Vec<Door> {
    let (low, high) = (row.origin, row.origin + row.extent);
    let doors = |kind: Lay| -> Vec<Door> {
        let mut doors = Vec::new();
        for ground in row.grounds.iter().filter(|ground| ground.kind == kind) {
            let (g_low, g_high) = (ground.low, ground.low + ground.size);
            let across = (g_low.x + g_high.x) as f32 / 2.0;
            let along = (g_low.y + g_high.y) as f32 / 2.0;
            for (touches, at, out) in [
                (
                    g_low.y == low.y,
                    Vec2::new(across, low.y as f32),
                    IVec2::NEG_Y,
                ),
                (
                    g_high.y == high.y,
                    Vec2::new(across, high.y as f32),
                    IVec2::Y,
                ),
                (
                    g_low.x == low.x,
                    Vec2::new(low.x as f32, along),
                    IVec2::NEG_X,
                ),
                (
                    g_high.x == high.x,
                    Vec2::new(high.x as f32, along),
                    IVec2::X,
                ),
            ] {
                if touches {
                    doors.push(Door {
                        at,
                        out,
                        front: at + out.as_vec2() * FRONT,
                    });
                }
            }
        }
        doors
    };
    let streets = doors(Lay::Street);
    let found = if streets.is_empty() {
        doors(Lay::Lane)
    } else {
        streets
    };
    if found.is_empty() {
        let at = Vec2::new((low.x + high.x) as f32 / 2.0, low.y as f32);
        return vec![Door {
            at,
            out: IVec2::NEG_Y,
            front: at - Vec2::Y * FRONT,
        }];
    }
    found
}

/// Tiles a door keeps from its site's corners as it is moved along a side.
const DOOR_CORNER: i32 = 6;

/// The door on a generated place's side `out`, `aside` tiles along it from
/// the middle.
fn side_door(stop: &Stop, out: IVec2, aside: i32) -> Door {
    let half = (stop.high - stop.low).as_vec2() / 2.0;
    let along = IVec2::new(out.y, out.x).as_vec2();
    let edge = stop.centre() + out.as_vec2() * half + along * aside as f32;
    Door {
        at: edge - out.as_vec2() * INSET,
        out,
        front: edge + out.as_vec2() * FRONT,
    }
}

/// Whether a door's way out, and [`DRY_BY`] tiles either side of it, is
/// clear of water.
fn dry_door(door: &Door) -> bool {
    let low = door.at.min(door.front).floor().as_ivec2() - IVec2::splat(DRY_BY);
    let high = door.at.max(door.front).floor().as_ivec2() + IVec2::splat(DRY_BY);
    (low.y..=high.y).all(|y| (low.x..=high.x).all(|x| !is_water(IVec2::new(x, y))))
}

/// A generated place's door toward `toward`: the middle of the side facing
/// it, or the nearest spot along a side, that side first and then the
/// others, whose way out is dry. A stream across a site's edge would
/// otherwise put the door's way out in it, short of anywhere the net could
/// bridge it from.
fn door_toward(stop: &Stop, toward: Vec2) -> Door {
    let facing = facing(toward);
    let mut sides = [IVec2::X, IVec2::Y, IVec2::NEG_X, IVec2::NEG_Y];
    sides.sort_by(|a, b| {
        (*b == facing)
            .cmp(&(*a == facing))
            .then(toward.dot(b.as_vec2()).total_cmp(&toward.dot(a.as_vec2())))
    });
    let size = stop.high - stop.low;
    let candidates = || {
        sides.into_iter().flat_map(move |out| {
            let room = (if out.x != 0 { size.y } else { size.x }) / 2 - DOOR_CORNER;
            std::iter::once(0)
                .chain((1..=room).flat_map(|k| [-k, k]))
                .map(move |aside| side_door(stop, out, aside))
        })
    };
    // Where a place's own ways climb to from its middle, so its road meets it:
    // a door at the foot of the terrace a hamlet stood on, or across a ravine
    // from a village, left it cut off. A hamlet has too few ways to climb a
    // level; a town's streets climb to wherever its door is.
    let climbs = match stop.what {
        What::Hamlet => Some(0),
        What::Village => Some(1),
        _ => None,
    };
    let reached = climbs.map(|climbs| reached_from_middle(stop, climbs));
    let on_its_ground = |door: &Door| {
        reached.as_ref().is_none_or(|reached| {
            [door.at, door.front]
                .iter()
                .all(|at| reached(at.floor().as_ivec2()))
        })
    };
    candidates()
        .find(|door| dry_door(door) && on_its_ground(door))
        .or_else(|| candidates().find(dry_door))
        .unwrap_or_else(|| side_door(stop, facing, 0))
}

/// Whether a tile of a stop's site, or just outside it, can be reached from
/// its middle over dry ground, a level at a time and never more than
/// `climbs` levels from the middle's.
fn reached_from_middle(stop: &Stop, climbs: i32) -> impl Fn(IVec2) -> bool {
    let low = stop.low - IVec2::splat(FRONT.ceil() as i32 + 1);
    let high = stop.high + IVec2::splat(FRONT.ceil() as i32 + 1);
    let level = crate::plateau::bare_level;
    let size = high - low;
    let slot = move |tile: IVec2| {
        let at = tile - low;
        (at.cmpge(IVec2::ZERO).all() && at.cmplt(size).all())
            .then(|| (at.y * size.x + at.x) as usize)
    };
    let mut seen = vec![false; (size.x * size.y) as usize];
    let middle = stop.centre().floor().as_ivec2();
    let home = level(middle);
    let mut frontier = vec![middle];
    if let Some(at) = slot(middle) {
        seen[at] = true;
    }
    while let Some(at) = frontier.pop() {
        for d in [IVec2::X, IVec2::Y, IVec2::NEG_X, IVec2::NEG_Y] {
            let next = at + d;
            let Some(i) = slot(next) else { continue };
            let there = level(next);
            let dry = there >= 0;
            if !seen[i] && dry && (there - home).abs() <= climbs && (there - level(at)).abs() <= 1 {
                seen[i] = true;
                frontier.push(next);
            }
        }
    }
    move |tile| slot(tile).is_some_and(|i| seen[i])
}

/// The side whose outward way is nearest `toward`.
fn facing(toward: Vec2) -> IVec2 {
    if toward.x.abs() >= toward.y.abs() {
        IVec2::new(if toward.x >= 0.0 { 1 } else { -1 }, 0)
    } else {
        IVec2::new(0, if toward.y >= 0.0 { 1 } else { -1 })
    }
}

/// A province's hub: its biggest place, or a crossroads at its middle
/// region's node where it has none. Only its own place is looked for on the
/// ground, since the hubs of a province's neighbours are asked for far more
/// often than everything in them.
pub fn hub(province: IVec2) -> Stop {
    recall(&HUBS, &SHARED_HUBS, REMEMBERED, province, || {
        hub_of(province)
    })
}

fn hub_of(province: IVec2) -> Stop {
    let _blind = blind();
    candidates(province)
        .into_iter()
        .find_map(|(what, region, _, source)| stop_of(what, region, source))
        .unwrap_or_else(|| {
            let region = province * PROVINCE + IVec2::splat(PROVINCE / 2);
            let at = node(region).at;
            let tile = at.floor().as_ivec2();
            Stop {
                what: What::Crossroads,
                region,
                low: tile,
                high: tile + IVec2::ONE,
                doors: vec![Door {
                    at,
                    out: IVec2::Y,
                    front: at,
                }],
            }
        })
}

/// Whether the highway from this province north to the next is built.
fn goes_north(province: IVec2) -> bool {
    if unit(hash(province + NORTH_SALT)) < NORTH {
        return true;
    }
    let block = province.x.div_euclid(TIE_EVERY);
    let tied = hash(IVec2::new(block, province.y) + TIE) % TIE_EVERY as u32;
    province.x.rem_euclid(TIE_EVERY) as u32 == tied
}

/// The provinces a province's hub has a highway to.
pub fn links(province: IVec2) -> Vec<IVec2> {
    let mut linked = vec![province + IVec2::X, province - IVec2::X];
    if goes_north(province) {
        linked.push(province + IVec2::Y);
    }
    if goes_north(province - IVec2::Y) {
        linked.push(province - IVec2::Y);
    }
    linked
}

/// The door a hub's highway toward `toward` leaves by. A generated hub has
/// one, facing the nearest of the provinces it is linked to, and every
/// highway leaves by it;
/// a baked one the door nearest the way it is going.
fn hub_door(province: IVec2, toward: Vec2) -> Door {
    let here = hub(province);
    if here.what.generated() {
        let middle = here.centre();
        let nearest = links(province)
            .into_iter()
            .map(|other| {
                let (low, high) = province_bounds(other);
                (low + high).as_vec2() / 2.0
            })
            .min_by(|a, b| {
                a.distance_squared(middle)
                    .total_cmp(&b.distance_squared(middle))
            })
            .unwrap_or(middle + Vec2::X);
        return door_toward(&here, nearest - middle);
    }
    here.doors
        .iter()
        .copied()
        .min_by(|a, b| {
            a.front
                .distance_squared(toward)
                .total_cmp(&b.front.distance_squared(toward))
        })
        .expect("every stop has a door")
}

/// The highway from a province's hub to its neighbour's east, or north, if
/// it is built. Owned by the province it starts from.
pub(crate) fn trunk(province: IVec2, north: bool) -> Option<Arc<Road>> {
    if let Some(known) = TRUNKS.with_borrow(|trunks| trunks.get(&(province, north)).cloned()) {
        return known;
    }
    if let Some(known) = shared(&SHARED_TRUNKS, (province, north)) {
        remember(&TRUNKS, REMEMBERED, (province, north), known.clone());
        return known;
    }
    let _blind = blind();
    let other = province + if north { IVec2::Y } else { IVec2::X };
    let road = (!north || goes_north(province)).then(|| {
        let from = hub_door(province, hub(other).centre());
        let to = hub_door(other, hub(province).centre());
        let lo = from.front.min(to.front).floor().as_ivec2() - IVec2::splat(ROOM);
        let hi = from.front.max(to.front).ceil().as_ivec2() + IVec2::splat(ROOM);
        let mut grid = Grid::over(lo, hi);
        // A highway north keeps its decks off those of the highways east that leave or reach
        // either of its hubs; those ask nothing of it, so neither waits on the other.
        if north {
            grid.decks = [province, other, province - IVec2::X, other - IVec2::X]
                .into_iter()
                .filter_map(|from| trunk(from, false))
                .flat_map(|road| road.bridges.clone())
                .collect();
        }
        let routed = match grid.route(from.front, &Aim::Point(to.front), Grade::Highway) {
            Some(routed) => routed,
            None if crosses_sea(from.front, to.front) => return None,
            None => Routed {
                points: vec![from.front, to.front],
                bridges: Vec::new(),
            },
        };
        let mut points = vec![from.at];
        points.extend(routed.points);
        points.push(to.at);
        Some(Arc::new(Road::new(
            rounded(&points, &routed.bridges),
            Grade::Highway,
            decks(&routed.bridges, Grade::Highway),
        )))
    });
    let road = road.flatten();
    share(&SHARED_TRUNKS, (province, north), road.clone());
    remember(&TRUNKS, REMEMBERED, (province, north), road.clone());
    road
}

fn province(at: IVec2) -> Arc<Province> {
    if let Some(known) = built(at) {
        return known;
    }
    // Not on a thread a frame waits on: a province is a quarter of a second
    // of routing, and a frame that asked about the ground under somebody far
    // off routed every province round them. Until a streamer has worked it
    // out it has no ways, and nothing is kept, so the ways are there once it
    // has.
    if !may_build() {
        crate::memo::went_without();
        return unlaid();
    }
    let claim = claim(at);
    if let Some(done) = shared(&SHARED_PROVINCES, at) {
        remember(&PROVINCES, REMEMBERED, at, done.clone());
        return done;
    }
    // Another thread is laying it out. Tests stream nothing and want it now,
    // so they lay it again; anything streaming goes without, and is told to
    // try again once it is laid.
    if claim.is_none() && !lays_again() {
        MISSED.set(Some(at));
        crate::memo::went_without();
        return unlaid();
    }
    let _blind = blind();
    let built = Arc::new(lay(at));
    share(&SHARED_PROVINCES, at, built.clone());
    remember(&PROVINCES, REMEMBERED, at, built.clone());
    crate::memo::made_more();
    built
}

/// What a province not laid out yet is taken as: no stops and no roads, one
/// for every ask rather than one made each time.
fn unlaid() -> Arc<Province> {
    static UNLAID: once_cell::race::OnceBox<Arc<Province>> = once_cell::race::OnceBox::new();
    UNLAID
        .get_or_init(|| {
            Box::new(Arc::new(Province {
                stops: Vec::new(),
                roads: Arc::from([]),
            }))
        })
        .clone()
}

/// A province already worked out, by this thread or any other.
fn built(at: IVec2) -> Option<Arc<Province>> {
    if let Some(known) = PROVINCES.with_borrow(|provinces| provinces.get(&at).cloned()) {
        return Some(known);
    }
    let known = shared(&SHARED_PROVINCES, at)?;
    remember(&PROVINCES, REMEMBERED, at, known.clone());
    Some(known)
}

thread_local! {
    static BUILDING: Cell<bool> = const { Cell::new(false) };
    /// A province this thread went without while building, as another
    /// thread was laying it out.
    static MISSED: Cell<Option<IVec2>> = const { Cell::new(None) };
}

/// `work` run where what it asks of the roads and the generated places is
/// worked out if it is not yet: a streamer's job, a worker's, never a frame's.
pub fn building<T>(work: impl FnOnce() -> T) -> T {
    let was = BUILDING.replace(true);
    let out = work();
    BUILDING.set(was);
    out
}

#[cfg(test)]
thread_local! {
    /// A test standing in for a streamer, which goes without a province
    /// another thread is laying out rather than laying it again.
    static STREAMS: Cell<bool> = const { Cell::new(false) };
}

/// Whether a province another thread is laying out is laid here too.
fn lays_again() -> bool {
    #[cfg(test)]
    if STREAMS.get() {
        return false;
    }
    cfg!(any(test, feature = "lay-on-ask"))
}

/// [`building`], or the province `work` went without because another thread
/// was laying it out: what it made is roadless there and is not to be kept,
/// and asking again once [`is_built`] says so gets it whole. Nothing waits.
pub fn building_whole<T>(work: impl FnOnce() -> T) -> Result<T, IVec2> {
    let outer = MISSED.take();
    let out = building(work);
    let missed = MISSED.get();
    MISSED.set(outer.or(missed));
    match missed {
        Some(province) => Err(province),
        None => Ok(out),
    }
}

/// Whether this thread may work out a province's roads or lay out a place
/// it is asked about.
pub fn may_build() -> bool {
    #[cfg(any(test, feature = "lay-on-ask"))]
    if AS_A_FRAME.get() {
        return BUILDING.get();
    }
    BUILDING.get() || cfg!(any(test, feature = "lay-on-ask"))
}

#[cfg(any(test, feature = "lay-on-ask"))]
thread_local! {
    static AS_A_FRAME: Cell<bool> = const { Cell::new(false) };
}

/// `work` asked as a frame asks, which works out no roads and lays out no
/// place, and panics where it works out a site: for a test of what it then keeps.
#[cfg(any(test, feature = "lay-on-ask"))]
pub fn as_a_frame<T>(work: impl FnOnce() -> T) -> T {
    let was = AS_A_FRAME.replace(true);
    let out = work();
    AS_A_FRAME.set(was);
    out
}

/// Panics where `did` was done to `region` by a thread [`as_a_frame`] stands in on.
#[cfg(any(test, feature = "lay-on-ask"))]
pub(crate) fn never_as_a_frame(did: &str, region: IVec2) {
    assert!(
        !AS_A_FRAME.get() || BUILDING.get(),
        "{did} by a tick or a frame: {region}"
    );
}

/// Works out the province's roads, if no thread has: for a streamer, ahead of
/// whoever walks into it.
pub fn build(at: IVec2) {
    if built(at).is_none() {
        building(|| province(at));
    }
}

/// Whether the province's roads are worked out.
pub fn is_built(at: IVec2) -> bool {
    built(at).is_some()
}

/// The provinces whose ways could come within a streamer's reach of `at`, in
/// world units: what a body there is about to walk among.
pub fn round(at: Vec2) -> impl Iterator<Item = IVec2> {
    reaching(at / TILE_SIZE as f32, (REGION * 2) as f32)
}

/// The provinces [`round`] any of `bodies` nobody has worked out yet, into `unbuilt`, nearest
/// first: started in that order, the ground somebody stands on does not wait on the far corners.
pub fn unbuilt_round(bodies: &[Vec2], unbuilt: &mut Vec<IVec2>) {
    unbuilt.clear();
    for at in bodies {
        unbuilt.extend(round(*at).filter(|province| !is_built(*province)));
    }
    let off = |province: IVec2| {
        let (low, high) = province_bounds(province);
        bodies
            .iter()
            .map(|at| {
                let tile = *at / TILE_SIZE as f32;
                tile.distance_squared(tile.clamp(low.as_vec2(), high.as_vec2()))
            })
            .fold(f32::INFINITY, f32::min)
    };
    unbuilt.sort_unstable_by(|a, b| {
        (off(*a).total_cmp(&off(*b))).then_with(|| (a.y, a.x).cmp(&(b.y, b.x)))
    });
    unbuilt.dedup();
}

/// A province's highways out, east and north, and a branch to every door of
/// every place in it that no highway ends at.
fn lay(at: IVec2) -> Province {
    let stops = stops_in(at);
    let hub_here = hub(at);
    // A highway the sea keeps from being built leaves its door to a branch.
    let used: Vec<Door> = links(at)
        .into_iter()
        .filter(|other| {
            let highway = match *other - at {
                IVec2::X => trunk(at, false),
                IVec2::NEG_X => trunk(*other, false),
                IVec2::Y => trunk(at, true),
                _ => trunk(*other, true),
            };
            highway.is_some()
        })
        .map(|other| hub_door(at, hub(other).centre()))
        .collect();
    let owned_trunks: Vec<Road> = [trunk(at, false), trunk(at, true)]
        .into_iter()
        .flatten()
        .map(|road| (*road).clone())
        .collect();
    let mut net: Vec<Road> = owned_trunks.clone();
    net.extend(
        [trunk(at - IVec2::X, false), trunk(at - IVec2::Y, true)]
            .into_iter()
            .flatten()
            .map(|road| (*road).clone()),
    );
    let (low, high) = province_bounds(at);
    let mut grid = Grid::over(low - IVec2::splat(ROOM), high + IVec2::splat(ROOM));
    grid.decks = net.iter().flat_map(|road| road.bridges.clone()).collect();
    // A neighbour's highway leaves from its hub, which can stand on the
    // edge between: its decks are kept off though it is no way to fork from.
    grid.decks.extend(
        [
            trunk(at - IVec2::X, true),
            trunk(at + IVec2::X, true),
            trunk(at + IVec2::Y, false),
        ]
        .into_iter()
        .flatten()
        .flat_map(|road| road.bridges.clone()),
    );
    let mut owned = owned_trunks;
    let mut decided = Vec::with_capacity(stops.len());
    for (index, stop) in stops.iter().enumerate() {
        let is_hub = index == 0 && *stop == hub_here;
        let doors = if !stop.what.generated() {
            stop.doors.clone()
        } else if is_hub {
            vec![hub_door(at, stop.centre())]
        } else {
            let middle = stop.centre();
            let toward = nearest_on(&net, middle).map_or(middle + Vec2::X, |(point, _)| point);
            vec![door_toward(stop, toward - middle)]
        };
        for door in &doors {
            if is_hub && used.contains(door) {
                continue;
            }
            let grade = stop.what.grade();
            let fork = grid.branch(door.front, &net, grade);
            let mut points = vec![door.at];
            points.extend(fork.points);
            let road = Road::new(
                rounded(&points, &fork.bridges),
                grade,
                decks(&fork.bridges, grade),
            );
            grid.decks.extend(road.bridges.iter().copied());
            net.push(road.clone());
            owned.push(road);
        }
        decided.push(Stop {
            doors,
            ..stop.clone()
        });
    }
    Province {
        stops: decided,
        roads: owned.into(),
    }
}

/// The ways a province owns: its highways east and north, and its branches.
pub fn roads_in(province_at: IVec2) -> Arc<[Road]> {
    province(province_at).roads.clone()
}

/// The places in a province with their doors, biggest first.
pub fn stops(province_at: IVec2) -> Vec<Stop> {
    province(province_at).stops.clone()
}

/// The first of a province's places that `pick` takes, the rest left uncopied.
pub fn stop_where(province_at: IVec2, pick: impl FnMut(&&Stop) -> bool) -> Option<Stop> {
    with_stop_where(province_at, pick, Stop::clone)
}

/// [`stop_where`], read where it stands rather than copied out.
pub fn with_stop_where<T>(
    province_at: IVec2,
    pick: impl FnMut(&&Stop) -> bool,
    then: impl FnOnce(&Stop) -> T,
) -> Option<T> {
    province(province_at).stops.iter().find(pick).map(then)
}

/// The door of the place generated for `region`, if one is: where its way-in
/// meets the road.
pub fn way_in(region: IVec2) -> Option<Door> {
    province(province_of_region(region))
        .stops
        .iter()
        .find(|stop| stop.what.generated() && stop.region == region)
        .and_then(|stop| stop.doors.first().copied())
}

/// The point of `roads` nearest `at`, and how far.
fn nearest_on(roads: &[Road], at: Vec2) -> Option<(Vec2, f32)> {
    let mut best: Option<(Vec2, f32)> = None;
    for road in roads {
        for pair in road.points.windows(2) {
            let (a, b) = (pair[0], pair[1]);
            let ab = b - a;
            let t = ((at - a).dot(ab) / ab.length_squared().max(f32::EPSILON)).clamp(0.0, 1.0);
            let point = a + ab * t;
            let far = point.distance_squared(at);
            if best.is_none_or(|(_, most)| far < most) {
                best = Some((point, far));
            }
        }
    }
    best
}

/// A corner of every bend rounded off over a few tiles, so a way turns
/// rather than kinks.
fn rounded(points: &[Vec2], bridges: &[(Vec2, Vec2)]) -> Vec<Vec2> {
    // Not where a way comes off a deck's approach: rounded there, a sharp turn on a narrow bank
    // took the corner off the end of the approach and bent the way onto the bridge.
    let approaches: Vec<Vec2> = bridges
        .iter()
        .flat_map(|(p, q)| {
            let out = (*q - *p).normalize_or_zero();
            [*p - out * APPROACH, *q + out * APPROACH]
        })
        .collect();
    let mut points: Vec<Vec2> = points.to_vec();
    points.dedup_by(|b, a| a.distance_squared(*b) < 1e-4);
    if points.len() < 3 {
        return points;
    }
    let mut out = vec![points[0]];
    for three in points.windows(3) {
        let (a, v, b) = (three[0], three[1], three[2]);
        let (to_a, to_b) = (a.distance(v), b.distance(v));
        let reach = ROUND.min(to_a / 2.0).min(to_b / 2.0);
        if reach < 0.25 || approaches.iter().any(|at| at.distance_squared(v) < 1e-4) {
            out.push(v);
            continue;
        }
        let p = v + (a - v) / to_a * reach;
        let q = v + (b - v) / to_b * reach;
        for step in 0..=4 {
            let t = step as f32 / 4.0;
            let u = 1.0 - t;
            out.push(p * (u * u) + v * (2.0 * u * t) + q * (t * t));
        }
    }
    out.push(points[points.len() - 1]);
    out.dedup_by(|b, a| a.distance_squared(*b) < 1e-4);
    out
}

/// The longest deck a way of `grade` crosses water on, in tiles.
fn span_of(grade: Grade) -> i32 {
    crate::bridge::kind_for(grade.carries()).map_or(0, |kind| kind.max_span)
}

/// The decks of a way of `grade` that crosses water between each pair of
/// points, built as its kind.
fn decks(between: &[(Vec2, Vec2)], grade: Grade) -> Vec<Span> {
    let Some(kind) = crate::bridge::kind_for(grade.carries()) else {
        return Vec::new();
    };
    between
        .iter()
        .map(|(p, q)| Span::between(kind.id, *p, *q, grade.deck_width()))
        .collect()
}

/// A way routed: its points, and the ends of each bridge's deck.
struct Routed {
    points: Vec<Vec2>,
    bridges: Vec<(Vec2, Vec2)>,
}

/// What a search is for.
enum Aim {
    /// A point: a highway's far end.
    Point(Vec2),
    /// Any cell of these: the net a branch forks off.
    Cells(HashSet<IVec2>),
}

/// The routing cells over a rectangle of the world, with what each costs,
/// asked of the ground only for the cells a search reaches.
struct Grid {
    low: IVec2,
    size: IVec2,
    ground: Vec<Option<Ground>>,
    /// Decks already laid that a new one keeps off: two ways leaving a hub
    /// across the same water laid theirs over each other.
    decks: Vec<Span>,
}

fn cell_of(at: Vec2) -> IVec2 {
    (at / CELL as f32).floor().as_ivec2()
}

fn cell_middle(cell: IVec2) -> Vec2 {
    (cell * CELL).as_vec2() + Vec2::splat(CELL as f32 / 2.0)
}

/// Whether `at` is in, or `room` tiles round, any place's site.
fn in_a_site(at: Vec2, room: f32) -> bool {
    let room = Vec2::splat(room);
    let inside = |low: IVec2, high: IVec2| {
        at.cmpge(low.as_vec2() - room).all() && at.cmplt(high.as_vec2() + room).all()
    };
    let home = region_of(at.floor().as_ivec2());
    (-1..=1).any(|y| {
        (-1..=1)
            .any(|x| kept(home + IVec2::new(x, y)).is_some_and(|(low, high, _)| inside(low, high)))
    }) || settlements()
        .iter()
        .any(|row| inside(row.origin, row.origin + row.extent))
}

/// Tiles round a cell a gate's rock keeps it from: a way between cells
/// crosses their corners, and a road is wider than its line.
const GATE_ROOM: i32 = 3;

/// Whether any tile of the cell at `corner`, or near it, is under a gate.
fn by_a_gate(corner: IVec2) -> bool {
    let middle = corner.as_vec2() + Vec2::splat(CELL as f32 / 2.0);
    let near = POSTS
        .iter()
        .any(|post| (post.stands / TILE_SIZE as f32).distance_squared(middle) < 24.0 * 24.0);
    near && (-GATE_ROOM..CELL + GATE_ROOM).any(|y| {
        (-GATE_ROOM..CELL + GATE_ROOM)
            .any(|x| under_gate((corner + IVec2::new(x, y)).as_vec2() + Vec2::splat(0.5)))
    })
}

/// Whether the straight line between two points, in tiles, runs out over the sea.
fn crosses_sea(from: Vec2, to: Vec2) -> bool {
    let steps = (from.distance(to) / 2.0).ceil().max(1.0) as i32;
    (0..=steps).any(|k| is_sea(from.lerp(to, k as f32 / steps as f32).floor().as_ivec2()))
}

fn ground_of(cell: IVec2) -> Ground {
    recall(&CELLS, &SHARED_CELLS, CELLS_REMEMBERED, cell, || {
        made_ground(cell)
    })
}

fn made_ground(cell: IVec2) -> Ground {
    let corner = cell * CELL;
    let middle = cell_middle(cell);
    let water_by = |by: i32| {
        (-by..CELL + by).any(|y| (-by..CELL + by).any(|x| is_water(corner + IVec2::new(x, y))))
    };
    let shore = water_by(SHORE_BY);
    let wet = shore && water_by(DRY_BY);
    let drowned = wet && water_by(0);
    let sea = drowned && (0..CELL).any(|y| (0..CELL).any(|x| is_sea(corner + IVec2::new(x, y))));
    let blocked = in_a_site(middle, KEEP_CLEAR) || by_a_gate(corner);
    // Between a place and the water a way keeps to the water's side: the
    // place's edge is a wall to it, and the bank is only wet where it is.
    let core = in_a_site(middle, KEEP_CLEAR / 2.0);
    let hemmed = blocked && wet && !drowned && !core;
    let bump = (field(middle / BUMP_SCALE + BUMP_OFFSET) * BUMP) as u32;
    let cost = BASE
        + bump
        + if drowned {
            WET
        } else if wet && !hemmed {
            DAMP
        } else {
            0
        }
        + if shore { SHORE } else { 0 }
        + if hemmed {
            INSIDE / 2
        } else if core {
            INSIDE * 5 / 3
        } else if blocked {
            INSIDE
        } else {
            0
        };
    Ground {
        cost: cost as u16,
        level: level_value(middle).floor() as i8,
        wet,
        inside: blocked,
        sea,
    }
}

/// The eight steps out of a cell, the four straight ones first.
const STEPS: [IVec2; 8] = [
    IVec2::new(1, 0),
    IVec2::new(-1, 0),
    IVec2::new(0, 1),
    IVec2::new(0, -1),
    IVec2::new(1, 1),
    IVec2::new(-1, 1),
    IVec2::new(1, -1),
    IVec2::new(-1, -1),
];

impl Grid {
    /// The cells over tiles `low` to `high`.
    fn over(low: IVec2, high: IVec2) -> Grid {
        let (first, last) = (
            low.div_euclid(IVec2::splat(CELL)),
            high.div_euclid(IVec2::splat(CELL)),
        );
        let size = last - first + IVec2::ONE;
        Grid {
            low: first,
            size,
            ground: vec![None; (size.x * size.y) as usize],
            decks: Vec::new(),
        }
    }

    fn ground(&mut self, slot: usize) -> Ground {
        if let Some(known) = self.ground[slot] {
            return known;
        }
        let ground = ground_of(self.cell(slot));
        self.ground[slot] = Some(ground);
        ground
    }

    fn slot(&self, cell: IVec2) -> Option<usize> {
        let at = cell - self.low;
        (at.cmpge(IVec2::ZERO).all() && at.cmplt(self.size).all())
            .then(|| (at.y * self.size.x + at.x) as usize)
    }

    fn cell(&self, slot: usize) -> IVec2 {
        self.low + IVec2::new(slot as i32 % self.size.x, slot as i32 / self.size.x)
    }

    /// What stepping from one cell into the next beside it costs.
    fn step(&mut self, from: usize, to: usize) -> u32 {
        let (a, b) = (self.ground(from), self.ground(to));
        let diagonal = self.cell(from) - self.cell(to);
        let length = if diagonal.x != 0 && diagonal.y != 0 {
            14
        } else {
            10
        };
        u32::from(b.cost) * length + CLIMB * a.level.abs_diff(b.level) as u32
    }

    /// The cheapest way from `from` to what `aim` wants, as points in tiles:
    /// `from` itself, the corners of the way pulled straight, and its end --
    /// the point aimed at, or the nearest point of the net reached -- with
    /// the bridges it crosses on, each the cells its deck runs between.
    ///
    /// Water is crossed only by a jump: straight on from a dry cell to the
    /// next dry one, over a deck no longer than `grade`'s kind is built to
    /// that covers every tile of water the way's width crosses between them.
    /// The cells either side of a jump stay corners, and the way runs
    /// straight onto the deck, so pulling or rounding it never bends a bridge.
    fn route(&mut self, from: Vec2, aim: &Aim, grade: Grade) -> Option<Routed> {
        let start = self.slot(cell_of(from))?;
        let target = match aim {
            Aim::Point(to) => Some(self.slot(cell_of(*to))?),
            Aim::Cells(_) => None,
        };
        let (low, wide) = (self.low, self.size.x);
        let cell = move |slot: usize| low + IVec2::new(slot as i32 % wide, slot as i32 / wide);
        let reached = |slot: usize| match aim {
            Aim::Point(_) => Some(slot) == target,
            Aim::Cells(cells) => cells.contains(&cell(slot)),
        };
        let guess = |slot: usize| -> u32 {
            let Some(target) = target else { return 0 };
            let d = (cell(slot) - cell(target)).abs();
            let (most, least) = (d.max_element() as u32, d.min_element() as u32);
            AIM * (10 * (most - least) + 14 * least)
        };
        let count = self.ground.len();
        let mut spent = vec![u32::MAX; count];
        let mut came = vec![usize::MAX; count];
        let mut jumped: Vec<Option<(Vec2, Vec2)>> = vec![None; count];
        let mut open = BinaryHeap::new();
        spent[start] = 0;
        open.push(Reverse((guess(start), start)));
        let mut end = None;
        while let Some(Reverse((_, at))) = open.pop() {
            if reached(at) {
                end = Some(at);
                break;
            }
            let here = self.cell(at);
            // A turn straight off a deck or onto one is dear, so a way between two rivers a few
            // tiles apart bends on its bank rather than on either bridge's approach.
            let landed = jumped[at].map(|(p, q)| (q - p).normalize_or_zero().round().as_ivec2());
            let arrived = (came[at] != usize::MAX).then(|| here - self.cell(came[at]));
            for step in STEPS {
                let Some(next) = self.slot(here + step) else {
                    continue;
                };
                if self.ground(next).sea {
                    continue;
                }
                let turning = landed.is_some_and(|way| way != step);
                let cost = spent[at] + self.step(at, next) + u32::from(turning) * TURN_AT_DECK;
                if cost < spent[next] {
                    spent[next] = cost;
                    came[next] = at;
                    jumped[next] = None;
                    open.push(Reverse((cost + guess(next), next)));
                }
            }
            // Never straight off one deck onto the next: where two rivers meet, a way that
            // turned on the bank between them bent both its bridges' approaches.
            for step in STEPS[..4].iter().filter(|_| landed.is_none()) {
                let Some((next, over, cost)) = self.jump(at, *step, grade) else {
                    continue;
                };
                let turning = arrived.is_some_and(|way| way != *step);
                let cost = spent[at] + cost + u32::from(turning) * TURN_AT_DECK;
                if cost < spent[next] {
                    spent[next] = cost;
                    came[next] = at;
                    jumped[next] = Some(over);
                    open.push(Reverse((cost + guess(next), next)));
                }
            }
        }
        let end = end?;
        let mut path = vec![end];
        while let Some(&back) = came.get(*path.last()?).filter(|back| **back != usize::MAX) {
            path.push(back);
        }
        path.reverse();
        let mut runs: Vec<Vec<usize>> = vec![Vec::new()];
        let mut overs = Vec::new();
        for slot in path {
            if let Some(over) = jumped[slot] {
                overs.push(over);
                runs.push(Vec::new());
            }
            runs.last_mut().expect("a run").push(slot);
        }
        let last_run = runs.len() - 1;
        let mut points = vec![from];
        for (index, run) in runs.iter().enumerate() {
            let corners = self.pulled(run, &spent);
            let last_corner = corners.len() - 1;
            for (at, slot) in corners.iter().enumerate() {
                let onto_bridge = (at == 0 && index > 0) || (at == last_corner && index < last_run);
                let an_end = (index == 0 && at == 0) || (index == last_run && at == last_corner);
                if an_end && !onto_bridge {
                    continue;
                }
                points.push(cell_middle(self.cell(*slot)));
            }
            if let Some((p, q)) = overs.get(index) {
                let out = (*q - *p).normalize_or_zero();
                points.push(*p - out * APPROACH);
                points.push(*p);
                points.push(*q);
                points.push(*q + out * APPROACH);
            }
        }
        points.push(match aim {
            Aim::Point(to) => *to,
            Aim::Cells(_) => cell_middle(self.cell(end)),
        });
        Some(Routed {
            points,
            bridges: overs,
        })
    }

    /// The jump from `at` over water toward `step` for a way of `grade`, if
    /// there is one: the first dry cell past the water it lands on, the two
    /// ends of its deck in tiles, and what it costs.
    ///
    /// The deck is measured in tiles along the way's line, as wide as the
    /// way, from a tile short of the first water to a tile past the last, so
    /// a stream is bridged as narrow as it is rather than as the cells round
    /// it are wet. Both its ends stand on the one level.
    fn jump(&mut self, at: usize, step: IVec2, grade: Grade) -> Option<(usize, (Vec2, Vec2), u32)> {
        if self.ground(at).wet {
            return None;
        }
        let span = span_of(grade);
        let here = self.cell(at);
        let from = cell_middle(here);
        let dir = step.as_vec2();
        let across = IVec2::new(step.y.abs(), step.x.abs());
        let half = i32::from(grade.deck_width() / 2);
        let line = from.as_ivec2();
        let strip = |t: i32| {
            let along = match step.x + step.y > 0 {
                true => line + step * t,
                false => line + step * (t + 1),
            };
            (-half..half).any(|r| is_water(along + across * r))
        };
        let room = APPROACH as i32 + 1;
        let mut k = 1;
        // Over and onto a place's margin is paid for cell by cell, as stepping across it is.
        // Refused, a way past a place on a river's far bank had no crossing left but to wade;
        // free, a deck carried a way deep into one and it doubled back out.
        let mut margin = 0;
        let mut last_water = None;
        let land = loop {
            let slot = self.slot(here + step * k)?;
            let ground = self.ground(slot);
            if ground.sea {
                return None;
            }
            margin += u32::from(ground.inside) * INSIDE;
            if let Some(t) = ((k - 1) * CELL..k * CELL).rev().find(|t| strip(*t)) {
                last_water = Some(t);
            }
            // Down on the first cell past the water, damp or not: run along a bank, every cell
            // beside it is damp, and a deck that waited for a dry one landed a street away.
            let past = last_water.is_some_and(|t| t + 1 + FOOTING <= k * CELL - room);
            if !ground.wet || (k > 1 && past) {
                break slot;
            }
            k += 1;
            if (k - 1) * CELL > span + CELL {
                return None;
            }
        };
        if k == 1 {
            return None;
        }
        let reach = k * CELL;
        let first = (0..reach).find(|t| strip(*t))?;
        let last = (first..reach).rev().find(|t| strip(*t))?;
        let (start, end) = (first - FOOTING, last + 1 + FOOTING);
        if start < room || end > reach - room || end - start > span {
            return None;
        }
        let (p, q) = (from + dir * start as f32, from + dir * end as f32);
        let level = |at: Vec2| level_value(at).floor() as i32;
        if level(p + dir * 0.5) != level(q - dir * 0.5) {
            return None;
        }
        let laid = Span::between(KindId(0), p, q, grade.deck_width());
        let (low, high) = (laid.low - IVec2::ONE, laid.high() + IVec2::ONE);
        if self
            .decks
            .iter()
            .any(|deck| deck.low.cmplt(high).all() && deck.high().cmpgt(low).all())
        {
            return None;
        }
        let climb = CLIMB * self.ground(at).level.abs_diff(self.ground(land).level) as u32;
        let cost = 10 * AIM * k as u32 + climb + margin + 10 * BASE * RAISE;
        Some((land, (p, q), cost))
    }

    /// Whether a cell is one a way only crosses when it has to.
    fn hard(&mut self, slot: usize) -> bool {
        let ground = self.ground(slot);
        ground.wet || ground.inside
    }

    /// The corners of `path` once pulled straight wherever the straight line
    /// crosses nothing it should not and costs little more.
    fn pulled(&mut self, path: &[usize], spent: &[u32]) -> Vec<usize> {
        let mut corners = vec![path[0]];
        let mut at = 0;
        while at + 1 < path.len() {
            let mut to = (at + PULL).min(path.len() - 1);
            while to > at + 1 {
                let along = spent[path[to]] - spent[path[at]];
                if let Some(straight) = self.straight(path[at], path[to])
                    && straight * 8 <= along * 9
                {
                    break;
                }
                to -= 1;
            }
            corners.push(path[to]);
            at = to;
        }
        corners
    }

    /// What the straight line between two cells costs, or `None` if it
    /// crosses water, a place or a gate on the way.
    fn straight(&mut self, from: usize, to: usize) -> Option<u32> {
        let (a, b) = (self.cell(from), self.cell(to));
        let d = b - a;
        let n = d.abs().max_element();
        let mut cost = 0;
        let mut previous = from;
        for k in 1..=n {
            let cell = a + (d * k * 2 + IVec2::splat(n)).div_euclid(IVec2::splat(2 * n));
            let slot = self.slot(cell)?;
            if k < n && self.hard(slot) {
                return None;
            }
            cost += self.step(previous, slot);
            previous = slot;
        }
        Some(cost)
    }

    /// A branch from `front` to the nearest point of `net`: `front`, the
    /// corners of the way, and the point of the net it forks off at.
    ///
    /// Only a stretch of the net in the open is forked off: not the end of a
    /// way inside the place it goes to, nor beside a gate's rock.
    fn branch(&mut self, front: Vec2, net: &[Road], grade: Grade) -> Routed {
        let mut forks: HashMap<IVec2, Vec2> = HashMap::new();
        for road in net {
            for pair in road.points.windows(2) {
                let steps = (pair[0].distance(pair[1]).ceil() as i32).max(1);
                for step in 0..=steps {
                    let at = pair[0].lerp(pair[1], step as f32 / steps as f32);
                    let cell = cell_of(at);
                    let Some(slot) = self.slot(cell) else {
                        continue;
                    };
                    let ground = self.ground(slot);
                    if ground.wet || ground.inside {
                        continue;
                    }
                    let middle = cell_middle(cell);
                    let nearer = forks.get(&cell).is_none_or(|kept| {
                        at.distance_squared(middle) < kept.distance_squared(middle)
                    });
                    if nearer {
                        forks.insert(cell, at);
                    }
                }
            }
        }
        let dry = |points: Vec<Vec2>| Routed {
            points,
            bridges: Vec::new(),
        };
        if let Some(fork) = forks.get(&cell_of(front)) {
            return dry(vec![front, *fork]);
        }
        let straight_on = |front: Vec2| match nearest_on(net, front) {
            Some((fork, _)) if !crosses_sea(front, fork) => dry(vec![front, fork]),
            _ => dry(vec![front]),
        };
        if forks.is_empty() {
            return straight_on(front);
        }
        let cells: HashSet<IVec2> = forks.keys().copied().collect();
        let Some(mut routed) = self.route(front, &Aim::Cells(cells), grade) else {
            return straight_on(front);
        };
        let end = routed.points.pop().expect("a route has an end");
        routed.points.push(forks[&cell_of(end)]);
        routed
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A place that grows is laid out round the ways as they were routed:
    /// they are the same either side of its growing, and no house of the
    /// grown place stands on one.
    #[test]
    fn a_grown_place_is_laid_round_the_ways_as_they_were() {
        let (region, tier) = (20..60)
            .map(|x| IVec2::new(x, -30))
            .find_map(|region| {
                let site = crate::generated::kept_site(region)?;
                crate::generated::room_to_grow(region, site.tier).map(|grown| (region, grown.tier))
            })
            .expect("a place with room to grow");
        let province = province_of_region(region);
        let ways = || {
            roads_in(province)
                .iter()
                .map(|road| (road.grade, road.points.clone()))
                .collect::<Vec<_>>()
        };
        let before = ways();
        let mut estate = crate::estate::current().as_ref().clone();
        assert!(estate.apply_growth(region, tier));
        crate::estate::scoped(estate, || {
            forget();
            assert!(before == ways(), "the ways moved for a place that grew");
            let grown = crate::generated::place(region).expect("laid at its grown tier");
            assert_eq!(grown.site.tier, tier);
            let (low, high) = grown.bounds();
            let tile = TILE_SIZE as f32;
            for y in low.y..high.y {
                for x in low.x..high.x {
                    let middle = Vec2::new(x as f32, y as f32) + Vec2::splat(0.5);
                    if crate::structures::house_at(middle * tile).is_some() {
                        assert_eq!(
                            super::super::road_at(middle),
                            0.0,
                            "a house on the way at {x},{y}"
                        );
                    }
                }
            }
        });
    }

    /// The province each body stands in is started before any other, each is named once, and one
    /// worked out is not named at all.
    #[test]
    fn the_nearest_unbuilt_province_is_named_first() {
        let middle = |province: IVec2| {
            let (low, high) = province_bounds(province);
            (low + high).as_vec2() / 2.0 * TILE_SIZE as f32
        };
        let homes = [IVec2::new(-52, 61), IVec2::new(-51, 61)];
        let bodies = homes.map(middle);
        let mut unbuilt = Vec::new();
        unbuilt_round(&bodies, &mut unbuilt);
        assert_eq!(unbuilt[..2], homes);
        let named: HashSet<IVec2> = unbuilt.iter().copied().collect();
        assert_eq!(named.len(), unbuilt.len(), "a province named twice");
        assert!(
            bodies
                .iter()
                .all(|at| round(*at).all(|p| named.contains(&p)))
        );
        let empty = Province {
            stops: Vec::new(),
            roads: Arc::from([]),
        };
        remember(&PROVINCES, REMEMBERED, homes[0], Arc::new(empty));
        unbuilt_round(&bodies, &mut unbuilt);
        assert_eq!(unbuilt[0], homes[1]);
        assert!(!unbuilt.contains(&homes[0]));
        PROVINCES.with_borrow_mut(HashMap::clear);
    }

    /// A worker that meets a province another is laying out neither waits
    /// nor lays it again: it goes without, is told which, and keeps nothing.
    #[test]
    fn a_province_being_laid_out_is_gone_without_and_named() {
        let at = IVec2::new(-41, 37);
        let held = claim(at).expect("nobody was laying it out");
        STREAMS.set(true);
        let missed = building_whole(|| province(at).roads.len());
        assert_eq!(missed, Err(at));
        assert!(!is_built(at), "a roadless stand-in was kept");
        drop(held);
        let whole = building_whole(|| province(at).stops.len());
        STREAMS.set(false);
        assert!(whole.is_ok());
        assert!(is_built(at));
    }
}
