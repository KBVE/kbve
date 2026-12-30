//! What is built, filed by chunk, so a question about one tile reads the
//! chunk it is in rather than every structure in the world. Tests hold it to
//! the scans `structures` keeps, as `covers_scan`, for what runs before this
//! can be built.
//!
//! A per-tile answer is a bit in a dense grid a chunk; a per-point one reads
//! the few footprints filed under the chunks its reach overlaps, in footprint
//! order, so the first match is the scan's.

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use bevy_math::{IVec2, Vec2};
use once_cell::race::OnceBox;

use crate::chunk::{
    CHUNK_SPAN, CHUNK_TILES, ChunkCoord, TILE_SIZE, TILES_PER_CHUNK, world_to_tile,
};
use crate::estate::{self, Estate, Stamp};
use crate::noise::smoothstep;
use crate::settlement::Ground;
use crate::structures::{self, WALL};

/// Tiles out from a footprint the ground is worn to the full, and to nothing.
pub const WORN_FULL: f32 = 1.0;
/// See [`WORN_FULL`].
pub const WORN_REACH: f32 = 3.5;

/// A tile a tower stands on, or a house or the tile of ground kept clear round
/// one.
pub const STANDS: u8 = 1;
/// A tile of a settlement's open ground: a square, a lane, a garden, a prop.
pub const GROUND: u8 = 2;
/// A tile in or beside anything built, as the router's survey bounds it.
pub const NEAR: u8 = 4;
/// A lane or a square is laid on the tile: `settlement::trodden`.
pub const TRODDEN: u8 = 8;
/// Inside a settlement's bounds, built on or not: `props::in_town`.
pub const TOWN: u8 = 16;
/// A curtain wall stands on the tile.
pub const WALLED: u8 = 32;

/// One byte a tile, filed by chunk: a grid the size of the world that costs
/// only where something is marked.
#[derive(Default, Clone)]
pub struct TileBits {
    chunks: HashMap<IVec2, Box<[u8; TILES_PER_CHUNK]>>,
    /// While some chunks are surveyed again, those, and every mark outside
    /// them dropped.
    only: Option<HashSet<IVec2>>,
}

impl TileBits {
    fn slot(tile: IVec2) -> (IVec2, usize) {
        let chunk = ChunkCoord::from_tile(tile).0;
        let local = tile - chunk * CHUNK_TILES as i32;
        (chunk, (local.y * CHUNK_TILES as i32 + local.x) as usize)
    }

    /// `bits` set on `tile`, beside whatever it had.
    pub fn mark(&mut self, tile: IVec2, bits: u8) {
        let (chunk, at) = Self::slot(tile);
        if self
            .only
            .as_ref()
            .is_some_and(|only| !only.contains(&chunk))
        {
            return;
        }
        self.chunks
            .entry(chunk)
            .or_insert_with(|| Box::new([0; TILES_PER_CHUNK]))[at] |= bits;
    }

    /// What is marked on `tile`; nought where nothing is.
    pub fn get(&self, tile: IVec2) -> u8 {
        let (chunk, at) = Self::slot(tile);
        self.chunks.get(&chunk).map_or(0, |bits| bits[at])
    }

    /// `bits` set on every tile from `low` to `high`, both included.
    pub fn mark_span(&mut self, low: IVec2, high: IVec2, bits: u8) {
        for y in low.y..=high.y {
            for x in low.x..=high.x {
                self.mark(IVec2::new(x, y), bits);
            }
        }
    }
}

/// What a footprint is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    /// A dock tower's stone core: the `n`th of [`structures::all`].
    Core(u32),
    /// A dock tower's lift shaft, and which of its cars rides in it.
    Shaft(u32, u8),
    /// A house's inside, wall middle to wall middle, by its id.
    House(u16),
}

/// A rectangle of the world something built takes, in world units: `low`
/// included, `high` not, as a structure's own area holds a point.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Footprint {
    /// What it is.
    pub kind: Kind,
    /// Its south-west corner.
    pub low: Vec2,
    /// Its north-east corner.
    pub high: Vec2,
}

impl Footprint {
    fn holds(&self, at: Vec2) -> bool {
        at.cmpge(self.low).all() && at.cmplt(self.high).all()
    }

    fn grown(&self, by: f32) -> (Vec2, Vec2) {
        (self.low - Vec2::splat(by), self.high + Vec2::splat(by))
    }

    /// What the ground is worn by: a tower's core and shaft as they stand, a
    /// house out to its walls' outer faces.
    fn worn_by(&self) -> (Vec2, Vec2) {
        match self.kind {
            Kind::House(_) => self.grown(WALL / 2.0 * TILE_SIZE as f32),
            _ => (self.low, self.high),
        }
    }

