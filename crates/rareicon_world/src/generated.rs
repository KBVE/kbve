//! The places [`crate::settle_gen`] lays out, standing in the world: a
//! function of their region, so never sent or stored, and kept a while, a
//! city taking tens of milliseconds to lay out.
//!
//! Laying a place out sees no generated place, and every question here
//! answers "nothing" on a thread laying one out, so a place never depends on
//! which came first and never waits on itself.

use std::cell::RefCell;
use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Mutex, MutexGuard, TryLockError};

use bevy_math::{IVec2, Vec2};

use crate::built_index::{BuiltIndex, TRODDEN};
use crate::chunk::TILE_SIZE;
use crate::estate::{Roofing, Style, Walls};
use crate::settle::region_of;
use crate::settle_gen::{self, LotKey, Site, Tier};
use crate::settlement::{BuildingRow, RowId, SettlementRow, building};
use crate::structures::{House, Plan};

/// The first house number a generated place's houses take. Baked houses are
/// numbered from nought and stay below it.
pub const FIRST_HOUSE: u16 = 0x8000;

/// Regions along each axis before a house number repeats: two houses with one
/// number are this many regions apart, further than anything asks across.
const WRAP: i32 = 16;

/// Lots a place may number. A city lays out under a hundred.
pub const MOST_LOTS: u16 = 128;

/// Places kept, shared by every thread, before the one asked about longest ago
/// is let go. Nine round each of a few players, and the ones they walk past.
#[cfg(not(test))]
const KEPT: usize = 48;

/// Every test in a run shares the one store, and between them they lay out
/// far more places than one player stands among: kept to the game's size, one
/// test's place was put out of mind by another's and laid out again.
#[cfg(test)]
const KEPT: usize = 4096;

/// Tiles past a place's site that its ground is worn to, so a question about
/// the ground just outside it still finds it.
const MARGIN: i32 = 5;

/// Regions either side of a tile's own whose places could hold it: as far as
/// the furthest any tier reaches past its region, worn margin and all.
const LOOK: i32 = up_to_regions(settle_gen::MOST_REACH - crate::settle::NODE_INSET + MARGIN);

/// The regions [`LOOK`] round a tile's own, its own among them.
const LOOKED: usize = ((2 * LOOK + 1) * (2 * LOOK + 1)) as usize;

/// Regions either side of a site's own whose sites could overlap it: two
/// places reach toward each other, each from inside its own square.
const OVERLAPS: i32 = up_to_regions(2 * (settle_gen::MOST_REACH - crate::settle::NODE_INSET));

/// Whole regions `tiles` takes, rounded up.
const fn up_to_regions(tiles: i32) -> i32 {
    (tiles + crate::settle::REGION - 1) / crate::settle::REGION
}

/// The site a region's place is laid out on, if one is:
/// [`settle_gen::site_of`], less one that overlaps a neighbour's that
/// outranks it, the bigger, then the one further south and west. Only sites
/// are compared, so it is a question about nodes alone.
pub fn kept_site(region: IVec2) -> Option<Site> {
    if let Some(grown) = crate::estate::grown(region) {
        return Some(grown);
    }
    site_as_made(region)
}

/// [`kept_site`] as the world was made, before any place grew: what the
/// roads are routed round. Routed round a grown site, an end that laid a
/// province after the growth would route its ways apart from one that laid
/// it before, and every place laid round them apart too.
pub fn site_as_made(region: IVec2) -> Option<Site> {
    KEPT_SITES_SHARED.recall(&KEPT_SITES, SITES_KEPT, region, || work_out_site(region))
}

/// [`kept_site`] as a tick or a frame may ask it, which works none out:
/// `None` while nobody has, and `Some(None)` where no place stands. A thread
/// that may build works it out.
pub fn known_site(region: IVec2) -> Option<Option<Site>> {
    if let Some(grown) = crate::estate::grown(region) {
        return Some(Some(grown));
    }
    match crate::settle::network::may_build() {
        true => Some(site_as_made(region)),
        false => KEPT_SITES_SHARED.known(&KEPT_SITES, SITES_KEPT, region),
    }
}

thread_local! {
    static KEPT_SITES: RefCell<crate::memo::TileMap<IVec2, Option<Site>>> = RefCell::new(crate::memo::TileMap::default());
}

/// Whether every site [`find`] reads round `at`, in world units, and
/// `regions` further, is worked out, without working any out: what a client's
/// frame asks first. Asked from the call, so whatever is kept of an answer is
/// the whole answer.
pub fn sites_known(at: Vec2, regions: i32) -> bool {
    thread_local! {
        static KNOWN: RefCell<VecDeque<(IVec2, i32)>> = const { RefCell::new(VecDeque::new()) };
    }
    let home = region_of((at / TILE_SIZE as f32).floor().as_ivec2());
    if KNOWN.with_borrow(|known| known.contains(&(home, regions))) {
        return true;
    }
    let reach = LOOK + regions;
    let known = (-reach..=reach).all(|y| {
        (-reach..=reach).all(|x| {
            KEPT_SITES_SHARED
                .known(&KEPT_SITES, SITES_KEPT, home + IVec2::new(x, y))
                .is_some()
        })
    });
    if known {
        KNOWN.with_borrow_mut(|known| {
            known.truncate(KNOWN_HOMES - 1);
            known.push_front((home, regions));
        });
    }
    known
}

/// Every thread's kept sites forgotten, so a test can ask with them cold.
#[cfg(test)]
pub(crate) fn forget_sites() {
    KEPT_SITES_SHARED.forget();
}

/// Every thread's kept sites: a function of the world as made. Asked afresh,
/// levelling every body was 0.8 s of the server's first tick.
///
/// Started again only past what a server is ever walked over: a tick goes
/// without the houses round somebody until the sites are worked out anew.
static KEPT_SITES_SHARED: crate::memo::Shared<IVec2, Option<Site>> =
    crate::memo::Shared::new(1 << 18);

/// How many regions' sites a thread keeps.
const SITES_KEPT: usize = 1024;

fn work_out_site(region: IVec2) -> Option<Site> {
    #[cfg(any(test, feature = "lay-on-ask"))]
    crate::settle::network::never_as_a_frame("a site was worked out", region);
    let _blind = Laying::begin();
    let site = settle_gen::site_of(region)?;
    let (low, high) = site.bounds();
    // A neighbour's site is only worked out where its tier could outrank
    // this one: the tier is a hash, the site asks the ground.
    let outranked = (-OVERLAPS..=OVERLAPS)
        .flat_map(|y| (-OVERLAPS..=OVERLAPS).map(move |x| IVec2::new(x, y)))
        .filter(|step| *step != IVec2::ZERO)
        .filter(|step| {
            settle_gen::tier_of(region + *step)
                .is_some_and(|tier| rank(tier, region + *step) > rank(site.tier, site.seed))
        })
        .filter_map(|step| settle_gen::site_of(region + step))
        .any(|other| {
            let (their_low, their_high) = other.bounds();
            let overlaps = low.cmplt(their_high).all() && their_low.cmplt(high).all();
            overlaps && outranks(&other, &site)
        });
    (!outranked).then_some(site)
}

/// The site a region's place of `tier` would take grown one more, if it has
/// room to: one that stands where [`settle_gen::site_at`] allows and over no
/// neighbour's kept site, whichever outranks, so nothing laid out round it
/// changes when it grows.
pub fn room_to_grow(region: IVec2, tier: Tier) -> Option<Site> {
    kept_site(region)?;
    let grown = grown_site(region, tier.grows_into()?)?;
    let (low, high) = grown.bounds();
    let crowded = (-OVERLAPS..=OVERLAPS)
        .flat_map(|y| (-OVERLAPS..=OVERLAPS).map(move |x| IVec2::new(x, y)))
        .filter(|step| *step != IVec2::ZERO)
        .filter_map(|step| kept_site(region + step))
        .any(|other| {
            let (their_low, their_high) = other.bounds();
            low.cmplt(their_high).all() && their_low.cmplt(high).all()
        });
    (!crowded).then_some(grown)
}

/// The site `region`'s place takes at a `tier` it was not made at, kept for
/// every thread: worked out by the worker that asks whether a place has room
/// to grow, and read by the tick that then grows it.
pub(crate) fn grown_site(region: IVec2, tier: Tier) -> Option<Site> {
    thread_local! {
        static GROWN: RefCell<crate::memo::TileMap<(IVec2, Tier), Option<Site>>> =
            RefCell::new(crate::memo::TileMap::default());
    }
    static GROWN_SHARED: crate::memo::Shared<(IVec2, Tier), Option<Site>> =
        crate::memo::Shared::new(SITES_KEPT);
    GROWN_SHARED.recall(&GROWN, SITES_KEPT, (region, tier), || {
        let _blind = Laying::begin();
        settle_gen::site_at(region, tier)
    })
}

