//! What stands in the world, as it stands now: the settlement and building
//! rows as baked, and every departure from them made since.
//!
//! A swap is ids and a few numbers, never geometry. The server checks one and
//! replicates it as a `Swapped`; each end applies it to its own `Estate` and
//! rebuilds from the rules here. The baked row is never edited, so undoing a
//! swap is dropping it. A lot is its town and its index in the row
//! (`LotRef`), a way the same (`WayRef`).
//!
//! A generated place is laid out as its rows lay it, never as swapped, so one
//! laid out before a swap and one after are the same place on every end.
//!
//! The built index, solids, raised houses, survey, wall walks and chunk
//! meshes are caches of an estate, each kept with the `Stamp` it was made
//! from and made again only where the changes touch. A process keeps one
//! estate, read without waiting; a test makes its own, on its own thread.
//!
//! A settlement's streets are its own as its buildings are: see `streets`.

use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, TryLockError};

use bevy_math::{IVec2, Vec2};
use kbve_proto::kbve::map::v1::{LayoutSide, RoofMaterial, SettlementLot, WallMaterial};
use once_cell::race::OnceBox;

use crate::bridge::{BridgeAt, BridgeRefused, BridgeSwap, Span};
use crate::chunk::TILE_SIZE;
use crate::settlement::{BuildingRow, Ground, Lot, RowId, SettlementRow, Standing, Unsupported};
use crate::streets::{Way, WayRef, WayRefused, WaySwap};
use crate::structures::{Cover, Plan, Section, Side};

/// A settlement: a baked row's, by its id, or a generated place's, by the
/// region it was laid out for.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Town {
    /// A `docs/mapdb` settlement row.
    Row(RowId),
    /// A place `settle_gen` lays out.
    Region(IVec2),
}

/// A lot of a town, by its index in the town's row: past the row's own lots
/// for one a swap added.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct LotRef {
    /// Its town.
    pub town: Town,
    /// Its index.
    pub lot: u16,
}

/// A lot of a town by its id rather than its place in the row: what a lot is
/// kept as past the process, so a row re-laid with its lots in another order
/// still names the same house. Within a run every end numbers lots alike, and
/// a [`LotRef`] is enough.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct LotKey {
    /// Its town.
    pub town: Town,
    /// Its id, hashed as a row's ref is.
    pub id: u64,
}

impl LotRef {
    /// Its key, if its town has such a lot.
    pub fn key(self) -> Option<LotKey> {
        let id = in_town(self.town, |lots| lot_id(lots, self.lot))??;
        Some(LotKey {
            town: self.town,
            id: crate::sheet::NpcId::of(&id).0,
        })
    }
}

impl LotKey {
    /// The lot it names in this run's rows.
    pub fn lot(self) -> Option<LotRef> {
        let lot = in_town(self.town, |lots| index_of(lots, self.id))??;
        Some(LotRef {
            town: self.town,
            lot,
        })
    }
}

/// `then` of `town`'s lots, as its row or its laid-out place has them.
fn in_town<T>(town: Town, then: impl FnOnce(&[Lot]) -> T) -> Option<T> {
    match town {
        Town::Row(id) => crate::settlement::settlements()
            .iter()
            .find(|settlement| settlement.id == id)
            .map(|settlement| then(&settlement.lots)),
        Town::Region(region) => crate::generated::place(region).map(|place| then(&place.row.lots)),
    }
}

/// The id of the `lot`th of a town whose row has `lots`: the row's own, or
/// `added-` its index for one a swap added past them.
fn lot_id(lots: &[Lot], lot: u16) -> Option<String> {
    match lots.get(usize::from(lot)) {
        Some(row) => Some(row.id.clone()),
        None => (usize::from(lot) < lots.len() + usize::from(MOST_ADDED))
            .then(|| format!("added-{lot}")),
    }
}

/// Which of a town whose row has `lots` has the id hashed as `id`.
fn index_of(lots: &[Lot], id: u64) -> Option<u16> {
    (0..lots.len() as u16 + MOST_ADDED)
        .find(|lot| lot_id(lots, *lot).is_some_and(|named| crate::sheet::NpcId::of(&named).0 == id))
}

/// What walls are built of, as `layout.proto` names it.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Walls {
    /// Stone.
    Stone,
    /// Timber framing.
    Timber,
    /// Oak studded close over ochre lime: no row names it yet, and a
    /// generated town's houses are raised in it.
    CloseStudded,
}

impl Walls {
    /// A row's wall material; stone for one this build has no rule for.
    pub fn of(material: i32) -> Walls {
        match WallMaterial::try_from(material) {
            Ok(WallMaterial::TimberFrame) => Walls::Timber,
            _ => Walls::Stone,
        }
    }

    /// The kit's prefix for it.
    pub fn kit(self) -> &'static str {
        match self {
            Walls::Stone => "st",
            Walls::Timber => "tf",
            Walls::CloseStudded => "ht",
        }
    }
}

/// What a roof is covered with, as `layout.proto` names it.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Roofing {
    /// Clay tiles.
    Clay,
    /// Slates.
    Slate,
    /// Thatch.
    Thatch,
}

impl Roofing {
    /// A row's roof material, if the kit has pieces for it.
    pub fn of(material: i32) -> Result<Roofing, Unsupported> {
        match RoofMaterial::try_from(material) {
            Ok(RoofMaterial::Clay) => Ok(Roofing::Clay),
            Ok(RoofMaterial::Slate) => Ok(Roofing::Slate),
            Ok(RoofMaterial::Thatch) => Ok(Roofing::Thatch),
            other => Err(Unsupported::Roof(other.unwrap_or_default())),
        }
    }

    /// The kit's prefix for it.
    pub fn kit(self) -> &'static str {
        match self {
            Roofing::Clay => "clay",
            Roofing::Slate => "slate",
            Roofing::Thatch => "thatch",
        }
    }
}

/// The materials a building is raised in over what its row says: each one
/// left `None` is the row's.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Style {
    /// Every storey's walls.
    pub walls: Option<Walls>,
    /// Every roof, but a flat one.
    pub roof: Option<Roofing>,
}

impl Style {
    /// The row's own.
    pub const ROW: Style = Style {
        walls: None,
        roof: None,
    };

    /// This where it says, and `under` where it does not.
    pub fn over(self, under: Style) -> Style {
        Style {
            walls: self.walls.or(under.walls),
            roof: self.roof.or(under.roof),
        }
    }

    fn on(self, plan: &Plan) -> Plan {
        let mut plan = *plan;
        if let Some(walls) = self.walls {
            let all: Vec<&'static str> = plan.walls.iter().map(|_| walls.kit()).collect();
            plan.walls = all.leak();
        }
        if let Some(roof) = self.roof {
            if !plan.roof.is_empty() {
                plan.roof = roof.kit();
            }
            if let Cover::Sections(sections) = plan.cover {
                let sections: Vec<Section> = sections
                    .iter()
                    .map(|section| Section {
                        material: roof.kit(),
                        ..*section
                    })
                    .collect();
                plan.cover = Cover::Sections(sections.leak());
            }
        }
        plan
    }
}

/// What stands on a lot: the layout row it is built as, the world tile its
/// turned plan's south-west inside tile is on, which way the plan's south
/// side faces, and the style over its row's. Ids and numbers: everything
/// else about the building is raised from them by the rules here.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Stand {
    /// The building row.
    pub building: RowId,
    /// Its corner.
    pub corner: IVec2,
    /// Its facing.
    #[cfg_attr(feature = "serde", serde(with = "facing"))]
    pub facing: Side,
    /// Its style.
    pub style: Style,
}

#[cfg(feature = "serde")]
mod facing {
    use serde::{Deserialize, Deserializer, Serializer};

    use crate::structures::Side;

    const SIDES: [Side; 4] = [Side::North, Side::East, Side::South, Side::West];

    pub fn serialize<S: Serializer>(side: &Side, to: S) -> Result<S::Ok, S::Error> {
        let at = SIDES.iter().position(|s| s == side).unwrap_or(2);
        to.serialize_u8(at as u8)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(from: D) -> Result<Side, D::Error> {
        let at = u8::deserialize(from)?;
        Ok(SIDES[usize::from(at) % 4])
    }
}

/// A change asked of the estate, and what is sent of one: what stands on a
/// lot, or the style a whole town is raised in.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Swap {
    /// A lot built as `to`, or left bare.
    Lot {
        /// The lot.
        lot: LotRef,
        /// What stands on it.
        to: Option<Stand>,
    },
    /// Every building of a town raised in `style` under its own.
    Town {
        /// The town.
        town: Town,
        /// Its style.
        style: Style,
    },
}

/// What a swap changes: a later swap of the same key replaces it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SwapKey {
    /// A lot.
    Lot(LotRef),
    /// A town's style.
    Town(Town),
}

impl Swap {
    /// What it changes.
    pub fn key(self) -> SwapKey {
        match self {
            Swap::Lot { lot, .. } => SwapKey::Lot(lot),
            Swap::Town { town, .. } => SwapKey::Town(town),
        }
    }

    /// The town it is in.
    pub fn town(self) -> Town {
        match self {
            Swap::Lot { lot, .. } => lot.town,
            Swap::Town { town, .. } => town,
        }
    }

    /// The swap that puts `key` back as its rows have it.
    pub fn undoing(key: SwapKey) -> Swap {
        match key {
            SwapKey::Lot(lot) => Swap::Lot {
                lot,
                to: seeded(lot),
            },
            SwapKey::Town(town) => Swap::Town {
                town,
                style: Style::ROW,
            },
        }
    }

    /// Whether it is what the rows already say, and so no change at all.
    pub fn is_rows(self) -> bool {
        self == Swap::undoing(self.key())
    }
}

impl Swap {
    /// The swaps a line of text asks for, for a dev to ask one by hand,
    /// `;` between them:
    ///
    /// - `long-field-village/inn=bakery` -- a lot, by its id, built as a row;
    /// - `...=bakery@east` -- facing east; `...=bakery@east:-30,9` -- with its
    ///   corner at that world tile;
    /// - `...=bakery+timber/slate` -- in a style, `-` for either the row's;
    /// - `long-field-village/inn=-` -- left bare;
    /// - `long-field-village/added-13=bothy:-37,20` -- a lot of its own;
    /// - `long-field-village=stone/thatch` -- a whole town's style.
    pub fn parse(text: &str) -> Result<Vec<Swap>, String> {
        text.split(';')
            .map(str::trim)
            .filter(|one| !one.is_empty())
            .map(Swap::parse_one)
            .collect()
    }