    fn meets(&self, low: Vec2, high: Vec2) -> bool {
        self.low.cmple(high).all() && self.high.cmpge(low).all()
    }
}

/// How far `at` is from the rectangle, nought inside it: `structures`'
/// `Area::distance`, the same arithmetic in the same order.
fn distance((low, high): (Vec2, Vec2), at: Vec2) -> f32 {
    (low - at).max(at - high).max(Vec2::ZERO).length()
}

/// Everything built, filed by chunk.
#[derive(Default, Clone)]
pub struct BuiltIndex {
    footprints: Vec<Footprint>,
    /// Each chunk's footprints, in the order they were added: lowest first, so
    /// a walk through them meets them in the order a scan would.
    filed: HashMap<IVec2, Vec<u32>>,
    tiles: TileBits,
    towers: u32,
    /// The chunks whose tiles were surveyed again rather than kept from the
    /// rows' index.
    resurveyed: Vec<IVec2>,
}

static WORLD: OnceBox<BuiltIndex> = OnceBox::new();

thread_local! {
    static STANDING: RefCell<Option<(Stamp, Arc<BuiltIndex>)>> = const { RefCell::new(None) };
}

static STANDING_SHARED: crate::memo::Stamped<Arc<BuiltIndex>> = crate::memo::Stamped::new();

thread_local! {
    static AS_MADE: Cell<bool> = const { Cell::new(false) };
}

/// `work` run where [`current`] answers as the world was made: for laying roads and generated
/// places, which a changed estate's index asks for, so laying them by that index would never end.
pub(crate) fn as_made<T>(work: impl FnOnce() -> T) -> T {
    struct Leave(bool);
    impl Drop for Leave {
        fn drop(&mut self) {
            AS_MADE.set(self.0);
        }
    }
    let _leave = Leave(AS_MADE.replace(true));
    work()
}

/// `ask` put to everything built as the estate this thread reads stands it:
/// the rows' index while nothing is changed or inside [`as_made`], and otherwise
/// one made from it once for each change.
pub fn current<T>(ask: impl FnOnce(&BuiltIndex) -> T) -> T {
    if AS_MADE.get() {
        return ask(BuiltIndex::world());
    }
    let stamp = estate::stamp();
    if stamp.is_rows() {
        return ask(BuiltIndex::world());
    }
    let index = STANDING_SHARED.recall(&STANDING, stamp, || {
        Arc::new(BuiltIndex::world().standing(&estate::current()))
    });
    ask(&index)
}

impl BuiltIndex {
    /// Nothing built.
    pub fn new() -> Self {
        Self::default()
    }