fn outranks(a: &Site, b: &Site) -> bool {
    rank(a.tier, a.seed) > rank(b.tier, b.seed)
}

fn rank(tier: Tier, seed: IVec2) -> (Tier, i32, i32) {
    (tier, -seed.y, -seed.x)
}

/// The number the house on `key`'s lot is known by: the low bits of its
/// region and its lot, above [`FIRST_HOUSE`].
pub fn house_id(key: LotKey) -> u16 {
    let wrap = |at: i32| at.rem_euclid(WRAP) as u16;
    debug_assert!(key.lot < MOST_LOTS);
    FIRST_HOUSE | (wrap(key.region.x) << 11) | (wrap(key.region.y) << 7) | key.lot
}

/// The lot house `id` stands on, the one of that number nearest `near`, a
/// world tile; `None` for a baked house.
pub fn key_of(id: u16, near: IVec2) -> Option<LotKey> {
    if id < FIRST_HOUSE {
        return None;
    }
    let bits = IVec2::new(i32::from((id >> 11) & 15), i32::from((id >> 7) & 15));
    let home = region_of(near);
    let region = home + (bits - home).rem_euclid(IVec2::splat(WRAP));
    let region = region
        - IVec2::select(
            (region - home).cmpgt(IVec2::splat(WRAP / 2)),
            IVec2::splat(WRAP),
            IVec2::ZERO,
        );
    Some(LotKey {
        region,
        lot: id & (MOST_LOTS - 1),
    })
}

/// A generated place, laid out, typed as a baked row is, and filed.
pub struct Place {
    /// The region it was laid out for.
    pub region: IVec2,
    /// What it was built to: its site's tier, or smaller.
    pub tier: Tier,
    /// The site it was laid out on: a grown place's is its grown site.
    pub site: Site,
    /// It as a settlement row: its lots, ground and props.
    pub row: SettlementRow,
    /// Its airship dock's row, standing a little way off by the road: its own
    /// row, as a hand-made dock is, so the town's streets are the town's.
    pub dock: Option<SettlementRow>,
    /// Each lot a house stands on, in lot order, and the dock's tower last.
    pub houses: Vec<Raised>,
    /// What it takes, as the baked index files the baked world: its houses
    /// and its open ground.
    index: BuiltIndex,
    /// Its people, made the first time they are asked after.
    people: once_cell::race::OnceBox<std::sync::Arc<[crate::villagers::Villager]>>,
}

/// A house of a generated place.
#[derive(Clone, Copy)]
pub struct Raised {
    /// Its lot.
    pub key: LotKey,
    /// The row it is built as.
    pub building: &'static BuildingRow,
    /// It where it stands, numbered by [`house_id`].
    pub house: House,
    /// What it is built of over its row's: see [`styled`].
    pub style: Style,
}

/// Of a hundred of a town's houses, how many are roofed as the town mostly
/// is, and how many as their own row is; the rest take any covering.
const TOWN_ROOFED: u32 = 50;
/// See [`TOWN_ROOFED`].
const ROW_ROOFED: u32 = 25;
/// Of a hundred, how many are walled as their row is; the rest all in stone,
/// all in timber or close studded, a third each.
const ROW_WALLED: u32 = 55;
/// Storeys past which a house is never thatched: a townhouse under straw.
const THATCHED_UP_TO: u8 = 2;

/// A house's materials over its row's: rolled from its town and its lot, so
/// a street of one row is not one house over and over, and a town keeps a
/// roof of its own. Only a dwelling: a chapel, a store or a smithy is known
/// by how it is built.
pub fn styled(region: IVec2, lot: u16, building: &BuildingRow, plan: &Plan) -> Style {
    if !matches!(
        settle_gen::Role::of(building),
        Some(settle_gen::Role::House | settle_gen::Role::Farm)
    ) {
        return Style::ROW;
    }
    let roll = |salt: u32| {
        let mut h = (region.x as u32).wrapping_mul(0x9E37_79B1)
            ^ (region.y as u32).wrapping_mul(0x85EB_CA77)
            ^ salt.wrapping_mul(0xC2B2_AE3D);
        h ^= h >> 15;
        h = h.wrapping_mul(0x2C1B_3C6D);
        h ^= h >> 12;
        h = h.wrapping_mul(0x297A_2D39);
        h ^ (h >> 15)
    };
    const ROOFS: [Roofing; 3] = [Roofing::Clay, Roofing::Slate, Roofing::Thatch];
    let mine = roll(1 + u32::from(lot));
    let roof = match mine % 100 {
        n if n < TOWN_ROOFED => Some(ROOFS[(roll(0) % 3) as usize]),
        n if n < TOWN_ROOFED + ROW_ROOFED => None,
        _ => Some(ROOFS[((mine / 100) % 3) as usize]),
    };
    let roof = match roof {
        Some(Roofing::Thatch) if plan.storeys() > THATCHED_UP_TO => Some(Roofing::Slate),
        roof => roof,
    };
    let walls = match (mine / 300) % 100 {
        n if n < ROW_WALLED => None,
        n => Some([Walls::Stone, Walls::Timber, Walls::CloseStudded][(n % 3) as usize]),
    };
    Style { walls, roof }
}

impl Place {
    /// Everybody living here, made once a laying: see
    /// [`crate::villagers::residents_of`].
    pub fn people(&self) -> std::sync::Arc<[crate::villagers::Villager]> {
        self.people
            .get_or_init(|| Box::new(crate::villagers::people_here(self).into()))
            .clone()
    }

    /// `site` laid out, from the baked building rows.
    pub fn lay(site: &Site) -> Place {
        crate::settle::network::building(|| Place::laid_out(site))
    }

    fn laid_out(site: &Site) -> Place {
        let made = {
            let _laying = Laying::begin();
            settle_gen::generate(site)
        };
        let slug = format!("generated-{}-{}", site.seed.x, site.seed.y);
        let row = SettlementRow::from_layout(RowId::of(&slug), slug, String::new(), &made.layout);
        let dock = crate::transport::stations::of_town(site.seed).map(dock_row);
        let houses = row
            .lots
            .iter()
            .enumerate()
            .filter_map(|(at, lot)| {
                let key = LotKey {
                    region: site.seed,
                    lot: u16::try_from(at).ok().filter(|lot| *lot < DOCK_LOT)?,
                };
                if row.refused(lot).is_some() {
                    return None;
                }
                let building = building(lot.building);
                let row: &'static Plan = building.facing(lot.facing).ok()?;
                let style = styled(site.seed, key.lot, building, row);
                let plan = crate::estate::plan_of(building, lot.facing, style).ok()?;
                Some(Raised {
                    key,
                    building,
                    house: House {
                        id: house_id(key),
                        corner: lot.corner,
                        plan,
                    },
                    style,
                })
            })
            .collect::<Vec<Raised>>();
        let tower = dock.as_ref().and_then(|dock| {
            let lot = dock.lots.first()?;
            let building = building(lot.building);
            let plan: &'static Plan = building.facing(lot.facing).ok()?;
            let key = LotKey {
                region: site.seed,
                lot: DOCK_LOT,
            };
            Some(Raised {
                key,
                building,
                house: House {
                    id: house_id(key),
                    corner: lot.corner,
                    plan,
                },
                style: Style::ROW,
            })
        });
        let mut houses = houses;
        houses.extend(tower);
        let mut place = Place {
            region: site.seed,
            tier: made.tier,
            site: *site,
            row,
            dock,
            houses,
            index: BuiltIndex::new(),
            people: once_cell::race::OnceBox::new(),
        };
        place.file();
        place
    }

    fn file(&mut self) {
        for raised in &self.houses {
            let house = raised.house;
            self.index
                .add_house(house.id, house.corner, house.plan.size());
        }
        self.index.add_settlement(&self.row);
        if let Some(dock) = &self.dock {
            self.index.add_settlement(dock);
        }
        if let Some(dock) = crate::transport::stations::of_town(self.region) {
            let tower = crate::structures::Structure::at(dock.stands, dock.half);
            self.index
                .add_tower(tower.core_rect(), &tower.shaft_rects());
        }
    }