    fn parse_one(text: &str) -> Result<Swap, String> {
        let (place, said) = text
            .split_once('=')
            .ok_or_else(|| format!("{text}: no `=`"))?;
        let (slug, lot) = match place.split_once('/') {
            Some((slug, lot)) => (slug, Some(lot)),
            None => (place, None),
        };
        let settlement = crate::settlement::settlements()
            .iter()
            .find(|settlement| settlement.slug == slug)
            .ok_or_else(|| format!("{slug}: no such settlement"))?;
        let town = Town::Row(settlement.id);
        let Some(lot) = lot else {
            return Ok(Swap::Town {
                town,
                style: style_of(said)?,
            });
        };
        let index = match lot.strip_prefix("added-") {
            Some(index) => index
                .parse::<u16>()
                .map_err(|_| format!("{lot}: not a lot number"))?,
            None => settlement
                .lots
                .iter()
                .position(|row| row.id == lot)
                .ok_or_else(|| format!("{slug}/{lot}: no such lot"))? as u16,
        };
        let lot = LotRef { town, lot: index };
        if said == "-" {
            return Ok(Swap::Lot { lot, to: None });
        }
        let (said, style) = match said.split_once('+') {
            Some((said, style)) => (said, style_of(style)?),
            None => (said, Style::ROW),
        };
        let (said, corner) = match said.split_once(':') {
            Some((said, corner)) => {
                let (x, y) = corner
                    .split_once(',')
                    .ok_or_else(|| format!("{corner}: not x,y"))?;
                let tile = |at: &str| {
                    at.trim()
                        .parse::<i32>()
                        .map_err(|_| format!("{corner}: not x,y"))
                };
                (said, Some(IVec2::new(tile(x)?, tile(y)?)))
            }
            None => (said, None),
        };
        let (building, facing) = match said.split_once('@') {
            Some((building, facing)) => (building, Some(side_of(facing)?)),
            None => (said, None),
        };
        let row = crate::settlement::buildings()
            .iter()
            .find(|row| row.slug == building)
            .ok_or_else(|| format!("{building}: no such building"))?;
        let was = seeded(lot);
        let corner = corner
            .or(was.map(|was| was.corner))
            .ok_or_else(|| format!("{place}: a lot of its own wants a corner"))?;
        Ok(Swap::Lot {
            lot,
            to: Some(Stand {
                building: row.id,
                corner,
                facing: facing.or(was.map(|was| was.facing)).unwrap_or(Side::South),
                style,
            }),
        })
    }
}

fn side_of(text: &str) -> Result<Side, String> {
    match text {
        "north" => Ok(Side::North),
        "east" => Ok(Side::East),
        "south" => Ok(Side::South),
        "west" => Ok(Side::West),
        _ => Err(format!("{text}: not a side")),
    }
}

fn style_of(text: &str) -> Result<Style, String> {
    let (walls, roof) = text
        .split_once('/')
        .ok_or_else(|| format!("{text}: not walls/roof"))?;
    Ok(Style {
        walls: match walls {
            "-" => None,
            "stone" => Some(Walls::Stone),
            "timber" => Some(Walls::Timber),
            "studded" => Some(Walls::CloseStudded),
            _ => return Err(format!("{walls}: not stone or timber")),
        },
        roof: match roof {
            "-" => None,
            "clay" => Some(Roofing::Clay),
            "slate" => Some(Roofing::Slate),
            "thatch" => Some(Roofing::Thatch),
            _ => return Err(format!("{roof}: not clay, slate or thatch")),
        },
    })
}

/// Why a swap is refused.
#[derive(Clone, Debug, PartialEq)]
pub enum Refused {
    /// No building row has the id.
    NoRow(RowId),
    /// No town of the estate's is the one named.
    NoTown(Town),
    /// The town has no such lot to leave bare, or none so far past its own.
    NoLot(LotRef),
    /// The row says what a plan cannot hold.
    Unsupported(Unsupported),
    /// The site, with the lot changed, breaks a rule every row is baked to.
    Site(kbve_registry::site::SiteFault),
    /// The ground under it or round it is not open, level and dry, from its
    /// corner.
    Ground(IVec2),
    /// A body stands where its walls would come or go.
    Occupied(Vec2),
}

/// How many lots past its row's own a town may be given.
pub const MOST_ADDED: u16 = 32;

/// Which estate a cache was made from, and how many changes into it: equal
/// stamps, equal answers. Every estate with nothing changed is the rows'.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Stamp {
    estate: u64,
    epoch: u64,
}

impl Stamp {
    /// The rows', as baked.
    pub const ROWS: Stamp = Stamp {
        estate: 0,
        epoch: 0,
    };

    /// Whether it is [`Self::ROWS`].
    pub fn is_rows(self) -> bool {
        self == Self::ROWS
    }
}

/// Every settlement and building as it stands: the rows, and what has been
/// changed of them.
#[derive(Clone)]
pub struct Estate {
    id: u64,
    epoch: u64,
    lots: HashMap<LotRef, Option<Stand>>,
    towns: HashMap<Town, Style>,
    ways: HashMap<WayRef, Option<Way>>,
    bridges: HashMap<BridgeAt, Option<Span>>,
    grown: HashMap<IVec2, crate::settle_gen::Site>,
    standing: Arc<[Standing]>,
}

static NEXT: AtomicU64 = AtomicU64::new(1);

/// House numbers a lot that stood in no row's seed takes, from here up, by its
/// settlement's place among the rows and its lot: below the generated ones.
pub const FIRST_ADDED: u16 = 0x4000;

impl Estate {
    /// The rows as baked, with nothing changed.
    pub fn rows() -> Estate {
        static STANDING: OnceBox<Arc<[Standing]>> = OnceBox::new();
        let standing = STANDING.get_or_init(|| {
            let lots = HashMap::new();
            Box::new(raise(&lots, &HashMap::new()).into())
        });
        Estate {
            id: NEXT.fetch_add(1, Ordering::Relaxed),
            epoch: 0,
            lots: HashMap::new(),
            towns: HashMap::new(),
            ways: HashMap::new(),
            bridges: HashMap::new(),
            grown: HashMap::new(),
            standing: standing.clone(),
        }
    }

    /// What it is, for a cache to be told apart by.
    pub fn stamp(&self) -> Stamp {
        match self.epoch {
            0 => Stamp::ROWS,
            epoch => Stamp {
                estate: self.id,
                epoch,
            },
        }
    }

    /// Every lot of a baked settlement a house stands on, in settlement then
    /// lot order.
    pub fn standing(&self) -> &[Standing] {
        &self.standing
    }

    /// The same, shared.
    pub fn standing_shared(&self) -> Arc<[Standing]> {
        self.standing.clone()
    }

    /// What stands on `lot` now, if anything: its change, else its row's.
    pub fn stand(&self, lot: LotRef) -> Option<Stand> {
        match self.lots.get(&lot) {
            Some(changed) => *changed,
            None => seeded(lot),
        }
    }

    /// The style `town` is raised in over its rows'.
    pub fn style(&self, town: Town) -> Style {
        self.towns.get(&town).copied().unwrap_or_default()
    }

    /// Whether anything of `town` is changed.
    pub fn changes(&self, town: Town) -> bool {
        self.towns.contains_key(&town)
            || self.lots.keys().any(|lot| lot.town == town)
            || self.ways.keys().any(|way| way.town == town)
    }

    /// What `way` is laid as now, if anything: its change, else its row's.
    pub fn way(&self, way: WayRef) -> Option<Way> {
        match self.ways.get(&way) {
            Some(changed) => *changed,
            None => self.bridged(crate::streets::seeded(way)),
        }
    }

    /// `seeded`, a way as its row lays it, as the bridge swaps have it: a
    /// town's bridge is laid as its swap builds it, keeping its name.
    fn bridged(&self, seeded: Option<Way>) -> Option<Way> {
        let laid = seeded?;
        if self.bridges.is_empty() || laid.kind != crate::streets::WayKind::Bridge {
            return Some(laid);
        }
        let Some(span) = Span::of_way(&laid) else {
            return Some(laid);
        };
        match self.bridges.get(&BridgeAt(span.low)) {
            None => Some(laid),
            Some(None) => None,
            Some(Some(to)) => to
                .as_way(laid.name.map(|name| name.as_str().to_string()))
                .or(Some(laid)),
        }
    }

    /// Every way of `town` laid now, by its index, in order.
    pub fn ways(&self, town: Town) -> Vec<(u16, Way)> {
        let own = match town {
            Town::Row(id) => crate::settlement::settlements()
                .iter()
                .find(|row| row.id == id)
                .map(|row| crate::streets::row_ways(row).collect::<Vec<Way>>()),
            Town::Region(region) => crate::generated::place(region)
                .map(|place| crate::streets::row_ways(&place.row).collect()),
        }
        .unwrap_or_default();
        let last = self
            .ways
            .keys()
            .filter(|way| way.town == town)
            .map(|way| usize::from(way.way) + 1)
            .max()
            .unwrap_or(0)
            .max(own.len());
        (0..last as u16)
            .filter_map(|way| {
                let at = WayRef { town, way };
                let laid = match self.ways.get(&at) {
                    Some(changed) => *changed,
                    None => self.bridged(own.get(usize::from(way)).copied()),
                };
                Some((way, laid?))
            })
            .collect()
    }

