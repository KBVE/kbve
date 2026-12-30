//! Doors: the one system every door in the world opens and shuts by.
//!
//! A great door is hung across a way -- a gap in a curtain wall, the head of
//! a pit's ramp -- shut to every body, and swings open for one of the faction
//! it is hung for come near and shuts behind it. Its rows are a settlement's
//! `gates`. A portcullis is one too, hung behind every outer gate's great
//! arch for the faction holding the town: drawn up all day, and dropped at
//! night but for its own.
//!
//! A house's door is hung in an edge of the house, and stands open unless it
//! is shut or locked (see [`crate::access::DoorState`]): a shut one swings
//! open for anyone come near it, a locked one only for whoever carries its
//! key. Only a door that is not open at rest has a state anywhere, so the
//! world's thousands of open doors cost nothing, and a generated place's
//! doors keep their state while the place is gone from every end.
//!
//! Whether any door is open is the authority's to say, on an entity of its
//! own every end follows (see [`DoorOpen`]), and what every end walks by.

#[cfg(not(test))]
use std::sync::atomic::{AtomicBool, AtomicUsize};
use std::sync::atomic::{AtomicU64, Ordering};

use bevy_math::{IVec2, Vec2};
use once_cell::race::OnceBox;

use crate::WorldTime;
use crate::access::Key;
use crate::chunk::TILE_SIZE;
use crate::estate::{Estate, Town};
use crate::settlement::{RowId, layout, settlements};
use crate::sheet::NpcId;
use crate::structures::Portcullis;

/// How near, in tiles from the door, one it opens for brings it open.
pub const OPENS_WITHIN: f32 = 4.0;
/// How far off that one must go before it shuts: farther, so a body standing
/// at the edge does not set it swinging back and forth.
pub const SHUTS_PAST: f32 = 5.5;
/// How near, in tiles from a gate or its drawbridge, a foe of the realm's
/// shuts it by night to all but the realm's own coming in.
pub const LOCKDOWN: f32 = 12.0;
/// How far out from a gate with no drawbridge one hails it from, in tiles.
pub const HAIL_OUT: f32 = 3.0;
/// How far from where one hails a gate from its warden hears, in tiles.
pub const HAIL_HEARD: f32 = 4.0;

/// A gate's warden's answer to a hail by night.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Answer {
    /// Let in: the gate is opened and its drawbridge let down.
    LetIn,
    /// A foe of the realm's is near, and the gate is held shut on this side.
    LockedDown,
    /// Too far from where the gate is hailed to be heard.
    Unheard,
    /// By day it stands open; nobody need hail it.
    ByDay,
    /// Its town's watch has named the hailer a thief.
    KnownThief,
}

impl Answer {
    /// What the warden calls back, as its `game.rareicon.json` key.
    pub fn said(self) -> &'static str {
        match self {
            Answer::LetIn => "say.warden.let_in",
            Answer::LockedDown => "say.warden.locked_down",
            Answer::Unheard => "say.warden.unheard",
            Answer::ByDay => "say.warden.by_day",
            Answer::KnownThief => "say.warden.known_thief",
        }
    }
}

/// A great door, in the world.
#[derive(Debug, Clone, PartialEq)]
pub struct GreatDoor {
    /// The settlement it is hung in.
    pub town: RowId,
    /// Its south-west tile.
    pub low: IVec2,
    /// Its tiles across and deep: one of the two is one, its thickness.
    pub size: IVec2,
    /// What it is called, if anything.
    pub name: Option<String>,
    /// The faction whose bodies it opens for: none, if empty.
    pub opens_for: String,
    /// What hangs across it.
    pub kind: Kind,
}

/// What hangs across a great door.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// Two leaves, hung at its ends and meeting in its middle.
    Leaves,
    /// A portcullis in house `house`'s gate bay, `hung` as its plan has it.
    Portcullis {
        /// The house.
        house: u16,
        /// Where in it.
        hung: Portcullis,
    },
}

impl GreatDoor {
    /// Whether it runs along x, its leaves hung at its west and east ends;
    /// otherwise along y, at its south and north.
    pub fn along_x(&self) -> bool {
        self.size.x >= self.size.y
    }

    /// Its corners in world pixels.
    pub fn bounds(&self) -> (Vec2, Vec2) {
        let tile = TILE_SIZE as f32;
        (
            self.low.as_vec2() * tile,
            (self.low + self.size).as_vec2() * tile,
        )
    }

    /// Whether it opens for a body of the row `npc`.
    pub fn opens_for(&self, npc: NpcId) -> bool {
        !self.opens_for.is_empty() && npc.faction() == self.opens_for
    }

    /// Whether it opens for a player: a portcullis of a town the realm
    /// holds, as every player holds for the realm. Leaves open for beasts
    /// alone.
    pub fn opens_for_players(&self) -> bool {
        matches!(self.kind, Kind::Portcullis { .. }) && self.opens_for == crate::sheet::REALM
    }

    /// How it stands before the authority first says: a portcullis drawn
    /// up, as by day, so a world nobody swings is walked through its gates.
    pub fn at_first(&self) -> bool {
        matches!(self.kind, Kind::Portcullis { .. })
    }

    /// Whether it should stand open, `open` now, at `now`, with these bodies
    /// and these players about it: open while one it opens for is near, by
    /// the nearer reach to open and the farther to stay so; a portcullis all
    /// day as well.
    pub fn wanted(
        &self,
        open: bool,
        now: WorldTime,
        bodies: impl IntoIterator<Item = (Vec2, NpcId)>,
        players: impl IntoIterator<Item = Vec2>,
    ) -> bool {
        if matches!(self.kind, Kind::Portcullis { .. }) && !now.is_night() {
            return true;
        }
        let reach = if open { SHUTS_PAST } else { OPENS_WITHIN } * TILE_SIZE as f32;
        // Its drawbridge is its way in: one coming over it, or waiting on the
        // far bank for it, is at the gate.
        self.with_ways(|ways| {
            let near = |at: Vec2| {
                ways.iter().any(|(low, high)| {
                    (*low - at).max(at - *high).max(Vec2::ZERO).length() <= reach
                })
            };
            bodies
                .into_iter()
                .any(|(at, npc)| self.opens_for(npc) && near(at))
                || self.opens_for_players() && players.into_iter().any(near)
        })
    }

    /// Whether it should stand open at `now`, `open` now, as door `at` with
    /// `about` round it: [`Self::wanted`] by day and for a pair of leaves. A
    /// portcullis's warden by night lets in the realm's own, players it has
    /// let in at their hail, and strangers for their toll; and while a foe of
    /// the realm's is near, only the realm's own and those let in coming in
    /// from outside.
    pub fn admits(&self, door: u16, open: bool, now: WorldTime, about: &About) -> bool {
        let Some(out) = self.outward() else {
            return self.wanted(
                open,
                now,
                about.bodies.iter().copied(),
                about.players.iter().copied(),
            );
        };
        if !now.is_night() {
            return true;
        }
        let reach = if open { SHUTS_PAST } else { OPENS_WITHIN } * TILE_SIZE as f32;
        self.with_ways(|ways| self.admits_by(ways, out, door, reach, about))
    }

