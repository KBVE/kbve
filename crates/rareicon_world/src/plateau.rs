//! Where the ground stands at which level: plateaus laid out on [`CELL`]-tile
//! cells, in the shapes a cliff can be drawn round. Each takes a level from
//! the field, never more than one above a neighbour; anything narrower than
//! two cells is opened away, and corners are chamfered at 45 degrees.
//!
//! Worked out a chunk at a time from cells further round than any tile's
//! answer reaches, so two chunks agree along their seam.

use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, TryLockError};

use bevy_math::IVec2;

use crate::chunk::{CHUNK_TILES, ChunkCoord};
use crate::height::{LEVELS, level_value};
use crate::noise::{hash, unit};
use crate::terrain::is_water;

/// Tiles to a side of the cells levels are decided on.
pub const CELL: i32 = 8;

/// Cells across the narrowest a plateau may stand.
pub(crate) const WIDEST: i32 = 3;

/// Passes that lower a cell to one above its lowest neighbour: as many as there are levels to
/// fall through.
const STEPS: usize = LEVELS as usize;

/// Tiles a convex corner is cut back by along each side, at its shortest and its longest; and a
/// concave corner's fill, which is shorter so the two do not meet in a point.
const CUT_SHORT: i32 = 3;
pub(crate) const CUT_LONG: i32 = 6;
const FILL: i32 = 3;

/// Cells worked from around a chunk: the steps reach [`STEPS`] cells twice over, the opening
/// [`WIDEST`] cells, the closing and the basins one more each, and the corners two.
const MARGIN_CELLS: i32 = 2 * STEPS as i32 + WIDEST + 6;

/// Chunks kept before the oldest is let go: two kilobytes each. At 512 the
/// squads walking every town's beat and the ground round the players went
/// over it, and a chunk let go was worked out again on the tick that next
/// stepped on it.
const KEPT: usize = 2048;

/// A chunk's levels and stairs, a tile each, rows from the south.
struct Worked {
    levels: Vec<i8>,
    stairs: Vec<u8>,
}

type Levels = Arc<Worked>;

/// `None` while a thread is working the chunk out.
#[derive(Default)]
struct Kept {
    chunks: HashMap<IVec2, Option<Levels>>,
    order: Vec<IVec2>,
}

static KEPT_CHUNKS: Mutex<Option<Kept>> = Mutex::new(None);

/// Rung when a chunk somebody was working out is kept.
#[allow(clippy::disallowed_types, reason = "waited on only where `WAITS`")]
static WORKED_OUT: std::sync::Condvar = std::sync::Condvar::new();

/// A browser's main thread throws rather than blocks, so there a busy lock or a chunk another
/// thread is on means working it out again. Everywhere else that was most of the work done: every
/// thread that met a new chunk at once worked it out for itself, four times over in a walk.
const WAITS: bool = cfg!(not(target_arch = "wasm32"));

/// Chunks a thread keeps its hand on: a line across a village crosses
/// three or four, and with the last one alone kept every tile of it went back
/// to the shared lock, which the tick then waited on behind every worker.
const RECENT: usize = 8;

thread_local! {
    static RECENT_CHUNKS: RefCell<Vec<(IVec2, Levels)>> = const { RefCell::new(Vec::new()) };
}

#[allow(
    clippy::disallowed_methods,
    reason = "waits only where `WAITS`, and no browser frame runs there"
)]
fn kept() -> Option<MutexGuard<'static, Option<Kept>>> {
    let kept = match WAITS {
        true => KEPT_CHUNKS.lock().ok(),
        false => match KEPT_CHUNKS.try_lock() {
            Ok(kept) => Some(kept),
            Err(TryLockError::WouldBlock) => return None,
            Err(TryLockError::Poisoned(_)) => None,
        },
    };
    Some(kept.expect("plateau cache poisoned"))
}

fn slot(tile: IVec2) -> (Levels, usize) {
    let chunk = ChunkCoord::from_tile(tile);
    let at = tile - chunk.origin_tile();
    (
        levels_of(chunk),
        (at.y * CHUNK_TILES as i32 + at.x) as usize,
    )
}

/// Whether a chunk's levels are worked out and kept, so asking about it costs
/// a lookup.
pub fn levels_worked(chunk: ChunkCoord) -> bool {
    kept().is_some_and(|kept| {
        kept.as_ref()
            .is_some_and(|kept| matches!(kept.chunks.get(&chunk.0), Some(Some(_))))
    })
}