    /// Everything the rows build, filed once and shared: it is the same on
    /// every thread, and a race to build it builds it twice and keeps one.
    /// What a generated place is laid out round, whatever is changed since:
    /// see [`current`] for the world as it stands.
    pub fn world() -> &'static BuiltIndex {
        WORLD.get_or_init(|| Box::new(Self::survey()))
    }

    /// Every tower, house and settlement the rows build, in the order
    /// `structures` and `settlement` list them.
    pub fn survey() -> Self {
        Self::survey_of(&Estate::rows())
    }

    /// Every tower, house and settlement of `estate`.
    pub fn survey_of(estate: &Estate) -> Self {
        let mut index = Self::new();
        for structure in structures::baked() {
            index.add_tower(structure.core_rect(), &structure.shaft_rects());
        }
        index.add_houses(estate);
        for settlement in crate::settlement::settlements() {
            index.add_settlement_in(settlement, estate);
        }
        index
    }

    fn add_houses(&mut self, estate: &Estate) {
        for house in estate.standing() {
            self.add_house(house.house, house.lot.corner, house.plan.size());
        }
    }

    /// This, the rows' index, as `estate` stands: its footprints filed
    /// again, which is a few hundred rectangles, and its tiles surveyed again
    /// only in the chunks a change of `estate`'s touches.
    pub fn standing(&self, estate: &Estate) -> BuiltIndex {
        let chunks: HashSet<IVec2> = estate
            .touched()
            .into_iter()
            .flat_map(|(low, high)| {
                let (low, high) = (low - IVec2::splat(2), high + IVec2::splat(2));
                let (first, last) = (ChunkCoord::from_tile(low).0, ChunkCoord::from_tile(high).0);
                (first.y..=last.y)
                    .flat_map(move |y| (first.x..=last.x).map(move |x| IVec2::new(x, y)))
            })
            .collect();
        let mut index = BuiltIndex {
            tiles: self.tiles.clone(),
            ..BuiltIndex::new()
        };
        for chunk in &chunks {
            index.tiles.chunks.remove(chunk);
        }
        index.tiles.only = Some(chunks.clone());
        for structure in structures::baked() {
            index.add_tower(structure.core_rect(), &structure.shaft_rects());
        }
        index.add_houses(estate);
        let reach = |settlement: &crate::settlement::SettlementRow| {
            let (low, high) = (
                ChunkCoord::from_tile(settlement.origin - IVec2::splat(2)).0,
                ChunkCoord::from_tile(settlement.origin + settlement.extent + IVec2::splat(2)).0,
            );
            chunks
                .iter()
                .any(|chunk| chunk.cmpge(low).all() && chunk.cmple(high).all())
        };
        for settlement in crate::settlement::settlements() {
            if reach(settlement) {
                index.add_settlement_in(settlement, estate);
            }
        }
        index.tiles.only = None;
        let mut resurveyed: Vec<IVec2> = chunks.into_iter().collect();
        resurveyed.sort_by_key(|chunk| (chunk.y, chunk.x));
        index.resurveyed = resurveyed;
        index
    }

    /// The chunks [`Self::standing`] surveyed again, south-west first.
    pub fn resurveyed(&self) -> &[IVec2] {
        &self.resurveyed
    }

    /// A settlement's open ground and walls, as `settlement` answers for
    /// them, within its reach; and the span over what is solid on it --
    /// fences, wells, stalls, walls, water -- which the router looks closer
    /// near, as its own survey marks it.
    pub fn add_settlement(&mut self, settlement: &crate::settlement::SettlementRow) {
        self.add_settlement_in(settlement, &estate::current());
    }

    /// [`Self::add_settlement`] as `estate` stands what is built on it.
    pub fn add_settlement_in(
        &mut self,
        settlement: &crate::settlement::SettlementRow,
        estate: &Estate,
    ) {
        let (low, extent) = (settlement.origin, settlement.extent);
        let within = |tile: IVec2| {
            let reach = tile - low;
            reach.cmpge(IVec2::ZERO).all() && reach.cmplt(extent).all()
        };
        self.tiles.mark_span(low, low + extent - IVec2::ONE, TOWN);
        let grounds = estate.grounds(settlement);
        for tile in grounds.iter().flat_map(Ground::tiles) {
            if within(tile) {
                self.tiles.mark(tile, GROUND);
            }
        }
        for wall in &settlement.walls {
            self.add_ground(wall.low, wall.size, within);
            for tile in (0..wall.size.y)
                .flat_map(|y| (0..wall.size.x).map(move |x| wall.low + IVec2::new(x, y)))
            {
                if within(tile) {
                    self.tiles.mark(tile, WALLED);
                }
            }
        }
        for prop in &settlement.props {
            self.add_ground(prop.at.floor().as_ivec2(), IVec2::ONE, within);
        }
        for y in low.y..low.y + extent.y {
            for x in low.x..low.x + extent.x {
                let at = IVec2::new(x, y);
                if settlement.trodden_on(&grounds, at) {
                    self.tiles.mark(at, TRODDEN);
                }
            }
        }
        let tile = TILE_SIZE as f32;
        let bounds = settlement
            .solids_in(estate)
            .into_iter()
            .map(|(low, high)| (world_to_tile(low * tile), world_to_tile(high * tile)))
            .reduce(|(a, b), (c, d)| (a.min(c), b.max(d)));
        if let Some((low, high)) = bounds {
            self.tiles
                .mark_span(low - IVec2::ONE, high + IVec2::ONE * 2, NEAR);
        }
    }

    fn file(&mut self, footprint: Footprint) {
        let at = self.footprints.len() as u32;
        let (low, high) = (
            ChunkCoord::from_world(footprint.low).0,
            ChunkCoord::from_world(footprint.high).0,
        );
        for y in low.y..=high.y {
            for x in low.x..=high.x {
                self.filed.entry(IVec2::new(x, y)).or_default().push(at);
            }
        }
        self.footprints.push(footprint);
    }

    /// A dock tower with its core at `core` and its lift's shafts, a car
    /// each, at `shafts`, low and high corners in the world, as `structures`
    /// sizes them.
    pub fn add_tower(&mut self, core: (Vec2, Vec2), shafts: &[(Vec2, Vec2)]) {
        let tower = self.towers;
        self.towers += 1;
        let tile = TILE_SIZE as f32;
        let shafts = shafts
            .iter()
            .enumerate()
            .map(|(which, shaft)| (Kind::Shaft(tower, which as u8), *shaft));
        for (kind, (low, high)) in std::iter::once((Kind::Core(tower), core)).chain(shafts) {
            let footprint = Footprint { kind, low, high };
            let (first, last) = (world_to_tile(low), world_to_tile(high));
            for y in first.y..=last.y {
                for x in first.x..=last.x {
                    let at = IVec2::new(x, y);
                    if footprint.holds((at.as_vec2() + Vec2::splat(0.5)) * tile) {
                        self.tiles.mark(at, STANDS);
                    }
                }
            }
            self.tiles
                .mark_span(first - IVec2::splat(1), last + IVec2::splat(1), NEAR);
            self.file(footprint);
        }
    }

    /// House `id`, its inside's south-west tile at `corner` and `size` tiles
    /// across and deep. Added in id order, as `structures::houses` lists them.
    pub fn add_house(&mut self, id: u16, corner: IVec2, size: IVec2) {
        let tile = TILE_SIZE as f32;
        let origin = corner.as_vec2() * tile;
        let footprint = Footprint {
            kind: Kind::House(id),
            low: origin,
            high: origin + size.as_vec2() * tile,
        };
        let (low, high) = (corner - IVec2::ONE, corner + size);
        self.tiles.mark_span(low, high, STANDS);
        self.tiles
            .mark_span(low - IVec2::ONE, high + IVec2::ONE, NEAR);
        self.file(footprint);
    }

    /// Open ground from `low`, `size` tiles across and deep, on the tiles of
    /// it `within` allows: a settlement's ground counts only inside its reach.
    pub fn add_ground(&mut self, low: IVec2, size: IVec2, within: impl Fn(IVec2) -> bool) {
        for y in low.y..low.y + size.y {
            for x in low.x..low.x + size.x {
                let at = IVec2::new(x, y);
                if within(at) {
                    self.tiles.mark(at, GROUND);
                }
            }
        }
    }

    /// The bits marked on `tile`: [`STANDS`], [`GROUND`], [`NEAR`].
    pub fn bits(&self, tile: IVec2) -> u8 {
        self.tiles.get(tile)
    }

    /// Whether anything built takes `tile`, settlement ground and all, for
    /// what grows and what lies about: `structures::covers`.
    pub fn covers(&self, tile: IVec2) -> bool {
        self.bits(tile) & (STANDS | GROUND) != 0
    }

    /// Whether a house or a curtain wall stands on `tile`, or the ground
    /// kept clear round a house: what a tree's crown would grow through.
    pub fn raised(&self, tile: IVec2) -> bool {
        self.bits(tile) & (STANDS | WALLED) != 0
    }

    /// Whether `tile` is inside a settlement's bounds: [`TOWN`].
    pub fn town(&self, tile: IVec2) -> bool {
        self.bits(tile) & TOWN != 0
    }

    /// Whether settlement ground takes `tile`: `settlement::covers`.
    pub fn ground(&self, tile: IVec2) -> bool {
        self.bits(tile) & GROUND != 0
    }

    /// Whether `tile` is in or beside anything built: the router's
    /// `Built::near`.
    pub fn near(&self, tile: IVec2) -> bool {
        self.bits(tile) & NEAR != 0
    }

    /// The footprints within `reach` of `at`, in the order they were added.
    pub fn around(&self, at: Vec2, reach: f32) -> Around<'_> {
        assert!(
            reach <= CHUNK_SPAN,
            "a reach past a chunk spans more chunks than are kept"
        );
        let (low, high) = (at - Vec2::splat(reach), at + Vec2::splat(reach));
        let (first, last) = (
            ChunkCoord::from_world(low).0,
            ChunkCoord::from_world(high).0,
        );
        let mut lists: [&[u32]; 9] = [&[]; 9];
        let mut count = 0;
        for y in first.y..=last.y {
            for x in first.x..=last.x {
                if let Some(filed) = self.filed.get(&IVec2::new(x, y)) {
                    lists[count] = filed.as_slice();
                    count += 1;
                }
            }
        }
        Around {
            index: self,
            lists,
            count,
            low,
            high,
        }
    }

    /// Which house `at` is inside, if any: `structures::inside`.
    pub fn inside(&self, at: Vec2) -> Option<u16> {
        self.around(at, 0.0)
            .find_map(|footprint| match footprint.kind {
                Kind::House(id) if footprint.holds(at) => Some(id),
                _ => None,
            })
    }

    /// The houses whose inside is within `reach` of `at`, lowest id first:
    /// the ones the walk rule asks about a body there, out of every house.
    pub fn houses_near(&self, at: Vec2, reach: f32) -> impl Iterator<Item = u16> + '_ {
        self.around(at, reach)
            .filter_map(move |footprint| match footprint.kind {
                Kind::House(id) => {
                    let (low, high) = footprint.grown(reach);
                    (at.cmpge(low).all() && at.cmplt(high).all()).then_some(id)
                }
                _ => None,
            })
    }

    /// The tower whose shaft or core `at` is in, the shaft first: what
    /// `stands_on` and `elevation` ask before a house.
    pub fn tower_at(&self, at: Vec2) -> Option<Kind> {
        let mut core = None;
        for footprint in self.around(at, 0.0) {
            match footprint.kind {
                Kind::Shaft(..) if footprint.holds(at) => return Some(footprint.kind),
                Kind::Core(_) if core.is_none() && footprint.holds(at) => {
                    core = Some(footprint.kind);
                }
                _ => {}
            }
        }
        core
    }

    /// How trodden the ground at a tile corner is: `structures::worn`.
    pub fn worn(&self, corner: IVec2) -> f32 {
        let laid = [IVec2::ZERO, IVec2::X, IVec2::Y, IVec2::ONE]
            .into_iter()
            .any(|off| self.bits(corner - off) & TRODDEN != 0);
        if laid {
            return 1.0;
        }
        let at = corner.as_vec2() * TILE_SIZE as f32;
        let reach = WORN_REACH * TILE_SIZE as f32;
        self.around(at, reach + WALL * TILE_SIZE as f32)
            .map(|footprint| {
                let near = distance(footprint.worn_by(), at) / TILE_SIZE as f32;
                1.0 - smoothstep(WORN_FULL, WORN_REACH, near)
            })
            .fold(0.0, f32::max)
    }

    /// How many footprints are filed.
    pub fn len(&self) -> usize {
        self.footprints.len()
    }

    /// Whether nothing is filed.
    pub fn is_empty(&self) -> bool {
        self.footprints.is_empty()
    }
}