    /// Its site's south-west tile and the tile past its north-east one, with
    /// [`MARGIN`] round them: nothing it takes or wears is outside.
    pub fn bounds(&self) -> (IVec2, IVec2) {
        let margin = IVec2::splat(MARGIN);
        (
            self.row.origin - margin,
            self.row.origin + self.row.extent + margin,
        )
    }

    /// Whether `tile` is within [`Self::bounds`].
    pub fn holds(&self, tile: IVec2) -> bool {
        let (low, high) = self.bounds();
        tile.cmpge(low).all() && tile.cmplt(high).all()
    }

    /// What it takes, filed: its houses by [`house_id`], and its open ground.
    pub fn index(&self) -> &BuiltIndex {
        &self.index
    }

    /// The lot a house of it stands on: its dock's tower's, or the town's.
    pub fn lot_of(&self, key: LotKey) -> Option<&crate::settlement::Lot> {
        match key.lot == DOCK_LOT {
            true => self.dock.as_ref()?.lots.first(),
            false => self.row.lots.get(usize::from(key.lot)),
        }
    }

    /// Its house numbered `id`, if it has one.
    pub fn house(&self, id: u16) -> Option<&Raised> {
        self.houses.iter().find(|raised| raised.house.id == id)
    }

    /// Whether a lane or a square is laid on `tile`.
    pub fn trodden(&self, tile: IVec2) -> bool {
        self.index.bits(tile) & TRODDEN != 0
    }
}

/// `None` while a thread is laying the place out; a region that builds
/// nothing is never kept.
#[derive(Default)]
struct Kept {
    places: HashMap<IVec2, Option<Arc<Place>>>,
    order: VecDeque<IVec2>,
}

static KEPT_PLACES: Mutex<Option<Kept>> = Mutex::new(None);

/// Rung when a place somebody was laying out is kept.
#[allow(clippy::disallowed_types, reason = "waited on only where `WAITS`")]
static LAID_OUT: std::sync::Condvar = std::sync::Condvar::new();

/// A browser's main thread throws rather than blocks, so there a busy lock or
/// a place another thread is on means laying it out again: the
/// `plateau` cache's rule, for the reason it gives.
const WAITS: bool = cfg!(not(target_arch = "wasm32"));

/// Whether another thread holds the kept places right now, so a [`laid`] that
/// found nothing may find it on asking again.
pub fn busy() -> bool {
    KEPT_PLACES.try_lock().is_err()
}

/// The place laid out for `region`, if one already is: never laying it out,
/// never waiting on the lock or on a thread laying it out.
pub fn laid(region: IVec2) -> Option<Arc<Place>> {
    let grown = crate::estate::grown(region);
    let kept = KEPT_PLACES.try_lock().ok()?;
    kept.as_ref()?
        .places
        .get(&region)?
        .clone()
        .filter(|place| is_current(place, grown))
}

/// Whether `place` is laid out as its region's place stands: a place laid
/// before it grew is not.
fn is_current(place: &Place, grown: Option<Site>) -> bool {
    grown.is_none_or(|site| place.site == site)
}

#[allow(
    clippy::disallowed_methods,
    reason = "waits only where `WAITS`, and no browser frame runs there"
)]
fn kept() -> Option<MutexGuard<'static, Option<Kept>>> {
    let kept = match WAITS {
        true => KEPT_PLACES.lock().ok(),
        false => match KEPT_PLACES.try_lock() {
            Ok(kept) => Some(kept),
            Err(TryLockError::WouldBlock) => return None,
            Err(TryLockError::Poisoned(_)) => None,
        },
    };
    Some(kept.expect("generated places poisoned"))
}

/// The place laid out for `region`, if it builds one: laid out the first time
/// any thread asks, and kept.
pub fn place(region: IVec2) -> Option<Arc<Place>> {
    let site = kept_site(region)?;
    Some(shared(&site))
}

#[allow(
    clippy::disallowed_methods,
    reason = "waits only where `WAITS`, and no browser frame runs there"
)]
fn shared(site: &Site) -> Arc<Place> {
    let region = site.seed;
    let Some(mut guard) = kept() else {
        return Arc::new(Place::lay(site));
    };
    loop {
        let held = guard.get_or_insert_with(Kept::default);
        match held.places.get(&region) {
            Some(Some(place)) if place.site == *site => return place.clone(),
            Some(None) if WAITS => {
                guard = LAID_OUT.wait(guard).expect("generated places poisoned");
            }
            Some(Some(_)) | None if WAITS => {
                held.places.insert(region, None);
                drop(guard);
                let mut claim = Claim(region, None);
                let place = Arc::new(Place::lay(site));
                claim.1 = Some(place.clone());
                return place;
            }
            _ => {
                drop(guard);
                let place = Arc::new(Place::lay(site));
                if let Some(mut guard) = kept() {
                    keep(guard.get_or_insert_with(Kept::default), region, &place);
                }
                return place;
            }
        }
    }
}

/// A place being laid out: kept when let go, or given up if laying it out
/// unwound, so nobody waits on it for ever.
struct Claim(IVec2, Option<Arc<Place>>);

impl Drop for Claim {
    fn drop(&mut self) {
        if let Some(mut guard) = kept() {
            let kept = guard.get_or_insert_with(Kept::default);
            match &self.1 {
                Some(place) => keep(kept, self.0, place),
                None => {
                    kept.places.remove(&self.0);
                }
            }
        }
        LAID_OUT.notify_all();
        crate::memo::made_more();
    }
}

fn keep(kept: &mut Kept, region: IVec2, place: &Arc<Place>) {
    #[cfg(test)]
    tests::laid(region);
    if kept.places.len() >= KEPT
        && let Some(oldest) = kept.order.pop_front()
    {
        kept.places.remove(&oldest);
    }
    if !matches!(
        kept.places.insert(region, Some(place.clone())),
        Some(Some(_))
    ) {
        kept.order.push_back(region);
    }
}