/// Works a chunk's levels out and keeps them, if no thread has: for a worker,
/// ahead of whoever walks onto it, since working one out is more than a tick
/// has.
pub fn work_out_levels(chunk: ChunkCoord) {
    shared(chunk);
}

/// The level of a tile.
pub(crate) fn level(tile: IVec2) -> i32 {
    let (worked, i) = slot(tile);
    worked.levels[i] as i32
}

/// Cells to a side of the blocks [`bare_level`] works out at once: a region, so the spots a place
/// is tried on share one.
const BARE_BLOCK: i32 = 16;

/// Blocks kept for every thread and by each, half a kilobyte apiece.
const BARE_SHARED: usize = 4096;
const BARE_MINE: usize = 256;

static BARE: crate::memo::Shared<IVec2, Arc<Grid<i8>>> = crate::memo::Shared::new(BARE_SHARED);

thread_local! {
    static BARE_HERE: RefCell<crate::memo::TileMap<IVec2, Arc<Grid<i8>>>> =
        RefCell::new(crate::memo::TileMap::default());
}

/// The level of a tile, without the stairs: those are set where a town's ways cross an edge, so
/// the road net, which the towns are laid round, cannot ask for them; and they are most of what
/// [`level`] costs from cold. Water is below every level, so nothing is reached across a lake.
pub(crate) fn bare_level(tile: IVec2) -> i32 {
    if is_water(tile) {
        return -1;
    }
    let block = cell_of(tile).div_euclid(IVec2::splat(BARE_BLOCK));
    let cells = BARE.recall(&BARE_HERE, BARE_MINE, block, || {
        let first = block * BARE_BLOCK;
        let worked = cells_from(
            first - IVec2::splat(MARGIN_CELLS),
            BARE_BLOCK + 2 * MARGIN_CELLS,
        );
        // One more all round, which a tile's corners are cut by.
        Arc::new(Grid::new(first - IVec2::ONE, BARE_BLOCK + 2, |c| {
            worked.at(c)
        }))
    });
    (1..LEVELS)
        .take_while(|l| reaches(&cells, tile, *l as i8))
        .count() as i32
}

/// The flight of stairs a tile is part of, if any.
pub fn stair_at(tile: IVec2) -> Option<Stair> {
    let (worked, i) = slot(tile);
    Stair::unpacked(worked.stairs[i])
}

fn levels_of(chunk: ChunkCoord) -> Levels {
    let recent = RECENT_CHUNKS.with_borrow_mut(|recent| {
        let at = recent.iter().position(|(at, _)| *at == chunk.0)?;
        // Kept at the front, so the scan stops at once on a run in one chunk.
        recent[..=at].rotate_right(1);
        Some(recent[0].1.clone())
    });
    if let Some(levels) = recent {
        return levels;
    }
    let levels = shared(chunk);
    RECENT_CHUNKS.with_borrow_mut(|recent| {
        recent.truncate(RECENT - 1);
        recent.insert(0, (chunk.0, levels.clone()));
    });
    levels
}

#[allow(
    clippy::disallowed_methods,
    reason = "waits only where `WAITS`, and no browser frame runs there"
)]
fn shared(chunk: ChunkCoord) -> Levels {
    let Some(mut guard) = kept() else {
        return Arc::new(work_out(chunk));
    };
    loop {
        let held = guard.get_or_insert_with(Kept::default);
        match held.chunks.get(&chunk.0) {
            Some(Some(levels)) => return levels.clone(),
            Some(None) if WAITS => {
                guard = WORKED_OUT.wait(guard).expect("plateau cache poisoned");
            }
            None if WAITS => {
                held.chunks.insert(chunk.0, None);
                drop(guard);
                let mut claim = Claim(chunk.0, None);
                let levels = Arc::new(work_out(chunk));
                claim.1 = Some(levels.clone());
                return levels;
            }
            _ => {
                drop(guard);
                let levels = Arc::new(work_out(chunk));
                if let Some(mut guard) = kept() {
                    keep(guard.get_or_insert_with(Kept::default), chunk.0, &levels);
                }
                return levels;
            }
        }
    }
}

/// A chunk being worked out: kept when it is let go, or given up if working it out unwound, so
/// nobody waits on it for ever.
struct Claim(IVec2, Option<Levels>);

impl Drop for Claim {
    fn drop(&mut self) {
        if let Some(mut guard) = kept() {
            let kept = guard.get_or_insert_with(Kept::default);
            match &self.1 {
                Some(levels) => keep(kept, self.0, levels),
                None => {
                    kept.chunks.remove(&self.0);
                }
            }
        }
        WORKED_OUT.notify_all();
    }
}