    /// The open ground `settlement` lays now, its ways as they are laid.
    pub fn grounds<'a>(&self, settlement: &'a SettlementRow) -> std::borrow::Cow<'a, [Ground]> {
        self.grounds_in(settlement, Town::Row(settlement.id))
    }

    /// [`Self::grounds`] for `row` laid out as `town`.
    pub fn grounds_in<'a>(
        &self,
        row: &'a SettlementRow,
        town: Town,
    ) -> std::borrow::Cow<'a, [Ground]> {
        if self.bridges.is_empty() {
            return crate::streets::grounds(row, town, &self.ways);
        }
        let mut laid = self.ways.clone();
        for (at, way) in crate::streets::row_ways(row).enumerate() {
            let at = WayRef {
                town,
                way: at as u16,
            };
            let now = self.bridged(Some(way));
            if !laid.contains_key(&at) && now != Some(way) {
                laid.insert(at, now);
            }
        }
        crate::streets::grounds(row, town, &laid)
    }

    /// The site `region`'s place grew to, if it has grown.
    pub fn grown(&self, region: IVec2) -> Option<crate::settle_gen::Site> {
        self.grown.get(&region).copied()
    }

    /// `region`'s place grown, or shrunk back, to `tier`, if that stands
    /// anywhere and it is not already: whether the estate changed. Back to
    /// the tier the world made it at, it is no longer grown.
    pub fn apply_growth(&mut self, region: IVec2, tier: crate::settle_gen::Tier) -> bool {
        if self.grown(region).is_some_and(|site| site.tier == tier) {
            return false;
        }
        if crate::generated::site_as_made(region).is_some_and(|site| site.tier == tier) {
            if self.grown.remove(&region).is_none() {
                return false;
            }
            self.epoch += 1;
            return true;
        }
        let Some(site) = crate::generated::grown_site(region, tier) else {
            return false;
        };
        self.grown.insert(region, site);
        self.epoch += 1;
        true
    }

    /// `swap` made: its way is laid as it says from now on, and nothing
    /// else is touched.
    pub fn apply_way(&mut self, swap: WaySwap) {
        match swap.is_rows() {
            true => self.ways.remove(&swap.way),
            false => self.ways.insert(swap.way, swap.to),
        };
        self.epoch += 1;
    }

    /// Every way changed from the rows, as the swaps that make it, in an
    /// order of their own.
    pub fn way_swaps(&self) -> Vec<WaySwap> {
        let mut swaps: Vec<WaySwap> = self
            .ways
            .iter()
            .map(|(way, to)| WaySwap { way: *way, to: *to })
            .collect();
        swaps.sort_by_key(|swap| format!("{swap:?}"));
        swaps
    }

    /// Why `swap` cannot be made, if it cannot: see [`crate::streets::check`].
    pub fn check_way(&self, swap: WaySwap) -> Result<(), WayRefused> {
        crate::streets::check(self, swap)
    }

    /// The tiles `way` lays now, as a south-west tile and the one past its
    /// north-east, a tile wider for a bridge's rails and a bank's foot.
    pub fn way_reach(&self, way: WayRef) -> Vec<(IVec2, IVec2)> {
        self.way(way)
            .map(|way| {
                let (low, high) = way.bounds();
                (low - IVec2::ONE, high + IVec2::ONE)
            })
            .into_iter()
            .collect()
    }

    /// What the bridge at `at` is built as now, if anything: its change,
    /// else the net's.
    pub fn bridge(&self, at: BridgeAt) -> Option<Span> {
        match self.bridges.get(&at) {
            Some(changed) => *changed,
            None => crate::bridge::seeded(at),
        }
    }

    /// Whether the bridge at `at` is changed from the net's.
    pub fn bridge_changed(&self, at: BridgeAt) -> bool {
        self.bridges.contains_key(&at)
    }

    /// `swap` made: its bridge is built as it says from now on, and nothing
    /// else is touched.
    pub fn apply_bridge(&mut self, swap: BridgeSwap) {
        self.apply_bridge_as(swap, swap.is_rows());
    }

    /// [`Self::apply_bridge`], told whether `swap` is the net's: asking
    /// routes the net, which reads the estate, so it is asked before the
    /// process's estate is held.
    fn apply_bridge_as(&mut self, swap: BridgeSwap, is_rows: bool) {
        match is_rows {
            true => self.bridges.remove(&swap.at),
            false => self.bridges.insert(swap.at, swap.to),
        };
        self.epoch += 1;
    }

    /// Every bridge changed from the net, as the swaps that make it, in an
    /// order of their own.
    pub fn bridge_swaps(&self) -> Vec<BridgeSwap> {
        let mut swaps: Vec<BridgeSwap> = self
            .bridges
            .iter()
            .map(|(at, to)| BridgeSwap { at: *at, to: *to })
            .collect();
        swaps.sort_by_key(|swap| (swap.at.0.y, swap.at.0.x));
        swaps
    }

    /// Why `swap` cannot be made with `bodies` standing where they are, if
    /// it cannot: see [`crate::bridge::check`].
    pub fn check_bridge(&self, swap: BridgeSwap, bodies: &[Vec2]) -> Result<(), BridgeRefused> {
        crate::bridge::check(self, swap, bodies)
    }

    /// The tiles the bridge at `at` covers now, as a south-west tile and the
    /// one past its north-east, a tile wider for its rails.
    pub fn bridge_reach(&self, at: BridgeAt) -> Vec<(IVec2, IVec2)> {
        self.bridge(at)
            .map(|span| (span.low - IVec2::ONE, span.high() + IVec2::ONE))
            .into_iter()
            .collect()
    }

    /// Each changed lot of `town`, in lot order.
    pub fn changed_in(&self, town: Town) -> Vec<(u16, Option<Stand>)> {
        let mut changed: Vec<(u16, Option<Stand>)> = self
            .lots
            .iter()
            .filter(|(lot, _)| lot.town == town)
            .map(|(lot, stand)| (lot.lot, *stand))
            .collect();
        changed.sort_by_key(|(lot, _)| *lot);
        changed
    }

    /// `swap` made: its lot or its town is as it says from now on, and
    /// nothing else is touched.
    pub fn apply(&mut self, swap: Swap) {
        match swap {
            Swap::Lot { lot, to } if to == seeded(lot) => {
                self.lots.remove(&lot);
            }
            Swap::Lot { lot, to } => {
                self.lots.insert(lot, to);
            }
            Swap::Town { town, style } if style == Style::ROW => {
                self.towns.remove(&town);
            }
            Swap::Town { town, style } => {
                self.towns.insert(town, style);
            }
        }
        self.epoch += 1;
        self.standing = raise(&self.lots, &self.towns).into();
    }

    /// Every change of the rows, as the swaps that make it from them, in an
    /// order of their own.
    pub fn swaps(&self) -> Vec<Swap> {
        let mut swaps: Vec<Swap> = self
            .lots
            .iter()
            .map(|(lot, to)| Swap::Lot { lot: *lot, to: *to })
            .chain(self.towns.iter().map(|(town, style)| Swap::Town {
                town: *town,
                style: *style,
            }))
            .collect();
        swaps.sort_by_key(|swap| format!("{swap:?}"));
        swaps
    }

    /// Why `swap` cannot be made with `bodies` standing where they are, in
    /// world units, if it cannot: the rules every baked row was held to,
    /// put to the lot as it would stand.
    pub fn check(&self, swap: Swap, bodies: &[Vec2]) -> Result<(), Refused> {
        let town = swap.town();
        let Town::Row(id) = town else {
            return Err(Refused::NoTown(town));
        };
        let settlement = crate::settlement::settlements()
            .iter()
            .find(|settlement| settlement.id == id)
            .ok_or(Refused::NoTown(town))?;
        let mut after = self.clone();
        after.apply(swap);
        let style = after.style(town);
        let lot = match swap {
            Swap::Town { .. } => None,
            Swap::Lot { lot, .. } => Some(lot),
        };
        if let Some(lot) = lot {
            let past = usize::from(lot.lot) >= settlement.lots.len();
            let added = past && self.lots.get(&lot).is_some_and(Option::is_some);
            if usize::from(lot.lot) >= settlement.lots.len() + usize::from(MOST_ADDED)
                || (past && after.stand(lot).is_none() && !added)
            {
                return Err(Refused::NoLot(lot));
            }
        }
        let lots = (0..settlement.lots.len() as u16 + MOST_ADDED).map(|lot| LotRef { town, lot });
        for lot in lots.clone() {
            let Some(stand) = after.stand(lot) else {
                continue;
            };
            let row =
                crate::settlement::find(stand.building).ok_or(Refused::NoRow(stand.building))?;
            plan_of(row, stand.facing, stand.style.over(style)).map_err(Refused::Unsupported)?;
        }
        if let Some(lot) = lot
            && let Some(stand) = after.stand(lot)
            && self.stand(lot) != Some(stand)
        {
            let row =
                crate::settlement::find(stand.building).ok_or(Refused::NoRow(stand.building))?;
            let size = turned(row.size, stand.facing);
            if !crate::settle_gen::stands_clear(stand.corner, size) {
                return Err(Refused::Ground(stand.corner));
            }
        }
        if let Some(site) = crate::settlement::layout(id) {
            let mut site = site.clone();
            let origin = settlement.origin;
            site.lots = lots
                .filter_map(|lot| {
                    let stand = after.stand(lot)?;
                    let row = crate::settlement::find(stand.building)?;
                    let seed = settlement.lots.get(usize::from(lot.lot));
                    Some(SettlementLot {
                        id: lot_id(&settlement.lots, lot.lot)?,
                        building_ref: row.slug.clone(),
                        x: stand.corner.x - origin.x,
                        y: stand.corner.y - origin.y,
                        facing: layout_side(stand.facing) as i32,
                        terrace: seed.and_then(|seed| seed.terrace.clone()),
                        for_sale: seed.and_then(|seed| seed.for_sale.then_some(true)),
                    })
                })
                .collect();
            kbve_registry::site::check_site(&site, |slug| {
                crate::settlement::buildings()
                    .iter()
                    .find(|row| row.slug == slug)
                    .map(|row| &row.layout)
            })
            .map_err(Refused::Site)?;
        }
        if let Some(lot) = lot {
            let rooms: Vec<(Vec2, Vec2)> = [self.stand(lot), after.stand(lot)]
                .into_iter()
                .flatten()
                .filter_map(|stand| {
                    let row = crate::settlement::find(stand.building)?;
                    let tile = TILE_SIZE as f32;
                    let low = (stand.corner - IVec2::ONE).as_vec2() * tile;
                    let high = (stand.corner + turned(row.size, stand.facing) + IVec2::ONE)
                        .as_vec2()
                        * tile;
                    Some((low, high))
                })
                .collect();
            let caught = bodies.iter().find(|at| {
                rooms
                    .iter()
                    .any(|(low, high)| at.cmpge(*low).all() && at.cmplt(*high).all())
            });
            if let (Some(at), true) = (caught, self.stand(lot) != after.stand(lot)) {
                return Err(Refused::Occupied(*at));
            }
        }
        Ok(())
    }

    /// What `swap`'s key is now, as the swap that would make it so: equal to
    /// `swap` where it is already made.
    pub fn stand_of(&self, swap: Swap) -> Swap {
        match swap.key() {
            SwapKey::Lot(lot) => Swap::Lot {
                lot,
                to: self.stand(lot),
            },
            SwapKey::Town(town) => Swap::Town {
                town,
                style: self.style(town),
            },
        }
    }

    /// The tiles what `swap` changes stands on now, each a south-west tile
    /// and the one past its north-east: its lot's building, or every
    /// building of its town.
    pub fn reach(&self, swap: Swap) -> Vec<(IVec2, IVec2)> {
        let span = |stand: Stand| {
            let row = crate::settlement::find(stand.building)?;
            Some((stand.corner, stand.corner + turned(row.size, stand.facing)))
        };
        match swap {
            Swap::Lot { lot, .. } => self.stand(lot).and_then(span).into_iter().collect(),
            Swap::Town { town, .. } => self
                .standing()
                .iter()
                .filter(|house| house.at.town == town)
                .map(|house| (house.lot.corner, house.lot.corner + house.plan.size()))
                .collect(),
        }
    }

    /// The tiles each change covers, before it and after, as a south-west
    /// tile and the one past its north-east: what an index of the rows'
    /// surveys again.
    pub fn touched(&self) -> Vec<(IVec2, IVec2)> {
        let span = |stand: Stand| {
            let row = crate::settlement::find(stand.building)?;
            Some((stand.corner, stand.corner + turned(row.size, stand.facing)))
        };
        let mut lots: Vec<LotRef> = self.lots.keys().copied().collect();
        for town in self.towns.keys() {
            if let Town::Row(id) = town
                && let Some(settlement) = crate::settlement::settlements()
                    .iter()
                    .find(|settlement| settlement.id == *id)
            {
                lots.extend(
                    (0..settlement.lots.len() as u16).map(|lot| LotRef { town: *town, lot }),
                );
            }
        }
        let mut touched: Vec<(IVec2, IVec2)> = lots
            .into_iter()
            .flat_map(|lot| [seeded(lot), self.stand(lot)])
            .flatten()
            .filter_map(span)
            .collect();
        for at in self.bridges.keys() {
            let laid = [crate::bridge::seeded(*at), self.bridge(*at)];
            touched.extend(
                laid.into_iter()
                    .flatten()
                    .map(|span| (span.low - IVec2::ONE, span.high() + IVec2::ONE)),
            );
        }
        for way in self.ways.keys() {
            let laid = [crate::streets::seeded(*way), self.way(*way)];
            touched.extend(laid.into_iter().flatten().map(|way| {
                let (low, high) = way.bounds();
                (low - IVec2::ONE, high + IVec2::ONE)
            }));
        }
        touched
    }

    /// The footprint of each building `settlement` stands on its lots, as
    /// their corner and turned size: what no open ground is laid under.
    pub fn footprints(&self, settlement: &SettlementRow) -> Vec<(IVec2, IVec2)> {
        self.stood(settlement)
            .into_iter()
            .map(|(corner, size, _)| (corner, size))
            .collect()
    }

    /// [`Self::footprints`], each with the row it is built as.
    pub fn stood(&self, settlement: &SettlementRow) -> Vec<(IVec2, IVec2, RowId)> {
        let town = Town::Row(settlement.id);
        let lots = settlement.lots.len() as u16;
        let last = self
            .lots
            .keys()
            .filter(|lot| lot.town == town)
            .map(|lot| lot.lot + 1)
            .max()
            .unwrap_or(0)
            .max(lots);
        match self.changes(town) {
            false => settlement
                .lots
                .iter()
                .filter_map(|lot| {
                    let row = crate::settlement::find(lot.building)?;
                    Some((lot.corner, turned(row.size, lot.facing), row.id))
                })
                .collect(),
            true => (0..last)
                .filter_map(|lot| self.stand(LotRef { town, lot }))
                .filter_map(|stand| {
                    let row = crate::settlement::find(stand.building)?;
                    Some((stand.corner, turned(row.size, stand.facing), row.id))
                })
                .collect(),
        }
    }
}