thread_local! {
    static LAYING: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// While a thread lays a place out, or finds which stand round a tile, every
/// generated place is out of its sight: damp ground asks how worn it is,
/// which asks the places, and would wait on its own claim. Worn ground stops
/// short of damp, so nothing read differs.
pub(crate) struct Laying(bool);

/// Blind to every generated place while what it returns is held: for a
/// question about sites alone, which must not lay a place out to answer.
pub(crate) fn blind() -> Laying {
    Laying::begin()
}

impl Laying {
    fn begin() -> Laying {
        Laying(LAYING.replace(true))
    }
}

impl Drop for Laying {
    fn drop(&mut self) {
        LAYING.set(self.0);
    }
}

/// The sites round one region, and their places once asked for: what a
/// thread asks about the tiles of that region, without the lock.
struct Around {
    stamp: crate::estate::Stamp,
    sites: Vec<(IVec2, IVec2, IVec2, Option<Arc<Place>>)>,
}

/// Homes [`sites_known`] remembers as known, per thread: a server asks for
/// every player each tick.
const KNOWN_HOMES: usize = 32;

/// Homes a thread keeps the sites of before starting again. Four, a tick
/// walking bodies in a hundred and more homes worked their sites out a
/// thousand times a tick.
const HOMES: usize = 256;

thread_local! {
    static AROUND: RefCell<crate::memo::TileMap<IVec2, Around>> =
        RefCell::new(crate::memo::TileMap::default());
}

/// `ask` put to each place whose bounds hold `tile` and is laid out, until it
/// answers. Asked on every stride, so no lock and no allocation, and it never
/// lays one out itself: see [`within_into`]. Where nobody has worked out the
/// sites round `tile` it goes without, and says so to whatever keeps the
/// answer; a worker is asked for them: see [`take_wanted`].
pub fn find<T>(tile: IVec2, mut ask: impl FnMut(&Place) -> Option<T>) -> Option<T> {
    if LAYING.get() {
        return None;
    }
    // Blind for the whole question: finding the places asks where their
    // nodes stand, which asks the ground, which asks what is worn here.
    let _blind = Laying::begin();
    let home = region_of(tile);
    // A place grown or a lot swapped since makes the sites and places held
    // round a home stale with the estate they were found in.
    let stamp = crate::estate::stamp();
    let mut held: [Option<Arc<Place>>; LOOKED] = std::array::from_fn(|_| None);
    let mut wanted: [Option<IVec2>; LOOKED] = [None; LOOKED];
    let known =
        AROUND.with_borrow(|homes| homes.get(&home).is_some_and(|around| around.stamp == stamp));
    // Worked out before the borrow, which nothing it asks may find held.
    let fresh = match known {
        true => None,
        false => match sites_round(home) {
            Some(sites) => Some(sites),
            None => {
                crate::memo::went_without();
                want(home);
                return None;
            }
        },
    };
    AROUND.with_borrow_mut(|homes| {
        if let Some(sites) = fresh {
            if homes.len() >= HOMES {
                homes.clear();
            }
            homes.insert(home, Around { stamp, sites });
        }
        let Some(around) = homes.get(&home) else {
            return;
        };
        for (at, (region, low, high, place)) in around.sites.iter().enumerate() {
            if tile.cmpge(*low).all() && tile.cmplt(*high).all() {
                match place {
                    Some(place) => held[at] = Some(place.clone()),
                    None => wanted[at] = Some(*region),
                }
            }
        }
    });
    // Laid out outside the borrow: laying out asks the ground, and nothing
    // the ground asks may find this thread's borrow held.
    for (at, region) in wanted.iter().enumerate() {
        let Some(region) = *region else { continue };
        held[at] = match crate::settle::network::may_build() {
            true => place(region),
            false => laid(region),
        };
        if held[at].is_none() {
            crate::memo::went_without();
        }
        AROUND.with_borrow_mut(|homes| {
            if let Some(around) = homes.get_mut(&home).filter(|around| around.stamp == stamp) {
                around.sites[at].3.clone_from(&held[at]);
            }
        });
    }
    held.iter().flatten().find_map(|place| ask(place))
}

/// Every site [`sites_round`] reads for a body at `at`, in world units, or
/// for one a region on from it, worked out: on a worker ahead of the body,
/// the frame that asks what it stands on reads them rather than working
/// them out, which held the first frame in play over a second.
pub fn work_out_sites_round(at: Vec2) {
    work_out_sites(
        region_of((at / TILE_SIZE as f32).floor().as_ivec2()),
        LOOK + 1,
    );
}

fn work_out_sites(home: IVec2, reach: i32) {
    let mut more = false;
    for y in -reach..=reach {
        for x in -reach..=reach {
            let region = home + IVec2::new(x, y);
            more |= KEPT_SITES_SHARED
                .known(&KEPT_SITES, SITES_KEPT, region)
                .is_none();
            site_as_made(region);
        }
    }
    // What went without them may be whole now.
    if more {
        crate::memo::made_more();
    }
}

/// Homes [`find`] was asked in with the sites round them not worked out.
static WANTED: Mutex<VecDeque<IVec2>> = Mutex::new(VecDeque::new());

/// Homes wanted at once: past it one is asked for again next time.
const MOST_WANTED: usize = 64;

fn want(home: IVec2) {
    if let Ok(mut wanted) = WANTED.try_lock()
        && wanted.len() < MOST_WANTED
        && !wanted.contains(&home)
    {
        wanted.push_back(home);
    }
}

/// The home first asked in with the sites round it not worked out, for a
/// streamer to have a worker [`work_out_wanted`]: a body walking far from
/// every player is in country nobody streams. One at a time, as a page
/// without workers does the work between two frames.
pub fn take_wanted() -> Option<IVec2> {
    WANTED.try_lock().ok()?.pop_front()
}

/// The sites a question about a tile of `home` reads worked out: for a worker.
pub fn work_out_wanted(home: IVec2) {
    work_out_sites(home, LOOK);
}

/// The sites a question about a tile of `home` reads, or `None` while one of
/// them is not known.
#[allow(clippy::type_complexity)]
fn sites_round(home: IVec2) -> Option<Vec<(IVec2, IVec2, IVec2, Option<Arc<Place>>)>> {
    let mut found = Vec::new();
    for y in -LOOK..=LOOK {
        for x in -LOOK..=LOOK {
            let Some(site) = known_site(home + IVec2::new(x, y))? else {
                continue;
            };
            let (low, high) = takes(&site);
            let margin = IVec2::splat(MARGIN);
            found.push((site.seed, low - margin, high + margin, None));
        }
    }
    Some(found)
}

/// What a site's place takes once laid out: its site, and its dock's row
/// standing a little way off by the road.
fn takes(site: &Site) -> (IVec2, IVec2) {
    let (low, high) = site.bounds();
    match crate::transport::stations::of_town(site.seed) {
        Some(dock) => {
            let (dock_low, dock_high) = crate::transport::stations::rect(dock);
            (low.min(dock_low), high.max(dock_high))
        }
        None => (low, high),
    }
}

/// The lot number a town's dock tower is filed under: past every lot the
/// town could lay out itself.
pub(crate) const DOCK_LOT: u16 = MOST_LOTS - 1;

/// `dock`'s row, laid as a hand-made dock row is: its tower and the way up to
/// it from the road.
fn dock_row(dock: &'static crate::transport::stations::Placed) -> SettlementRow {
    use crate::settlement::{Ground, Lay, Lot};
    use crate::transport::stations::{TOWER_AT, WAY_UP};
    let mut way_up = Ground {
        kind: Lay::Street,
        low: dock.corner + WAY_UP.0,
        size: WAY_UP.1,
        name: Some("the way up".to_string()),
        fence: None,
        way: None,
        farm: None,
    };
    way_up.way =
        crate::streets::Way::of_ground(&way_up).map(|way| crate::settlement::drawn(way, None));
    SettlementRow {
        id: RowId::of(&dock.slug),
        slug: dock.slug.clone(),
        name: dock.named.clone(),
        origin: dock.corner,
        extent: dock.extent,
        terraces: Vec::new(),
        lots: vec![Lot {
            id: "tower".to_string(),
            building: RowId::of(dock.tower),
            corner: dock.corner + TOWER_AT,
            facing: crate::structures::Side::South,
            terrace: None,
            for_sale: false,
        }],
        grounds: vec![way_up],
        props: Vec::new(),
        walled: false,
        walls: Vec::new(),
        held_by: None,
        sold_at: None,
    }
}

/// The regions whose place's site comes within `reach` tiles of any of
/// `bodies`, in world units, into `near`, emptied first: what a body there is
/// about to walk into. Asks nodes alone, and lays nothing out. Whether that
/// is all of them: `false` while a site that could be one is not known, and a
/// place missing from `near` is then not known to be far.
#[must_use]
pub fn within_into(bodies: &[Vec2], reach: i32, near: &mut Vec<IVec2>) -> bool {
    near.clear();
    let mut whole = true;
    // A site reaches at most two fifths of a region into the next, so none
    // further than two regions off comes within any reach asked here.
    debug_assert!(reach < 2 * crate::settle::REGION - 2 * Tier::City.reach() / 3);
    for at in bodies {
        let tile = (*at / TILE_SIZE as f32).floor().as_ivec2();
        let home = region_of(tile);
        for y in -2..=2 {
            for x in -2..=2 {
                let region = home + IVec2::new(x, y);
                if near.contains(&region) {
                    continue;
                }
                let Some(site) = known_site(region) else {
                    whole = false;
                    continue;
                };
                let close = site.is_some_and(|site| {
                    let (low, high) = takes(&site);
                    (low - tile).max(tile - (high - IVec2::ONE)).max_element() <= reach
                });
                if close {
                    near.push(region);
                }
            }
        }
    }
    whole
}

/// The middle of `region`, in world units.
fn middle_of(region: IVec2) -> Vec2 {
    let tile = region * crate::settle::REGION + IVec2::splat(crate::settle::REGION / 2);
    tile.as_vec2() * TILE_SIZE as f32
}

/// Whether `region`'s place is laid out and the sites round every tile it
/// takes are known: stood before they are, its own houses are asked after and
/// not found.
pub fn is_ready(region: IVec2) -> bool {
    is_laid(region) && sites_known(middle_of(region), 1)
}

/// `region`'s place made [`is_ready`]: for a worker.
pub fn make_ready(region: IVec2) {
    work_out_sites_round(middle_of(region));
    place(region);
}

/// Whether `region`'s place is laid out and kept, without waiting on the
/// lock or laying it out: for what lays places out ahead of need.
pub fn is_laid(region: IVec2) -> bool {
    let grown = crate::estate::grown(region);
    KEPT_PLACES.try_lock().is_ok_and(|kept| {
        kept.as_ref().is_some_and(|kept| {
            matches!(kept.places.get(&region), Some(Some(place)) if is_current(place, grown))
        })
    })
}

/// Every place whose bounds hold `tile`, laid out.
pub fn places_at(tile: IVec2) -> Vec<Arc<Place>> {
    let mut found = Vec::new();
    find::<()>(tile, |place| {
        found.push(place.region);
        None
    });
    // A frame takes those laid out: `place` lays out or waits on whoever is.
    let build = crate::settle::network::may_build();
    found
        .into_iter()
        .filter_map(|region| match build {
            true => place(region),
            false => {
                let place = laid(region);
                if place.is_none() {
                    crate::memo::went_without();
                }
                place
            }
        })
        .collect()
}

/// Whether a generated house, the tile kept clear round one, or a generated
/// place's open ground takes `tile`: what `structures::covers` says of the
/// baked world.
pub fn covers(tile: IVec2) -> bool {
    find(tile, |place| place.index.covers(tile).then_some(())).is_some()
}

/// Whether a generated place's open ground takes `tile`.
pub fn ground(tile: IVec2) -> bool {
    find(tile, |place| place.index.ground(tile).then_some(())).is_some()
}

/// Whether a generated place lays a lane or a square on `tile`.
pub fn trodden(tile: IVec2) -> bool {
    find(tile, |place| place.trodden(tile).then_some(())).is_some()
}

/// How trodden the ground at a tile corner is by what generated places stand
/// there: nought where none does.
pub fn worn(corner: IVec2) -> f32 {
    let mut most = 0.0_f32;
    find::<()>(corner, |place| {
        most = most.max(place.index.worn(corner));
        None
    });
    most
}

/// Which generated house `at`, in world units, is inside, if any.
pub fn inside(at: Vec2) -> Option<u16> {
    let tile = (at / TILE_SIZE as f32).floor().as_ivec2();
    find(tile, |place| place.index.inside(at))
}

#[cfg(feature = "bevy")]
pub use ecs::*;

#[cfg(feature = "bevy")]
mod ecs {
    use std::cell::RefCell;
    use std::collections::HashMap;

    use bevy_ecs::prelude::*;
    use bevy_math::{IVec2, Vec2};

    use std::sync::Arc;

    use bevy_app::{App, Plugin, Update};

    use super::{Place, laid, middle_of, place, sites_known, within_into};
    use crate::estate::{LotRef, Town};
    use crate::settle_gen::Tier;
    use crate::settlement::{Building, InSettlement, Services, Settlement};

    /// Tiles from a body a place's site comes within before it is spawned:
    /// past the chunks a client draws round its player, so a place is up
    /// before its first house is on screen.
    pub const COME_IN: i32 = 112;

    /// Tiles from every body a place's site must be past before it is
    /// despawned: further than [`COME_IN`], so a body on the line does not
    /// spawn and despawn a town every step.
    pub const GO_OUT: i32 = 176;

    /// On a generated place's settlement and on each of its buildings: the
    /// region it was laid out for, which is all it is known by.
    #[derive(Component, Debug, Clone, Copy, PartialEq, Eq, Hash)]
    pub struct Generated {
        /// The region.
        pub region: IVec2,
    }

    /// A place the server has grown, on an entity it replicates: each end
    /// grows it in its own estate, and lays it out again at its new tier.
    #[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
    #[derive(Component, Clone, Copy, Debug, PartialEq)]
    pub struct Grew {
        /// Its region.
        pub region: IVec2,
        /// What it grew to.
        pub tier: Tier,
    }

    /// A streamed place laid out again at the tier it grew to, and the
    /// houses of its old layout that no longer stand where they stood: what
    /// was kept of them is let go.
    #[derive(Message, Clone, Debug)]
    pub struct Regrown {
        /// Its region.
        pub region: IVec2,
        /// The numbers of the houses gone.
        pub gone: Vec<u16>,
    }

    /// Every end's half of growing: the message, and each `Grew` followed
    /// into this end's estate. Added by `EstatePlugin`.
    pub struct GrowthPlugin;

    impl Plugin for GrowthPlugin {
        fn build(&self, app: &mut App) {
            app.add_message::<Regrown>()
                .add_systems(Update, follow_growth.in_set(crate::estate::Following));
        }
    }

    fn follow_growth(grew: Query<&Grew, Changed<Grew>>) {
        for grew in &grew {
            let now = crate::estate::current().grown(grew.region);
            if now.is_none_or(|site| site.tier != grew.tier) {
                crate::estate::change_growth(grew.region, grew.tier);
            }
        }
    }

    /// Which end asks for a place: a client that hosts its own world runs
    /// both in one `World`, and a place stays while either wants it.
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum Asker {
        /// The rules' end.
        Server,
        /// The end that draws.
        Client,
    }

    impl Asker {
        fn bit(self) -> u8 {
            match self {
                Asker::Server => 1,
                Asker::Client => 2,
            }
        }
    }

    /// The generated places on entities, by region: each settlement's entity
    /// and which ends want it.
    #[derive(Resource, Default)]
    pub struct Streamed {
        places: HashMap<IVec2, (Entity, u8, Arc<Place>)>,
    }

    impl Streamed {
        /// The settlement entity of `region`'s place, if it is spawned.
        pub fn get(&self, region: IVec2) -> Option<Entity> {
            self.places.get(&region).map(|(entity, ..)| *entity)
        }

        /// The spawned place whose row lays the bridge `at`, if one does, and
        /// its deck there.
        pub(crate) fn bridged(
            &self,
            at: crate::bridge::BridgeAt,
        ) -> Option<(Town, crate::bridge::Span)> {
            self.places.values().find_map(|(_, _, place)| {
                crate::bridge::row_bridges(&place.row)
                    .into_iter()
                    .find(|(_, span)| span.low == at.0)
                    .map(|(_, span)| (Town::Region(place.region), span))
            })
        }

        /// Every region whose place is spawned.
        pub fn regions(&self) -> impl Iterator<Item = IVec2> + '_ {
            self.places.keys().copied()
        }

        /// How many places are spawned.
        pub fn len(&self) -> usize {
            self.places.len()
        }

        /// Whether none is.
        pub fn is_empty(&self) -> bool {
            self.places.is_empty()
        }
    }

    /// The places `asker` wants for bodies standing at `bodies`, in world
    /// units, spawned, and those no end wants despawned. Exclusive, so a
    /// server and a hosting client in one `World` spawn a place once. One is
    /// held back until `ready`, rather than waited for on the frame, and none
    /// is despawned while where places stand round `bodies` is not all known.
    pub fn stream(world: &mut World, asker: Asker, bodies: &[Vec2], ready: impl Fn(IVec2) -> bool) {
        let (mut wanted, mut kept, mut held) = SCRATCH.take();
        let _ = within_into(bodies, COME_IN, &mut wanted);
        let whole = within_into(bodies, GO_OUT, &mut kept);
        world.init_resource::<Streamed>();
        held.clear();
        held.extend(
            world
                .resource::<Streamed>()
                .places
                .iter()
                .map(|(region, (_, askers, _))| (*region, *askers)),
        );
        let bit = asker.bit();
        regrow(world);
        for &(region, askers) in &held {
            if !whole || askers & bit == 0 || kept.contains(&region) {
                continue;
            }
            let left = askers & !bit;
            if left != 0 {
                if let Some(entry) = world.resource_mut::<Streamed>().places.get_mut(&region) {
                    entry.1 = left;
                }
                continue;
            }
            despawn(world, region);
        }
        for &region in &wanted {
            let mut streamed = world.resource_mut::<Streamed>();
            if let Some(entry) = streamed.places.get_mut(&region) {
                entry.1 |= bit;
                continue;
            }
            let known = crate::settle::network::may_build() || sites_known(middle_of(region), 1);
            if !known || !ready(region) {
                continue;
            }
            let Some(place) = place(region) else {
                continue;
            };
            let entity = spawn(world, &place);
            world
                .resource_mut::<Streamed>()
                .places
                .insert(region, (entity, bit, place));
        }
        SCRATCH.set((wanted, kept, held));
    }

    thread_local! {
        /// [`stream`]'s lists, kept from call to call.
        static SCRATCH: RefCell<Scratch> = RefCell::default();
    }

    type Scratch = (Vec<IVec2>, Vec<IVec2>, Vec<(IVec2, u8)>);

    /// Each streamed place that has grown spawned again as it now stands,
    /// once it is laid out at its new tier: laid out ahead on a worker as
    /// any place is, never here.
    fn regrow(world: &mut World) {
        let grown: Vec<(IVec2, u8, Arc<Place>, Arc<Place>)> = world
            .resource::<Streamed>()
            .places
            .iter()
            .filter_map(|(region, (_, askers, was))| {
                let now = laid(*region).filter(|now| now.site != was.site)?;
                Some((*region, *askers, was.clone(), now))
            })
            .collect();
        for (region, askers, was, now) in grown {
            despawn(world, region);
            let entity = spawn(world, &now);
            let gone = was
                .houses
                .iter()
                .filter(|old| {
                    !now.houses.iter().any(|new| {
                        new.key == old.key
                            && new.building.id == old.building.id
                            && new.house.corner == old.house.corner
                    })
                })
                .map(|old| old.house.id)
                .collect();
            world
                .resource_mut::<Streamed>()
                .places
                .insert(region, (entity, askers, now));
            if let Some(mut regrown) = world.get_resource_mut::<Messages<Regrown>>() {
                regrown.write(Regrown { region, gone });
            }
        }
    }

    fn spawn(world: &mut World, place: &Place) -> Entity {
        let generated = Generated {
            region: place.region,
        };
        let town = Town::Region(place.region);
        let settlement = world
            .spawn((Settlement::of(&place.row, town), generated))
            .id();
        crate::streets::spawn_streets(world, &crate::estate::current(), town, settlement);
        for raised in &place.houses {
            world.spawn((
                Building {
                    id: raised.building.id,
                    house: raised.house.id,
                    lot: LotRef {
                        town,
                        lot: raised.key.lot,
                    },
                    corner: raised.house.corner,
                    size: raised.house.plan.size(),
                    storeys: raised.house.plan.storeys(),
                    facing: place
                        .lot_of(raised.key)
                        .map_or(crate::structures::Side::South, |lot| lot.facing),
                    style: raised.style,
                },
                Services(raised.building.services.clone()),
                InSettlement(settlement),
                generated,
            ));
        }
        let house_of = |lot: &str| {
            place
                .houses
                .iter()
                .find(|raised| {
                    place
                        .row
                        .lots
                        .get(usize::from(raised.key.lot))
                        .is_some_and(|at| at.id == lot)
                })
                .map(|raised| raised.house.id)
        };
        crate::farming::spawn_fields(world, &place.row.grounds, house_of, settlement);
        settlement
    }

    fn despawn(world: &mut World, region: IVec2) {
        let Some((settlement, ..)) = world.resource_mut::<Streamed>().places.remove(&region) else {
            return;
        };
        let mut built = world.query::<(Entity, &Generated, &InSettlement)>();
        let buildings: Vec<Entity> = built
            .iter(world)
            .filter(|(_, generated, within)| generated.region == region && within.0 == settlement)
            .map(|(entity, ..)| entity)
            .collect();
        for entity in buildings {
            world.despawn(entity);
        }
        world.despawn(settlement);
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;
    use std::sync::Mutex;

    use super::*;
    use crate::settlement::Lay;

    static LAID: Mutex<Vec<IVec2>> = Mutex::new(Vec::new());

    #[allow(clippy::disallowed_methods, reason = "a test, on no browser frame")]
    pub(super) fn laid(region: IVec2) {
        LAID.lock().unwrap().push(region);
    }

    #[allow(clippy::disallowed_methods, reason = "a test, on no browser frame")]
    fn times_laid(region: IVec2) -> usize {
        LAID.lock()
            .unwrap()
            .iter()
            .filter(|at| **at == region)
            .count()
    }

    /// A region that builds, past every region another test lays out, for a
    /// test that counts how often its own is: the count is the whole run's,
    /// and tests run side by side.
    fn of_its_own(nth: usize) -> IVec2 {
        building_near(9)
            .into_iter()
            .filter(|region| region.abs().max_element() > 6)
            .nth(nth)
            .expect("regions enough past the others")
    }

    /// The regions round the spawn that build, nearest first.
    fn building_near(span: i32) -> Vec<IVec2> {
        let mut found: Vec<IVec2> = (-span..=span)
            .flat_map(|y| (-span..=span).map(move |x| IVec2::new(x, y)))
            .filter(|region| kept_site(*region).is_some())
            .collect();
        found.sort_by_key(|region| region.abs().max_element());
        found
    }

    /// `work` on a thread of its own, with nothing kept on it yet, and room
    /// to lay places out on.
    fn apart<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> T {
        std::thread::Builder::new()
            .stack_size(64 << 20)
            .spawn(work)
            .expect("a thread")
            .join()
            .expect("the work done")
    }

    /// A client's frame asks whether the sites round it are worked out and
    /// goes without until a worker has; then what it finds is what the
    /// server, working them out, finds. Far from every other test's ground,
    /// so its sites are cold until this works them out.
    #[test]
    fn a_frame_finds_what_is_worked_out_once_a_worker_has() {
        let region = (40..80)
            .map(|x| IVec2::new(x, -147))
            .find(|region| {
                apart({
                    let region = *region;
                    move || kept_site(region).is_some()
                })
            })
            .expect("a place out there");
        let (low, high) = apart(move || kept_site(region).unwrap().bounds());
        let middle = ((low + high) / 2).as_vec2() * TILE_SIZE as f32;
        let tiles: Vec<IVec2> = (0..3)
            .flat_map(|y| (0..3).map(move |x| IVec2::new(x, y)))
            .map(|step| low + (high - low) * (step * 2 + IVec2::ONE) / 6)
            .collect();
        let found = move |client: bool| {
            let tiles = tiles.clone();
            apart(move || {
                if client && !sites_known(middle, 0) {
                    return None;
                }
                Some(
                    tiles
                        .iter()
                        .map(|tile| places_at(*tile).iter().map(|place| place.region).collect())
                        .collect::<Vec<Vec<IVec2>>>(),
                )
            })
        };
        assert_eq!(found(true), None, "a cold frame went without");
        apart(move || work_out_sites_round(middle));
        let worked_out = found(false).expect("the server always answers");
        assert!(worked_out.iter().any(|regions| regions.contains(&region)));
        // A held lock is a miss, for a site kept as for one asked, and other
        // tests hold it as they go.
        let client = (0..200).find_map(|_| {
            apart(move || work_out_sites_round(middle));
            found(true)
        });
        assert_eq!(client, Some(worked_out));
    }

    /// Where nobody has worked out the sites, a tick is told so, keeps
    /// nothing whole of it, and has a worker asked; then it finds what a
    /// thread that works them out finds. In country no other test asks about.
    #[test]
    fn a_tick_goes_without_sites_not_known_and_a_worker_is_asked() {
        use crate::settle::network::as_a_frame;
        const REACH: i32 = 176;
        let home = IVec2::new(-61, 83);
        let at = middle_of(home);
        let tile = crate::chunk::world_to_tile(at);
        apart(move || {
            as_a_frame(|| {
                assert_eq!(known_site(home), None, "known already");
                assert!(!within_into(&[at], REACH, &mut Vec::new()));
                let (found, went_without) = crate::memo::noting(|| covers(tile));
                assert!(!found && went_without, "taken for the whole answer");
            });
        });
        // Asked again, as a held lock is a miss; drained, as the queue is short.
        let asked = (0..200).any(|_| {
            apart(move || as_a_frame(|| covers(tile)));
            std::iter::from_fn(take_wanted).any(|wanted| wanted == home)
        });
        assert!(asked, "no worker is asked");
        let near = |frame: bool| {
            apart(move || {
                let mut near = Vec::new();
                let whole = match frame {
                    true => as_a_frame(|| within_into(&[at], REACH, &mut near)),
                    false => within_into(&[at], REACH, &mut near),
                };
                (whole, near)
            })
        };
        // Another test's streamer may have taken it, and left it asked for; and
        // a held lock is a miss, for a site kept as for one asked.
        let found = (0..200)
            .map(|_| {
                apart(move || work_out_sites_round(at));
                near(true)
            })
            .find(|(whole, _)| *whole)
            .expect("still not known");
        assert_eq!(found, near(false));
    }

    #[test]
    #[should_panic(expected = "by a tick or a frame")]
    fn a_tick_that_works_a_site_out_is_caught() {
        crate::settle::network::as_a_frame(|| kept_site(IVec2::new(-67, 91)));
    }

    #[test]
    fn no_two_kept_sites_overlap() {
        for region in building_near(6) {
            let (low, high) = kept_site(region).unwrap().bounds();
            for step in [IVec2::X, IVec2::Y, IVec2::ONE, IVec2::new(1, -1)] {
                let Some(other) = kept_site(region + step) else {
                    continue;
                };
                let (their_low, their_high) = other.bounds();
                assert!(
                    !(low.cmplt(their_high).all() && their_low.cmplt(high).all()),
                    "{region} and {} overlap",
                    region + step
                );
            }
        }
    }

    /// A hamlet or a village grows a tier on its own node, over no
    /// neighbour's ground, and is laid out bigger for it; a town or a city
    /// does not grow.
    #[test]
    fn a_place_grows_a_tier_on_its_own_ground() {
        let mut bigger = 0;
        for region in building_near(6) {
            let site = kept_site(region).unwrap();
            let Some(grown) = room_to_grow(region, site.tier) else {
                continue;
            };
            assert_eq!(Some(grown.tier), site.tier.grows_into());
            assert_eq!((grown.centre, grown.seed), (site.centre, site.seed));
            let (low, high) = grown.bounds();
            for step in (-OVERLAPS..=OVERLAPS)
                .flat_map(|y| (-OVERLAPS..=OVERLAPS).map(move |x| IVec2::new(x, y)))
                .filter(|step| *step != IVec2::ZERO)
            {
                let Some(other) = kept_site(region + step) else {
                    continue;
                };
                let (their_low, their_high) = other.bounds();
                assert!(
                    !(low.cmplt(their_high).all() && their_low.cmplt(high).all()),
                    "{region} grew over {}",
                    region + step
                );
            }
            let (was, now) = {
                let _laying = Laying::begin();
                (settle_gen::generate(&site), settle_gen::generate(&grown))
            };
            if now.tier > was.tier && now.layout.lots.len() > was.layout.lots.len() {
                bigger += 1;
            }
        }
        assert!(bigger > 0, "no place grew bigger");
        for region in building_near(6) {
            let tier = kept_site(region).unwrap().tier;
            if tier >= Tier::Town {
                assert_eq!(
                    room_to_grow(region, tier),
                    None,
                    "{region} grew past a town"
                );
            }
        }
    }

    #[test]
    fn a_house_number_comes_back_to_its_lot() {
        for region in [
            IVec2::ZERO,
            IVec2::new(-3, 7),
            IVec2::new(15, -16),
            IVec2::new(-9, -9),
        ] {
            for lot in [0, 1, 77, MOST_LOTS - 1] {
                let key = LotKey { region, lot };
                let id = house_id(key);
                assert!(id >= FIRST_HOUSE);
                for off in [IVec2::ZERO, IVec2::new(7, -7), IVec2::new(-7, 7)] {
                    let near = (region + off) * crate::settle::REGION + IVec2::splat(5);
                    assert_eq!(key_of(id, near), Some(key), "{key:?} from {off}");
                }
            }
        }
        assert_eq!(key_of(11, IVec2::ZERO), None);
    }

    #[test]
    fn a_place_lays_out_the_same_on_every_thread() {
        let region = building_near(3)[0];
        let site = kept_site(region).unwrap();
        let here = Place::lay(&site);
        let there = std::thread::spawn(move || {
            let place = Place::lay(&site);
            (place.row.lots, place.row.grounds, place.row.props)
        })
        .join()
        .unwrap();
        assert_eq!((here.row.lots, here.row.grounds, here.row.props), there);
    }

    #[test]
    fn a_region_is_laid_out_once_however_many_ask() {
        let region = of_its_own(0);
        let before = times_laid(region);
        let site = kept_site(region).unwrap();
        let (low, high) = site.bounds();
        let middle = (low + high) / 2;
        let askers: Vec<_> = (0..4)
            .map(|_| {
                std::thread::spawn(move || {
                    let _ = covers(middle);
                    place(region).map(|place| Arc::as_ptr(&place) as usize)
                })
            })
            .collect();
        let seen: HashSet<Option<usize>> = askers
            .into_iter()
            .map(|asker| asker.join().unwrap())
            .collect();
        assert_eq!(seen.len(), 1, "four threads were given different places");
        // At most once: another test may have laid it already.
        assert!(times_laid(region) - before <= 1, "laid out more than once");
    }

    #[test]
    fn a_town_has_a_roof_of_its_own_and_its_houses_are_not_all_alike() {
        let mut varied = 0;
        for region in building_near(2).into_iter().take(4) {
            let place = place(region).unwrap();
            let dwellings: Vec<&Raised> = place
                .houses
                .iter()
                .filter(|raised| {
                    matches!(
                        settle_gen::Role::of(raised.building),
                        Some(settle_gen::Role::House | settle_gen::Role::Farm)
                    )
                })
                .collect();
            let looks: std::collections::HashSet<(&str, &[&str])> = dwellings
                .iter()
                .map(|raised| (raised.house.plan.roof, raised.house.plan.walls))
                .collect();
            if dwellings.len() >= 4 && looks.len() >= 2 {
                varied += 1;
            }
            for raised in &place.houses {
                assert!(
                    raised.house.plan.storeys() <= THATCHED_UP_TO
                        || raised.style.roof != Some(Roofing::Thatch),
                    "{} is a townhouse under thatch",
                    raised.building.slug
                );
            }
        }
        assert!(varied > 0, "every town's houses look alike");
    }

    /// Every house of a generated place is a row's plan turned to its lot,
    /// as a baked lot is raised, and stands on ground the generator's own
    /// rule clears, with its door step open: so the plan tests that hold
    /// every row at every facing hold it too.
    #[test]
    fn every_generated_house_stands_as_a_baked_one_would() {
        for region in building_near(2).into_iter().take(4) {
            let place = place(region).unwrap();
            assert!(!place.houses.is_empty(), "{region} raised nothing");
            for raised in &place.houses {
                let house = raised.house;
                let row = raised.building;
                let lot = place.lot_of(raised.key).expect("a house with no lot");
                assert!(std::ptr::eq(
                    house.plan,
                    crate::estate::plan_of(row, lot.facing, raised.style).unwrap()
                ));
                assert!(
                    settle_gen::stands_clear(house.corner, house.plan.size()),
                    "{} at {}",
                    row.slug,
                    house.corner
                );
                let door = house.plan.entrance().expect("a house with no way in");
                let step = house.corner + door.tile + door.side.out();
                assert!(crate::walkable(step), "{} steps out onto rock", row.slug);
                let outside = (step.as_vec2() + Vec2::splat(0.5)) * TILE_SIZE as f32;
                assert_eq!(
                    place.index.inside(outside),
                    None,
                    "{} steps into a house",
                    row.slug
                );
                assert_eq!(
                    place.index.inside(house.origin() + Vec2::splat(8.0)),
                    Some(house.id)
                );
            }
        }
    }

    /// A generated house's key is its number and its own region, so the
    /// house of that number sixteen regions on is kept apart from it, and a
    /// baked house's is its number alone.
    #[test]
    fn a_generated_house_is_keyed_by_its_region_as_well_as_its_number() {
        let region = building_near(2).into_iter().next().expect("a place");
        let place = place(region).unwrap();
        let house = place.houses.first().expect("a house").house;
        let key = house.key();
        assert_eq!(key.region, Some(region));
        let far = LotKey {
            region: region + IVec2::new(WRAP, 0),
            lot: key.id & (MOST_LOTS - 1),
        };
        assert_eq!(house_id(far), key.id, "a number that does not repeat");
        let there = crate::structures::HouseKey {
            id: house_id(far),
            region: Some(far.region),
        };
        assert_ne!(key, there);
        let baked = crate::structures::houses().next().expect("a baked house");
        assert_eq!(baked.key().region, None);
    }

    #[test]
    fn a_generated_place_covers_its_houses_and_ground_and_nothing_past_them() {
        let region = building_near(2)[0];
        let place = place(region).unwrap();
        let house = place.houses[0].house;
        assert!(covers(house.corner));
        assert!(covers(house.corner - IVec2::ONE), "the clear ring");
        assert_eq!(inside(house.origin() + Vec2::splat(4.0)), Some(house.id));
        let lane = place
            .row
            .grounds
            .iter()
            .find(|ground| ground.kind != Lay::Garden)
            .expect("no street");
        assert!(covers(lane.low) && trodden(lane.low) && ground(lane.low));
        assert_eq!(worn(lane.low + IVec2::ONE), 1.0);
        let (low, _) = place.bounds();
        assert!(!covers(low - IVec2::splat(40)));
    }

    /// What `structures::covers` and `worn` will ask once they read
    /// generated places, asked from inside a place being laid out: it sees
    /// none, so laying out never waits on itself.
    #[test]
    fn laying_out_a_place_sees_no_generated_place() {
        let region = building_near(2)[0];
        let place = place(region).unwrap();
        let house = place.houses[0].house;
        assert!(covers(house.corner));
        let _laying = Laying::begin();
        assert!(!covers(house.corner));
        assert_eq!(worn(house.corner), 0.0);
        assert_eq!(inside(house.origin() + Vec2::splat(4.0)), None);
    }

    #[cfg(feature = "bevy")]
    #[test]
    fn a_place_streams_in_once_and_out_once_nobody_is_near() {
        use bevy_ecs::prelude::*;

        use crate::settlement::{Building, InSettlement, Settlement};

        let region = of_its_own(1);
        let (low, high) = kept_site(region).unwrap().bounds();
        let tile = TILE_SIZE as f32;
        let middle = ((low + high) / 2).as_vec2() * tile;
        let mut world = World::new();
        let count = |world: &mut World| {
            let mut settled = world.query::<(&Settlement, &Generated)>();
            let places = settled
                .iter(world)
                .filter(|(_, generated)| generated.region == region)
                .count();
            let mut built = world.query::<(&Building, &Generated, &InSettlement)>();
            let houses = built
                .iter(world)
                .filter(|(_, generated, _)| generated.region == region)
                .count();
            (places, houses)
        };
        // A hosting client runs both ends' streams in one world.
        stream(&mut world, Asker::Server, &[middle], |_| true);
        stream(&mut world, Asker::Client, &[middle], |_| true);
        stream(&mut world, Asker::Server, &[middle], |_| true);
        let houses = place(region).unwrap().houses.len();
        assert_eq!(count(&mut world), (1, houses));
        // Between coming in and going out it stays.
        let edge = Vec2::new(
            high.x as f32 + (COME_IN + GO_OUT) as f32 / 2.0,
            middle.y / tile,
        );
        stream(&mut world, Asker::Server, &[edge * tile], |_| true);
        stream(&mut world, Asker::Client, &[edge * tile], |_| true);
        assert_eq!(count(&mut world), (1, houses));
        // Gone only once neither end has anybody near.
        let far = middle + Vec2::splat(20.0 * crate::settle::REGION as f32 * tile);
        stream(&mut world, Asker::Client, &[far], |_| true);
        assert_eq!(count(&mut world), (1, houses));
        stream(&mut world, Asker::Server, &[far], |_| true);
        assert_eq!(count(&mut world), (0, 0));
        // Counted over this step alone: places are kept for every test at
        // once, and others laying out theirs may put this one out of mind.
        let back = times_laid(region);
        stream(&mut world, Asker::Server, &[middle], |_| true);
        assert_eq!(count(&mut world), (1, houses));
        assert_eq!(times_laid(region), back, "streamed back in, laid out again");
    }

    /// A streamed place that grows keeps its old layout up until its new
    /// one is laid out, then is spawned again as it now stands, and the
    /// houses that no longer stand where they stood are named.
    #[cfg(feature = "bevy")]
    #[test]
    fn a_place_that_grows_streams_in_again_as_it_stands() {
        use bevy_ecs::message::Messages;
        use bevy_ecs::prelude::*;

        use crate::settlement::Building;

        let (region, site) = (20..60)
            .map(|x| IVec2::new(x, -30))
            .find_map(|region| {
                let site = kept_site(region)?;
                room_to_grow(region, site.tier).map(|_| (region, site))
            })
            .expect("a place with room to grow");
        let tier = site.tier.grows_into().unwrap();
        let (low, high) = site.bounds();
        let middle = ((low + high) / 2).as_vec2() * TILE_SIZE as f32;
        let mut world = World::new();
        world.init_resource::<Messages<Regrown>>();
        stream(&mut world, Asker::Server, &[middle], |_| true);
        let was = world
            .resource::<Streamed>()
            .get(region)
            .expect("streamed in");
        let old = place(region).unwrap();
        // Out past its old site, inside its grown one: found round here
        // before it grew, it is the grown place that is found after.
        let edge = settle_gen::site_at(region, tier).unwrap().bounds().0;
        assert!(!old.holds(edge));
        let found = || {
            find(edge, |place| {
                (place.region == region).then_some(place.site.tier)
            })
        };
        assert_eq!(found(), None);

        let mut estate = crate::estate::current().as_ref().clone();
        assert!(estate.apply_growth(region, tier));
        assert!(!estate.apply_growth(region, tier), "grew twice to one tier");
        crate::estate::scoped(estate, || {
            assert_eq!(kept_site(region).map(|site| site.tier), Some(tier));
            assert!(
                super::laid(region).is_none(),
                "the old layout passed for the grown"
            );
            assert!(!is_laid(region));
            stream(&mut world, Asker::Server, &[middle], |_| true);
            assert_eq!(
                world.resource::<Streamed>().get(region),
                Some(was),
                "taken down before its new layout was laid out"
            );

            let grown = place(region).unwrap();
            assert_eq!(grown.site.tier, tier);
            // A held lock is a miss, and other tests hold it as they go.
            let now = (0..200)
                .find_map(|_| {
                    stream(&mut world, Asker::Server, &[middle], |_| true);
                    let now = world.resource::<Streamed>().get(region).expect("streamed");
                    (now != was).then_some(now)
                })
                .expect("never spawned again");
            assert!(world.resource::<Streamed>().get(region) == Some(now));
            let found = (0..200).find_map(|_| found());
            assert_eq!(found, Some(tier), "the old place found round here");
            let mut built = world.query::<(&Building, &Generated)>();
            let houses = built
                .iter(&world)
                .filter(|(_, generated)| generated.region == region)
                .count();
            assert_eq!(houses, grown.houses.len());

            let regrown: Vec<Regrown> = world.resource_mut::<Messages<Regrown>>().drain().collect();
            assert_eq!(regrown.len(), 1);
            assert_eq!(regrown[0].region, region);
            for house in &old.houses {
                let stands = grown.houses.iter().any(|new| {
                    new.key == house.key
                        && new.building.id == house.building.id
                        && new.house.corner == house.house.corner
                });
                assert_eq!(regrown[0].gone.contains(&house.house.id), !stands);
            }
        });
    }

    /// A grown place shrunk back to the tier the world made it at is no
    /// longer grown, and found as it was made.
    #[test]
    fn a_place_shrunk_back_is_as_it_was_made() {
        let (region, site) = (20..60)
            .map(|x| IVec2::new(x, -30))
            .find_map(|region| {
                let site = kept_site(region)?;
                room_to_grow(region, site.tier).map(|_| (region, site))
            })
            .expect("a place with room to grow");
        let grown = site.tier.grows_into().unwrap();
        let mut estate = crate::estate::current().as_ref().clone();
        assert!(
            !estate.apply_growth(region, site.tier),
            "shrank what never grew"
        );
        assert!(estate.apply_growth(region, grown));
        assert!(estate.apply_growth(region, site.tier));
        assert_eq!(estate.grown(region), None);
        assert!(!estate.apply_growth(region, site.tier), "shrank twice");
        crate::estate::scoped(estate, || {
            assert_eq!(kept_site(region), Some(site));
        });
    }

    #[test]
    fn nothing_grows_on_generated_ground() {
        let region = building_near(2)[0];
        let place = place(region).unwrap();
        let (low, high) = place.bounds();
        for y in low.y..high.y {
            for x in low.x..high.x {
                let tile = IVec2::new(x, y);
                if place.index.covers(tile) {
                    assert!(crate::stone_at(tile).is_none(), "a stone on {tile}");
                }
            }
        }
        // A tree is asked of its lattice cell, and stands on the tiles round
        // its roots.
        let tile = TILE_SIZE as f32;
        let (first, last) = (
            crate::grove_at(low.as_vec2() * tile) - IVec2::ONE,
            crate::grove_at(high.as_vec2() * tile) + IVec2::ONE,
        );
        let mut grown = 0;
        for y in first.y..=last.y {
            for x in first.x..=last.x {
                let cell = IVec2::new(x, y);
                if crate::tree_at(cell).is_none() {
                    continue;
                }
                grown += 1;
                let standing = crate::world_to_tile(crate::roots_at(cell));
                for under in [IVec2::ZERO, IVec2::X, IVec2::Y, IVec2::ONE] {
                    assert!(
                        !place.index.covers(standing + under),
                        "a tree on {}",
                        standing + under
                    );
                }
            }
        }
        assert!(grown > 0, "no tree anywhere round {region} to test");
    }
}