fn keep(kept: &mut Kept, chunk: IVec2, levels: &Levels) {
    if kept.chunks.len() >= KEPT && !kept.order.is_empty() {
        let oldest = kept.order.remove(0);
        kept.chunks.remove(&oldest);
    }
    if !matches!(
        kept.chunks.insert(chunk, Some(levels.clone())),
        Some(Some(_))
    ) {
        kept.order.push(chunk);
    }
}

/// A square of cells, addressed from its own corner.
struct Grid<T> {
    origin: IVec2,
    size: i32,
    cells: Vec<T>,
}

impl<T: Copy> Grid<T> {
    fn new(origin: IVec2, size: i32, fill: impl Fn(IVec2) -> T) -> Self {
        let mut cells = Vec::with_capacity((size * size) as usize);
        for y in 0..size {
            for x in 0..size {
                cells.push(fill(origin + IVec2::new(x, y)));
            }
        }
        Self {
            origin,
            size,
            cells,
        }
    }

    /// Past the edge is more of the edge, which only the margin ever reaches.
    fn at(&self, cell: IVec2) -> T {
        let local = (cell - self.origin).clamp(IVec2::ZERO, IVec2::splat(self.size - 1));
        self.cells[(local.y * self.size + local.x) as usize]
    }
}

const AROUND: [IVec2; 8] = [
    IVec2::new(-1, -1),
    IVec2::new(0, -1),
    IVec2::new(1, -1),
    IVec2::new(-1, 0),
    IVec2::new(1, 0),
    IVec2::new(-1, 1),
    IVec2::new(0, 1),
    IVec2::new(1, 1),
];

fn cell_of(tile: IVec2) -> IVec2 {
    IVec2::new(tile.x.div_euclid(CELL), tile.y.div_euclid(CELL))
}

/// Whether a pond reaches into a cell.
fn wet(cell: IVec2) -> bool {
    let corner = cell * CELL;
    // Three by three across the cell: a pond smaller than the gaps between them is a puddle.
    [1, 4, 7].into_iter().any(|y| {
        [1, 4, 7]
            .into_iter()
            .any(|x| crate::terrain::is_water_as_laid(corner + IVec2::new(x, y)))
    })
}

/// Whether a river reaches into a cell, read as [`wet`] reads a pond.
fn by_a_river(cell: IVec2) -> bool {
    let corner = cell * CELL;
    [1, 4, 7].into_iter().any(|y| {
        [1, 4, 7]
            .into_iter()
            .any(|x| crate::river::edge_as_laid((corner + IVec2::new(x, y)).as_vec2()) > 0.0)
    })
}

/// The level the field puts a cell at, before anything is asked of its neighbours.
fn rough(cell: IVec2) -> i8 {
    let corner = cell * CELL;
    let middle = (corner + IVec2::splat(CELL / 2)).as_vec2();
    (level_value(middle) as i32).clamp(0, LEVELS - 1) as i8
}

/// Lowers every cell until it stands no more than one above any neighbour, diagonals included, so
/// a cliff is one level tall wherever it is.
fn one_step(cells: &Grid<i8>) -> Grid<i8> {
    let mut cells = Grid::new(cells.origin, cells.size, |c| cells.at(c));
    for _ in 0..STEPS {
        let before = &cells;
        let next = Grid::new(before.origin, before.size, |c| {
            let lowest = AROUND.iter().map(|d| before.at(c + *d)).min().unwrap_or(0);
            before.at(c).min(lowest + 1)
        });
        cells = next;
    }
    cells
}

/// Each level opened by a square [`WIDEST`] cells across: what no such square fits inside goes down
/// a level. A plateau narrower had its corners cut into every side, and no straight edge was left
/// to set a flight of stairs on.
fn opened(cells: &Grid<i8>) -> Grid<i8> {
    let square: Vec<IVec2> = (0..WIDEST)
        .flat_map(|y| (0..WIDEST).map(move |x| IVec2::new(x, y)))
        .collect();
    let mut out = Grid::new(cells.origin, cells.size, |_| 0i8);
    for level in 1..LEVELS as i8 {
        let fits = Grid::new(cells.origin, cells.size, |c| {
            square.iter().all(|d| cells.at(c + *d) >= level)
        });
        for (i, slot) in out.cells.iter_mut().enumerate() {
            let c = cells.origin + IVec2::new(i as i32 % cells.size, i as i32 / cells.size);
            if square.iter().any(|d| fits.at(c - *d)) {
                *slot = level;
            }
        }
    }
    out
}