/// `side` as `layout.proto` writes it.
fn layout_side(side: Side) -> LayoutSide {
    match side {
        Side::North => LayoutSide::North,
        Side::East => LayoutSide::East,
        Side::South => LayoutSide::South,
        Side::West => LayoutSide::West,
    }
}

/// A footprint of `size` turned to `facing`.
fn turned(size: IVec2, facing: Side) -> IVec2 {
    match facing {
        Side::East | Side::West => IVec2::new(size.y, size.x),
        _ => size,
    }
}

/// What a baked lot stands as in its row, if it is one.
fn seeded(lot: LotRef) -> Option<Stand> {
    let Town::Row(id) = lot.town else {
        return None;
    };
    let settlement = crate::settlement::settlements()
        .iter()
        .find(|settlement| settlement.id == id)?;
    let row = settlement.lots.get(usize::from(lot.lot))?;
    Some(Stand {
        building: row.building,
        corner: row.corner,
        facing: row.facing,
        style: Style::ROW,
    })
}

/// `row`'s plan in `style`, turned to `facing`, or what of the row no plan can
/// hold: made once for each, and kept for the life of the process, as a
/// row's plan is.
pub fn plan_of(
    row: &'static BuildingRow,
    facing: Side,
    style: Style,
) -> Result<&'static Plan, Unsupported> {
    if style == Style::ROW {
        return row.facing(facing).map_err(Clone::clone);
    }
    let written = row.plan().map_err(Clone::clone)?;
    type Styled = HashMap<(RowId, u8, Style), &'static Plan>;
    static STYLED: Mutex<Option<Styled>> = Mutex::new(None);
    let key = (row.id, facing as u8, style);
    if let Some(plan) = hold(&STYLED).as_ref().and_then(|kept| kept.get(&key)) {
        return Ok(plan);
    }
    let made: &'static Plan = Box::leak(Box::new(style.on(written).turned(facing)));
    Ok(*hold(&STYLED)
        .get_or_insert_with(HashMap::new)
        .entry(key)
        .or_insert(made))
}

/// The lot a house stands on, as the rows say it unless it was changed:
/// made once for each lot and stand, and kept, so what a house names keeps
/// for as long as it is asked about.
fn lot_of(seed: Option<&'static Lot>, lot: u16, stand: Stand) -> &'static Lot {
    if let Some(seed) = seed
        && (seed.building, seed.corner, seed.facing) == (stand.building, stand.corner, stand.facing)
    {
        return seed;
    }
    type Made = HashMap<(String, Stand), &'static Lot>;
    static MADE: Mutex<Option<Made>> = Mutex::new(None);
    let id = seed.map_or_else(|| format!("added-{lot}"), |seed| seed.id.clone());
    let key = (
        id.clone(),
        Stand {
            style: Style::ROW,
            ..stand
        },
    );
    if let Some(made) = hold(&MADE).as_ref().and_then(|kept| kept.get(&key)) {
        return made;
    }
    let made: &'static Lot = Box::leak(Box::new(Lot {
        id,
        building: stand.building,
        corner: stand.corner,
        facing: stand.facing,
        terrace: seed.and_then(|seed| seed.terrace.clone()),
        for_sale: seed.is_some_and(|seed| seed.for_sale),
    }));
    hold(&MADE)
        .get_or_insert_with(HashMap::new)
        .entry(key)
        .or_insert(made)
}

/// Every baked lot a house stands on, under `lots` and `towns` changed. A
/// house a row raised keeps the number the rows give it; one they did not
/// takes [`FIRST_ADDED`] and up by where it is.
fn raise(lots: &HashMap<LotRef, Option<Stand>>, towns: &HashMap<Town, Style>) -> Vec<Standing> {
    let mut standing = Vec::new();
    let mut seed_house = 0u16;
    for (at, settlement) in crate::settlement::settlements().iter().enumerate() {
        let town = Town::Row(settlement.id);
        let style = towns.get(&town).copied().unwrap_or_default();
        let added = lots
            .keys()
            .filter(|lot| lot.town == town)
            .map(|lot| usize::from(lot.lot) + 1)
            .max()
            .unwrap_or(0);
        for index in 0..settlement.lots.len().max(added) {
            let lot = LotRef {
                town,
                lot: index as u16,
            };
            let seed = settlement.lots.get(index);
            let seed_stood = seed.is_some_and(|seed| settlement.refused(seed).is_none());
            let house = match seed_stood {
                true => {
                    seed_house += 1;
                    seed_house - 1
                }
                false => FIRST_ADDED + ((at as u16) << 8) + index as u16,
            };
            let stand = match lots.get(&lot) {
                Some(changed) => *changed,
                None => seed.map(|seed| Stand {
                    building: seed.building,
                    corner: seed.corner,
                    facing: seed.facing,
                    style: Style::ROW,
                }),
            };
            let Some(stand) = stand else { continue };
            let Some(building) = crate::settlement::find(stand.building) else {
                continue;
            };
            let Ok(plan) = plan_of(building, stand.facing, stand.style.over(style)) else {
                continue;
            };
            standing.push(Standing {
                house,
                settlement,
                lot: lot_of(seed, index as u16, stand),
                at: lot,
                building,
                plan,
            });
        }
    }
    standing
}