/// The footprints filed under the chunks a square of the world overlaps that
/// meet the square, each once and in the order they were added: the lists
/// are each in that order, and this walks them together.
pub struct Around<'a> {
    index: &'a BuiltIndex,
    lists: [&'a [u32]; 9],
    count: usize,
    low: Vec2,
    high: Vec2,
}

impl<'a> Iterator for Around<'a> {
    type Item = &'a Footprint;

    fn next(&mut self) -> Option<&'a Footprint> {
        // Most squares lie in one chunk, and one list needs no merging.
        if self.count == 1 {
            while let Some((&first, rest)) = self.lists[0].split_first() {
                self.lists[0] = rest;
                let footprint = &self.index.footprints[first as usize];
                if footprint.meets(self.low, self.high) {
                    return Some(footprint);
                }
            }
            return None;
        }
        loop {
            let least = self.lists[..self.count]
                .iter()
                .filter_map(|list| list.first().copied())
                .min()?;
            for list in &mut self.lists[..self.count] {
                if list.first() == Some(&least) {
                    *list = &list[1..];
                }
            }
            let footprint = &self.index.footprints[least as usize];
            if footprint.meets(self.low, self.high) {
                return Some(footprint);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::hint::black_box;
    use std::time::Instant;

    use super::*;

    const TILE: f32 = TILE_SIZE as f32;

    /// The tiles round everything the world has built, with room to spare.
    fn reach_of(index: &BuiltIndex) -> (IVec2, IVec2) {
        let mut low = IVec2::MAX;
        let mut high = IVec2::MIN;
        for footprint in &index.footprints {
            low = low.min(world_to_tile(footprint.low));
            high = high.max(world_to_tile(footprint.high));
        }
        for settlement in crate::settlement::settlements() {
            low = low.min(settlement.origin);
            high = high.max(settlement.origin + settlement.extent);
        }
        (low - IVec2::splat(6), high + IVec2::splat(6))
    }

    #[test]
    fn the_world_index_answers_as_the_scans_do() {
        let index = BuiltIndex::world();
        let (low, high) = reach_of(index);
        let mut built = 0;
        for y in low.y..=high.y {
            for x in low.x..=high.x {
                let tile = IVec2::new(x, y);
                assert_eq!(index.covers(tile), structures::covers_scan(tile), "{tile}");
                assert_eq!(
                    index.ground(tile),
                    crate::settlement::covers(tile),
                    "{tile}"
                );
                // The router's survey takes every tower, and a town's dock
                // tower is filed with its place rather than here.
                let by_a_town_tower = crate::transport::stations::placed()
                    .iter()
                    .any(|dock| (dock.stands / TILE - tile.as_vec2()).abs().max_element() < 16.0);
                if !by_a_town_tower {
                    assert_eq!(
                        index.near(tile),
                        structures::House::built(|b| b.near(tile)),
                        "{tile}"
                    );
                }
                assert_eq!(index.worn(tile), structures::worn_scan(tile), "{tile}");
                for nudge in [Vec2::splat(0.5), Vec2::ZERO, Vec2::new(0.99, 0.01)] {
                    let at = (tile.as_vec2() + nudge) * TILE;
                    assert_eq!(index.inside(at), structures::inside_scan(at), "{at}");
                }
                built += usize::from(index.covers(tile));
            }
        }
        assert!(built > 0, "the world has something built in it");
    }

    /// Every answer of two indexes over the tiles from `low` to `high`.
    fn agree(one: &BuiltIndex, other: &BuiltIndex, low: IVec2, high: IVec2) {
        for y in low.y..=high.y {
            for x in low.x..=high.x {
                let tile = IVec2::new(x, y);
                assert_eq!(one.bits(tile), other.bits(tile), "{tile}");
                assert_eq!(one.worn(tile), other.worn(tile), "{tile}");
                let at = (tile.as_vec2() + Vec2::splat(0.5)) * TILE;
                assert_eq!(one.inside(at), other.inside(at), "{at}");
            }
        }
    }

    /// With nothing changed the index as the estate stands is the rows'
    /// own, and nothing of it is surveyed again.
    #[test]
    fn an_estate_with_nothing_changed_surveys_nothing_again() {
        let rows = BuiltIndex::world();
        let standing = rows.standing(&Estate::rows());
        assert!(standing.resurveyed().is_empty());
        let (low, high) = reach_of(rows);
        agree(rows, &standing, low, high);
    }

    /// A swap surveys again the chunks under the lot, before and after, and
    /// those alone; and what it makes is what a survey of the whole changed
    /// estate makes.
    #[test]
    fn a_swap_surveys_again_only_the_chunks_it_touched() {
        let field = crate::settlement::settlements()
            .iter()
            .find(|settlement| settlement.slug == "long-field-village")
            .unwrap();
        let lot = estate::LotRef {
            town: estate::Town::Row(field.id),
            lot: 2,
        };
        let inn = Estate::rows().stand(lot).unwrap();
        let swap = estate::Swap::Lot {
            lot,
            to: Some(estate::Stand {
                building: crate::settlement::RowId::of("bakery"),
                ..inn
            }),
        };
        estate::scoped(Estate::rows(), || {
            estate::change(swap);
            let changed = estate::current();
            let mut wanted: Vec<IVec2> = Vec::new();
            for (low, high) in changed.touched() {
                let (first, last) = (
                    ChunkCoord::from_tile(low - IVec2::splat(2)).0,
                    ChunkCoord::from_tile(high + IVec2::splat(2)).0,
                );
                for y in first.y..=last.y {
                    for x in first.x..=last.x {
                        wanted.push(IVec2::new(x, y));
                    }
                }
            }
            wanted.sort_by_key(|chunk| (chunk.y, chunk.x));
            wanted.dedup();
            let resurveyed = current(|index| index.resurveyed().to_vec());
            assert_eq!(resurveyed, wanted);
            assert!(resurveyed.len() <= 4, "{resurveyed:?}");
            let whole = BuiltIndex::survey_of(&changed);
            let (low, high) = reach_of(BuiltIndex::world());
            current(|index| agree(index, &whole, low, high));
            for y in low.y..=high.y {
                for x in low.x..=high.x {
                    let tile = IVec2::new(x, y);
                    if !resurveyed.contains(&ChunkCoord::from_tile(tile).0) {
                        assert_eq!(
                            current(|index| index.bits(tile)),
                            BuiltIndex::world().bits(tile),
                            "{tile}"
                        );
                    }
                }
            }
            let gone = (IVec2::new(-30, 22) + IVec2::new(9, 3)).as_vec2() * TILE;
            assert_eq!(BuiltIndex::world().inside(gone), Some(2));
            assert_eq!(current(|index| index.inside(gone)), None);
        });
    }

    /// A way laid again surveys again the chunks under it, before and after,
    /// and those alone; and what it makes is what a survey of the whole
    /// changed estate makes.
    #[test]
    fn a_way_swap_surveys_again_only_the_chunks_it_touched() {
        let field = crate::settlement::settlements()
            .iter()
            .find(|settlement| settlement.slug == "long-field-village")
            .unwrap();
        let alley = crate::streets::WayRef {
            town: estate::Town::Row(field.id),
            way: 7,
        };
        let was = Estate::rows().way(alley).unwrap();
        let points = [
            IVec2::new(-42, 72),
            IVec2::new(-42, 78),
            IVec2::new(-48, 78),
            IVec2::new(-42, 84),
        ];
        let swap = crate::streets::WaySwap {
            way: alley,
            to: Some(crate::streets::Way {
                line: crate::streets::Line::new(&points).unwrap(),
                ..was
            }),
        };
        estate::scoped(Estate::rows(), || {
            assert_eq!(estate::current().check_way(swap), Ok(()));
            estate::change_way(swap);
            let changed = estate::current();
            let mut wanted: Vec<IVec2> = Vec::new();
            for (low, high) in changed.touched() {
                let (first, last) = (
                    ChunkCoord::from_tile(low - IVec2::splat(2)).0,
                    ChunkCoord::from_tile(high + IVec2::splat(2)).0,
                );
                for y in first.y..=last.y {
                    for x in first.x..=last.x {
                        wanted.push(IVec2::new(x, y));
                    }
                }
            }
            wanted.sort_by_key(|chunk| (chunk.y, chunk.x));
            wanted.dedup();
            let resurveyed = current(|index| index.resurveyed().to_vec());
            assert_eq!(resurveyed, wanted);
            assert!(resurveyed.len() <= 4, "{resurveyed:?}");
            let whole = BuiltIndex::survey_of(&changed);
            let (low, high) = reach_of(BuiltIndex::world());
            current(|index| agree(index, &whole, low, high));
            let mut moved = 0;
            for y in low.y..=high.y {
                for x in low.x..=high.x {
                    let tile = IVec2::new(x, y);
                    let (now, rows) = (
                        current(|index| index.bits(tile)),
                        BuiltIndex::world().bits(tile),
                    );
                    if !resurveyed.contains(&ChunkCoord::from_tile(tile).0) {
                        assert_eq!(now, rows, "{tile}");
                    }
                    moved += usize::from(now != rows);
                }
            }
            assert!(moved > 0, "the way moved nothing");
        });
    }

    #[test]
    fn a_tower_is_found_shaft_first() {
        let index = BuiltIndex::world();
        for (n, structure) in structures::baked().enumerate() {
            let n = n as u32;
            assert_eq!(index.tower_at(structure.stands), Some(Kind::Core(n)));
            assert_eq!(index.tower_at(structure.car()), Some(Kind::Shaft(n, 0)));
            assert_eq!(index.tower_at(structure.car_of(1)), Some(Kind::Shaft(n, 1)));
            assert_eq!(
                index.tower_at(structure.stands - Vec2::splat(40.0 * TILE)),
                None
            );
        }
    }

    #[test]
    fn a_footprint_across_chunks_is_met_once() {
        let mut index = BuiltIndex::new();
        let edge = CHUNK_TILES as i32;
        index.add_house(0, IVec2::new(edge - 3, edge - 3), IVec2::new(6, 6));
        index.add_house(1, IVec2::new(edge + 8, edge - 3), IVec2::new(4, 4));
        let at = Vec2::splat(edge as f32 * TILE);
        assert_eq!(index.around(at, 4.0 * TILE).count(), 1);
        assert_eq!(index.around(at, CHUNK_SPAN).count(), 2);
        assert_eq!(index.inside(at), Some(0));
        let near: Vec<u16> = index.houses_near(at, 9.5 * TILE).collect();
        assert_eq!(near, [0, 1]);
    }

    /// A town of `n` houses on a grid of plots, and a tower at each corner of
    /// it: what the scans and the index are both put to.
    fn city(n: u16) -> (Vec<(u16, IVec2, IVec2)>, Vec<Vec2>) {
        let across = f32::from(n).sqrt().ceil() as i32;
        let houses = (0..n)
            .map(|id| {
                let i = i32::from(id);
                let size = IVec2::new(5 + i % 4, 4 + (i / 3) % 3);
                (id, IVec2::new(i % across * 12, i / across * 11), size)
            })
            .collect();
        let far = across as f32 * 12.0 * TILE;
        let towers = vec![
            Vec2::new(-80.0, -80.0),
            Vec2::new(far + 80.0, -80.0),
            Vec2::new(-80.0, far + 80.0),
            Vec2::new(far + 80.0, far + 80.0),
        ];
        (houses, towers)
    }

    /// The scans as `structures` writes them, put to a list rather than the
    /// world's own: what a city's lookups cost today.
    /// A tower's core and its shafts, low and high corners.
    type ScannedTower = ((Vec2, Vec2), Vec<(Vec2, Vec2)>);

    struct Scan {
        houses: Vec<(u16, IVec2, IVec2)>,
        towers: Vec<ScannedTower>,
    }

    impl Scan {
        fn room(corner: IVec2, size: IVec2) -> (Vec2, Vec2) {
            let origin = corner.as_vec2() * TILE;
            (origin, origin + size.as_vec2() * TILE)
        }

        fn holds((low, high): (Vec2, Vec2), at: Vec2) -> bool {
            at.cmpge(low).all() && at.cmplt(high).all()
        }

        fn covers(&self, tile: IVec2) -> bool {
            let middle = (tile.as_vec2() + Vec2::splat(0.5)) * TILE;
            self.towers.iter().any(|(core, shafts)| {
                Self::holds(*core, middle) || shafts.iter().any(|shaft| Self::holds(*shaft, middle))
            }) || self.houses.iter().any(|(_, corner, size)| {
                let (low, high) = (*corner - IVec2::ONE, *corner + *size);
                tile.cmpge(low).all() && tile.cmple(high).all()
            })
        }

        fn inside(&self, at: Vec2) -> Option<u16> {
            self.houses
                .iter()
                .find(|(_, corner, size)| Self::holds(Self::room(*corner, *size), at))
                .map(|(id, ..)| *id)
        }

        fn worn(&self, corner: IVec2) -> f32 {
            let at = corner.as_vec2() * TILE;
            let walls = Vec2::splat(WALL / 2.0 * TILE);
            let indoors = self
                .houses
                .iter()
                .map(|(_, corner, size)| {
                    let (low, high) = Self::room(*corner, *size);
                    distance((low - walls, high + walls), at)
                })
                .fold(f32::INFINITY, f32::min);
            let indoors = 1.0 - smoothstep(WORN_FULL, WORN_REACH, indoors / TILE);
            self.towers
                .iter()
                .map(|(core, shafts)| {
                    let near = shafts
                        .iter()
                        .map(|shaft| distance(*shaft, at))
                        .fold(distance(*core, at), f32::min)
                        / TILE;
                    1.0 - smoothstep(WORN_FULL, WORN_REACH, near)
                })
                .fold(indoors, f32::max)
        }
    }

    fn built_city(n: u16) -> (Scan, BuiltIndex) {
        let (houses, towers) = city(n);
        let mut index = BuiltIndex::new();
        let towers: Vec<ScannedTower> = towers
            .into_iter()
            .map(|stands| {
                let tower = structures::Structure::at(stands, structures::SHAPES[0]);
                (tower.core_rect(), tower.shaft_rects().to_vec())
            })
            .collect();
        for (core, shafts) in &towers {
            index.add_tower(*core, shafts);
        }
        for (id, corner, size) in &houses {
            index.add_house(*id, *corner, *size);
        }
        (Scan { houses, towers }, index)
    }

    #[test]
    fn a_city_of_a_hundred_answers_as_its_scan_does() {
        let (scan, index) = built_city(100);
        for y in -12..130 {
            for x in -12..130 {
                let tile = IVec2::new(x, y);
                assert_eq!(index.covers(tile), scan.covers(tile), "{tile}");
                assert_eq!(index.worn(tile), scan.worn(tile), "{tile}");
                let at = (tile.as_vec2() + Vec2::splat(0.5)) * TILE;
                assert_eq!(index.inside(at), scan.inside(at), "{at}");
                assert_eq!(
                    index.inside(tile.as_vec2() * TILE),
                    scan.inside(tile.as_vec2() * TILE)
                );
            }
        }
    }

    /// Lookups a second, the best of a few rounds so one descheduled round
    /// does not decide it.
    fn rate(tiles: &[IVec2], ask: impl Fn(IVec2) -> f32) -> f64 {
        (0..5)
            .map(|_| {
                let start = Instant::now();
                let mut sum = 0.0;
                for &tile in tiles {
                    sum += ask(black_box(tile));
                }
                black_box(sum);
                tiles.len() as f64 / start.elapsed().as_secs_f64()
            })
            .fold(0.0, f64::max)
    }

    #[test]
    #[ignore = "a race against the clock; run in release"]
    fn a_city_of_a_hundred_is_looked_up_faster_than_it_is_scanned() {
        let (scan, index) = built_city(100);
        let tiles: Vec<IVec2> = (0..40_000)
            .map(|i| IVec2::new(i % 200 - 30, (i / 200) % 140 - 10))
            .collect();
        let middle = |tile: IVec2| (tile.as_vec2() + Vec2::splat(0.5)) * TILE;
        let asks: [(&str, f64, f64); 3] = [
            (
                "covers",
                rate(&tiles, |t| f32::from(u8::from(scan.covers(t)))),
                rate(&tiles, |t| f32::from(u8::from(index.covers(t)))),
            ),
            (
                "inside",
                rate(&tiles, |t| scan.inside(middle(t)).map_or(0.0, f32::from)),
                rate(&tiles, |t| index.inside(middle(t)).map_or(0.0, f32::from)),
            ),
            (
                "worn",
                rate(&tiles, |t| scan.worn(t)),
                rate(&tiles, |t| index.worn(t)),
            ),
        ];
        for (ask, scanned, indexed) in asks {
            println!(
                "{ask}: scan {:.2} M/s, index {:.2} M/s, {:.1}x",
                scanned / 1e6,
                indexed / 1e6,
                indexed / scanned
            );
            assert!(
                indexed > scanned,
                "{ask}: the index ({indexed:.0}/s) is no faster than the scan ({scanned:.0}/s)"
            );
        }
    }
}