/// The same for hollows: a dip into a level that no two-by-two of cells fits inside is filled to it,
/// so no pit or notch is narrower than a plateau may be.
fn closed(cells: &Grid<i8>) -> Grid<i8> {
    let square = [IVec2::ZERO, IVec2::X, IVec2::Y, IVec2::ONE];
    let mut out = Grid::new(cells.origin, cells.size, |c| cells.at(c));
    for level in 1..LEVELS as i8 {
        let fits = Grid::new(cells.origin, cells.size, |c| {
            square.iter().all(|d| cells.at(c + *d) < level)
        });
        for (i, slot) in out.cells.iter_mut().enumerate() {
            let c = cells.origin + IVec2::new(i as i32 % cells.size, i as i32 / cells.size);
            if *slot < level && !square.iter().any(|d| fits.at(c - *d)) {
                *slot = level;
            }
        }
    }
    out
}

/// A pond lies in a basin: its cells and every cell round them on the floor, so there is a bank
/// to walk round it and a straight edge above that to set stairs on. Without it, filling hollows
/// raised a pond's cells round the water and left it pressed against a cliff.
fn basins(cells: &Grid<i8>, wet: &Grid<bool>) -> Grid<i8> {
    Grid::new(cells.origin, cells.size, |c| {
        let near = wet.at(c) || AROUND.iter().any(|d| wet.at(c + *d));
        if near { 0 } else { cells.at(c) }
    })
}

/// What the field alone says of a cell: its level, whether a pond reaches into it, and whether a
/// river does.
#[derive(Clone, Copy)]
struct Raw {
    rough: i8,
    wet: bool,
    river: bool,
}

static RAW: crate::memo::Points = crate::memo::Points::new();

thread_local! {
    static RAW_LAST: RefCell<crate::memo::LastBlock> = crate::memo::LastBlock::new();
}

/// Kept for every thread as a small whole number: chunks' margins overlap, so each cell is read
/// for hundreds of them.
fn raw(cell: IVec2) -> Raw {
    let kept = crate::memo::at_point(&RAW, &RAW_LAST, cell, || {
        let wet = wet(cell);
        // A cell with a pond in it is the floor from the start, so nothing is built up round it.
        let rough = if wet { 0 } else { rough(cell) };
        let river = wet && by_a_river(cell);
        f32::from(rough as u8 | u8::from(wet) << 4 | u8::from(river) << 5)
    }) as u8;
    Raw {
        rough: (kept & 0xF) as i8,
        wet: kept & 1 << 4 != 0,
        river: kept & 1 << 5 != 0,
    }
}

/// Every cell's level, from the cell at `first` across `size` of them; right only well inside.
fn cells_from(first: IVec2, size: i32) -> Grid<i8> {
    let raw = Grid::new(first, size, raw);
    let wet = Grid::new(first, size, |c| raw.at(c).wet);
    let rough = Grid::new(first, size, |c| raw.at(c).rough);
    // A river's basin before the opening as well as after: its valley cut through high ground
    // after it left a terrace a cell wide on either side, which the opening is there to widen.
    // A pond's only after, as it always was.
    let river = Grid::new(first, size, |c| raw.at(c).river);
    let carved = basins(&rough, &river);
    one_step(&basins(&closed(&opened(&one_step(&carved))), &wet))
}

/// How far a convex corner of `cell` toward `d` is cut back, picked per corner so the chamfers are
/// not all one size.
fn cut(cell: IVec2, d: IVec2, level: i8) -> i32 {
    let roll = unit(hash(cell * 4 + d + IVec2::splat(level as i32 * 7919)));
    CUT_SHORT + (roll * (CUT_LONG - CUT_SHORT + 1) as f32) as i32
}

/// Whether a tile is at or above `level`, from the cells: a cell's own level, with its convex
/// corners cut back and its concave ones filled, both at 45 degrees.
fn reaches(cells: &Grid<i8>, tile: IVec2, level: i8) -> bool {
    let c = cell_of(tile);
    let u = tile - c * CELL;
    let at = |cell: IVec2| cells.at(cell) >= level;
    let here = at(c);
    for d in [
        IVec2::new(-1, -1),
        IVec2::new(1, -1),
        IVec2::new(-1, 1),
        IVec2::new(1, 1),
    ] {
        let du = if d.x < 0 { u.x } else { CELL - 1 - u.x };
        let dv = if d.y < 0 { u.y } else { CELL - 1 - u.y };
        let a = at(c + IVec2::new(d.x, 0));
        let b = at(c + IVec2::new(0, d.y));
        let diagonal = at(c + d);
        if here && !a && !b && du + dv < cut(c, d, level) {
            return false;
        }
        // Filled only where the corner is a true inside corner, with ground on the diagonal too;
        // otherwise two plateaus meeting at a point would be joined by a bridge of fill.
        if !here && a && b && diagonal && du + dv < FILL {
            return true;
        }
    }
    here
}