/// `lock` held: tried until it is free rather than waited on, as a browser's
/// frame cannot wait, and held only while an `Arc` is cloned or swapped.
fn hold<T>(lock: &'static Mutex<T>) -> MutexGuard<'static, T> {
    loop {
        match lock.try_lock() {
            Ok(held) => return held,
            Err(TryLockError::Poisoned(poisoned)) => return poisoned.into_inner(),
            Err(TryLockError::WouldBlock) => std::hint::spin_loop(),
        }
    }
}

/// The process's estate, and its epoch, read without the lock while it has
/// not moved.
static GLOBAL: Mutex<Option<Arc<Estate>>> = Mutex::new(None);
static EPOCH: AtomicU64 = AtomicU64::new(0);

struct Local {
    scoped: Vec<Arc<Estate>>,
    seen: Option<Arc<Estate>>,
}

thread_local! {
    static LOCAL: RefCell<Local> = const {
        RefCell::new(Local {
            scoped: Vec::new(),
            seen: None,
        })
    };
}

/// Every baked house's lot, by its number: what keeps a house past the process,
/// the number being a count over every row before it.
pub fn house_keys() -> std::collections::HashMap<u16, LotKey> {
    current()
        .standing()
        .iter()
        .filter_map(|house| Some((house.house, house.at.key()?)))
        .collect()
}

/// The number the house on `lot` has in this run's rows.
pub fn house_on(lot: LotKey) -> Option<u16> {
    let lot = lot.lot()?;
    current()
        .standing()
        .iter()
        .find(|house| house.at == lot)
        .map(|house| house.house)
}

/// The estate [`current`] would give, if it is to hand without laying the
/// rows out or waiting on whichever thread is: what a frame asks, so it
/// waits a frame rather than stopping the game while the first is laid out.
pub fn ready() -> Option<Arc<Estate>> {
    let epoch = EPOCH.load(Ordering::Acquire);
    let known = LOCAL.with_borrow(|local| {
        local
            .scoped
            .last()
            .cloned()
            .or_else(|| local.seen.clone().filter(|seen| seen.epoch == epoch))
    });
    if known.is_some() {
        return known;
    }
    let estate = GLOBAL.try_lock().ok()?.clone()?;
    LOCAL.with_borrow_mut(|local| local.seen = Some(estate.clone()));
    Some(estate)
}

/// The estate this thread reads: its own, inside [`scoped`], and the
/// process's otherwise.
pub fn current() -> Arc<Estate> {
    let epoch = EPOCH.load(Ordering::Acquire);
    let known = LOCAL.with_borrow(|local| {
        local
            .scoped
            .last()
            .cloned()
            .or_else(|| local.seen.clone().filter(|seen| seen.epoch == epoch))
    });
    if let Some(estate) = known {
        return estate;
    }
    let estate = hold(&GLOBAL)
        .get_or_insert_with(|| Arc::new(Estate::rows()))
        .clone();
    LOCAL.with_borrow_mut(|local| local.seen = Some(estate.clone()));
    estate
}

/// `swap` made to the estate this thread reads, as [`change`] makes a lot's.
pub fn change_way(swap: WaySwap) -> Stamp {
    let scoped = LOCAL.with_borrow_mut(|local| {
        let top = local.scoped.last_mut()?;
        let mut next = (**top).clone();
        next.apply_way(swap);
        let stamp = next.stamp();
        *top = Arc::new(next);
        Some(stamp)
    });
    if let Some(stamp) = scoped {
        return stamp;
    }
    let mut held = hold(&GLOBAL);
    let mut next = held
        .get_or_insert_with(|| Arc::new(Estate::rows()))
        .as_ref()
        .clone();
    next.apply_way(swap);
    let stamp = next.stamp();
    let epoch = next.epoch;
    *held = Some(Arc::new(next));
    EPOCH.store(epoch, Ordering::Release);
    stamp
}

/// `swap` made to the estate this thread reads, as [`change`] makes a lot's.
pub fn change_bridge(swap: BridgeSwap) -> Stamp {
    let is_rows = swap.is_rows();
    bridges_changed(|estate| estate.apply_bridge_as(swap, is_rows))
}

/// The bridge at `at` put back as the net has it in the estate this thread
/// reads, whether or not what the net has there is known yet.
pub fn undo_bridge(at: BridgeAt) -> Stamp {
    bridges_changed(|estate| estate.apply_bridge_as(BridgeSwap { at, to: None }, true))
}

fn bridges_changed(change: impl Fn(&mut Estate)) -> Stamp {
    let scoped = LOCAL.with_borrow_mut(|local| {
        let top = local.scoped.last_mut()?;
        let mut next = (**top).clone();
        change(&mut next);
        let stamp = next.stamp();
        *top = Arc::new(next);
        Some(stamp)
    });
    if let Some(stamp) = scoped {
        return stamp;
    }
    let mut held = hold(&GLOBAL);
    let mut next = held
        .get_or_insert_with(|| Arc::new(Estate::rows()))
        .as_ref()
        .clone();
    change(&mut next);
    let stamp = next.stamp();
    let epoch = next.epoch;
    *held = Some(Arc::new(next));
    EPOCH.store(epoch, Ordering::Release);
    stamp
}

/// `region`'s place grown to `tier` in the estate this thread reads, as
/// [`change_way`] makes a way's.
pub fn change_growth(region: IVec2, tier: crate::settle_gen::Tier) -> Stamp {
    let scoped = LOCAL.with_borrow_mut(|local| {
        let top = local.scoped.last_mut()?;
        let mut next = (**top).clone();
        next.apply_growth(region, tier);
        let stamp = next.stamp();
        *top = Arc::new(next);
        Some(stamp)
    });
    if let Some(stamp) = scoped {
        return stamp;
    }
    let mut held = hold(&GLOBAL);
    let mut next = held
        .get_or_insert_with(|| Arc::new(Estate::rows()))
        .as_ref()
        .clone();
    if !next.apply_growth(region, tier) {
        return next.stamp();
    }
    let stamp = next.stamp();
    let epoch = next.epoch;
    *held = Some(Arc::new(next));
    EPOCH.store(epoch, Ordering::Release);
    stamp
}

/// The site `region`'s place grew to in the estate this thread reads, if it
/// has grown: nothing asked of the estate while nothing has changed.
pub fn grown(region: IVec2) -> Option<crate::settle_gen::Site> {
    if stamp().is_rows() {
        return None;
    }
    current().grown(region)
}

/// [`current`]'s stamp, without taking a share of it while it is known.
pub fn stamp() -> Stamp {
    let epoch = EPOCH.load(Ordering::Acquire);
    let known = LOCAL.with_borrow(|local| match local.scoped.last() {
        Some(scoped) => Some(scoped.stamp()),
        None => local
            .seen
            .as_ref()
            .filter(|seen| seen.epoch == epoch)
            .map(|seen| seen.stamp()),
    });
    known.unwrap_or_else(|| current().stamp())
}

/// `swap` made to the estate this thread reads: a test's own inside
/// [`scoped`], and otherwise the process's, which every thread then reads.
/// Unchecked: the authority checks a swap before it is made, and every
/// other end makes what the authority made.
pub fn change(swap: Swap) -> Stamp {
    let scoped = LOCAL.with_borrow_mut(|local| {
        let top = local.scoped.last_mut()?;
        let mut next = (**top).clone();
        next.apply(swap);
        let stamp = next.stamp();
        *top = Arc::new(next);
        Some(stamp)
    });
    if let Some(stamp) = scoped {
        return stamp;
    }
    let mut held = hold(&GLOBAL);
    let mut next = held
        .get_or_insert_with(|| Arc::new(Estate::rows()))
        .as_ref()
        .clone();
    next.apply(swap);
    let stamp = next.stamp();
    let epoch = next.epoch;
    *held = Some(Arc::new(next));
    EPOCH.store(epoch, Ordering::Release);
    stamp
}

/// `estate` read on this thread, rather than the process's, while `run`
/// runs: a test's own, which no other thread sees.
pub fn scoped<T>(estate: Estate, run: impl FnOnce() -> T) -> T {
    struct Leave;
    impl Drop for Leave {
        fn drop(&mut self) {
            LOCAL.with_borrow_mut(|local| local.scoped.pop());
        }
    }
    LOCAL.with_borrow_mut(|local| local.scoped.push(Arc::new(estate)));
    let _leave = Leave;
    run()
}

#[cfg(feature = "bevy")]
pub use ecs::*;

#[cfg(feature = "bevy")]
mod ecs {
    use std::collections::HashMap;

    use bevy_app::{App, Plugin, Update};
    use bevy_ecs::prelude::*;
    use bevy_math::{IVec2, Vec2};

    use super::{Refused, Swap, SwapKey, Town, change, change_way, current};
    use crate::settlement::{Building, InSettlement, Services, Settlement};
    use crate::streets::{Street, WayRef, WayRefused, WaySwap};

    /// A swap the authority made, on an entity of its own: what a server
    /// replicates, and every end follows. Its entity gone, the swap is
    /// undone.
    #[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
    #[derive(Component, Clone, Copy, Debug, PartialEq)]
    pub struct Swapped(pub Swap);

    /// A swap asked of the end that holds authority: the server, or a game
    /// alone.
    #[derive(Message, Clone, Copy, Debug)]
    pub struct Rebuild(pub Swap);

    /// A swap the authority would not make, and why.
    #[derive(Message, Clone, Debug)]
    pub struct Refusal {
        /// What was asked.
        pub swap: Swap,
        /// Why not.
        pub why: Refused,
    }

    /// A swap this end's estate took, and the tiles it touched, before and
    /// after, each a south-west tile and the one past its north-east: what
    /// draws them is drawn again there.
    #[derive(Message, Clone, Debug)]
    pub struct Rebuilt {
        /// The swap.
        pub swap: Swap,
        /// The tiles.
        pub touched: Vec<(IVec2, IVec2)>,
    }

    /// Where every body a swap must not wall in or out stands, in world
    /// units: filled by the end that holds authority before it rebuilds.
    #[derive(Resource, Default, Debug)]
    pub struct Bodies(pub Vec<Vec2>);

    /// Each `Swapped` entity and the swap this end made of it.
    #[derive(Resource, Default)]
    struct Followed(HashMap<Entity, Swap>);

    /// A way laid again by the authority, on an entity of its own, as a
    /// [`Swapped`] is a lot's: replicated, and every end follows it.
    #[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
    #[derive(Component, Clone, Copy, Debug, PartialEq)]
    pub struct WaySwapped(pub WaySwap);

    /// A way swap asked of the end that holds authority.
    #[derive(Message, Clone, Copy, Debug)]
    pub struct RebuildWay(pub WaySwap);

    /// A way swap the authority would not make, and why.
    #[derive(Message, Clone, Debug)]
    pub struct WayRefusal {
        /// What was asked.
        pub swap: WaySwap,
        /// Why not.
        pub why: WayRefused,
    }

    /// A way swap this end's estate took, and the tiles it touched, before
    /// and after, as [`Rebuilt`] says a lot's.
    #[derive(Message, Clone, Debug)]
    pub struct WayRebuilt {
        /// The swap.
        pub swap: WaySwap,
        /// The tiles.
        pub touched: Vec<(IVec2, IVec2)>,
    }

    /// Each `WaySwapped` entity and the swap this end made of it.
    #[derive(Resource, Default)]
    struct FollowedWays(HashMap<Entity, WaySwap>);

    /// Every end's half: the messages, and following each `Swapped` into
    /// this end's estate and its entities. A client hosting its own world has
    /// both ends in one `App`, and adds it once.
    pub struct EstatePlugin;

    impl Plugin for EstatePlugin {
        fn build(&self, app: &mut App) {
            if !app.is_plugin_added::<crate::bridge::BridgePlugin>() {
                app.add_plugins(crate::bridge::BridgePlugin);
            }
            if !app.is_plugin_added::<crate::generated::GrowthPlugin>() {
                app.add_plugins(crate::generated::GrowthPlugin);
            }
            app.add_message::<Rebuild>()
                .add_message::<Refusal>()
                .add_message::<Rebuilt>()
                .add_message::<RebuildWay>()
                .add_message::<WayRefusal>()
                .add_message::<WayRebuilt>()
                .init_resource::<Bodies>()
                .init_resource::<Followed>()
                .init_resource::<FollowedWays>()
                .add_systems(Update, (follow, follow_ways).chain().in_set(Following));
        }
    }

    /// Where `Swapped` is followed: what reads the estate as changed goes
    /// after it.
    #[derive(SystemSet, Clone, Copy, Debug, PartialEq, Eq, Hash)]
    pub struct Following;

    /// The authority's half: each swap asked, checked against the estate as
    /// it will be once those before it this frame are made and against
    /// [`Bodies`], and made a `Swapped` -- or that one undone, where the
    /// swap is back to the rows -- or refused. Runs before [`Following`].
    pub fn rebuild(
        mut commands: Commands,
        mut asked: MessageReader<Rebuild>,
        bodies: Res<Bodies>,
        made: Query<(Entity, &Swapped)>,
        mut refused: MessageWriter<Refusal>,
    ) {
        let mut working: Option<super::Estate> = None;
        let mut spawned: HashMap<SwapKey, Entity> = HashMap::new();
        for Rebuild(swap) in asked.read() {
            let estate = working.get_or_insert_with(|| current().as_ref().clone());
            if let Err(why) = estate.check(*swap, &bodies.0) {
                refused.write(Refusal { swap: *swap, why });
                continue;
            }
            estate.apply(*swap);
            let key = swap.key();
            let had = spawned.get(&key).copied().or_else(|| {
                made.iter()
                    .find(|(_, made)| made.0.key() == key)
                    .map(|(entity, _)| entity)
            });
            match (had, swap.is_rows()) {
                (Some(entity), true) => {
                    commands.entity(entity).despawn();
                    spawned.remove(&key);
                }
                (Some(entity), false) => {
                    commands.entity(entity).insert(Swapped(*swap));
                }
                (None, true) => {}
                (None, false) => {
                    spawned.insert(key, commands.spawn(Swapped(*swap)).id());
                }
            }
        }
    }

    /// The authority's half for ways, as [`rebuild`] is for lots: each asked
    /// checked against the estate as those before it this frame leave it,
    /// and made a `WaySwapped`, or that one undone, or refused. Runs before
    /// [`Following`].
    pub fn rebuild_ways(
        mut commands: Commands,
        mut asked: MessageReader<RebuildWay>,
        made: Query<(Entity, &WaySwapped)>,
        mut refused: MessageWriter<WayRefusal>,
    ) {
        let mut working: Option<super::Estate> = None;
        let mut spawned: HashMap<WayRef, Entity> = HashMap::new();
        for RebuildWay(swap) in asked.read() {
            let estate = working.get_or_insert_with(|| current().as_ref().clone());
            if let Err(why) = estate.check_way(*swap) {
                refused.write(WayRefusal { swap: *swap, why });
                continue;
            }
            estate.apply_way(*swap);
            let had = spawned.get(&swap.way).copied().or_else(|| {
                made.iter()
                    .find(|(_, made)| made.0.way == swap.way)
                    .map(|(entity, _)| entity)
            });
            match (had, swap.is_rows()) {
                (Some(entity), true) => {
                    commands.entity(entity).despawn();
                    spawned.remove(&swap.way);
                }
                (Some(entity), false) => {
                    commands.entity(entity).insert(WaySwapped(*swap));
                }
                (None, true) => {}
                (None, false) => {
                    spawned.insert(swap.way, commands.spawn(WaySwapped(*swap)).id());
                }
            }
        }
    }

    /// Every `WaySwapped` made, changed or gone, made of this end's estate;
    /// the `Street` entities of the towns it touched stood again as their
    /// ways are now laid; and what it touched said.
    fn follow_ways(
        mut commands: Commands,
        mut followed: ResMut<FollowedWays>,
        swapped: Query<(Entity, &WaySwapped), Changed<WaySwapped>>,
        mut gone: RemovedComponents<WaySwapped>,
        settlements: Query<(Entity, &Settlement)>,
        streets: Query<(Entity, &Street)>,
        mut rebuilt: MessageWriter<WayRebuilt>,
    ) {
        let mut made: Vec<WaySwap> = gone
            .read()
            .filter_map(|entity| followed.0.remove(&entity))
            .map(|swap| WaySwap::undoing(swap.way))
            .collect();
        for (entity, WaySwapped(swap)) in &swapped {
            if followed.0.insert(entity, *swap) != Some(*swap) {
                made.push(*swap);
            }
        }
        let mut towns: Vec<Town> = Vec::new();
        for swap in made {
            let before = current();
            if before.way(swap.way) == swap.to {
                continue;
            }
            change_way(swap);
            let mut touched = before.way_reach(swap.way);
            touched.extend(current().way_reach(swap.way));
            rebuilt.write(WayRebuilt { swap, touched });
            if !towns.contains(&swap.way.town) {
                towns.push(swap.way.town);
            }
        }
        if towns.is_empty() {
            return;
        }
        let estate = current();
        let stood: Vec<(Entity, Street)> = streets
            .iter()
            .map(|(entity, street)| (entity, *street))
            .collect();
        for town in towns {
            if let Some((settlement, _)) = settlements
                .iter()
                .find(|(_, settlement)| settlement.town == town)
            {
                crate::streets::restreet(&mut commands, &estate, town, settlement, &stood);
            }
        }
    }

    /// Every `Swapped` made, changed or gone, made of this end's estate; the
    /// settlement and building entities of the towns it touched stood again
    /// as the estate now stands them; and what it touched said.
    fn follow(
        mut commands: Commands,
        mut followed: ResMut<Followed>,
        swapped: Query<(Entity, &Swapped), Changed<Swapped>>,
        mut gone: RemovedComponents<Swapped>,
        settlements: Query<(Entity, &Settlement)>,
        buildings: Query<(Entity, &Building)>,
        mut rebuilt: MessageWriter<Rebuilt>,
    ) {
        let mut made: Vec<Swap> = gone
            .read()
            .filter_map(|entity| followed.0.remove(&entity))
            .map(|swap| Swap::undoing(swap.key()))
            .collect();
        for (entity, Swapped(swap)) in &swapped {
            if followed.0.insert(entity, *swap) != Some(*swap) {
                made.push(*swap);
            }
        }
        let mut towns: Vec<Town> = Vec::new();
        for swap in made {
            let before = current();
            if before.stand_of(swap) == swap {
                continue;
            }
            change(swap);
            let after = current();
            let mut touched = before.reach(swap);
            touched.extend(after.reach(swap));
            rebuilt.write(Rebuilt { swap, touched });
            if !towns.contains(&swap.town()) {
                towns.push(swap.town());
            }
        }
        let estate = current();
        for town in towns {
            let Some((settlement, row)) = settlements
                .iter()
                .find(|(_, settlement)| settlement.town == town)
            else {
                continue;
            };
            let Town::Row(_) = town else { continue };
            commands.entity(settlement).insert(Settlement {
                style: estate.style(town),
                ..*row
            });
            let mut stood: HashMap<super::LotRef, (Entity, Building)> = buildings
                .iter()
                .filter(|(_, building)| building.lot.town == town)
                .map(|(entity, building)| (building.lot, (entity, *building)))
                .collect();
            for house in estate
                .standing()
                .iter()
                .filter(|house| house.at.town == town)
            {
                let style = estate
                    .stand(house.at)
                    .map(|stand| stand.style)
                    .unwrap_or_default()
                    .over(estate.style(town));
                let now = Building::of(house, style);
                // An entity whose building is unchanged is kept, and with it
                // whatever else is on it.
                let services = Services(house.building.services.clone());
                match stood.remove(&house.at) {
                    Some((_, was)) if was == now => {}
                    Some((entity, _)) => {
                        commands.entity(entity).insert((now, services));
                    }
                    None => {
                        commands.spawn((now, services, InSettlement(settlement)));
                    }
                }
            }
            for (entity, _) in stood.into_values() {
                commands.entity(entity).despawn();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// With nothing changed, an estate is its rows: every lot that converts,
    /// numbered from nought with no gaps, standing as its row says.
    #[test]
    fn an_estate_with_nothing_changed_is_its_rows() {
        let estate = Estate::rows();
        assert!(estate.stamp().is_rows());
        let houses: Vec<u16> = estate.standing().iter().map(|house| house.house).collect();
        assert_eq!(houses, (0..houses.len() as u16).collect::<Vec<_>>());
        for house in estate.standing() {
            let stand = estate.stand(house.at).expect("a standing lot stands");
            assert_eq!(stand.building, house.building.id);
            assert_eq!(stand.corner, house.lot.corner);
            assert!(std::ptr::eq(
                house.plan,
                house.building.facing(stand.facing).unwrap()
            ));
            let row = &house.settlement.lots[usize::from(house.at.lot)];
            assert!(std::ptr::eq(house.lot, row), "{}", row.id);
        }
        assert!(estate.touched().is_empty());
    }

    fn town(slug: &str) -> Town {
        let row = crate::settlement::settlements()
            .iter()
            .find(|settlement| settlement.slug == slug)
            .expect("no such settlement");
        Town::Row(row.id)
    }

    fn field(lot: u16) -> LotRef {
        LotRef {
            town: town("long-field-village"),
            lot,
        }
    }

    #[test]
    fn every_lot_is_found_again_by_its_key() {
        for settlement in crate::settlement::settlements() {
            let town = Town::Row(settlement.id);
            for lot in 0..settlement.lots.len() as u16 + MOST_ADDED {
                let lot = LotRef { town, lot };
                assert_eq!(
                    lot.key().and_then(LotKey::lot),
                    Some(lot),
                    "{}",
                    settlement.slug
                );
            }
            let past = LotRef {
                town,
                lot: settlement.lots.len() as u16 + MOST_ADDED,
            };
            assert_eq!(past.key(), None);
        }
    }

    /// A row re-laid with its lots in another order names the same houses by
    /// their keys, though not by their places.
    #[test]
    fn a_key_outlives_its_row_reordered() {
        let settlement = crate::settlement::settlements()
            .iter()
            .find(|settlement| settlement.lots.len() > 2)
            .expect("a settlement of several lots");
        let mut relaid = settlement.lots.clone();
        relaid.reverse();
        for (at, lot) in settlement.lots.iter().enumerate() {
            let id = crate::sheet::NpcId::of(&lot.id).0;
            let moved = index_of(&relaid, id).expect("still there");
            assert_eq!(relaid[usize::from(moved)].id, lot.id);
            assert_eq!(index_of(&settlement.lots, id), Some(at as u16));
        }
    }

    #[test]
    fn a_lot_of_a_town_there_is_not_has_no_key() {
        let nowhere = LotRef {
            town: Town::Row(RowId::of("no-such-settlement")),
            lot: 0,
        };
        assert_eq!(nowhere.key(), None);
    }

    /// Long Field's inn, lot 2, built as a bakery where it stands.
    fn bakery_for_the_inn() -> Swap {
        let inn = Estate::rows().stand(field(2)).unwrap();
        Swap::Lot {
            lot: field(2),
            to: Some(Stand {
                building: RowId::of("bakery"),
                ..inn
            }),
        }
    }

    fn middle(tile: IVec2) -> Vec2 {
        (tile.as_vec2() + Vec2::splat(0.5)) * TILE_SIZE as f32
    }

    /// The inn becomes a bakery on its lot, keeping its house number, and the
    /// rules walk the bakery's walls and not the inn's; undone, the inn is
    /// back as it was.
    #[test]
    fn a_swap_stands_a_new_plan_on_its_lot_and_undoing_it_puts_the_old_one_back() {
        let rows: Vec<(u16, RowId, IVec2)> = Estate::rows()
            .standing()
            .iter()
            .map(|house| (house.house, house.building.id, house.lot.corner))
            .collect();
        let corner = IVec2::new(-30, 22);
        let past_the_bakery = middle(corner + IVec2::new(8, 2));
        let in_the_bakery = middle(corner + IVec2::new(2, 2));
        scoped(Estate::rows(), || {
            assert_eq!(crate::structures::inside(past_the_bakery), Some(2));
            let swap = bakery_for_the_inn();
            assert_eq!(current().check(swap, &[]), Ok(()));
            assert!(!change(swap).is_rows());
            let inn = crate::settlement::standing()
                .find(|house| house.at == field(2))
                .expect("the lot stands");
            assert_eq!((inn.house, inn.building.slug.as_str()), (2, "bakery"));
            assert_eq!(inn.lot.id, "inn");
            assert_eq!(crate::structures::inside(past_the_bakery), None);
            assert_eq!(crate::structures::inside(in_the_bakery), Some(2));
            assert!(!crate::structures::covers(world_tile(past_the_bakery)));
            assert_eq!(current().swaps(), vec![swap]);

            change(Swap::undoing(swap.key()));
            let after: Vec<(u16, RowId, IVec2)> = crate::settlement::standing()
                .map(|house| (house.house, house.building.id, house.lot.corner))
                .collect();
            assert_eq!(after, rows);
            assert!(current().swaps().is_empty());
            assert_eq!(crate::structures::inside(past_the_bakery), Some(2));
        });
    }

    fn world_tile(at: Vec2) -> IVec2 {
        crate::world_to_tile(at)
    }

    /// What breaks a rule a baked row is held to is refused, and nothing is
    /// changed by asking.
    #[test]
    fn a_swap_that_does_not_fit_is_refused() {
        let estate = Estate::rows();
        let cottage = estate.stand(field(0)).unwrap();
        let onto = |lot: u16, slug: &str| Swap::Lot {
            lot: field(lot),
            to: Some(Stand {
                building: RowId::of(slug),
                ..estate.stand(field(lot)).unwrap()
            }),
        };
        // Into the inn beside it.
        assert!(matches!(
            estate.check(onto(4, "inn"), &[]),
            Err(Refused::Site(fault)) if fault.why.contains("overlaps")
        ));
        // Down the bank the store stands at the top of.
        assert_eq!(
            estate.check(onto(3, "cottage"), &[]),
            Err(Refused::Ground(IVec2::new(-14, 5)))
        );
        assert_eq!(
            estate.check(onto(0, "no-such-row"), &[]),
            Err(Refused::NoRow(RowId::of("no-such-row")))
        );
        // With somebody inside, whose walls would move round them.
        let indoors = middle(IVec2::new(-30, 22) + IVec2::new(9, 4));
        assert_eq!(
            estate.check(bakery_for_the_inn(), &[indoors]),
            Err(Refused::Occupied(indoors))
        );
        assert_eq!(
            estate.check(bakery_for_the_inn(), &[middle(IVec2::ZERO)]),
            Ok(())
        );
        // A lot the row never had cannot be left bare, nor one far past it.
        let bare = |lot| Swap::Lot {
            lot: field(lot),
            to: None,
        };
        assert_eq!(estate.check(bare(13), &[]), Err(Refused::NoLot(field(13))));
        let far = Swap::Lot {
            lot: field(13 + MOST_ADDED),
            to: Some(cottage),
        };
        assert_eq!(
            estate.check(far, &[]),
            Err(Refused::NoLot(field(13 + MOST_ADDED)))
        );
        // A tower a curtain wall ends at holds it up.
        let tower = Swap::Lot {
            lot: LotRef {
                town: town("rareford"),
                lot: 0,
            },
            to: None,
        };
        assert!(matches!(
            estate.check(tower, &[]),
            Err(Refused::Site(fault)) if fault.why.contains("ends at")
        ));
        assert!(estate.stamp().is_rows());
    }

    /// Lots can be left bare and built on again, a building can be added on
    /// a lot of its own, and a town restyled, and the house numbers the rows
    /// gave stay where they were.
    #[test]
    fn a_building_is_added_and_one_removed_and_a_town_restyled() {
        scoped(Estate::rows(), || {
            let bothy = current().stand(field(5)).unwrap();
            let gone = Swap::Lot {
                lot: field(5),
                to: None,
            };
            assert_eq!(current().check(gone, &[]), Ok(()));
            change(gone);
            assert!(!crate::settlement::standing().any(|house| house.at == field(5)));
            let added = Swap::Lot {
                lot: field(13),
                to: Some(Stand {
                    facing: Side::South,
                    ..bothy
                }),
            };
            assert_eq!(current().check(added, &[]), Ok(()));
            change(added);
            let new = crate::settlement::standing()
                .find(|house| house.at == field(13))
                .expect("the added bothy stands");
            assert!(new.house >= FIRST_ADDED);
            assert_eq!(new.lot.id, "added-13");
            assert_eq!(
                crate::structures::inside(middle(IVec2::new(-35, 39))),
                Some(new.house)
            );
            let slate = Swap::Town {
                town: field(0).town,
                style: Style {
                    walls: Some(Walls::Timber),
                    roof: Some(Roofing::Slate),
                },
            };
            assert_eq!(current().check(slate, &[]), Ok(()));
            change(slate);
            for house in
                crate::settlement::standing().filter(|house| house.at.town == field(0).town)
            {
                assert!(house.plan.walls.iter().all(|walls| *walls == "tf"));
                assert!(house.plan.roof.is_empty() || house.plan.roof == "slate");
            }
            let numbers: Vec<u16> = crate::settlement::standing()
                .filter(|house| house.house < FIRST_ADDED)
                .map(|house| house.house)
                .collect();
            let rows: Vec<u16> = Estate::rows()
                .standing()
                .iter()
                .map(|house| house.house)
                .filter(|house| *house != 5)
                .collect();
            assert_eq!(numbers, rows);
        });
    }

    /// The authority's estate and one rebuilt elsewhere from the swaps it
    /// sends answer every rule alike: the lots, the walls, the ground.
    #[test]
    fn an_estate_made_from_the_swaps_sent_agrees_with_the_one_that_sent_them() {
        let answers = |estate: Estate| {
            std::thread::spawn(move || {
                scoped(estate, || {
                    let houses: Vec<(u16, RowId, IVec2, usize)> = crate::settlement::standing()
                        .map(|house| {
                            (
                                house.house,
                                house.building.id,
                                house.lot.corner,
                                house.plan as *const Plan as usize,
                            )
                        })
                        .collect();
                    let mut ground = Vec::new();
                    for y in -4..42 {
                        for x in -56..8 {
                            let tile = IVec2::new(x, y);
                            let at = middle(tile);
                            ground.push((
                                crate::structures::covers(tile),
                                crate::structures::inside(at),
                                crate::structures::worn(tile).to_bits(),
                                crate::structures::step(
                                    at,
                                    at + Vec2::new(6.0, 3.0),
                                    4.0,
                                    Default::default(),
                                ),
                                crate::structures::House::built(|built| {
                                    built.lets(tile, IVec2::X, crate::route::Walker::Folk)
                                }),
                            ));
                        }
                    }
                    (houses, ground)
                })
            })
            .join()
            .unwrap()
        };
        let mut authority = Estate::rows();
        authority.apply(bakery_for_the_inn());
        authority.apply(Swap::Lot {
            lot: field(5),
            to: None,
        });
        let mut client = Estate::rows();
        for swap in authority.swaps() {
            client.apply(swap);
        }
        let sent = answers(authority);
        assert_eq!(sent, answers(client));
        assert_ne!(sent, answers(Estate::rows()));
    }

    #[cfg(feature = "bevy")]
    fn an_end(authority: bool) -> bevy_app::App {
        use bevy_ecs::prelude::*;
        use bevy_ecs::schedule::SingleThreadedExecutor;
        let mut app = bevy_app::App::new();
        app.add_plugins(EstatePlugin)
            .add_systems(bevy_app::Startup, crate::settlement::spawn);
        if authority {
            app.add_systems(bevy_app::Update, rebuild.before(Following));
        }
        app.edit_schedule(bevy_app::Update, |schedule| {
            schedule.set_executor(SingleThreadedExecutor::new());
        });
        app.update();
        app
    }

    #[cfg(feature = "bevy")]
    fn buildings(app: &mut bevy_app::App) -> Vec<(u16, RowId, IVec2, Style)> {
        let mut built: Vec<(u16, RowId, IVec2, Style)> = app
            .world_mut()
            .query::<&crate::settlement::Building>()
            .iter(app.world())
            .map(|building| (building.house, building.id, building.corner, building.style))
            .collect();
        built.sort_by_key(|(house, ..)| *house);
        built
    }

    #[cfg(feature = "bevy")]
    fn ask(app: &mut bevy_app::App, swap: Swap) {
        app.world_mut().write_message(Rebuild(swap));
        app.update();
    }

    /// Asked, a swap is checked, made a `Swapped`, followed into the estate
    /// and the building entities, and said; asked back to the rows, the
    /// `Swapped` goes and all of it is undone.
    #[cfg(feature = "bevy")]
    #[test]
    fn a_swap_asked_is_made_followed_and_undone() {
        use bevy_ecs::prelude::*;
        scoped(Estate::rows(), || {
            let mut app = an_end(true);
            let rows = buildings(&mut app);
            assert_eq!(rows.len(), Estate::rows().standing().len());
            let entity_of = |app: &mut bevy_app::App, house: u16| {
                app.world_mut()
                    .query::<(Entity, &crate::settlement::Building)>()
                    .iter(app.world())
                    .find(|(_, building)| building.house == house)
                    .map(|(entity, _)| entity)
                    .unwrap()
            };
            let (cottage, inn) = (entity_of(&mut app, 0), entity_of(&mut app, 2));
            let swap = bakery_for_the_inn();
            ask(&mut app, swap);
            assert_eq!(
                entity_of(&mut app, 0),
                cottage,
                "an unchanged building kept"
            );
            assert_eq!(
                entity_of(&mut app, 2),
                inn,
                "a changed one changed in place"
            );
            let made: Vec<Swapped> = app
                .world_mut()
                .query::<&Swapped>()
                .iter(app.world())
                .copied()
                .collect();
            assert_eq!(made, [Swapped(swap)]);
            assert_eq!(current().swaps(), vec![swap]);
            let now = buildings(&mut app);
            let inn = now.iter().find(|(house, ..)| *house == 2).unwrap();
            assert_eq!(inn.1, RowId::of("bakery"));
            let said: Vec<Rebuilt> = app
                .world_mut()
                .resource_mut::<Messages<Rebuilt>>()
                .drain()
                .collect();
            assert_eq!(said.len(), 1);
            assert_eq!(said[0].touched.len(), 2);

            ask(&mut app, Swap::undoing(swap.key()));
            assert_eq!(
                app.world_mut()
                    .query::<&Swapped>()
                    .iter(app.world())
                    .count(),
                0
            );
            assert!(current().swaps().is_empty());
            assert_eq!(buildings(&mut app), rows);
        });
    }

    /// A swap that does not fit is refused and nothing is made of it.
    #[cfg(feature = "bevy")]
    #[test]
    fn a_swap_that_does_not_fit_is_said_to_be_refused() {
        use bevy_ecs::prelude::*;
        scoped(Estate::rows(), || {
            let mut app = an_end(true);
            let rows = buildings(&mut app);
            let inn_on_the_cottage = Swap::Lot {
                lot: field(0),
                to: Some(Stand {
                    building: RowId::of("inn"),
                    ..Estate::rows().stand(field(0)).unwrap()
                }),
            };
            // Someone indoors at the inn, wherever its lot stands.
            let inn = Estate::rows().stand(field(2)).unwrap().corner;
            app.world_mut().resource_mut::<Bodies>().0 = vec![middle(inn + IVec2::new(9, 4))];
            ask(&mut app, inn_on_the_cottage);
            ask(&mut app, bakery_for_the_inn());
            let refused: Vec<Refusal> = app
                .world_mut()
                .resource_mut::<Messages<Refusal>>()
                .drain()
                .collect();
            assert_eq!(refused.len(), 2);
            assert!(matches!(refused[0].why, Refused::Site(_)));
            assert!(matches!(refused[1].why, Refused::Occupied(_)));
            assert_eq!(
                app.world_mut()
                    .query::<&Swapped>()
                    .iter(app.world())
                    .count(),
                0
            );
            assert!(current().stamp().is_rows());
            assert_eq!(buildings(&mut app), rows);
        });
    }

    /// The server makes a swap and a client is sent its `Swapped`: the two
    /// stand the same buildings, and walk the same walls.
    #[cfg(feature = "bevy")]
    #[test]
    fn a_client_sent_the_servers_swaps_stands_what_the_server_does() {
        let swaps = [
            bakery_for_the_inn(),
            Swap::Town {
                town: field(0).town,
                style: Style {
                    walls: None,
                    roof: Some(Roofing::Thatch),
                },
            },
        ];
        let probe = || {
            let walk: Vec<Vec2> = (0..40)
                .map(|k| {
                    let from = middle(IVec2::new(-33 + k / 8, 6 + k % 8));
                    crate::structures::step(
                        from,
                        from + Vec2::new(9.0, 7.0),
                        4.0,
                        Default::default(),
                    )
                })
                .collect();
            let plans: Vec<(u16, &'static str)> = crate::settlement::standing()
                .map(|house| (house.house, house.plan.roof))
                .collect();
            (walk, plans)
        };
        let (sent, server) = std::thread::spawn(move || {
            scoped(Estate::rows(), || {
                let mut app = an_end(true);
                for swap in swaps {
                    ask(&mut app, swap);
                }
                let sent: Vec<Swapped> = app
                    .world_mut()
                    .query::<&Swapped>()
                    .iter(app.world())
                    .copied()
                    .collect();
                (sent, (buildings(&mut app), probe()))
            })
        })
        .join()
        .unwrap();
        assert_eq!(sent.len(), 2);
        let client = std::thread::spawn(move || {
            scoped(Estate::rows(), || {
                let mut app = an_end(false);
                for swapped in sent {
                    app.world_mut().spawn(swapped);
                }
                app.update();
                (buildings(&mut app), probe())
            })
        })
        .join()
        .unwrap();
        assert_eq!(client, server);
        let thatched = client.1.1.iter().find(|(house, _)| *house == 0).unwrap();
        assert_eq!(thatched.1, "thatch");
    }

    #[test]
    fn a_swap_is_read_as_a_dev_writes_it() {
        assert_eq!(
            Swap::parse("long-field-village/inn=bakery"),
            Ok(vec![bakery_for_the_inn()])
        );
        let swaps = Swap::parse(
            "long-field-village/bothy_n=-; long-field-village/added-13=bothy@east:-37,20+timber/-;\
             long-field-village=-/slate",
        )
        .unwrap();
        assert_eq!(
            swaps,
            [
                Swap::Lot {
                    lot: field(5),
                    to: None
                },
                Swap::Lot {
                    lot: field(13),
                    to: Some(Stand {
                        building: RowId::of("bothy"),
                        corner: IVec2::new(-37, 20),
                        facing: Side::East,
                        style: Style {
                            walls: Some(Walls::Timber),
                            roof: None
                        },
                    })
                },
                Swap::Town {
                    town: field(0).town,
                    style: Style {
                        walls: None,
                        roof: Some(Roofing::Slate)
                    }
                },
            ]
        );
        assert!(Swap::parse("long-field-village/nowhere=bakery").is_err());
        assert!(Swap::parse("long-field-village/inn=no-such-row").is_err());
        assert!(Swap::parse("long-field-village/added-13=bothy").is_err());
    }

    /// A thread inside [`scoped`] reads its own estate and nobody else does.
    #[test]
    fn a_scoped_estate_is_read_on_its_own_thread_alone() {
        let mut mine = Estate::rows();
        mine.epoch = 7;
        let stamp = mine.stamp();
        assert!(!stamp.is_rows());
        scoped(mine, || {
            assert_eq!(super::stamp(), stamp);
            let elsewhere = std::thread::spawn(super::stamp).join().unwrap();
            assert_ne!(elsewhere, stamp);
        });
        assert_ne!(super::stamp(), stamp);
    }

    /// The stack of a browser's main thread, as rustc links it, and the least
    /// any thread we ship runs on.
    const LEAST_STACK: usize = 1 << 20;

    /// How worn `corner` is in `estate`, asked on a thread of [`LEAST_STACK`]
    /// and waited on only so long: a place that asks for itself never answers.
    fn worn_after(estate: Estate, corner: IVec2) -> f32 {
        let (said, heard) = std::sync::mpsc::channel();
        std::thread::Builder::new()
            .stack_size(LEAST_STACK)
            .spawn(move || said.send(scoped(estate, || crate::structures::worn(corner))))
            .expect("a thread");
        heard
            .recv_timeout(std::time::Duration::from_secs(600))
            .expect("the ground waits on itself")
    }

    /// An estate that says a bridge is changed in a province nobody has laid,
    /// as a client is told one: filing it lays the roads, whose sites ask how
    /// worn the ground is. Far from every other test's ground.
    #[test]
    fn a_bridge_changed_where_no_road_is_laid_is_filed_once() {
        let at = BridgeAt(IVec2::new(21_000, -17_000));
        let province = crate::settle::province_of(at.0);
        assert!(!crate::settle::network::is_built(province), "laid already");
        let mut estate = Estate::rows();
        estate.apply_bridge_as(BridgeSwap { at, to: None }, false);
        worn_after(estate, at.0);
        assert!(crate::settle::network::is_built(province));
    }

    /// The same of a way changed in a generated place nobody has laid out, in
    /// the country round region [-190, 140], which no other test asks about.
    #[test]
    fn a_way_changed_in_a_place_not_laid_out_is_filed_once() {
        // Blind, or asking where a place stands lays it out.
        let site = {
            let _blind = crate::generated::blind();
            crate::settle_gen::sites_near(IVec2::new(-190, 140) * crate::settle::REGION, 3)[0]
        };
        assert!(!crate::generated::is_laid(site.seed), "laid already");
        let mut estate = Estate::rows();
        let way = WayRef {
            town: Town::Region(site.seed),
            way: 0,
        };
        estate.ways.insert(way, None);
        estate.epoch += 1;
        worn_after(estate, site.centre);
        assert!(crate::generated::is_laid(site.seed));
    }

    /// The ground roads and places are laid by is the same asked of a changed
    /// estate as of the world as it was made: with every house of every town
    /// gone, and with a place grown.
    #[test]
    fn a_changed_estate_leaves_the_ground_roads_are_laid_by() {
        let mut emptied = Estate::rows();
        for town in crate::settlement::settlements() {
            for lot in 0..town.lots.len() as u16 {
                let lot = LotRef {
                    town: Town::Row(town.id),
                    lot,
                };
                emptied.apply(Swap::Lot { lot, to: None });
            }
        }
        let region = (-6..=6)
            .flat_map(|y| (-6..=6).map(move |x| IVec2::new(x, y)))
            .find(|region| {
                crate::settle_gen::tier_of(*region)
                    .and_then(|tier| crate::generated::room_to_grow(*region, tier))
                    .is_some()
            })
            .expect("a place with room to grow");
        let mut grown = Estate::rows();
        let tier = crate::settle_gen::tier_of(region).unwrap();
        assert!(grown.apply_growth(region, tier.grows_into().unwrap()));
        let mut worn = 0;
        for (estate, changes) in [(emptied, true), (grown, false)] {
            scoped(estate, || {
                for town in crate::settlement::settlements() {
                    let (low, high) = (
                        town.origin - IVec2::splat(8),
                        town.origin + town.extent + IVec2::splat(8),
                    );
                    for y in low.y..high.y {
                        for x in low.x..high.x {
                            let corner = IVec2::new(x, y);
                            let now = crate::built_index::current(|index| index.worn(corner));
                            let made = crate::built_index::BuiltIndex::world().worn(corner);
                            assert!(changes || now == made, "a place grown wears {corner}");
                            worn += usize::from(now != made);
                            assert_eq!(
                                crate::terrain::is_damp(corner),
                                crate::built_index::as_made(|| crate::terrain::is_damp(corner)),
                                "{} at {corner}",
                                town.slug
                            );
                        }
                    }
                }
            });
        }
        assert!(worn > 0, "taking every house down changed nothing");
    }
}