    fn admits_by(
        &self,
        ways: &[(Vec2, Vec2)],
        out: Vec2,
        door: u16,
        reach: f32,
        about: &About,
    ) -> bool {
        let within = |at: Vec2, reach: f32| {
            ways.iter()
                .any(|(low, high)| (*low - at).max(at - *high).max(Vec2::ZERO).length() <= reach)
        };
        let near = |at: Vec2| within(at, reach);
        let (low, high) = self.bounds();
        let middle = (low + high) / 2.0;
        let locked = self.locked_down_by(ways, about);
        // Locked down, the gate is opened only to bring its own in.
        let coming = |at: Vec2| !locked || (at - middle).dot(out) > 0.0;
        let own = about
            .bodies
            .iter()
            .any(|(at, npc)| self.opens_for(*npc) && near(*at) && coming(*at))
            || self.opens_for_players() && about.players.iter().any(|at| near(*at) && coming(*at))
            || about
                .hailed
                .iter()
                .any(|(hailed, at)| *hailed == door && near(*at) && coming(*at));
        own || !locked
            && about
                .bodies
                .iter()
                .any(|(at, npc)| npc.is_stranger() && near(*at))
    }

    /// Whether a foe of the realm's is within [`LOCKDOWN`] of it or its
    /// drawbridge: a portcullis's alone.
    pub fn locked_down(&self, about: &About) -> bool {
        if self.outward().is_none() {
            return false;
        }
        self.with_ways(|ways| self.locked_down_by(ways, about))
    }

    fn locked_down_by(&self, ways: &[(Vec2, Vec2)], about: &About) -> bool {
        let reach = LOCKDOWN * TILE_SIZE as f32;
        about.bodies.iter().any(|(at, npc)| {
            npc.is_realms_enemy()
                && ways.iter().any(|(low, high)| {
                    (*low - *at).max(*at - *high).max(Vec2::ZERO).length() <= reach
                })
        })
    }

    /// Where one hails it from, in world pixels: the far bank's end of its
    /// drawbridge, or [`HAIL_OUT`] tiles out from its line. A portcullis's
    /// alone.
    pub fn hail_spot(&self) -> Option<Vec2> {
        self.hail_spot_by(self.decks())
    }

    fn hail_spot_by(&self, decks: Vec<(Vec2, Vec2)>) -> Option<Vec2> {
        let out = self.outward()?;
        let tile = TILE_SIZE as f32;
        let (low, high) = self.bounds();
        let middle = (low + high) / 2.0;
        // How far out its farthest drawbridge runs, if it has one.
        let bank = decks
            .into_iter()
            .map(|(low, high)| ((low - middle).dot(out)).max((high - middle).dot(out)))
            .fold(None, |most: Option<f32>, far| {
                Some(most.map_or(far, |most| most.max(far)))
            });
        Some(middle + out * bank.map_or(HAIL_OUT * tile, |bank| bank + tile))
    }

    /// The warden's answer to a player hailing it from `at` at `now`, with
    /// `about` round it: a portcullis's alone. Every player holds for the
    /// realm and is let in; but while it is locked down, only one coming in
    /// from outside.
    pub fn answer(&self, at: Vec2, now: WorldTime, about: &About) -> Option<Answer> {
        let out = self.outward()?;
        if !now.is_night() {
            return Some(Answer::ByDay);
        }
        let tile = TILE_SIZE as f32;
        let (low, high) = self.bounds();
        let middle = (low + high) / 2.0;
        let heard = self
            .hail_spots()?
            .iter()
            .any(|spot| spot.distance(at) <= HAIL_HEARD * tile);
        if !heard {
            return Some(Answer::Unheard);
        }
        if self.locked_down(about) && (at - middle).dot(out) <= 0.0 {
            return Some(Answer::LockedDown);
        }
        Some(Answer::LetIn)
    }

    /// Where it is hailed from, outside and in, in world pixels: the far
    /// bank or [`HAIL_OUT`] tiles out, and as far in from its line.
    pub fn hail_spots(&self) -> Option<[Vec2; 2]> {
        self.hail_spots_by(self.decks())
    }

    /// [`Self::hail_spots`], its drawbridges found among the towns' bridges
    /// alone: a drawbridge is a town's, and asking the roads round every gate
    /// in the realm was seconds of a worker's time at start-up.
    fn hail_spots_of_towns(&self) -> Option<[Vec2; 2]> {
        self.hail_spots_by(self.decks_in(crate::bridge::near_towns))
    }

    fn hail_spots_by(&self, decks: Vec<(Vec2, Vec2)>) -> Option<[Vec2; 2]> {
        let out = self.outward()?;
        let (low, high) = self.bounds();
        let inside = (low + high) / 2.0 - out * HAIL_OUT * TILE_SIZE as f32;
        Some([self.hail_spot_by(decks)?, inside])
    }

    /// Where its warden stands by night, in world pixels: just inside the
    /// gate, by the pier at its west or south end, out of the wagons' way.
    pub fn warden_stand(&self) -> Option<Vec2> {
        let out = self.outward()?;
        let tile = TILE_SIZE as f32;
        let (low, high) = self.bounds();
        let along = out.perp().abs();
        let half = (high - low).dot(along) / 2.0;
        Some((low + high) / 2.0 - out * tile * 2.0 - along * (half - tile * 1.5))
    }

    /// The way it faces out of its town, a unit: a portcullis's alone.
    pub fn outward(&self) -> Option<Vec2> {
        match self.kind {
            Kind::Portcullis { hung, .. } => Some(hung.side.out().as_vec2()),
            Kind::Leaves => None,
        }
    }

    /// Its own bounds and its drawbridges' decks, in world pixels.
    /// `then` asked of its decks and bounds, in a list each thread keeps.
    fn with_ways<T>(&self, then: impl FnOnce(&[(Vec2, Vec2)]) -> T) -> T {
        thread_local! {
            static WAYS: std::cell::RefCell<Vec<(Vec2, Vec2)>> = const { std::cell::RefCell::new(Vec::new()) };
        }
        let mut ways = WAYS.take();
        ways.clear();
        self.decks_into(crate::bridge::near, &mut ways);
        ways.push(self.bounds());
        let answer = then(&ways);
        WAYS.set(ways);
        answer
    }