/// Tiles of level and water worked out round a chunk for its stairs: a flight looks along its edge
/// past the places either side of it that it is weighed against, and those look past theirs.
const STAIR_MARGIN: i32 =
    2 * (STAIR_APART + 1) * STAIR_PITCH + STAIR_WIDE + STAIR_CLEAR + STAIR_DRY;

/// What the stairs round a chunk are decided from, with each place's verdict kept, since every tile
/// near it asks.
struct Ground {
    levels: Grid<i8>,
    water: Grid<bool>,
    fits: std::cell::RefCell<HashMap<(usize, i32, i32), bool>>,
}

fn work_out(chunk: ChunkCoord) -> Worked {
    #[cfg(test)]
    tests::worked(chunk);
    let base = chunk.origin_tile();
    let first = cell_of(base) - IVec2::splat(MARGIN_CELLS);
    let size = CHUNK_TILES as i32 / CELL + 2 * MARGIN_CELLS;
    let cells = cells_from(first, size);
    let level_of = |tile: IVec2| -> i8 {
        if is_water(tile) {
            return 0;
        }
        (1..LEVELS as i8)
            .take_while(|l| reaches(&cells, tile, *l))
            .count() as i8
    };
    let origin = base - IVec2::splat(STAIR_MARGIN);
    let span = CHUNK_TILES as i32 + 2 * STAIR_MARGIN;
    let ground = Ground {
        levels: Grid::new(origin, span, level_of),
        water: Grid::new(origin, span, is_water),
        fits: Default::default(),
    };

    let mut levels = Vec::with_capacity((CHUNK_TILES * CHUNK_TILES) as usize);
    let mut stairs = Vec::with_capacity(levels.capacity());
    for y in 0..CHUNK_TILES as i32 {
        for x in 0..CHUNK_TILES as i32 {
            let tile = base + IVec2::new(x, y);
            levels.push(ground.levels.at(tile));
            stairs.push(stair_on(&ground, tile).map_or(0, Stair::packed));
        }
    }
    Worked { levels, stairs }
}

/// Which way a flight of stairs goes down.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Descent {
    /// Cut into a wall, from its lip down to the ground at its foot.
    South,
    /// Over a plateau's back edge.
    North,
    /// Over its eastern edge.
    East,
    /// Over its western edge.
    West,
}

impl Descent {
    const ALL: [Descent; 4] = [Descent::South, Descent::North, Descent::East, Descent::West];

    /// A step down the flight, in tiles.
    pub fn down(self) -> IVec2 {
        match self {
            Descent::South => -IVec2::Y,
            Descent::North => IVec2::Y,
            Descent::East => IVec2::X,
            Descent::West => -IVec2::X,
        }
    }

    /// Along the edge the flight is set in.
    fn along(self) -> IVec2 {
        match self {
            Descent::South | Descent::North => IVec2::X,
            Descent::East | Descent::West => IVec2::Y,
        }
    }
}

/// A tile of a flight of stairs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Stair {
    /// Which way it goes down.
    pub descent: Descent,
    /// Which of its [`STAIR_WIDE`] tiles across this is, from the west or the south.
    pub across: u8,
    /// Which of its two rows this is: nought at the top.
    pub down: u8,
}

/// Tiles a flight is across.
pub const STAIR_WIDE: i32 = 3;

/// Tiles of edge either side of a flight that have to run straight for it to be set there.
pub(crate) const STAIR_CLEAR: i32 = 2;

/// Tiles between the places a flight may be set along an edge, and how many places either side a
/// set flight keeps clear of another.
const STAIR_PITCH: i32 = 4;

/// Tiles of dry ground a flight keeps between itself and any water, at its top, its foot and its
/// sides.
const STAIR_DRY: i32 = 4;
const STAIR_APART: i32 = 6;

impl Stair {
    fn packed(self) -> u8 {
        let descent = Descent::ALL
            .iter()
            .position(|d| *d == self.descent)
            .unwrap_or(0) as u8;
        1 + (descent | self.across << 2 | self.down << 4)
    }

    fn unpacked(byte: u8) -> Option<Self> {
        let bits = byte.checked_sub(1)?;
        Some(Self {
            descent: Descent::ALL[(bits & 3) as usize],
            across: (bits >> 2) & 3,
            down: (bits >> 4) & 1,
        })
    }
}