    /// The decks, in world pixels, of the drawbridges hung before it: a
    /// portcullis's only, see [`crate::bridge::hangs_before`].
    pub fn decks(&self) -> Vec<(Vec2, Vec2)> {
        self.decks_in(crate::bridge::near)
    }

    /// [`Self::decks`] with the bridges round a tile asked of `near`.
    fn decks_in<N: AsRef<[(crate::bridge::BridgeAt, crate::bridge::Span)]>>(
        &self,
        near: impl Fn(IVec2) -> N,
    ) -> Vec<(Vec2, Vec2)> {
        let mut decks = Vec::new();
        self.decks_into(near, &mut decks);
        decks
    }

    /// [`Self::decks_in`] added to the end of `decks`.
    fn decks_into<N: AsRef<[(crate::bridge::BridgeAt, crate::bridge::Span)]>>(
        &self,
        near: impl Fn(IVec2) -> N,
        decks: &mut Vec<(Vec2, Vec2)>,
    ) {
        if !matches!(self.kind, Kind::Portcullis { .. }) {
            return;
        }
        let tile = TILE_SIZE as f32;
        let reach = crate::bridge::GATE_REACH;
        let from = decks.len();
        for dy in [-reach, 0, reach] {
            for dx in [-reach, 0, reach] {
                let at = self.low + self.size / 2 + IVec2::new(dx, dy);
                for (_, span) in near(at).as_ref() {
                    let deck = (span.low.as_vec2() * tile, span.high().as_vec2() * tile);
                    if crate::bridge::hangs_before(*span, self) && !decks[from..].contains(&deck) {
                        decks.push(deck);
                    }
                }
            }
        }
    }

    /// Whether anything stands in its way or on its drawbridge's deck, so it
    /// cannot be let down on it: a body, or any corner of a cart's bed.
    pub fn in_the_way(&self, about: &About) -> bool {
        if !matches!(self.kind, Kind::Portcullis { .. }) {
            return false;
        }
        self.with_ways(|ways| Self::in_the_way_of(ways, about))
    }

    fn in_the_way_of(ways: &[(Vec2, Vec2)], about: &About) -> bool {
        let tile = TILE_SIZE as f32;
        let feet = Vec2::splat(tile / 2.0);
        let bodies = about.standing.iter().any(|at| {
            ways.iter()
                .any(|(low, high)| at.cmpgt(*low - feet).all() && at.cmplt(*high + feet).all())
        });
        bodies
            || about.carts.iter().any(|bed| {
                let (low, high) = bed.iter().fold((Vec2::MAX, Vec2::MIN), |(low, high), at| {
                    (low.min(*at), high.max(*at))
                });
                ways.iter()
                    .any(|(a, b)| low.cmplt(*b).all() && high.cmpgt(*a).all())
            })
    }
}

/// Who is about the great doors, as `decide` weighs them: the
/// bodies whose faction may open one, the players and the realm's own
/// walkers every portcullis of the realm's opens for, and where every body
/// and every cart's bed stands, so no portcullis is let down on one.
#[derive(Default)]
pub struct About<'a> {
    /// Bodies a door may open for by their faction.
    pub bodies: &'a [(Vec2, NpcId)],
    /// Players, and the realm's own walkers that go where a player may.
    pub players: &'a [Vec2],
    /// Every body, whoever's.
    pub standing: &'a [Vec2],
    /// Every cart's bed, as `transport::cart::footprint` gives it.
    pub carts: &'a [[Vec2; 8]],
    /// Players a gate's warden has let in by night, each with the door they
    /// hailed: a player is not let in by night for coming near alone.
    pub hailed: &'a [(u16, Vec2)],
}

static HAILS: OnceBox<Vec<(u16, [Vec2; 2])>> = OnceBox::new();

/// Every gate hailed from, by its index in [`doors`], and the two spots it is
/// hailed from: found once for the process, a deck to find for each.
pub fn hails() -> &'static [(u16, [Vec2; 2])] {
    HAILS.get_or_init(|| {
        Box::new(
            doors()
                .iter()
                .enumerate()
                .filter_map(|(at, door)| {
                    Some((u16::try_from(at).ok()?, door.hail_spots_of_towns()?))
                })
                .collect(),
        )
    })
}

/// [`hails`] if they are found yet, without finding them: for a frame.
pub fn hails_found() -> &'static [(u16, [Vec2; 2])] {
    HAILS.get().map_or(&[], Vec::as_slice)
}

/// Every great door, settlement by settlement in ref order, its gates' rows
/// first and then its houses' portcullises in house order: what a door's
/// index names. The portcullises come after every row's gates, so a gate
/// keeps its index.
pub fn doors() -> &'static [GreatDoor] {
    static DOORS: OnceBox<Vec<GreatDoor>> = OnceBox::new();
    DOORS.get_or_init(|| {
        let gates = settlements().iter().flat_map(|row| {
            layout(row.id)
                .into_iter()
                .flat_map(|layout| &layout.gates)
                .map(move |gate| GreatDoor {
                    town: row.id,
                    low: row.origin + IVec2::new(gate.x, gate.y),
                    size: IVec2::new(gate.w, gate.d),
                    name: gate.name.clone(),
                    opens_for: gate.opens_for.clone(),
                    kind: Kind::Leaves,
                })
        });
        let rows = Estate::rows();
        let portcullises = rows.standing().iter().flat_map(|standing| {
            let town = standing.settlement.id;
            let opens_for = crate::faction::held_by_its_row(Town::Row(town))
                .and_then(crate::faction::faction)
                .map(|faction| faction.slug.clone())
                .unwrap_or_default();
            standing
                .plan
                .portcullises()
                .into_iter()
                .map(move |hung| GreatDoor {
                    town,
                    low: standing.lot.corner + hung.low,
                    size: hung.size(),
                    name: None,
                    opens_for: opens_for.clone(),
                    kind: Kind::Portcullis {
                        house: standing.house,
                        hung,
                    },
                })
        });
        Box::new(gates.chain(portcullises).collect())
    })
}

/// Whether each door stands open, as this end last heard: written by
/// [`follow`](DoorOpen) alone, read by every step a body takes.
#[cfg(not(test))]
fn open() -> &'static [AtomicBool] {
    static OPEN: OnceBox<Vec<AtomicBool>> = OnceBox::new();
    OPEN.get_or_init(|| {
        Box::new(
            doors()
                .iter()
                .map(|door| AtomicBool::new(door.at_first()))
                .collect(),
        )
    })
}

#[cfg(test)]
std::thread_local! {
    /// A test's own, as [`CLOSED_HERE`] is.
    static OPEN_HERE: Vec<std::cell::Cell<bool>> =
        doors().iter().map(|door| std::cell::Cell::new(door.at_first())).collect();
}

/// Whether door `door` stands open.
#[cfg(not(test))]
pub fn is_open(door: usize) -> bool {
    open()
        .get(door)
        .is_some_and(|open| open.load(Ordering::Relaxed))
}

/// Whether door `door` stands open.
#[cfg(test)]
pub fn is_open(door: usize) -> bool {
    OPEN_HERE.with(|open| open.get(door).is_some_and(std::cell::Cell::get))
}

/// Door `door` stood open `now`, and how it stood before.
#[cfg(not(test))]
fn swap_open(door: usize, now: bool) -> Option<bool> {
    open()
        .get(door)
        .map(|open| open.swap(now, Ordering::Relaxed))
}

#[cfg(test)]
fn swap_open(door: usize, now: bool) -> Option<bool> {
    OPEN_HERE.with(|open| open.get(door).map(|open| open.replace(now)))
}

/// The door `door` stands open, or shut.
pub fn set_open(door: usize, now: bool) {
    if swap_open(door, now).is_some_and(|was| was != now) {
        SWUNG.fetch_add(1, Ordering::Release);
    }
}

static SWUNG: AtomicU64 = AtomicU64::new(0);

/// A count that moves whenever any door at this end opens or shuts, so what
/// draws them can tell nothing did without asking after each.
pub fn swung() -> u64 {
    SWUNG.load(Ordering::Acquire)
}

/// Whether a body at `at` is held at a gate at `now`: within a tile and a
/// half of a great door shut, or of a drawbridge's raised leaf. Where a
/// walker stops for one of these it waits on the gate, not on the router.
pub fn held_at(at: Vec2, now: WorldTime) -> bool {
    let tile = TILE_SIZE as f32;
    let reach = Vec2::splat(tile * 1.5);
    let within =
        |(low, high): (Vec2, Vec2)| at.cmpgt(low - reach).all() && at.cmplt(high + reach).all();
    shut().any(within)
        || crate::bridge::near(crate::chunk::world_to_tile(at))
            .iter()
            .filter(|(_, span)| span.raised(now))
            .any(|(_, span)| within((span.low.as_vec2() * tile, span.high().as_vec2() * tile)))
}

/// The world pixels of every great door that is shut: what no body walks
/// through.
pub(crate) fn shut() -> impl Iterator<Item = (Vec2, Vec2)> {
    doors()
        .iter()
        .enumerate()
        .filter(|(at, _)| !is_open(*at))
        .map(|(_, door)| door.bounds())
}

/// How near, in tiles from a house's door, one it opens for brings it open.
pub const HOUSE_OPENS_WITHIN: f32 = 1.25;
/// How far off that one must go before it shuts.
pub const HOUSE_SHUTS_PAST: f32 = 1.75;

/// A body come near a house's door: where, the keys it carries, and the
/// player it answers to -- its own, or its leader's for a companion.
#[derive(Clone, Copy, Debug)]
pub struct Comer<'a> {
    /// Where, in world pixels.
    pub at: Vec2,
    /// The keys it carries.
    pub keys: &'a [Key],
    /// The player it answers to, if any.
    pub player: Option<u64>,
}

/// A house's door, by the edge it is hung in: which storey's, the world tile
/// it is the south or west edge of, and whether it runs east-west.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Hung {
    /// The storey.
    pub storey: u8,
    /// The world tile.
    pub tile: IVec2,
    /// Whether it runs east-west, as a tile's south edge does.
    pub along_x: bool,
}

impl Hung {
    /// Where it hangs from: the west or south end of its edge, in world
    /// pixels.
    pub fn hinge(self) -> Vec2 {
        self.tile.as_vec2() * TILE_SIZE as f32
    }

    /// The middle of its edge, in world pixels.
    pub fn middle(self) -> Vec2 {
        let along = match self.along_x {
            true => Vec2::new(0.5, 0.0),
            false => Vec2::new(0.0, 0.5),
        };
        (self.tile.as_vec2() + along) * TILE_SIZE as f32
    }

    /// What it holds a body out of while it is shut, in world pixels: its
    /// edge, a wall thick.
    pub fn bounds(self) -> (Vec2, Vec2) {
        let half = crate::structures::WALL / 2.0;
        let at = self.tile.as_vec2();
        let (low, high) = match self.along_x {
            true => (at - Vec2::new(0.0, half), at + Vec2::new(1.0, half)),
            false => (at - Vec2::new(half, 0.0), at + Vec2::new(half, 1.0)),
        };
        (low * TILE_SIZE as f32, high * TILE_SIZE as f32)
    }

    /// Whether it should stand open, `open` now, locked by `lock` if
    /// anything and its house held by `holder` if anyone, with these bodies
    /// about it: open while one it opens for is near -- carrying its key,
    /// and answering to its holder.
    pub fn wanted(
        self,
        lock: Option<Key>,
        holder: Option<u64>,
        open: bool,
        bodies: &[Comer],
    ) -> bool {
        let reach = if open {
            HOUSE_SHUTS_PAST
        } else {
            HOUSE_OPENS_WITHIN
        } * TILE_SIZE as f32;
        let middle = self.middle();
        bodies.iter().any(|comer| {
            lock.is_none_or(|lock| comer.keys.contains(&lock))
                && holder.is_none_or(|holder| comer.player == Some(holder))
                && comer.at.distance(middle) <= reach
        })
    }

    fn packed(self) -> u64 {
        let bits = |n: i32| u64::from(n as u32 & 0xFF_FFFF);
        1 << 63
            | u64::from(self.storey & 0x3F) << 56
            | u64::from(self.along_x) << 55
            | bits(self.tile.x) << 24
            | bits(self.tile.y)
    }

    fn unpacked(packed: u64) -> Option<Hung> {
        let bits = |n: u64| ((n & 0xFF_FFFF) as i32) << 8 >> 8;
        (packed >> 63 == 1).then(|| Hung {
            storey: (packed >> 56 & 0x3F) as u8,
            along_x: packed >> 55 & 1 == 1,
            tile: IVec2::new(bits(packed >> 24), bits(packed)),
        })
    }
}

/// Any door, by what names it on every end: a great door by its index in
/// [`doors`], a house's by where it is hung.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum DoorId {
    /// A great door.
    Great(u16),
    /// A house's door.
    House(Hung),
}

/// The most house doors shut at once that every step is held out of.
#[cfg(not(test))]
const CLOSED_MOST: usize = 4096;

/// The house doors shut at this end, packed: written by every end's
/// follower alone, read by every step a body takes without waiting.
#[cfg(not(test))]
fn closed_slots() -> &'static [AtomicU64] {
    static SLOTS: OnceBox<Vec<AtomicU64>> = OnceBox::new();
    SLOTS.get_or_init(|| Box::new((0..CLOSED_MOST).map(|_| AtomicU64::new(0)).collect()))
}