/// The top-of-flight tile of the middle of a flight at place `k` along the edge line `line`, for
/// stairs going down `descent`. Edges run on cell lines, so that is where the places are.
fn place(descent: Descent, line: i32, k: i32) -> IVec2 {
    let middle = k * STAIR_PITCH + STAIR_PITCH / 2;
    match descent {
        // The lip is the row north of the line; the wall falls south from it.
        Descent::South => IVec2::new(middle, line * CELL - 1),
        // The plateau is south of the line and the ground beyond it north.
        Descent::North => IVec2::new(middle, line * CELL - 1),
        Descent::East => IVec2::new(line * CELL - 1, middle),
        Descent::West => IVec2::new(line * CELL, middle),
    }
}

/// Whether a flight could be set at place `k`: the edge runs straight a few tiles either side,
/// one level down, and for a wall the ground at its foot is the lower level too.
fn fits(ground: &Grid<i8>, water: &Grid<bool>, descent: Descent, line: i32, k: i32) -> bool {
    let levels = ground;
    let top = place(descent, line, k);
    let down = descent.down();
    let along = descent.along();
    let (high, low) = match descent {
        Descent::South => (top + IVec2::Y, top),
        _ => (top, top + down),
    };
    let level = levels.at(high);
    if level == 0 {
        return false;
    }
    let reach = STAIR_WIDE / 2 + STAIR_CLEAR;
    // Nowhere near a pond: a flight that comes down into the water, or onto a strip of bank beside
    // it, is a way that goes nowhere.
    let dry = (-reach - STAIR_DRY..=reach + STAIR_DRY)
        .all(|i| (-STAIR_DRY..=STAIR_DRY + 3).all(|r| !water.at(high + along * i + down * r)));
    dry && (-reach..=reach).all(|i| {
        let step = along * i;
        let wall_clear = descent != Descent::South
            || (1..=3).all(|r| levels.at(high + step + down * r) == level - 1);
        levels.at(high + step) == level
            && levels.at(low + step) == level - 1
            && levels.at(high + step - down) == level
            && wall_clear
    }) && !by_town_water(high, along, down)
}

/// Whether a town's moat, pond or harbour lies within [`STAIR_DRY`] of a flight whose top row is
/// `high`, as the ground's own water is kept from it in [`fits`].
fn by_town_water(high: IVec2, along: IVec2, down: IVec2) -> bool {
    use crate::settlement::Lay;
    let reach = STAIR_WIDE / 2 + STAIR_CLEAR + STAIR_DRY;
    let (a, b) = (
        high - along * reach - down * STAIR_DRY,
        high + along * reach + down * (STAIR_DRY + 3),
    );
    let (low, high) = (a.min(b), a.max(b));
    crate::settlement::settlements().iter().any(|town| {
        town.grounds.iter().any(|ground| {
            ground.kind == Lay::Water
                && low.cmplt(ground.low + ground.size).all()
                && high.cmpge(ground.low).all()
        })
    })
}

/// Whether the flight at place `k` is the one set there: it fits, and no place near it along the
/// same edge that fits rolls lower.
fn set(ground: &Ground, descent: Descent, line: i32, k: i32) -> bool {
    let d = Descent::ALL.iter().position(|x| *x == descent).unwrap_or(0);
    let roll = |k: i32| unit(hash(IVec2::new(k * 4 + d as i32, line)));
    let fits = |k: i32| {
        if let Some(known) = ground.fits.borrow().get(&(d, line, k)) {
            return *known;
        }
        let known = fits(&ground.levels, &ground.water, descent, line, k);
        ground.fits.borrow_mut().insert((d, line, k), known);
        known
    };
    fits(k)
        && (by_a_way(descent, line, k)
            || (-STAIR_APART..=STAIR_APART)
                .filter(|o| *o != 0)
                .all(|o| !fits(k + o) || roll(k + o) > roll(k)))
}

/// Whether a town's street, lane or square runs over the edge at place `k`, from its top to its
/// foot: there a flight is set wherever it fits, so a town can climb from one level to the next
/// along its own ways rather than where the roll happens to put a flight.
fn by_a_way(descent: Descent, line: i32, k: i32) -> bool {
    use crate::settlement::Lay;
    let top = place(descent, line, k);
    let (high, low) = match descent {
        Descent::South => (top + IVec2::Y, top),
        _ => (top, top + descent.down()),
    };
    crate::settlement::settlements().iter().any(|town| {
        town.grounds.iter().any(|ground| {
            matches!(
                ground.kind,
                Lay::Street | Lay::Lane | Lay::Alley | Lay::Paving | Lay::Quay
            ) && ground.holds(high)
                && ground.holds(low)
        })
    })
}

/// The stair tile at `tile`, if a set flight covers it.
fn stair_on(ground: &Ground, tile: IVec2) -> Option<Stair> {
    for descent in Descent::ALL {
        let along = descent.along();
        let down = descent.down();
        // The two rows a flight covers, from its top: the lip and the row below for a wall, the
        // edge's two sides otherwise.
        for row in 0..2 {
            let top = tile - down * row;
            let line = match descent {
                Descent::South => (top.y + 1).div_euclid(CELL),
                Descent::North => (top.y + 1).div_euclid(CELL),
                Descent::East => (top.x + 1).div_euclid(CELL),
                Descent::West => top.x.div_euclid(CELL),
            };
            if place(descent, line, 0).dot(IVec2::ONE - along) != top.dot(IVec2::ONE - along) {
                continue;
            }
            let at = top.dot(along);
            let k = (at - STAIR_PITCH / 2 + 1).div_euclid(STAIR_PITCH);
            for k in [k, k - 1, k + 1] {
                let middle = place(descent, line, k).dot(along);
                let across = at - middle + STAIR_WIDE / 2;
                if (0..STAIR_WIDE).contains(&across) && set(ground, descent, line, k) {
                    return Some(Stair {
                        descent,
                        across: across as u8,
                        down: row as u8,
                    });
                }
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::height::{height, walkable};

    static WORKED: Mutex<Option<HashMap<IVec2, usize>>> = Mutex::new(None);

    #[allow(clippy::disallowed_methods, reason = "a test, on no frame")]
    pub(super) fn worked(chunk: ChunkCoord) {
        *WORKED
            .lock()
            .unwrap()
            .get_or_insert_with(HashMap::new)
            .entry(chunk.0)
            .or_default() += 1;
    }

    #[test]
    #[allow(clippy::disallowed_methods, reason = "a test, on no frame")]
    fn a_chunk_asked_after_by_many_threads_at_once_is_worked_out_once() {
        let chunk = ChunkCoord(IVec2::new(-4093, 2711));
        let asking: Vec<_> = (0..8)
            .map(|_| std::thread::spawn(move || level(chunk.origin_tile())))
            .collect();
        let answers: Vec<i32> = asking.into_iter().map(|t| t.join().unwrap()).collect();
        assert!(answers.windows(2).all(|two| two[0] == two[1]));
        let times = WORKED.lock().unwrap().as_ref().unwrap()[&chunk.0];
        assert_eq!(times, 1, "worked out {times} times");
    }

    /// The level asked without the stairs is the level: at the spawn's settlements, over the
    /// coast, on the realm's edge and far past it, across the seams of its blocks.
    #[test]
    fn a_bare_level_is_the_level() {
        for middle in [
            IVec2::new(0, 128),
            IVec2::new(600, 700),
            IVec2::new(1450, -1450),
            IVec2::new(-7680, -7552),
        ] {
            let mut levels = std::collections::HashSet::new();
            for y in (-70..70).step_by(3) {
                for x in (-70..70).step_by(3) {
                    let tile = middle + IVec2::new(x, y);
                    let bare = bare_level(tile);
                    assert_eq!(bare < 0, is_water(tile), "{tile}");
                    assert_eq!(bare.max(0), level(tile), "{tile}");
                    levels.insert(bare);
                }
            }
            assert!(levels.len() > 1, "all one level round {middle}");
        }
    }

    /// Regions of one level that a walker from the spawn cannot get onto, out of all regions bigger
    /// than `least` tiles in the window.
    fn unreached(r: i32, least: usize) -> (usize, usize) {
        use std::collections::{HashSet, VecDeque};
        let inside = |t: IVec2| t.x.abs() < r && t.y.abs() < r;
        let steps = [IVec2::X, -IVec2::X, IVec2::Y, -IVec2::Y];
        let mut reached = HashSet::new();
        let mut queue = VecDeque::from([IVec2::ZERO]);
        reached.insert(IVec2::ZERO);
        while let Some(t) = queue.pop_front() {
            for s in steps {
                let n = t + s;
                if inside(n) && !reached.contains(&n) && walkable(n) {
                    reached.insert(n);
                    queue.push_back(n);
                }
            }
        }
        let mut seen = HashSet::new();
        let (mut regions, mut missed) = (0, 0);
        for y in -r + 1..r {
            for x in -r + 1..r {
                let start = IVec2::new(x, y);
                if seen.contains(&start) || !walkable(start) || crate::terrain::is_water(start) {
                    continue;
                }
                let level = height(start);
                let mut region = vec![start];
                seen.insert(start);
                let mut i = 0;
                while i < region.len() {
                    let t = region[i];
                    i += 1;
                    for s in steps {
                        let n = t + s;
                        if inside(n)
                            && !seen.contains(&n)
                            && walkable(n)
                            && !crate::terrain::is_water(n)
                            && height(n) == level
                        {
                            seen.insert(n);
                            region.push(n);
                        }
                    }
                }
                // A region the window cuts off may have its stairs outside it.
                let cut_off = region
                    .iter()
                    .any(|t| t.x.abs() >= r - 1 || t.y.abs() >= r - 1);
                if region.len() >= least && !cut_off {
                    regions += 1;
                    if !region.iter().any(|t| reached.contains(t)) {
                        missed += 1;
                    }
                }
            }
        }
        (missed, regions)
    }

    /// The walk rule alone, with no level asked, keeps a walker off a plateau but by its stairs.
    #[test]
    fn a_level_is_only_changed_on_stairs() {
        let mut stairs = 0usize;
        for t in around(160) {
            if !walkable(t) {
                continue;
            }
            for d in [IVec2::X, IVec2::Y] {
                let n = t + d;
                if walkable(n) && height(n) != height(t) {
                    assert!(
                        crate::height::flight_at(t).is_some()
                            || crate::height::flight_at(n).is_some(),
                        "{t} steps to {n} with no stairs between"
                    );
                    stairs += 1;
                }
            }
        }
        assert!(stairs > 20, "only {stairs} steps on stairs to measure");
    }

    #[test]
    fn no_flight_comes_down_into_a_towns_water() {
        let moat = crate::settlement::settlements()
            .iter()
            .flat_map(|town| &town.grounds)
            .find(|ground| ground.name.as_deref() == Some("the east moat"))
            .expect("rareford has no east moat");
        let margin = IVec2::splat(STAIR_DRY);
        for y in moat.low.y - margin.y..moat.low.y + moat.size.y + margin.y {
            for x in moat.low.x - margin.x..moat.low.x + moat.size.x + margin.x {
                let tile = IVec2::new(x, y);
                assert_eq!(stair_at(tile), None, "a flight at {tile} by the moat");
            }
        }
    }

    /// Every plateau and terrace the world makes can be walked onto from the spawn by stairs.
    #[test]
    fn every_plateau_is_reached_by_stairs() {
        let (missed, regions) = unreached(384, 64);
        assert!(regions > 10, "only {regions} regions to measure");
        assert_eq!(
            missed, 0,
            "{missed} of {regions} regions have no way onto them"
        );
    }

    fn around(r: i32) -> impl Iterator<Item = IVec2> {
        (-r..r).flat_map(move |y| (-r..r).map(move |x| IVec2::new(x, y)))
    }

    #[test]
    fn neighbouring_tiles_are_never_more_than_a_level_apart() {
        for t in around(96) {
            let here = level(t);
            for d in [IVec2::X, IVec2::Y, IVec2::ONE, IVec2::new(1, -1)] {
                assert!(
                    (level(t + d) - here).abs() <= 1,
                    "{t} and {} are two levels apart",
                    t + d
                );
            }
        }
    }

    #[test]
    fn a_level_is_the_same_from_either_side_of_a_seam() {
        for chunk in [
            IVec2::new(0, 0),
            IVec2::new(-1, 0),
            IVec2::new(3, -2),
            IVec2::new(9, -9),
        ] {
            let own = work_out(ChunkCoord(chunk));
            // Worked out again from a chunk away: the cells it reads are the same ones.
            let base = ChunkCoord(chunk).origin_tile();
            let first = cell_of(base + IVec2::X * CHUNK_TILES as i32) - IVec2::splat(MARGIN_CELLS);
            let size = CHUNK_TILES as i32 / CELL + 2 * MARGIN_CELLS;
            let cells = cells_from(first, size);
            for y in 0..CHUNK_TILES as i32 {
                for x in CHUNK_TILES as i32 - 8..CHUNK_TILES as i32 {
                    let tile = base + IVec2::new(x, y);
                    if is_water(tile) {
                        continue;
                    }
                    let there = (1..LEVELS as i8)
                        .take_while(|l| reaches(&cells, tile, *l))
                        .count();
                    assert_eq!(
                        own.levels[(y * CHUNK_TILES as i32 + x) as usize] as usize,
                        there,
                        "{tile} depends on which chunk it was worked out for"
                    );
                }
            }
        }
    }
}