#[cfg(not(test))]
static CLOSED: AtomicUsize = AtomicUsize::new(0);

#[cfg(test)]
std::thread_local! {
    /// A test's own, so one shutting a door is never walked into by another.
    static CLOSED_HERE: std::cell::RefCell<Vec<Hung>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// The house doors that are shut, now `doors` and no others.
pub fn set_closed(doors: impl IntoIterator<Item = Hung>) {
    #[cfg(not(test))]
    {
        let slots = closed_slots();
        let mut count = 0;
        for door in doors.into_iter().take(CLOSED_MOST) {
            slots[count].store(door.packed(), Ordering::Relaxed);
            count += 1;
        }
        CLOSED.store(count, Ordering::Release);
    }
    #[cfg(test)]
    CLOSED_HERE.with_borrow_mut(|here| *here = doors.into_iter().collect());
    SWUNG.fetch_add(1, Ordering::Release);
}

/// Every house door that is shut.
#[cfg(not(test))]
pub fn closed() -> impl Iterator<Item = Hung> {
    let slots = closed_slots();
    (0..CLOSED.load(Ordering::Acquire))
        .filter_map(|at| Hung::unpacked(slots[at].load(Ordering::Relaxed)))
}

/// Every house door that is shut.
#[cfg(test)]
pub fn closed() -> impl Iterator<Item = Hung> {
    CLOSED_HERE.with_borrow(Vec::clone).into_iter()
}

/// The world pixels of every house door shut on `storey`: what no body on
/// that storey walks through.
pub(crate) fn shut_on(storey: u8) -> impl Iterator<Item = (Vec2, Vec2)> {
    closed()
        .filter(move |door| door.storey == storey)
        .map(Hung::bounds)
}

/// Whether door `door` stands open: a great door as it was last swung, a
/// house's unless it is shut.
pub fn stands_open(door: DoorId) -> bool {
    match door {
        DoorId::Great(at) => is_open(usize::from(at)),
        DoorId::House(hung) => !closed().any(|shut| shut == hung),
    }
}

#[cfg(feature = "bevy")]
pub use ecs::*;

#[cfg(feature = "bevy")]
mod ecs {
    use bevy_app::{App, Plugin, Update};
    use bevy_ecs::prelude::*;
    use bevy_ecs::query::QueryFilter;

    use super::{Comer, DoorId, Hung, doors, set_closed, set_open};
    use crate::WorldTime;
    use crate::access::{DoorState, Key};

    /// Whether a door stands open, on an entity of its own: what the
    /// authority writes, a server replicates and every end follows, so one
    /// joining late finds every door as it is. A house's door has one only
    /// while it is shut or locked at rest, or its house is held; `lock` is
    /// its key while it is locked.
    #[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
    #[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
    pub struct DoorOpen {
        /// The door.
        pub door: DoorId,
        /// Whether it stands open.
        pub open: bool,
        /// The key it opens for, while it is locked.
        pub lock: Option<Key>,
        /// The player holding its house, whose own alone it opens for.
        pub holder: Option<u64>,
    }

    impl DoorOpen {
        /// How the door stands at rest: shut, or locked by its key.
        pub fn rest(&self) -> DoorState {
            match self.lock {
                Some(key) => DoorState::Locked(key),
                None => DoorState::Shut,
            }
        }
    }

    /// Where [`DoorOpen`] is followed: what walks or draws by a door goes
    /// after it.
    #[derive(SystemSet, Clone, Copy, Debug, PartialEq, Eq, Hash)]
    pub struct Swinging;

    /// Both ends follow the doors. Only the authority adds [`raise`] and
    /// swings them by [`decide`].
    pub struct GreatDoorsPlugin;

    impl Plugin for GreatDoorsPlugin {
        fn build(&self, app: &mut App) {
            app.add_systems(Update, follow.in_set(Swinging));
        }
    }

    fn follow(
        changed: Query<&DoorOpen, Changed<DoorOpen>>,
        every: Query<&DoorOpen>,
        mut gone: RemovedComponents<DoorOpen>,
    ) {
        let mut houses = gone.read().count() > 0;
        for door in &changed {
            match door.door {
                DoorId::Great(at) => set_open(usize::from(at), door.open),
                DoorId::House(_) => houses = true,
            }
        }
        if houses {
            set_closed(every.iter().filter_map(|door| match door.door {
                DoorId::House(hung) if !door.open => Some(hung),
                _ => None,
            }));
        }
    }

    /// The authority's: house door `hung` at rest as `rest`, by the entity
    /// that says so -- spawned for a door shut or locked, gone for one open.
    pub fn hang(
        commands: &mut Commands,
        held: &Query<(Entity, &DoorOpen)>,
        hung: Hung,
        rest: DoorState,
    ) {
        let had = held
            .iter()
            .find(|(_, door)| door.door == DoorId::House(hung));
        let lock = match rest {
            DoorState::Open => {
                if let Some((entity, _)) = had {
                    commands.entity(entity).despawn();
                }
                return;
            }
            DoorState::Shut => None,
            DoorState::Locked(key) => Some(key),
        };
        match had {
            Some((entity, door)) if door.lock != lock => {
                commands.entity(entity).insert(DoorOpen { lock, ..*door });
            }
            Some(_) => {}
            None => {
                commands.spawn(DoorOpen {
                    door: DoorId::House(hung),
                    open: false,
                    lock,
                    holder: None,
                });
            }
        }
    }

    /// The authority's: house door `hung` shut to all but `holder`'s own,
    /// the player holding its house, or let go of once nobody holds it.
    pub fn hold(
        commands: &mut Commands,
        held: &Query<(Entity, &DoorOpen)>,
        hung: Hung,
        holder: Option<u64>,
    ) {
        let had = held
            .iter()
            .find(|(_, door)| door.door == DoorId::House(hung));
        match (had, holder) {
            (Some((_, door)), _) if door.holder == holder => {}
            (Some((entity, door)), None) if door.lock.is_none() => {
                commands.entity(entity).despawn();
            }
            (Some((entity, door)), _) => {
                commands.entity(entity).insert(DoorOpen { holder, ..*door });
            }
            (None, Some(_)) => {
                commands.spawn(DoorOpen {
                    door: DoorId::House(hung),
                    open: false,
                    lock: None,
                    holder,
                });
            }
            (None, None) => {}
        }
    }

    /// The authority's: each house door open while one it opens for is near
    /// it, of these bodies, written only where it changes. A great door is
    /// [`decide`]'s.
    pub fn decide_houses<F: QueryFilter>(doors_at: &mut Query<&mut DoorOpen, F>, bodies: &[Comer]) {
        for mut state in doors_at.iter_mut() {
            let DoorId::House(hung) = state.door else {
                continue;
            };
            let wanted = hung.wanted(state.lock, state.holder, state.open, bodies);
            if state.open != wanted {
                state.open = wanted;
            }
        }
    }

    /// The authority's: one [`DoorOpen`] for every great door, as it stands
    /// at first, once.
    pub fn raise(mut commands: Commands, made: Query<&DoorOpen>) {
        if made
            .iter()
            .any(|door| matches!(door.door, DoorId::Great(_)))
        {
            return;
        }
        for (at, door) in doors().iter().enumerate() {
            commands.spawn(DoorOpen {
                door: DoorId::Great(at as u16),
                open: door.at_first(),
                lock: None,
                holder: None,
            });
        }
    }

    /// The authority's: each great door open while one it opens for is near
    /// it, of these bodies and these players, or a portcullis by day at
    /// `now`, written only where it changes. A house's door is
    /// [`decide_houses`]'s.
    pub fn decide<F: QueryFilter>(
        doors_at: &mut Query<&mut DoorOpen, F>,
        about: &super::About,
        now: WorldTime,
    ) {
        for mut state in doors_at.iter_mut() {
            let DoorId::Great(at) = state.door else {
                continue;
            };
            let Some(door) = doors().get(usize::from(at)) else {
                continue;
            };
            let wanted =
                door.admits(at, state.open, now, about) || state.open && door.in_the_way(about);
            if state.open != wanted {
                state.open = wanted;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every gate is hailed from the same spots whether its drawbridges are
    /// found among every bridge round it or among the towns' alone: no road
    /// of the country is laid as a drawbridge.
    #[test]
    fn a_gate_is_hailed_from_where_the_towns_bridges_say() {
        std::thread::Builder::new()
            .stack_size(64 << 20)
            .spawn(|| {
                let mut decked = 0;
                for (at, door) in doors().iter().enumerate() {
                    assert_eq!(door.hail_spots_of_towns(), door.hail_spots(), "door {at}");
                    let decks = door.decks();
                    assert_eq!(door.decks_in(crate::bridge::near_towns), decks, "door {at}");
                    decked += usize::from(!decks.is_empty());
                }
                assert!(decked > 0, "no gate with a drawbridge to try");
            })
            .expect("a thread")
            .join()
            .expect("every gate alike");
    }
    use crate::structures::Side;

    fn door() -> GreatDoor {
        GreatDoor {
            town: RowId::of("rareford"),
            low: IVec2::new(10, 10),
            size: IVec2::new(3, 1),
            name: None,
            opens_for: crate::sheet::REALM.to_string(),
            kind: Kind::Leaves,
        }
    }

    #[test]
    fn it_opens_for_its_own_as_they_come_near_and_shuts_once_they_are_gone() {
        let door = door();
        let day = WorldTime::default();
        let dragon = NpcId::of("dragon");
        let tile = TILE_SIZE as f32;
        let middle = Vec2::new(11.5, 10.5) * tile;
        let near = middle + Vec2::Y * tile * (OPENS_WITHIN - 0.5);
        let between = middle + Vec2::Y * tile * (OPENS_WITHIN + 1.0);
        assert!(door.wanted(false, day, [(near, dragon)], []));
        assert!(
            !door.wanted(false, day, [(between, dragon)], []),
            "not near enough to open"
        );
        assert!(
            door.wanted(true, day, [(between, dragon)], []),
            "near enough to stay open"
        );
        assert!(!door.wanted(true, day, [(middle + Vec2::Y * tile * 9.0, dragon)], []));
    }

    #[test]
    fn a_house_door_is_named_the_same_packed_as_unpacked() {
        for hung in [
            Hung {
                storey: 0,
                tile: IVec2::new(-51, 7),
                along_x: true,
            },
            Hung {
                storey: 3,
                tile: IVec2::new(1672, -1048),
                along_x: false,
            },
        ] {
            assert_eq!(Hung::unpacked(hung.packed()), Some(hung));
        }
        assert_eq!(Hung::unpacked(0), None);
    }

    /// A shut house door opens for anyone come near it, and a locked one only
    /// for whoever carries its key.
    #[test]
    fn a_house_door_opens_for_who_may_pass_it() {
        let hung = Hung {
            storey: 0,
            tile: IVec2::new(4, 4),
            along_x: true,
        };
        let key = Key::of("iron-key");
        let at = hung.middle() + Vec2::Y * TILE_SIZE as f32;
        let far = hung.middle() + Vec2::Y * TILE_SIZE as f32 * 5.0;
        let comer =
            |at: Vec2, keys: &'static [Key], player: Option<u64>| Comer { at, keys, player };
        let keyed: &'static [Key] = Box::leak(Box::new([key]));
        assert!(hung.wanted(None, None, false, &[comer(at, &[], None)]));
        assert!(!hung.wanted(None, None, false, &[comer(far, &[], None)]));
        assert!(!hung.wanted(Some(key), None, false, &[comer(at, &[], None)]));
        assert!(hung.wanted(Some(key), None, false, &[comer(at, keyed, None)]));
        assert!(
            !hung.wanted(None, Some(7), false, &[comer(at, &[], None)]),
            "a villager"
        );
        assert!(
            !hung.wanted(None, Some(7), false, &[comer(at, &[], Some(8))]),
            "a stranger"
        );
        assert!(
            hung.wanted(None, Some(7), false, &[comer(at, &[], Some(7))]),
            "its holder's own"
        );
    }

    #[test]
    fn a_house_door_shut_is_closed_and_open_is_not() {
        let hung = Hung {
            storey: 1,
            tile: IVec2::new(2, 9),
            along_x: false,
        };
        assert!(stands_open(DoorId::House(hung)));
        set_closed([hung]);
        assert!(!stands_open(DoorId::House(hung)));
        assert_eq!(shut_on(1).count(), 1);
        assert_eq!(shut_on(0).count(), 0);
        set_closed([]);
        assert!(stands_open(DoorId::House(hung)));
    }

    #[test]
    fn it_does_not_open_for_anyone_else() {
        let door = door();
        let day = WorldTime::default();
        let slime = NpcId::of("poison-slime");
        let at = Vec2::new(11.5, 10.5) * TILE_SIZE as f32;
        assert!(!door.wanted(false, day, [(at, slime)], []));
        assert!(
            !door.wanted(false, day, [], [at]),
            "leaves opened for a player"
        );
        assert!(door.along_x());
    }

    /// A portcullis is never let down on what stands in its way: a body in
    /// its bay or on its drawbridge, or a wagon's bed left in the bay after
    /// its puller walked on; and one coming over its drawbridge by night is
    /// at its gate, though the deck keeps them past the reach of its line.
    #[test]
    fn a_portcullis_is_not_let_down_on_a_body_or_a_wagon() {
        use crate::transport::cart::{CartId, CartPose, Kind as Cart, footprint};
        let tile = TILE_SIZE as f32;
        let night = WorldTime::from_days(1.0);
        let mut decked = 0;
        for (_, door, hung, ..) in rareford_portcullises() {
            let (low, high) = door.bounds();
            let middle = (low + high) / 2.0;
            let out = hung.side.out().as_vec2();
            assert!(!door.in_the_way(&About::default()));
            let standing = [middle];
            let body = About {
                standing: &standing,
                ..About::default()
            };
            assert!(door.in_the_way(&body), "{door:?} let down on a body");
            let far = [middle + out * tile * 40.0];
            let gone = About {
                standing: &far,
                ..About::default()
            };
            assert!(!door.in_the_way(&gone));
            let pose = CartPose {
                cart: CartId(0),
                at: middle + out * tile * 2.0,
                heading: out.to_angle(),
                held_by: None,
            };
            let bed = [footprint(pose, Cart::Wagon)];
            let wagon = About {
                carts: &bed,
                ..About::default()
            };
            assert!(door.in_the_way(&wagon), "{door:?} let down on a wagon");
            for (low, high) in door.decks() {
                decked += 1;
                let on = [(low + high) / 2.0];
                assert!(
                    door.in_the_way(&About {
                        standing: &on,
                        ..About::default()
                    }),
                    "{door:?} let down on its drawbridge"
                );
                let bank = (low + high) / 2.0 + out * ((high - low).dot(out.abs()) / 2.0 + tile);
                assert!(
                    door.wanted(false, night, [], [bank]),
                    "{door:?} stayed down for a player across its drawbridge"
                );
            }
        }
        assert!(decked >= 2, "Rareford's drawbridges hang before its gates");
    }

    /// A body stopped at a portcullis let down, or at its drawbridge drawn
    /// up, is held at the gate; one stopped far from any is not.
    #[test]
    fn a_body_by_a_shut_gate_is_held_at_it() {
        let tile = TILE_SIZE as f32;
        let night = WorldTime::from_days(1.0);
        for (at, door, hung, ..) in rareford_portcullises() {
            let (low, high) = door.bounds();
            let by = (low + high) / 2.0 + hung.side.out().as_vec2() * tile;
            assert!(!held_at(by, night), "{door:?} held a body while drawn up");
            set_open(at, false);
            assert!(held_at(by, night), "{door:?} let down held nobody");
            assert!(!held_at(by + Vec2::splat(tile * 40.0), night));
            set_open(at, true);
        }
        // A leaf is drawn up only once every gate it hangs before is down.
        let gates = rareford_portcullises();
        gates.iter().for_each(|(at, ..)| set_open(*at, false));
        for (_, door, ..) in &gates {
            for (low, high) in door.decks() {
                let on = (low + high) / 2.0;
                assert!(held_at(on, night), "{door:?}'s raised leaf held nobody");
            }
        }
        gates.iter().for_each(|(at, ..)| set_open(*at, true));
    }

    /// By night a gate's warden lets in the realm's own and the players it
    /// has let in at their hail, not a player who only walks up nor a
    /// creature of no faction's; and with a foe of the realm's near, only
    /// those coming in from outside. A hail is heard from the far bank or
    /// just inside, and answered as the gate stands.
    #[test]
    fn a_warden_lets_in_its_own_by_night_and_holds_the_gate_when_foes_are_near() {
        let tile = TILE_SIZE as f32;
        let night = WorldTime::from_days(1.0);
        let (at, door, ..) = rareford_portcullises()[0];
        let at = at as u16;
        let out = door.outward().unwrap();
        let (low, high) = door.bounds();
        let middle = (low + high) / 2.0;
        let (outside, inside) = (middle + out * tile * 2.0, middle - out * tile * 2.0);
        let scout = NpcId::of("goblin-mage");
        let bandit = NpcId::of("bandit");
        let wyvern = NpcId::of("wyvern-air");
        let about = |bodies: &[(Vec2, NpcId)], hailed: &[(u16, Vec2)]| -> bool {
            let about = About {
                bodies,
                hailed,
                ..About::default()
            };
            door.admits(at, false, night, &about)
        };
        assert!(!about(&[], &[]), "up at night for nobody");
        assert!(about(&[(inside, scout)], &[]), "shut on a scout");
        assert!(!about(&[(outside, wyvern)], &[]), "up for a wyvern");
        assert!(about(&[], &[(at, outside)]), "shut on a player let in");
        assert!(
            !about(&[], &[(at + 1, outside)]),
            "up for another gate's hail"
        );
        let foe = (middle + out * tile * 8.0, bandit);
        assert!(bandit.is_realms_enemy());
        assert!(
            about(&[(outside, scout), foe], &[]),
            "shut on a scout coming in"
        );
        assert!(
            !about(&[(inside, scout), foe], &[]),
            "up to let a scout out to the foe"
        );
        assert!(
            about(&[foe], &[(at, outside)]),
            "shut on a player let in coming in"
        );

        let spot = door.hail_spot().unwrap();
        let quiet = About::default();
        assert_eq!(door.answer(spot, night, &quiet), Some(Answer::LetIn));
        assert_eq!(
            door.answer(middle - out * tile * HAIL_OUT, night, &quiet),
            Some(Answer::LetIn)
        );
        assert_eq!(
            door.answer(spot + out * tile * 20.0, night, &quiet),
            Some(Answer::Unheard)
        );
        assert_eq!(
            door.answer(spot, WorldTime::default(), &quiet),
            Some(Answer::ByDay)
        );
        let foes = [foe];
        let alarmed = About {
            bodies: &foes,
            ..About::default()
        };
        assert_eq!(door.answer(spot, night, &alarmed), Some(Answer::LetIn));
        assert_eq!(
            door.answer(middle - out * tile * HAIL_OUT, night, &alarmed),
            Some(Answer::LockedDown)
        );
    }

    /// A gate's warden stands just inside it, clear of its line, so it is
    /// neither let down on him nor held up by him, and on ground a body
    /// stands on.
    #[test]
    fn a_warden_stands_inside_his_gate_and_clear_of_it() {
        let tile = TILE_SIZE as f32;
        for (_, door, ..) in rareford_portcullises() {
            let stand = door.warden_stand().unwrap();
            let (low, high) = door.bounds();
            let middle = (low + high) / 2.0;
            assert!((stand - middle).dot(door.outward().unwrap()) < -tile);
            let standing = [stand];
            let about = About {
                standing: &standing,
                ..About::default()
            };
            assert!(!door.in_the_way(&about), "{door:?}'s warden holds it up");
            let (put, _) = crate::structures::step_on(
                stand,
                stand,
                crate::structures::Storey::GROUND,
                4.0,
                WorldTime::from_days(1.0),
            );
            assert!(
                put.distance(stand) < 1.0,
                "{door:?}'s warden stands in a wall"
            );
        }
    }

    /// Let down, a portcullis stands on its sill; drawn up, it is in its
    /// slot over the arch, its teeth over two doors' height -- a wagon and
    /// its load clear -- and still under the crown, where they are seen; and
    /// it is one grille, cut to whatever arch it hangs in.
    #[test]
    fn a_portcullis_drawn_up_clears_a_wagon_and_hangs_in_its_arch() {
        use crate::structures::great_soffit;
        for (_, door, hung, ..) in rareford_portcullises() {
            assert_eq!(hung.lifted_by(0.0), 0.0, "{door:?} let down off its sill");
            let up = hung.lifted_by(1.0);
            assert!(
                up >= 2.0 * crate::sizing::DOOR_HIGH,
                "{door:?} drawn up only {up}"
            );
            let (span, spring, crown) = hung.arch();
            let soffit = great_soffit(0.0, span, spring, crown);
            assert!(up < soffit, "{door:?}'s teeth hidden in its arch at {up}");
            assert!(up > soffit - 1.0, "{door:?} hangs across its arch at {up}");
            assert!(hung.piece().starts_with("pgrid_"));
        }
    }

    /// Rareford's portcullises, each with its gatehouse's lot.
    fn rareford_portcullises() -> Vec<(usize, &'static GreatDoor, Portcullis, Side, IVec2)> {
        let rareford = RowId::of("rareford");
        doors()
            .iter()
            .enumerate()
            .filter_map(|(at, door)| match door.kind {
                Kind::Portcullis { house, hung } if door.town == rareford => {
                    let standing = Estate::rows()
                        .standing()
                        .iter()
                        .find(|standing| standing.house == house)
                        .copied()?;
                    Some((at, door, hung, standing.lot.facing, standing.lot.corner))
                }
                _ => None,
            })
            .collect()
    }

    #[test]
    fn rareford_drops_a_portcullis_behind_every_gatehouse_arch_the_right_way_round() {
        let rareford = RowId::of("rareford");
        let gatehouses = settlements()
            .iter()
            .find(|row| row.id == rareford)
            .expect("rareford")
            .lots
            .iter()
            .filter(|lot| {
                [RowId::of("gatehouse"), RowId::of("watch-gatehouse")].contains(&lot.building)
            })
            .count();
        let portcullises = rareford_portcullises();
        assert_eq!(portcullises.len(), gatehouses);
        assert!(gatehouses >= 5, "only {gatehouses} gatehouses");
        let gates = doors()
            .iter()
            .position(|door| door.kind != Kind::Leaves)
            .expect("a portcullis");
        assert!(
            doors()[..gates]
                .iter()
                .all(|door| door.kind == Kind::Leaves)
        );
        for (_, door, hung, facing, corner) in portcullises {
            assert_eq!(hung.side, facing, "{door:?} hangs in another wall");
            assert_eq!(door.opens_for, crate::sheet::REALM);
            let along = hung.side.out().perp().abs();
            assert_eq!(door.size, along * 15 + (IVec2::ONE - along));
            for k in 0..15 {
                let tile = door.low + along * k;
                let middle = (tile.as_vec2() + Vec2::splat(0.5)) * TILE_SIZE as f32;
                let out = middle + hung.side.out().as_vec2() * TILE_SIZE as f32;
                assert!(
                    crate::structures::inside(middle).is_some(),
                    "{door:?} is not in its gate bay at {tile}"
                );
                assert_eq!(
                    crate::structures::inside(out),
                    None,
                    "{door:?} is not just inside its arch at {tile}"
                );
                let arch = corner + (hung.at(k) - Vec2::new(0.5, 0.5)).round().as_ivec2();
                assert!((arch - tile).abs().max_element() <= 1);
            }
        }
    }

    #[test]
    fn a_portcullis_stands_drawn_up_by_day_and_lifts_at_night_only_for_its_own() {
        let (_, door, ..) = rareford_portcullises()[0];
        let (day, night) = (WorldTime::default(), WorldTime::from_days(1.0));
        assert!(!day.is_night() && night.is_night());
        let (low, high) = door.bounds();
        let near = (low + high) / 2.0 + Vec2::Y * TILE_SIZE as f32 * 2.0;
        let far = near + Vec2::Y * TILE_SIZE as f32 * 40.0;
        let (dragon, slime) = (NpcId::of("dragon"), NpcId::of("poison-slime"));
        assert!(door.at_first());
        assert!(door.wanted(false, day, [], []));
        assert!(door.wanted(true, day, [(far, slime)], []));
        assert!(!door.wanted(true, night, [], []));
        assert!(!door.wanted(false, night, [(far, dragon)], []));
        assert!(door.wanted(false, night, [(near, dragon)], []));
        assert!(!door.wanted(false, night, [(near, slime)], []));
        assert!(
            door.wanted(false, night, [], [near]),
            "it shut out a player"
        );
        assert!(!door.wanted(false, night, [], [far]));
    }

    #[test]
    fn a_portcullis_down_holds_walkers_and_wagons_and_up_lets_them_through() {
        use crate::structures::{Storey, step_on};
        use crate::transport::cart;
        let tile = TILE_SIZE as f32;
        let now = WorldTime::default();
        for (at, door, hung, ..) in rareford_portcullises() {
            let along = hung.side.out().perp().abs().as_vec2();
            let out = hung.side.out().as_vec2();
            let (low, high) = door.bounds();
            let middle = (low + high) / 2.0;
            let outside = middle + out * 2.5 * tile;
            let within = middle - out * 3.0 * tile;
            let walk = || {
                let (mut at, mut storey) = (outside, Storey::GROUND);
                for _ in 0..200 {
                    let toward = (within - at).clamp_length_max(2.0);
                    (at, storey) = step_on(at, at + toward, storey, 4.0, now);
                }
                at
            };
            let bays: Vec<Vec2> = (0..15)
                .map(|k| {
                    low.min(high) + (along * (k as f32 + 0.5) + (Vec2::ONE - along) * 0.5) * tile
                })
                .collect();
            assert!(is_open(at), "{door:?} is not drawn up at first");
            assert!(walk().distance(within) < tile, "{door:?} up let nobody by");
            assert!(bays.iter().all(|bay| !cart::solid(*bay, None)));
            set_open(at, false);
            let held = walk();
            let wagon = bays.iter().filter(|bay| cart::solid(**bay, None)).count();
            set_open(at, true);
            assert!(
                (held - middle).dot(out) > 0.5 * tile,
                "{door:?} down let a body by, to {held}"
            );
            assert_eq!(wagon, 15, "{door:?} down let a wagon by");
        }
    }
}
