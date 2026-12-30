//! The settlements and the buildings in them, read from `docs/mapdb`, decoded
//! once from the baked registry so every end raises the same village.
//!
//! [`BuildingRow::plan`] turns a row into the [`Plan`] both ends raise, or an
//! [`Unsupported`]. [`standing`] is every lot a house is raised on and its
//! id; [`unbuilt`] every lot waiting. With the `bevy` feature, [`spawn`] puts
//! them on entities.

use std::collections::HashMap;

use bevy_math::{IVec2, Vec2};
use kbve_proto::kbve::map::v1::{
    BuildingLayout, EdgeGap, GroundKind, LayoutSide, MapRegistry, RidgeAxis, RoofMaterial,
    RoofShape, RoomPurpose, ServiceKind, SettlementLayout,
};
use once_cell::race::OnceBox;
use prost::Message;

use crate::estate::{Estate, LotRef, Roofing, Walls};
use crate::live::Table;
use crate::streets::Way;
use crate::structures::{
    Cover, Furnish, Gap, Opening, Outside, Plan, Purpose, Ridge, Room, Section, Shape, Side, Stair,
};

/// A `docs/mapdb` row, by a hash of its ref: FNV-1a, as [`crate::sheet::NpcId`]
/// names a creature, so the number needs no table to agree on.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct RowId(pub u64);

impl RowId {
    /// The id of the row whose ref is `slug`.
    pub const fn of(slug: &str) -> RowId {
        RowId(crate::sheet::NpcId::of(slug).0)
    }
}

/// What a row names a room the wounded are put to bed in.
pub const TENDS_IN: &str = "infirmary";

/// What a building offers the bodies near it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Service {
    /// What it is.
    pub kind: Offer,
    /// Of two that offer it, the higher is gone to.
    pub priority: i32,
    /// Beds for sleep; otherwise as the row means it.
    pub capacity: i32,
}

/// A service, as the rules here know them. A row may name one a game has no
/// rule for yet; it is kept as [`Offer::Other`] rather than dropped.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Offer {
    /// A meal.
    Food,
    /// A bed.
    Sleep,
    /// Mending.
    Healing,
    /// Buying and selling.
    Merchant,
    /// A shared store.
    Storage,
    /// Coin kept for whoever banks it.
    Bank,
    /// A lookout over the town, sighting its enemies for its guardians.
    Watch,
    /// Anything else, by its schema number.
    Other(i32),
}

impl Offer {
    fn of(kind: i32) -> Offer {
        match ServiceKind::try_from(kind) {
            Ok(ServiceKind::Food) => Offer::Food,
            Ok(ServiceKind::Sleep) => Offer::Sleep,
            Ok(ServiceKind::Healing) => Offer::Healing,
            Ok(ServiceKind::Merchant) => Offer::Merchant,
            Ok(ServiceKind::Storage) => Offer::Storage,
            Ok(ServiceKind::Banker) => Offer::Bank,
            Ok(ServiceKind::Watch) => Offer::Watch,
            _ => Offer::Other(kind),
        }
    }
}

/// A walk-in building's row.
pub struct BuildingRow {
    /// Its row.
    pub id: RowId,
    /// Its row's ref.
    pub slug: String,
    /// What it is called.
    pub name: String,
    /// Tiles across and deep: the ground storey's extent.
    pub size: IVec2,
    /// How many storeys it stands.
    pub storeys: u8,
    /// What it offers.
    pub services: Vec<Service>,
    /// How it is put together, as the row says it.
    pub layout: BuildingLayout,
    /// Its plan turned to each of [`FACINGS`].
    plans: Result<[Plan; 4], Unsupported>,
}

/// The ways a lot faces, in the order a row's turned plans are kept.
const FACINGS: [Side; 4] = [Side::North, Side::East, Side::South, Side::West];

impl BuildingRow {
    /// The kit's paving its row says is laid round it, if it says one.
    pub fn forecourt(&self) -> Option<&'static str> {
        use kbve_proto::kbve::map::v1::Paving;
        match Paving::try_from(self.layout.forecourt?).ok()? {
            Paving::Cobble => Some("cobble"),
            Paving::Marble => Some("marble"),
            Paving::Granite => Some("granite"),
            Paving::Brick => Some("brick"),
            Paving::Clay => Some("clay"),
            Paving::Unspecified => None,
        }
    }

    /// It as a [`Plan`], as written, or what in its row a plan cannot yet
    /// hold.
    pub fn plan(&self) -> Result<&Plan, &Unsupported> {
        self.facing(Side::South)
    }

    /// Its plan turned so its south side faces `facing`, as a lot facing
    /// that way stands.
    pub fn facing(&self, facing: Side) -> Result<&Plan, &Unsupported> {
        let at = FACINGS.iter().position(|side| *side == facing).unwrap_or(2);
        self.plans.as_ref().map(|plans| &plans[at])
    }

    /// How many sleep here.
    pub fn beds(&self) -> i32 {
        self.offers(Offer::Sleep)
            .map_or(0, |service| service.capacity)
    }

    /// What it offers of `kind`, if anything.
    pub fn offers(&self, kind: Offer) -> Option<Service> {
        self.services
            .iter()
            .copied()
            .find(|service| service.kind == kind)
    }
}

/// Something a building row says that [`Plan`] has no way to hold yet.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Unsupported {
    /// A gap the game has no rule for: one written after this build.
    Gap(EdgeGap),
    /// A room the game has no rule for.
    Purpose(RoomPurpose),
    /// A roof the kit has no pieces for.
    Roof(RoofMaterial),
    /// A roof the raise has no shape for: a whole house under a lean-to or
    /// a spire, or a section with none.
    Shape(RoofShape),
}

/// One building of a settlement where it stands.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Lot {
    /// Its id within its settlement.
    pub id: String,
    /// The row it is built as.
    pub building: RowId,
    /// The world tile the south-west inside tile of its plan, turned to
    /// [`Self::facing`], stands on.
    pub corner: IVec2,
    /// Which way the plan's south side faces. South is the plan as written.
    pub facing: Side,
    /// The terrace it shares party walls with, if any.
    pub terrace: Option<String>,
    /// Standing empty until a player buys it.
    pub for_sale: bool,
}

/// A rectangle of open ground, in world tiles.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ground {
    /// What it is.
    pub kind: Lay,
    /// Its south-west tile.
    pub low: IVec2,
    /// Tiles across and deep.
    pub size: IVec2,
    /// What it is called, if anything.
    pub name: Option<String>,
    /// Its fence, if it has one: the gates in it, each a side and how many
    /// tiles along that side from its west or south end.
    pub fence: Option<Vec<(Side, i32)>>,
    /// The way it is, for a street, lane, alley, square or bridge: what it
    /// holds within its rectangle, which is the way's bounds.
    pub way: Option<Way>,
    /// For a garden worked as a field, the id of the farmhouse lot whose
    /// farmer works it.
    pub farm: Option<String>,
}

impl Ground {
    /// Whether `tile` is in it.
    pub fn holds(&self, tile: IVec2) -> bool {
        tile.cmpge(self.low).all()
            && tile.cmplt(self.low + self.size).all()
            && self.way.is_none_or(|way| way.holds(tile))
    }

    /// How far below the ground the `corner` (0 or 1 across, 0 or 1 up) of
    /// `tile` lies, in tiles of height, if it is in this ground and the
    /// ground is dug.
    pub fn dug_corner(&self, tile: IVec2, corner: IVec2) -> Option<f32> {
        if !self.holds(tile) {
            return None;
        }
        let deep = |levels: u8| levels as f32 * crate::height::LEVEL_RISE as f32;
        match self.kind {
            Lay::Pit(levels) => Some(deep(levels)),
            Lay::Ramp(toward, levels) => {
                let at = (tile + corner - self.low).as_vec2() / self.size.as_vec2();
                let down = match toward {
                    Side::North => at.y,
                    Side::South => 1.0 - at.y,
                    Side::East => at.x,
                    Side::West => 1.0 - at.x,
                };
                Some(deep(levels) * down)
            }
            _ => None,
        }
    }

    /// Whether it is dug below the ground: a pit or a ramp.
    pub fn dug(&self) -> bool {
        matches!(self.kind, Lay::Pit(_) | Lay::Ramp(..))
    }

    /// Every tile in it, south-west first, row by row.
    pub fn tiles(&self) -> impl Iterator<Item = IVec2> + '_ {
        (0..self.size.y)
            .flat_map(move |y| (0..self.size.x).map(move |x| self.low + IVec2::new(x, y)))
            .filter(|tile| self.holds(*tile))
    }
}

/// What open ground is laid as.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Lay {
    /// Laid stone.
    Paving,
    /// Worn ground a way runs along.
    Lane,
    /// Worn ground as a lane is, a back way behind or between buildings.
    Alley,
    /// Tilled rows.
    Garden,
    /// Setts with a gutter down the middle.
    Street,
    /// A river or a moat, sunk [`RIVER`] between banks: nobody walks in it.
    Water,
    /// Kept grass.
    Grass,
    /// A deck over water, crossed toward this side and back.
    Bridge(Side),
    /// Dug this many levels below the ground, its floor laid stone. Its edges
    /// are walls, but where a ramp meets it.
    Pit(u8),
    /// A way down to a pit's floor this many levels below, descending toward
    /// this side: level with the ground at the far edge, with the floor here.
    Ramp(Side, u8),
    /// Flagstones laid flush along the water, its edge on it a dressed stone
    /// face down to it.
    Quay,
    /// A timber deck over water at the ground's level, run out toward this
    /// side from the land at the other. The water stays water under it, and
    /// no cart is pulled onto it.
    Pier(Side),
}

/// How far below the ground a settlement's water is, in tiles: a quay's
/// top and a pier's deck stand this far over it, about a pinnace's deck.
pub const RIVER: f32 = 1.5;

/// Tiles a pinnace lies in at a berth, along and across: the game's hull
/// (`transport/boat.rs`).
pub const BERTH: IVec2 = IVec2::new(22, 6);

/// How thick a dug ground's walls are, in tiles, straddling the edge.
const DUG_WALL: f32 = 0.2;

/// Heights closer than this, in tiles, are one height: a ramp's foot meets its
/// pit's floor, and its head the ground.
const LEVEL_EPSILON: f32 = 0.01;

/// A run of curtain wall, in world tiles: [`kbve_registry::site::WALL_THICK`]
/// tiles across, grown out from its line on the side it faces out of, solid
/// from the ground up through `storeys`, and with a walk its top is walked on
/// at the floor of the storey above.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Wall {
    /// Its south-west tile.
    pub low: IVec2,
    /// Tiles across and deep.
    pub size: IVec2,
    /// How many storeys it stands; its walk is on the storey this counts to.
    pub storeys: u8,
    /// Whether its top is walked.
    pub walk: bool,
    /// Whether its line runs east-west.
    pub along_x: bool,
    /// The side it faces out of the place it walls in: what is past it is
    /// the larger of the two, the world outside being the largest.
    pub outward: Side,
    /// What it is called, if anything.
    pub name: Option<String>,
}

impl Wall {
    /// Whether `tile` is in it.
    pub fn holds(&self, tile: IVec2) -> bool {
        tile.cmpge(self.low).all() && tile.cmplt(self.low + self.size).all()
    }

    /// Its line, a grid line through its middle, as the world points at
    /// each end.
    pub fn line(&self) -> [IVec2; 2] {
        match self.along_x {
            true => {
                let y = self.low.y + self.size.y / 2;
                [
                    IVec2::new(self.low.x, y),
                    IVec2::new(self.low.x + self.size.x, y),
                ]
            }
            false => {
                let x = self.low.x + self.size.x / 2;
                [
                    IVec2::new(x, self.low.y),
                    IVec2::new(x, self.low.y + self.size.y),
                ]
            }
        }
    }
}

/// A kit piece on open ground, at its origin in world tiles.
#[derive(Debug, Clone, PartialEq)]
pub struct Prop {
    /// Which piece.
    pub piece: String,
    /// Where, in world tiles.
    pub at: Vec2,
    /// Levels over the ground it stands at.
    pub up: f32,
}

/// Ground a row holds at one level, in world tiles.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Terrace {
    /// Its south-west tile.
    pub low: IVec2,
    /// Tiles across and deep.
    pub size: IVec2,
    /// The level it is held at.
    pub level: i32,
}

/// A settlement's row, placed in the world.
pub struct SettlementRow {
    /// Its row.
    pub id: RowId,
    /// Its row's ref.
    pub slug: String,
    /// What it is called.
    pub name: String,
    /// The world tile of its south-west reach.
    pub origin: IVec2,
    /// Tiles across and deep from [`Self::origin`].
    pub extent: IVec2,
    /// Its ground held at a level; the rest stands on the country as it was.
    pub terraces: Vec<Terrace>,
    /// Its buildings, in the row's order.
    pub lots: Vec<Lot>,
    /// Its squares, lanes and gardens.
    pub grounds: Vec<Ground>,
    /// What stands on its open ground.
    pub props: Vec<Prop>,
    /// Whether a curtain wall runs round it.
    pub walled: bool,
    /// Its curtain wall's runs.
    pub walls: Vec<Wall>,
    /// The faction its row says holds it as the world begins: see
    /// [`crate::faction`]. A place a game laid out for itself is held by
    /// nobody.
    pub held_by: Option<RowId>,
    /// The lot at whose front step its holder sells its charter, if it is
    /// for sale.
    pub sold_at: Option<String>,
}

impl SettlementRow {
    /// `layout` placed in the world as the row `slug`: a baked row's, or
    /// one a game laid out for itself, typed by the one conversion.
    pub fn from_layout(
        id: RowId,
        slug: String,
        name: String,
        layout: &SettlementLayout,
    ) -> SettlementRow {
        let placed = layout.placement.unwrap_or_default();
        let origin = IVec2::new(placed.x, placed.y);
        let lots: Vec<Lot> = layout
            .lots
            .iter()
            .map(|lot| Lot {
                id: lot.id.clone(),
                building: RowId::of(&lot.building_ref),
                corner: origin + IVec2::new(lot.x, lot.y),
                facing: side(lot.facing),
                terrace: lot.terrace.clone(),
                for_sale: lot.for_sale.unwrap_or(false),
            })
            .collect();
        let extent = IVec2::new(layout.width, layout.depth);
        let runs: Vec<&kbve_proto::kbve::map::v1::WallRun> = layout
            .walls
            .iter()
            .filter(|run| kbve_registry::site::line_tiles(run).is_some())
            .collect();
        let lines: Vec<([i32; 4], bool)> = runs
            .iter()
            .filter_map(|run| Some((kbve_registry::site::line_tiles(run)?, run.y0 == run.y1)))
            .collect();
        let lots_at: Vec<[i32; 4]> = layout
            .lots
            .iter()
            .map(|lot| {
                let size = rows_size(&lot.building_ref, side(lot.facing));
                [lot.x, lot.y, lot.x + size.x, lot.y + size.y]
            })
            .collect();
        let low = kbve_registry::site::faces_low(layout.width, layout.depth, &lines, &lots_at);
        let walls = runs
            .iter()
            .zip(low)
            .filter_map(|(run, low)| {
                let [x0, y0, x1, y1] = kbve_registry::site::run_tiles(run, low)?;
                let storeys = run.storeys.or(layout.wall_storeys).unwrap_or(1);
                let along_x = run.y0 == run.y1;
                Some(Wall {
                    low: origin + IVec2::new(x0, y0),
                    size: IVec2::new(x1 - x0, y1 - y0),
                    storeys: storeys.max(1) as u8,
                    walk: run.walk,
                    along_x,
                    outward: match (along_x, low) {
                        (true, true) => Side::South,
                        (true, false) => Side::North,
                        (false, true) => Side::West,
                        (false, false) => Side::East,
                    },
                    name: run.name.clone(),
                })
            })
            .collect();
        SettlementRow {
            id,
            slug,
            name,
            origin,
            extent,
            terraces: layout
                .terraces
                .iter()
                .map(|terrace| Terrace {
                    low: origin + IVec2::new(terrace.x, terrace.y),
                    size: IVec2::new(terrace.w, terrace.d),
                    level: terrace.level,
                })
                .collect(),
            lots,
            walled: !layout.walls.is_empty(),
            walls,
            held_by: None,
            sold_at: layout.sold_at.clone(),
            grounds: layout
                .grounds
                .iter()
                .map(|ground| Ground {
                    kind: match GroundKind::try_from(ground.kind) {
                        Ok(GroundKind::Paving) => Lay::Paving,
                        Ok(GroundKind::Garden) => Lay::Garden,
                        Ok(GroundKind::Street) => Lay::Street,
                        Ok(GroundKind::Water) => Lay::Water,
                        Ok(GroundKind::Grass) => Lay::Grass,
                        Ok(GroundKind::Alley) => Lay::Alley,
                        Ok(GroundKind::Bridge) => {
                            Lay::Bridge(side(ground.span.unwrap_or_default()))
                        }
                        Ok(GroundKind::Pit) => Lay::Pit(levels(ground.depth)),
                        Ok(GroundKind::Ramp) => {
                            Lay::Ramp(side(ground.span.unwrap_or_default()), levels(ground.depth))
                        }
                        Ok(GroundKind::Quay) => Lay::Quay,
                        Ok(GroundKind::Pier) => Lay::Pier(side(ground.span.unwrap_or_default())),
                        _ => Lay::Lane,
                    },
                    low: origin + IVec2::new(ground.x, ground.y),
                    size: IVec2::new(ground.w, ground.d),
                    name: ground.name.clone(),
                    fence: ground.fence.as_ref().map(|fence| {
                        fence
                            .gates
                            .iter()
                            .map(|gate| (side(gate.side), gate.at))
                            .collect()
                    }),
                    way: None,
                    farm: ground.farm.clone(),
                })
                .zip(&layout.grounds)
                .map(|(ground, area)| Ground {
                    way: Way::of_ground(&ground).map(|way| drawn(way, area.bridge.as_deref())),
                    ..ground
                })
                .collect(),
            props: layout
                .props
                .iter()
                .map(|prop| Prop {
                    piece: prop.piece.clone(),
                    at: origin.as_vec2() + Vec2::new(prop.x, prop.y),
                    up: prop.z.unwrap_or(0.0),
                })
                .collect(),
        }
    }

    /// Whether `tile` is in its reach, which is what coming into it means.
    pub fn within(&self, tile: IVec2) -> bool {
        crate::landmarks::reaches(self.origin, self.extent, tile)
    }

    /// Whether its open ground takes `tile`: a square, a lane, a garden, the
    /// water, a wall, or the tile a prop stands on. Its houses are the house
    /// rule's to answer.
    pub fn covers(&self, tile: IVec2) -> bool {
        self.within(tile)
            && (crate::estate::current()
                .grounds(self)
                .iter()
                .any(|ground| ground.holds(tile))
                || self.walls.iter().any(|wall| wall.holds(tile))
                || self
                    .props
                    .iter()
                    .any(|prop| prop.at.floor().as_ivec2() == tile))
    }

    /// Whether `tile` is ground trodden bare: a lane, a street or a square,
    /// a bridge, the bed of the water, or under a wall. Grass and gardens
    /// grow.
    pub fn trodden(&self, tile: IVec2) -> bool {
        self.trodden_on(&crate::estate::current().grounds(self), tile)
    }

    /// [`Self::trodden`] with `grounds` laid on it.
    pub fn trodden_on(&self, grounds: &[Ground], tile: IVec2) -> bool {
        self.within(tile)
            && (self.walls.iter().any(|wall| wall.holds(tile))
                || grounds.iter().any(|ground| {
                    !matches!(ground.kind, Lay::Grass | Lay::Garden) && ground.holds(tile)
                }))
    }

    /// Whether `tile` is under its water, bridged or not.
    pub fn wet(&self, tile: IVec2) -> bool {
        self.grounds
            .iter()
            .any(|ground| ground.kind == Lay::Water && ground.holds(tile))
    }

    /// Whether a pier of its is laid on `tile`: walked on, and no cart's.
    pub fn footway(&self, tile: IVec2) -> bool {
        self.grounds
            .iter()
            .any(|ground| matches!(ground.kind, Lay::Pier(_)) && ground.holds(tile))
    }

    fn quay(&self, tile: IVec2) -> bool {
        self.grounds
            .iter()
            .any(|ground| ground.kind == Lay::Quay && ground.holds(tile))
    }

    /// Whether a pinnace lies clear in [`BERTH`] from `low`, its long way
    /// along x or y: all of it the sea's water no pier is over, deep at one
    /// of its ends, and a quay or a pier alongside one of its long sides.
    pub fn berths(&self, low: IVec2, along_x: bool) -> bool {
        self.berths_on(low, along_x, crate::coast::is_sea, crate::coast::is_deep)
    }

    /// [`Self::berths`] with the sea and its depths as `sea` and `deep` say.
    fn berths_on(
        &self,
        low: IVec2,
        along_x: bool,
        sea: impl Fn(IVec2) -> bool,
        deep: impl Fn(IVec2) -> bool,
    ) -> bool {
        let size = match along_x {
            true => BERTH,
            false => IVec2::new(BERTH.y, BERTH.x),
        };
        let clear = (0..size.y)
            .flat_map(|y| (0..size.x).map(move |x| low + IVec2::new(x, y)))
            .all(|tile| self.wet(tile) && !self.footway(tile) && sea(tile));
        // Deep at its outer end alone: between two piers the sea's edge is
        // read off the fingers' sides, and a berth's inner end is shallow.
        let ends = match along_x {
            true => [
                IVec2::new(0, size.y / 2),
                IVec2::new(size.x - 1, size.y / 2),
            ],
            false => [
                IVec2::new(size.x / 2, 0),
                IVec2::new(size.x / 2, size.y - 1),
            ],
        };
        let deep_end = ends.iter().any(|end| deep(low + *end));
        let beside = |tile: IVec2| self.quay(tile) || self.footway(tile);
        let alongside = match along_x {
            true => (0..size.x)
                .any(|x| beside(low + IVec2::new(x, -1)) || beside(low + IVec2::new(x, size.y))),
            false => (0..size.y)
                .any(|y| beside(low + IVec2::new(-1, y)) || beside(low + IVec2::new(size.x, y))),
        };
        clear && deep_end && alongside
    }

    /// Whether a building or a wall stands on `tile`, so no ground is laid
    /// under it: `built` is each building's corner and size, as the estate
    /// stands them.
    fn built_on(&self, built: &[(IVec2, IVec2)], tile: IVec2) -> bool {
        self.walls.iter().any(|wall| wall.holds(tile))
            || built.iter().any(|(corner, size)| {
                tile.cmpge(*corner).all() && tile.cmplt(*corner + *size).all()
            })
    }

    /// Every kit piece its open ground is drawn and walked round by, at its
    /// origin in world tiles: see [`Self::laid_up`].
    pub fn laid(&self) -> impl Iterator<Item = (&str, Vec2)> + '_ {
        self.laid_up().into_iter().map(|(piece, at, _)| (piece, at))
    }

    fn laid_in(&self, estate: &Estate) -> impl Iterator<Item = (&str, Vec2)> + '_ {
        self.laid_up_in(estate)
            .into_iter()
            .map(|(piece, at, _)| (piece, at))
    }

    /// Every kit piece its open ground is drawn and walked round by, at its
    /// origin in world tiles and how far above the ground. None under a
    /// building or a wall.
    pub fn laid_up(&self) -> Vec<(&str, Vec2, f32)> {
        self.laid_up_in(&crate::estate::current())
    }

    /// [`Self::laid_up`] round the buildings `estate` stands on it.
    pub fn laid_up_in(&self, estate: &Estate) -> Vec<(&str, Vec2, f32)> {
        let middle = |tile: IVec2| tile.as_vec2() + Vec2::splat(0.5);
        let built = estate.footprints(self);
        let grounds = estate.grounds(self);
        let mut laid: Vec<(&str, Vec2, f32)> = Vec::new();
        for ground in grounds.iter() {
            for tile in ground.tiles() {
                if self.built_on(&built, tile) {
                    continue;
                }
                let gutter = ground.way.and_then(|way| way.gutter(tile));
                let piece = match ground.kind {
                    Lay::Paving => "cobble",
                    Lay::Garden => "garden",
                    Lay::Street => gutter.unwrap_or("street"),
                    Lay::Water => "water",
                    Lay::Bridge(_) => deck_piece(ground),
                    Lay::Pit(_) | Lay::Ramp(..) => "cobble",
                    Lay::Quay => "quay_flags",
                    Lay::Pier(span) => pier_deck(span),
                    // The ground's own grass, not a flat tile laid over it.
                    Lay::Lane | Lay::Alley | Lay::Grass => continue,
                };
                let up = match ground.kind {
                    Lay::Water => -RIVER,
                    Lay::Bridge(_) => {
                        deck_of(ground).map_or(0.0, |span| span.height_at(middle(tile)))
                    }
                    _ => 0.0,
                };
                laid.push((piece, middle(tile), up));
            }
            if let Lay::Bridge(span) = ground.kind {
                laid.extend(bridge(ground, span));
            }
            if let Lay::Pier(span) = ground.kind {
                laid.extend(pier(ground, span));
            }
            if let Some(gates) = &ground.fence {
                laid.extend(
                    fence(ground, gates)
                        .into_iter()
                        .map(|(piece, at)| (piece, at, 0.0)),
                );
            }
        }
        let abutments: Vec<Vec2> = grounds
            .iter()
            .filter_map(deck_of)
            .flat_map(crate::bridge::Span::abutments)
            .collect();
        laid.extend(self.banks(&abutments));
        laid.extend(
            self.props
                .iter()
                .map(|prop| (prop.piece.as_str(), prop.at, prop.up)),
        );
        laid
    }

    /// The banks the water is sunk between, on each edge with dry ground past
    /// it, with a corner where two meet; none under a bridge's abutment,
    /// which they would be drawn over. Against a quay: its coping, bollards,
    /// faces and quoins.
    fn banks(&self, abutments: &[Vec2]) -> Vec<(&'static str, Vec2, f32)> {
        let mut banks = Vec::new();
        let mut ends: HashMap<IVec2, (bool, bool, bool, bool)> = HashMap::new();
        for ground in self
            .grounds
            .iter()
            .filter(|ground| ground.kind == Lay::Water)
        {
            for y in 0..ground.size.y {
                for x in 0..ground.size.x {
                    let tile = ground.low + IVec2::new(x, y);
                    // The country's own water, under a generated place's
                    // bridge, lies level with the ground it is drawn in. A
                    // port's sea is the country's too, and its quays stand
                    // over it as over the row's own.
                    let port = crate::coast::harbour(tile).is_some();
                    if crate::terrain::is_water(tile) && !port {
                        continue;
                    }
                    for side in [Side::North, Side::East, Side::South, Side::West] {
                        let next = tile + side.out();
                        if self.wet(next)
                            || !self.within(next)
                            || crate::terrain::is_water(next) && !self.quay(next)
                        {
                            continue;
                        }
                        let middle = tile.as_vec2() + Vec2::splat(0.5) + side.out().as_vec2() / 2.0;
                        if abutments
                            .iter()
                            .any(|at| at.distance_squared(middle) < 0.01)
                        {
                            continue;
                        }
                        let along_x = matches!(side, Side::North | Side::South);
                        let quay = self.quay(tile + side.out());
                        let decked = self.footway(tile);
                        // A bank's coping stands proud of a pier's deck.
                        let faced = quay || decked;
                        // The camera looks north-west, onto the faces of
                        // land north or west of its water. Any other face is
                        // the quay's back to it, and drawn on the water as a
                        // face is, it came up through the quay's flags.
                        let seen = faced && matches!(side, Side::North | Side::West);
                        let piece = match (faced, along_x) {
                            (false, true) => Some("bank_x"),
                            (false, false) => Some("bank_y"),
                            (true, true) => seen.then_some("quay_face_x"),
                            (true, false) => seen.then_some("quay_face_y"),
                        };
                        if let Some(piece) = piece {
                            banks.push((piece, middle, -RIVER));
                        }
                        if quay && !decked {
                            let cope = if along_x {
                                "quay_cope_x"
                            } else {
                                "quay_cope_y"
                            };
                            // In from the edge, its outer edge over the
                            // face's top course: the kit's `COPE_IN`.
                            banks.push((cope, middle + side.out().as_vec2() * COPE_IN, 0.0));
                        }
                        let along = if along_x { tile.x } else { tile.y };
                        if quay && !decked && along.rem_euclid(BOLLARDS_EVERY) == 0 {
                            let inset = side.out().as_vec2() * COPED_BOLLARD;
                            banks.push(("bollard", middle + inset, 0.0));
                        }
                        let half = match along_x {
                            true => Vec2::new(0.5, 0.0),
                            false => Vec2::new(0.0, 0.5),
                        };
                        for end in [middle - half, middle + half] {
                            let met = ends
                                .entry(end.round().as_ivec2())
                                .or_insert((false, false, true, false));
                            match along_x {
                                true => met.0 = true,
                                false => met.1 = true,
                            }
                            met.2 &= faced;
                            met.3 |= seen;
                        }
                    }
                }
            }
        }
        let mut corners: Vec<(IVec2, bool, bool)> = ends
            .into_iter()
            .filter(|(_, (x, y, ..))| *x && *y)
            .map(|(point, (_, _, quay, seen))| (point, quay, seen))
            .collect();
        corners.sort_by_key(|(point, ..)| (point.y, point.x));
        for (point, quay, seen) in corners {
            let at = point.as_vec2();
            match quay {
                false => banks.push(("bank_corner", at, -RIVER)),
                true => {
                    // The camera sees its south and east sides, on the water
                    // only if the tile between them is; at the one inside
                    // corner it looks into, the two faces meet square.
                    let dry = |by: IVec2| !self.wet(point + by);
                    let water_in = self.wet(point - IVec2::Y)
                        && dry(IVec2::ZERO)
                        && dry(-IVec2::X)
                        && dry(-IVec2::ONE);
                    if water_in {
                        banks.push(("quay_face_in", at, -RIVER));
                    } else if seen && self.wet(point - IVec2::Y) {
                        banks.push(("quay_corner", at, -RIVER));
                    }
                    banks.push(("quay_cope_corner", at, 0.0));
                }
            }
        }
        banks
    }

    /// What is solid on its open ground, in world tiles from each low corner
    /// to its high one: the footprint of every laid piece a body is kept off,
    /// its walls from the ground, and its water but where a bridge is over
    /// it. The one list both ends walk round and the router reads.
    pub fn solids(&self) -> Vec<(Vec2, Vec2)> {
        self.solids_in(&crate::estate::current())
    }

    /// [`Self::solids`] round the buildings `estate` stands on it.
    pub fn solids_in(&self, estate: &Estate) -> Vec<(Vec2, Vec2)> {
        let mut solids: Vec<(Vec2, Vec2)> = self
            .laid_in(estate)
            // A cart is pulled away from where it is laid, so it is no
            // standing solid.
            .filter(|(piece, _)| !crate::transport::cart::is_cart(piece))
            .filter_map(|(piece, at)| solid(piece).map(|(low, high)| (at + low, at + high)))
            .collect();
        solids.extend(
            self.walls
                .iter()
                .map(|wall| (wall.low.as_vec2(), (wall.low + wall.size).as_vec2())),
        );
        solids.extend(
            estate
                .grounds(self)
                .iter()
                .filter_map(deck_of)
                .flat_map(|span| span.rails()),
        );
        let bridges: Vec<(IVec2, IVec2)> = estate
            .grounds(self)
            .iter()
            .filter(|ground| matches!(ground.kind, Lay::Bridge(_) | Lay::Pier(_)))
            .map(|ground| (ground.low, ground.low + ground.size))
            .collect();
        for ground in self
            .grounds
            .iter()
            .filter(|ground| ground.kind == Lay::Water)
        {
            let mut dry = unswum(ground);
            for hole in &bridges {
                dry = dry.into_iter().flat_map(|rect| cut(rect, *hole)).collect();
            }
            solids.extend(
                dry.into_iter()
                    .map(|(low, high)| (low.as_vec2(), high.as_vec2())),
            );
        }
        solids.extend(self.dug_walls());
        solids.extend(self.harbour_walls());
        solids
    }

    /// The wall a swimmer in a port's sea is kept off its quays and piers by,
    /// but at steps and ladders.
    fn harbour_walls(&self) -> Vec<(Vec2, Vec2)> {
        let open = self.ways_out();
        let half = HARBOUR_WALL / 2.0;
        let mut walls = Vec::new();
        for ground in self
            .grounds
            .iter()
            .filter(|ground| ground.kind != Lay::Water)
        {
            for tile in ground.tiles() {
                if swum(tile) {
                    continue;
                }
                for side in [Side::North, Side::East, Side::South, Side::West] {
                    let next = tile + side.out();
                    if !swum(next) {
                        continue;
                    }
                    let middle = edge_middle(tile, side);
                    if open
                        .iter()
                        .any(|(at, _)| at.distance_squared(middle) < 0.01)
                    {
                        continue;
                    }
                    let along = match side {
                        Side::North | Side::South => Vec2::new(0.5, half),
                        Side::East | Side::West => Vec2::new(half, 0.5),
                    };
                    walls.push((middle - along, middle + along));
                }
            }
        }
        walls
    }

    /// Each way up out of a port's sea onto its dry ground: a quay's steps
    /// and a pier's ladder, as the middle of the edge it opens and the way
    /// up it, out of the water.
    pub fn ways_out(&self) -> Vec<(Vec2, IVec2)> {
        let mut ways: Vec<(Vec2, IVec2)> = self
            .props
            .iter()
            .filter_map(|prop| {
                let down = match prop.piece.strip_prefix("quay_steps_")? {
                    "n" => IVec2::Y,
                    "e" => IVec2::X,
                    "s" => -IVec2::Y,
                    "w" => -IVec2::X,
                    _ => return None,
                };
                Some((prop.at, -down))
            })
            .collect();
        for ground in &self.grounds {
            let Lay::Pier(span) = ground.kind else {
                continue;
            };
            ways.extend(
                pier(ground, span)
                    .into_iter()
                    .filter(|(piece, ..)| piece.starts_with("pier_end_"))
                    .map(|(_, at, _)| (at, -span.out())),
            );
        }
        ways
    }

    /// The walls its dug ground stands behind: on every tile edge whose two
    /// sides are not at one height, worked from the heights so any shape of
    /// pit needs none written.
    fn dug_walls(&self) -> Vec<(Vec2, Vec2)> {
        let dug: Vec<&Ground> = self.grounds.iter().filter(|ground| ground.dug()).collect();
        let depth = |tile: IVec2, corner: IVec2| {
            dug.iter()
                .find_map(|ground| ground.dug_corner(tile, corner))
                .unwrap_or(0.0)
        };
        let is_dug = |tile: IVec2| dug.iter().any(|ground| ground.holds(tile));
        let half = DUG_WALL / 2.0;
        let mut walls = Vec::new();
        for tile in dug.iter().flat_map(|ground| ground.tiles()) {
            // Each edge by the two corners it runs between.
            let edges = [
                (-IVec2::Y, IVec2::ZERO, IVec2::X),
                (IVec2::X, IVec2::X, IVec2::ONE),
                (IVec2::Y, IVec2::Y, IVec2::ONE),
                (-IVec2::X, IVec2::ZERO, IVec2::Y),
            ];
            for (toward, from, to) in edges {
                let next = tile + toward;
                // Two dug tiles share an edge: the wall is raised once, by the
                // one first in order.
                if is_dug(next) && (next.y, next.x) < (tile.y, tile.x) {
                    continue;
                }
                let mine = [depth(tile, from), depth(tile, to)];
                let theirs = [depth(next, from - toward), depth(next, to - toward)];
                if (mine[0] - theirs[0]).abs() < LEVEL_EPSILON
                    && (mine[1] - theirs[1]).abs() < LEVEL_EPSILON
                {
                    continue;
                }
                let (a, b) = ((tile + from).as_vec2(), (tile + to).as_vec2());
                walls.push((a.min(b) - Vec2::splat(half), a.max(b) + Vec2::splat(half)));
            }
        }
        walls
    }

    /// Why no house stands on `lot` of it, if none does.
    pub fn refused(&self, lot: &Lot) -> Option<Unsupported> {
        refused(lot, building(lot.building))
    }
}

/// How thick the wall along a quay's or a pier's edge on a port's sea is, in
/// tiles, straddling the edge.
const HARBOUR_WALL: f32 = 0.2;

/// Whether a body is swimming on `tile`: a port's sea, not under a pier's
/// deck. A row's water there is no solid, and it is stood in as the open
/// sea's shallows are.
pub fn swum(tile: IVec2) -> bool {
    crate::coast::harbour(tile) == Some(true) && !footway(tile)
}

/// A water ground's rectangles less the tiles of it that are swum: by row,
/// each run of what is left.
fn unswum(ground: &Ground) -> Vec<(IVec2, IVec2)> {
    let (low, high) = (ground.low, ground.low + ground.size);
    let mut runs = Vec::new();
    for y in low.y..high.y {
        let mut from = None;
        for x in low.x..=high.x {
            let kept = x < high.x && !swum(IVec2::new(x, y));
            match (kept, from) {
                (true, None) => from = Some(x),
                (false, Some(start)) => {
                    runs.push((IVec2::new(start, y), IVec2::new(x, y + 1)));
                    from = None;
                }
                _ => {}
            }
        }
    }
    runs
}

/// The middle of `tile`'s edge on `side`, in world tiles.
fn edge_middle(tile: IVec2, side: Side) -> Vec2 {
    tile.as_vec2() + Vec2::splat(0.5) + side.out().as_vec2() / 2.0
}

/// `rect` less `hole`, as the rectangles left: each `[low, high)` in tiles.
fn cut((low, high): (IVec2, IVec2), (hole_low, hole_high): (IVec2, IVec2)) -> Vec<(IVec2, IVec2)> {
    let (a, b) = (low.max(hole_low), high.min(hole_high));
    if a.cmpge(b).any() {
        return vec![(low, high)];
    }
    [
        (low, IVec2::new(high.x, a.y)),
        (IVec2::new(low.x, b.y), high),
        (IVec2::new(low.x, a.y), IVec2::new(a.x, b.y)),
        (IVec2::new(b.x, a.y), IVec2::new(high.x, b.y)),
    ]
    .into_iter()
    .filter(|(low, high)| low.cmplt(*high).all())
    .collect()
}

/// `way` laid as the bridge row `bridge` names: a drawbridge's deck is its
/// leaf, and every other kind's is the deck its way is laid with.
pub(crate) fn drawn(way: Way, bridge: Option<&str>) -> Way {
    let leaf = bridge
        .and_then(|slug| crate::bridge::kind(crate::bridge::KindId::of(slug)))
        .is_some_and(|kind| kind.draw.is_some());
    match leaf && way.paving == crate::streets::Paving::Deck {
        true => Way {
            paving: crate::streets::Paving::Drawn,
            ..way
        },
        false => way,
    }
}

/// A bridge ground's deck, built as a street's bridge is.
fn deck_of(ground: &Ground) -> Option<crate::bridge::Span> {
    let Lay::Bridge(span) = ground.kind else {
        return None;
    };
    if let Some(way) = &ground.way {
        return crate::bridge::Span::of_way(way);
    }
    let along_x = matches!(span, Side::East | Side::West);
    let (length, width) = match along_x {
        true => (ground.size.x, ground.size.y),
        false => (ground.size.y, ground.size.x),
    };
    Some(crate::bridge::Span {
        kind: crate::bridge::kind_for(crate::bridge::Carries::Street)?.id,
        low: ground.low,
        length: u16::try_from(length).ok()?,
        width: u8::try_from(width).ok()?,
        along_x,
    })
}

/// Tiles apart a pier's piles stand along it and across its end.
const PILE_EVERY: i32 = 2;

/// Tiles apart a quay's bollards stand along its edge on the water.
const BOLLARDS_EVERY: i32 = 4;

/// Tiles in from the water's edge a bollard stands.
const BOLLARD_INSET: f32 = 0.3;

/// Tiles in from a quay's edge its coping's middle is laid: `COPE_IN` in
/// the kit's `port.py`.
const COPE_IN: f32 = 0.035;

/// Tiles in from a quay's edge its bollards stand, on its coping.
const COPED_BOLLARD: f32 = 0.14;

/// The piece a pier's deck is laid in, its planks across the way it runs.
fn pier_deck(span: Side) -> &'static str {
    match span {
        Side::East | Side::West => "pier_deck_x",
        Side::North | Side::South => "pier_deck_y",
    }
}

/// What a pier stands on and is fitted with, about its deck. Its land end
/// stands on the bank, so has no piles.
fn pier(ground: &Ground, span: Side) -> Vec<(&'static str, Vec2, f32)> {
    let along_x = matches!(span, Side::East | Side::West);
    let (length, width) = match along_x {
        true => (ground.size.x, ground.size.y),
        false => (ground.size.y, ground.size.x),
    };
    let outward = matches!(span, Side::East | Side::North);
    let low = ground.low.as_vec2();
    let at = |from_land: f32, across: f32| {
        let along = if outward {
            from_land
        } else {
            length as f32 - from_land
        };
        low + match along_x {
            true => Vec2::new(along, across),
            false => Vec2::new(across, along),
        }
    };
    let end = length as f32;
    let mut laid = Vec::new();
    let down: Vec<i32> = (1..length)
        .filter(|d| d % PILE_EVERY == 0)
        .chain([length])
        .collect();
    for d in down {
        for across in [0, width] {
            laid.push(("pier_pile", at(d as f32, across as f32), -RIVER));
        }
    }
    for across in (1..width).filter(|k| k % PILE_EVERY == 0) {
        laid.push(("pier_pile", at(end, across as f32), -RIVER));
    }
    // Its stringer down the side the camera sees, so the deck reads as
    // timber of a depth rather than planks laid on the water.
    let (side, seen) = match along_x {
        true => ("pier_side_x", 0),
        false => ("pier_side_y", width),
    };
    for d in 0..length {
        laid.push((side, at(d as f32 + 0.5, seen as f32), -RIVER));
    }
    let ladder = if along_x { "pier_end_y" } else { "pier_end_x" };
    laid.push((ladder, at(end, (width / 2) as f32 + 0.5), -RIVER));
    for across in [BOLLARD_INSET, width as f32 - BOLLARD_INSET] {
        laid.push(("bollard", at(end - BOLLARD_INSET, across), 0.0));
    }
    laid
}

/// The piece a bridge ground's deck is laid in, tile by tile: its kind's.
fn deck_piece(ground: &Ground) -> &'static str {
    deck_of(ground)
        .and_then(crate::bridge::Span::kind)
        .map_or("bridge_deck", |kind| kind.deck.as_str())
}

/// A bridge's sides, abutments and arches, as the bridge rule lays every
/// bridge's: its deck is laid tile by tile with the rest of the ground.
fn bridge(ground: &Ground, _: Side) -> Vec<(&'static str, Vec2, f32)> {
    let Some(span) = deck_of(ground) else {
        return Vec::new();
    };
    let deck = span.kind().map(|kind| kind.deck.as_str());
    span.pieces()
        .into_iter()
        .filter(|(piece, ..)| Some(*piece) != deck)
        .collect()
}

fn rows_size(slug: &str, facing: Side) -> IVec2 {
    let size = registry()
        .object_defs
        .iter()
        .find(|def| def.r#ref == slug)
        .and_then(|def| def.layout.as_ref())
        .map_or(IVec2::ZERO, |layout| {
            let (w, d) = kbve_registry::site::extent(&layout.rooms);
            IVec2::new(w, d)
        });
    match facing {
        Side::East | Side::West => IVec2::new(size.y, size.x),
        _ => size,
    }
}

/// A fence round `ground`: a piece on each tile edge of its sides, a gate
/// where one of `gates` is, each a side and how many tiles along it from its
/// west or south end.
fn fence(ground: &Ground, gates: &[(Side, i32)]) -> Vec<(&'static str, Vec2)> {
    let (low, size) = (ground.low.as_vec2(), ground.size.as_vec2());
    let sides = [
        (Side::South, ground.size.x),
        (Side::North, ground.size.x),
        (Side::West, ground.size.y),
        (Side::East, ground.size.y),
    ];
    sides
        .into_iter()
        .flat_map(|(side, long)| (0..long).map(move |along| (side, along)))
        .map(|(side, along)| {
            let mid = along as f32 + 0.5;
            let (at, across_x) = match side {
                Side::South => (Vec2::new(mid, 0.0), true),
                Side::North => (Vec2::new(mid, size.y), true),
                Side::West => (Vec2::new(0.0, mid), false),
                Side::East => (Vec2::new(size.x, mid), false),
            };
            let piece = match (gates.contains(&(side, along)), across_x) {
                (true, true) => "fence_gate_x",
                (true, false) => "fence_gate_y",
                (false, true) => "fence_x",
                (false, false) => "fence_y",
            };
            (piece, low + at)
        })
        .collect()
}

/// The ground a piece laid on open ground takes up about its origin, in
/// tiles, if a body is kept off it. An item's row is asked first.
pub fn solid(piece: &str) -> Option<(Vec2, Vec2)> {
    if let Some(row) = crate::items::footprint_of(piece) {
        return Some(row);
    }
    match piece {
        "fence_x" => Some((Vec2::new(-0.5, -0.06), Vec2::new(0.5, 0.06))),
        "fence_y" => Some((Vec2::new(-0.06, -0.5), Vec2::new(0.06, 0.5))),
        _ => None,
    }
}

/// Tiles up a row's water from a port's sea over which the one gives way to
/// the other: a river let into a basin end on met the sea on a straight seam.
pub const MOUTH: i32 = 7;

/// How many tiles `tile` of a row's own water is up from a port's sea, the
/// first tile beside it one, where that is under [`MOUTH`].
pub fn up_from_the_sea(tile: IVec2) -> Option<i32> {
    static MOUTHS: OnceBox<HashMap<IVec2, i32>> = OnceBox::new();
    MOUTHS
        .get_or_init(|| Box::new(mouths()))
        .get(&tile)
        .copied()
}

fn mouths() -> HashMap<IVec2, i32> {
    const AROUND: [IVec2; 4] = [IVec2::X, IVec2::Y, IVec2::NEG_X, IVec2::NEG_Y];
    let town = |tile: IVec2| crate::coast::harbour(tile) == Some(false);
    let mut up = HashMap::new();
    for row in settlements() {
        let mut frontier: Vec<IVec2> = row
            .grounds
            .iter()
            .filter(|ground| ground.kind == Lay::Water)
            .flat_map(Ground::tiles)
            .filter(|tile| {
                town(*tile)
                    && AROUND
                        .iter()
                        .any(|by| crate::coast::harbour(*tile + *by) == Some(true))
            })
            .collect();
        for tile in &frontier {
            up.insert(*tile, 1);
        }
        for step in 2..MOUTH {
            let mut next = Vec::new();
            for tile in frontier {
                for by in AROUND {
                    let near = tile + by;
                    if row.wet(near) && !up.contains_key(&near) && town(near) {
                        up.insert(near, step);
                        next.push(near);
                    }
                }
            }
            frontier = next;
        }
    }
    up
}

/// Whether any settlement's pier is laid on `tile`, where a body walks and
/// no cart is pulled. Piers are no ways, so no swap moves one.
pub fn footway(tile: IVec2) -> bool {
    static PIERS: OnceBox<Vec<(IVec2, IVec2)>> = OnceBox::new();
    PIERS
        .get_or_init(|| {
            Box::new(
                settlements()
                    .iter()
                    .flat_map(|row| &row.grounds)
                    .filter(|ground| matches!(ground.kind, Lay::Pier(_)))
                    .map(|ground| (ground.low, ground.low + ground.size))
                    .collect(),
            )
        })
        .iter()
        .any(|(low, high)| tile.cmpge(*low).all() && tile.cmplt(*high).all())
}

/// Whether any settlement's lanes or squares are laid on `tile`.
pub fn trodden(tile: IVec2) -> bool {
    settlements()
        .iter()
        .any(|settlement| settlement.trodden(tile))
}

/// Whether any settlement's open ground takes `tile`, for what grows there.
pub fn covers(tile: IVec2) -> bool {
    settlements()
        .iter()
        .any(|settlement| settlement.covers(tile))
}

struct Rows {
    buildings: Vec<BuildingRow>,
    by_id: HashMap<RowId, usize>,
    settlements: Vec<SettlementRow>,
}

/// The registry's bytes decoded, kept apart from what is made of them so a
/// [`Plan`] can borrow its piece names from here for as long as the process
/// runs.
static REGISTRY: Table<MapRegistry> = Table::new(|| {
    MapRegistry::decode(kbve_registry::MAPDB).expect("the baked map registry decodes")
});
static ROWS: OnceBox<Rows> = OnceBox::new();

pub(crate) fn registry() -> &'static MapRegistry {
    &REGISTRY
}

/// Puts the rows `registry` holds in place of the map's, for every later
/// faction and layout lookup. The settlements and buildings stay as first
/// read: the estate, the gates and every laid place hold them by address, and
/// the world they were laid into does not lay itself again.
#[cfg(feature = "dev")]
pub fn swap(registry: MapRegistry) {
    REGISTRY.replace(registry);
}

/// The settlement row `id`'s layout as baked, if it has one: what a change
/// to one of its lots is checked against, the rest of the site as it is.
pub fn layout(id: RowId) -> Option<&'static SettlementLayout> {
    registry()
        .object_defs
        .iter()
        .find(|def| RowId::of(&def.r#ref) == id)
        .and_then(|def| def.settlement_layout.as_ref())
}

fn rows() -> &'static Rows {
    ROWS.get_or_init(|| Box::new(read(registry())))
}

fn read(registry: &'static MapRegistry) -> Rows {
    let mut buildings = Vec::new();
    let mut settlements = Vec::new();
    for def in &registry.object_defs {
        let services = def
            .services
            .iter()
            .map(|service| Service {
                kind: Offer::of(service.kind),
                priority: service.priority,
                capacity: service.capacity,
            })
            .collect();
        if let Some(layout) = def.layout.as_ref() {
            let ground = layout.rooms.iter().filter(|room| room.storey == 0);
            buildings.push(BuildingRow {
                id: RowId::of(&def.r#ref),
                slug: def.r#ref.clone(),
                name: def.name.clone(),
                size: ground.fold(IVec2::ZERO, |size, room| {
                    size.max(IVec2::new(room.x + room.w, room.y + room.d))
                }),
                storeys: layout
                    .rooms
                    .iter()
                    .map(|room| room.storey + room.height.unwrap_or(1))
                    .max()
                    .unwrap_or(1) as u8,
                services,
                layout: layout.clone(),
                plans: plan(layout).map(|plan| FACINGS.map(|facing| plan.turned(facing))),
            });
        }
        if let Some(site) = def.settlement_layout.as_ref() {
            let mut row = SettlementRow::from_layout(
                RowId::of(&def.r#ref),
                def.r#ref.clone(),
                def.name.clone(),
                site,
            );
            row.held_by = def.faction_ref.as_deref().map(RowId::of);
            settlements.push(row);
        }
    }
    let by_id: HashMap<RowId, usize> = buildings
        .iter()
        .enumerate()
        .map(|(at, building)| (building.id, at))
        .collect();
    Rows {
        buildings,
        by_id,
        settlements,
    }
}

/// Why no house stands on `lot`, built as `row`, if none does.
fn refused(lot: &Lot, row: &BuildingRow) -> Option<Unsupported> {
    row.facing(lot.facing).err().cloned()
}

/// A pit's or a ramp's depth, in levels; the bake refuses one without.
fn levels(depth: Option<i32>) -> u8 {
    depth.unwrap_or(1).clamp(1, u8::MAX as i32) as u8
}

fn side(side: i32) -> Side {
    match LayoutSide::try_from(side) {
        Ok(LayoutSide::North) => Side::North,
        Ok(LayoutSide::East) => Side::East,
        Ok(LayoutSide::West) => Side::West,
        _ => Side::South,
    }
}

/// A row's layout as a [`Plan`], borrowing from the decoded registry, which
/// lives as long as the process.
fn plan(layout: &'static BuildingLayout) -> Result<Plan, Unsupported> {
    let roof = layout.roof.unwrap_or_default();
    let ridge = |axis: i32| match RidgeAxis::try_from(axis) {
        Ok(RidgeAxis::Y) => Ridge::NorthSouth,
        _ => Ridge::EastWest,
    };
    let material = |material: i32| Roofing::of(material).map(Roofing::kit);
    let flat = RoofShape::try_from(roof.shape) == Ok(RoofShape::Flat);
    let cover = match RoofShape::try_from(roof.shape) {
        _ if !layout.roof_sections.is_empty() => {
            let sections = layout
                .roof_sections
                .iter()
                .map(|section| {
                    let shape = match RoofShape::try_from(section.shape) {
                        Ok(RoofShape::Gable) => {
                            Shape::Gable(ridge(section.ridge.unwrap_or_default()))
                        }
                        Ok(RoofShape::Lean) => {
                            Shape::Lean(self::side(section.face.unwrap_or_default()))
                        }
                        Ok(RoofShape::Spire) => Shape::Spire,
                        other => return Err(Unsupported::Shape(other.unwrap_or_default())),
                    };
                    Ok(Section {
                        shape,
                        material: material(section.material)?,
                        low: IVec2::new(section.x, section.y),
                        size: IVec2::new(section.w, section.d),
                        storey: section.storey as u8,
                    })
                })
                .collect::<Result<Vec<_>, _>>()?;
            Cover::Sections(sections.leak())
        }
        Ok(RoofShape::Gable | RoofShape::Unspecified) => Cover::Gable,
        Ok(RoofShape::Flat) => Cover::Flat,
        other => return Err(Unsupported::Shape(other.unwrap_or_default())),
    };
    let material = match flat {
        true => "",
        false => material(roof.material)?,
    };
    let ridge = ridge(roof.ridge);
    let rooms = layout
        .rooms
        .iter()
        .map(|room| {
            let purpose = match RoomPurpose::try_from(room.purpose) {
                Ok(RoomPurpose::Living) => Purpose::Living,
                Ok(RoomPurpose::Kitchen) => Purpose::Kitchen,
                Ok(RoomPurpose::Bedroom) => Purpose::Bedroom,
                Ok(RoomPurpose::Passage) => Purpose::Passage,
                Ok(RoomPurpose::Shop) => Purpose::Shop,
                Ok(RoomPurpose::Work) => Purpose::Work,
                Ok(RoomPurpose::Nave) => Purpose::Nave,
                Ok(RoomPurpose::Store) => Purpose::Store,
                Ok(RoomPurpose::Walk) => Purpose::Walk,
                other => return Err(Unsupported::Purpose(other.unwrap_or_default())),
            };
            Ok(
                Room::new(room.storey as u8, purpose, room.x, room.y, room.w, room.d)
                    .through(room.height.unwrap_or(1) as u8)
                    .cramped(room.lore.is_some())
                    .tending(room.name.as_deref() == Some(TENDS_IN)),
            )
        })
        .collect::<Result<Vec<_>, _>>()?;
    let openings = layout
        .openings
        .iter()
        .map(|opening| {
            let gap = match EdgeGap::try_from(opening.gap) {
                Ok(EdgeGap::Door) => Gap::Door,
                Ok(EdgeGap::Window) => Gap::Window,
                Ok(EdgeGap::ShopWindow) => Gap::Shop,
                Ok(EdgeGap::Lancet) => Gap::Lancet,
                Ok(EdgeGap::OpenBay) => Gap::Open,
                Ok(EdgeGap::DoubleDoor) => Gap::DoubleDoor,
                Ok(EdgeGap::Arch) => Gap::Arch,
                Ok(EdgeGap::Slit) => Gap::Slit,
                Ok(EdgeGap::GreatArch) => Gap::GreatArch,
                other => return Err(Unsupported::Gap(other.unwrap_or_default())),
            };
            Ok(Opening {
                storey: opening.storey as u8,
                tile: IVec2::new(opening.x, opening.y),
                side: side(opening.side),
                gap,
                onto_walk: opening.onto_walk == Some(true),
                onto_dock: opening.onto_dock == Some(true),
            })
        })
        .collect::<Result<Vec<_>, _>>()?;
    let outside: Vec<Outside> = layout
        .outside
        .iter()
        .map(|piece| Outside {
            piece: piece.piece.as_str(),
            at: Vec2::new(piece.x, piece.y),
            up: piece.z,
        })
        .collect();
    let stairs: Vec<Stair> = layout
        .stairs
        .iter()
        .map(|stair| Stair {
            from: stair.from as u8,
            foot: IVec2::new(stair.x, stair.y),
            climbs: side(stair.climbs),
            wide: stair.wide.unwrap_or(1),
        })
        .collect();
    let walls: Vec<&'static str> = layout
        .walls
        .iter()
        .map(|wall| Walls::of(*wall).kit())
        .collect();
    let furnish: Vec<Furnish> = layout
        .furnish
        .iter()
        .map(|piece| Furnish {
            storey: piece.storey as u8,
            piece: piece.piece.as_str(),
            tile: IVec2::new(piece.x, piece.y),
        })
        .collect();
    // Leaked, a row's worth, each time `ROWS` is built -- once, or twice when
    // two threads race to it: what a `Plan` holds is `'static` by type, as the
    // consts it stands in for are.
    Ok(Plan {
        rooms: rooms.leak(),
        openings: openings.leak(),
        stairs: stairs.leak(),
        walls: walls.leak(),
        roof: material,
        ridge,
        furnish: furnish.leak(),
        outside: outside.leak(),
        cover,
        facing: Side::South,
    })
}

/// Every walk-in building row, in ref order.
pub fn buildings() -> &'static [BuildingRow] {
    &rows().buildings
}

/// The building row `id`.
///
/// Panics on an id no row has: the registry is baked and its lots are checked
/// against its buildings at the bake, so a miss is a typo in code.
pub fn building(id: RowId) -> &'static BuildingRow {
    find(id).unwrap_or_else(|| panic!("docs/mapdb has no building {id:?}"))
}

/// The building row `id`, if there is one: for an id that came from a swap
/// rather than a baked lot.
pub fn find(id: RowId) -> Option<&'static BuildingRow> {
    let rows = rows();
    rows.by_id.get(&id).map(|&at| &rows.buildings[at])
}

/// How far below the ground the `corner` (0 or 1 across, 0 or 1 up) of
/// `tile` is dug, in tiles of height: nought where no settlement digs. What
/// both ends stand a body on and the client lays the ground's mesh at, so the
/// rim of a pit is a wall in the one and the other.
pub fn dug_corner(tile: IVec2, corner: IVec2) -> f32 {
    dug_index()
        .get(&tile)
        .and_then(|&(row, ground)| settlements()[row].grounds[ground].dug_corner(tile, corner))
        .unwrap_or(0.0)
}

/// [`dug_corner`] at a point, in world tiles, between its tile's corners.
pub fn dug(at: Vec2) -> f32 {
    let tile = at.floor().as_ivec2();
    if !dug_index().contains_key(&tile) {
        return 0.0;
    }
    let f = at - at.floor();
    let c = |x, y| dug_corner(tile, IVec2::new(x, y));
    let south = c(0, 0) + (c(1, 0) - c(0, 0)) * f.x;
    let north = c(0, 1) + (c(1, 1) - c(0, 1)) * f.x;
    south + (north - south) * f.y
}

/// Every dug tile, and the settlement and ground it is dug in.
fn dug_index() -> &'static HashMap<IVec2, (usize, usize)> {
    static DUG: OnceBox<HashMap<IVec2, (usize, usize)>> = OnceBox::new();
    DUG.get_or_init(|| {
        let mut index = HashMap::new();
        for (row, settlement) in settlements().iter().enumerate() {
            for (at, ground) in settlement.grounds.iter().enumerate() {
                if ground.dug() {
                    for tile in ground.tiles() {
                        index.insert(tile, (row, at));
                    }
                }
            }
        }
        Box::new(index)
    })
}

/// Every settlement, in ref order.
pub fn settlements() -> &'static [SettlementRow] {
    &rows().settlements
}

/// A lot a house stands on.
#[derive(Clone, Copy)]
pub struct Standing {
    /// Which house: numbered from nought in settlement then lot order, over
    /// the lots that stand in the rows, so the same on both ends; see
    /// [`crate::estate`] for one a change raised.
    pub house: u16,
    /// The settlement it is in.
    pub settlement: &'static SettlementRow,
    /// The lot, as it stands.
    pub lot: &'static Lot,
    /// Which lot it is.
    pub at: LotRef,
    /// The row it is built as.
    pub building: &'static BuildingRow,
    /// What it is raised from.
    pub plan: &'static Plan,
}

/// Every lot a house stands on, as the estate this thread reads has them:
/// those whose row converts to a [`Plan`], turned to the lot's facing. The
/// rest of the rows' lots are [`unbuilt`].
pub fn standing() -> impl Iterator<Item = Standing> {
    let all = crate::estate::current().standing_shared();
    (0..all.len()).map(move |at| all[at])
}

/// Every lot of the rows no house stands on yet, and why.
pub fn unbuilt() -> impl Iterator<Item = (&'static SettlementRow, &'static Lot, Unsupported)> {
    settlements().iter().flat_map(|settlement| {
        settlement.lots.iter().filter_map(move |lot| {
            let why = refused(lot, building(lot.building))?;
            Some((settlement, lot, why))
        })
    })
}

#[cfg(feature = "bevy")]
pub use ecs::*;

#[cfg(feature = "bevy")]
mod ecs {
    use bevy_ecs::prelude::*;
    use bevy_math::IVec2;

    use super::{RowId, Service, SettlementRow, Side, Standing, settlements};
    use crate::estate::{self, LotRef, Style, Town};

    /// A settlement, on its own entity.
    #[derive(Component, Debug, Clone, Copy, PartialEq, Eq)]
    pub struct Settlement {
        /// Its row.
        pub id: RowId,
        /// Which town it is to the estate: its row, or its region.
        pub town: Town,
        /// The world tile of its south-west reach.
        pub origin: IVec2,
        /// Tiles across and deep.
        pub extent: IVec2,
        /// Whether a curtain wall runs round it.
        pub walled: bool,
        /// The style its buildings are raised in over their rows'.
        pub style: Style,
    }

    impl Settlement {
        /// `row` as `town`, in the style the estate this thread reads gives it.
        pub fn of(row: &SettlementRow, town: Town) -> Settlement {
            Settlement {
                id: row.id,
                town,
                origin: row.origin,
                extent: row.extent,
                walled: row.walled,
                style: estate::current().style(town),
            }
        }

        /// As [`SettlementRow::within`].
        pub fn within(&self, tile: IVec2) -> bool {
            crate::landmarks::reaches(self.origin, self.extent, tile)
        }
    }

    /// A building on a lot, on its own entity.
    #[derive(Component, Debug, Clone, Copy, PartialEq, Eq)]
    pub struct Building {
        /// The layout row it is built as.
        pub id: RowId,
        /// Which house: the same as its `House::id`.
        pub house: u16,
        /// The lot it stands on.
        pub lot: LotRef,
        /// The world tile its turned plan's south-west inside tile stands on.
        pub corner: IVec2,
        /// Tiles across and deep, as it stands: its row's, across and deep
        /// swapped for a quarter turn.
        pub size: IVec2,
        /// How many storeys.
        pub storeys: u8,
        /// Which way its plan's south side faces.
        pub facing: Side,
        /// The style it is raised in over its row's, its settlement's under
        /// its own.
        pub style: Style,
    }

    impl Building {
        /// The building `house` stands as, on `lot` and in `style`.
        pub fn of(house: &Standing, style: Style) -> Building {
            Building {
                id: house.building.id,
                house: house.house,
                lot: house.at,
                corner: house.lot.corner,
                size: house.plan.size(),
                storeys: house.plan.storeys(),
                facing: house.lot.facing,
                style,
            }
        }
    }

    /// What a building offers, from its row.
    #[derive(Component, Debug, Clone, PartialEq, Eq)]
    pub struct Services(pub Vec<Service>);

    /// The settlement a building stands in.
    #[derive(Component, Debug, PartialEq, Eq)]
    #[relationship(relationship_target = Buildings)]
    pub struct InSettlement(pub Entity);

    /// The buildings standing in a settlement.
    #[derive(Component, Debug, Default, PartialEq, Eq)]
    #[relationship_target(relationship = InSettlement)]
    pub struct Buildings(Vec<Entity>);

    impl Buildings {
        /// Each building's entity.
        pub fn iter(&self) -> impl Iterator<Item = Entity> + '_ {
            self.0.iter().copied()
        }
    }

    /// Present once the rows have been spawned.
    #[derive(Resource)]
    struct Spawned;

    /// Puts every settlement, and every house standing in one, on an entity.
    /// Each end adds this at `Startup`, and a host has both in one `World`:
    /// exclusive, so a second copy sees the first one's mark.
    pub fn spawn(world: &mut World) {
        if world.contains_resource::<Spawned>() {
            return;
        }
        world.insert_resource(Spawned);
        let estate = estate::current();
        let placed: Vec<(RowId, Entity)> = settlements()
            .iter()
            .map(|settlement| {
                let town = Town::Row(settlement.id);
                let entity = world.spawn(Settlement::of(settlement, town)).id();
                crate::streets::spawn_streets(world, &estate, town, entity);
                (settlement.id, entity)
            })
            .collect();
        for house in estate.standing() {
            let (_, settlement) = placed
                .iter()
                .find(|(id, _)| *id == house.settlement.id)
                .expect("a lot's settlement is spawned");
            let style = estate
                .stand(house.at)
                .map(|stand| stand.style)
                .unwrap_or_default()
                .over(estate.style(house.at.town));
            world.spawn((
                Building::of(house, style),
                Services(house.building.services.clone()),
                InSettlement(*settlement),
            ));
        }
        for (row, (_, settlement)) in settlements().iter().zip(&placed) {
            let house_of = |lot: &str| {
                estate
                    .standing()
                    .iter()
                    .find(|house| house.settlement.id == row.id && house.lot.id == lot)
                    .map(|house| house.house)
            };
            crate::farming::spawn_fields(world, &row.grounds, house_of, *settlement);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A pit four tiles square and a level deep, and a ramp down into it
    /// from the south.
    fn pit_site() -> SettlementRow {
        use kbve_proto::kbve::map::v1::{GroundArea, SettlementPlacement};
        let ground = |kind: GroundKind, x, y, w, d, span: Option<LayoutSide>| GroundArea {
            kind: kind as i32,
            x,
            y,
            w,
            d,
            span: span.map(|side| side as i32),
            depth: Some(1),
            ..Default::default()
        };
        SettlementRow::from_layout(
            RowId::of("a-pit"),
            "a-pit".to_string(),
            "A pit".to_string(),
            &SettlementLayout {
                placement: Some(SettlementPlacement::default()),
                width: 10,
                depth: 10,
                grounds: vec![
                    ground(GroundKind::Pit, 2, 4, 4, 4, None),
                    ground(GroundKind::Ramp, 3, 1, 2, 3, Some(LayoutSide::North)),
                ],
                ..Default::default()
            },
        )
    }

    /// Water along the south of the site, a quay on its north bank, and a
    /// pier run out south from the quay over the water to a berth either
    /// side of it.
    fn harbour() -> SettlementRow {
        use kbve_proto::kbve::map::v1::{GroundArea, SettlementPlacement};
        let ground = |kind: GroundKind, x, y, w, d, span: Option<LayoutSide>| GroundArea {
            kind: kind as i32,
            x,
            y,
            w,
            d,
            span: span.map(|side| side as i32),
            ..Default::default()
        };
        SettlementRow::from_layout(
            RowId::of("a-harbour"),
            "a-harbour".to_string(),
            "A harbour".to_string(),
            &SettlementLayout {
                placement: Some(SettlementPlacement::default()),
                width: 60,
                depth: 40,
                grounds: vec![
                    ground(GroundKind::Water, 0, 0, 60, 30, None),
                    ground(GroundKind::Quay, 0, 30, 60, 6, None),
                    ground(GroundKind::Pier, 28, 4, 6, 26, Some(LayoutSide::South)),
                ],
                ..Default::default()
            },
        )
    }

    /// Whether a body `feet` tiles about stands clear of every one of `solids`.
    fn stands(solids: &[(Vec2, Vec2)], at: Vec2, feet: f32) -> bool {
        solids.iter().all(|(low, high)| {
            at.cmplt(*low - Vec2::splat(feet)).any() || at.cmpgt(*high + Vec2::splat(feet)).any()
        })
    }

    #[test]
    fn a_body_walks_the_quay_and_out_to_the_piers_end_over_water_that_stays_water() {
        let site = harbour();
        let solids = site.solids_in(&Estate::rows());
        let feet = 0.3;
        let walk = [
            Vec2::new(4.0, 33.0),
            Vec2::new(31.0, 33.0),
            Vec2::new(31.0, 4.5),
        ];
        for leg in walk.windows(2) {
            for k in 0..=100 {
                let at = leg[0].lerp(leg[1], k as f32 / 100.0);
                assert!(stands(&solids, at, feet), "a body is kept off {at}");
            }
        }
        assert!(
            !stands(&solids, Vec2::new(26.5, 15.5), feet),
            "the water beside it"
        );
        assert!(!stands(&solids, Vec2::new(31.0, 3.5), feet), "past its end");
        for tile in [IVec2::new(28, 4), IVec2::new(33, 29)] {
            assert!(
                site.wet(tile) && site.footway(tile),
                "{tile} is water under a deck"
            );
        }
        let laid = site.laid_up_in(&Estate::rows());
        let at = |piece: &str, tile: IVec2| {
            laid.iter()
                .any(|(name, on, _)| *name == piece && on.floor().as_ivec2() == tile)
        };
        assert!(at("water", IVec2::new(28, 15)) && at("pier_deck_y", IVec2::new(28, 15)));
        assert!(
            at("pier_end_x", IVec2::new(31, 4)),
            "a ladder down from its end"
        );
        assert!(laid.iter().any(|(name, ..)| *name == "pier_pile"));
        assert!(at("quay_flags", IVec2::new(10, 31)));
        assert!(at("quay_face_x", IVec2::new(10, 30)) && at("quay_cope_x", IVec2::new(10, 30)));
        assert!(
            !at("quay_cope_x", IVec2::new(28, 30)),
            "no coping proud of the pier's deck"
        );
        assert!(!laid.iter().any(|(name, ..)| name.starts_with("bank_")));
    }

    #[test]
    fn a_wagon_drives_the_quay_and_is_kept_off_the_pier() {
        use crate::transport::cart::{self, CartId, CartPose, Kind};
        let site = harbour();
        let solids = site.solids_in(&Estate::rows());
        let tile = crate::TILE_SIZE as f32;
        let kind = Kind::Wagon;
        // Pulled from `from` to `to`: whether its shafts got there, and
        // whether it was ever on the pier.
        let drive = |from: Vec2, to: Vec2, footway: bool| {
            // cart::solid's own rule, on this row: what a body is kept off,
            // and its piers.
            let solid = |at: Vec2| {
                let at = at / tile;
                !stands(&solids, at, 0.0) || footway && site.footway(at.floor().as_ivec2())
            };
            let toward = (to - from).normalize();
            let mut pose = CartPose {
                cart: CartId(0),
                at: from * tile - toward * kind.reach(),
                heading: toward.to_angle(),
                held_by: None,
            };
            let mut on_the_pier = false;
            for k in 1..=200 {
                let hands = from.lerp(to, k as f32 / 200.0) * tile;
                pose = cart::step(pose, hands, kind, solid);
                on_the_pier |= cart::footprint(pose, kind)
                    .iter()
                    .any(|at| site.footway((*at / tile).floor().as_ivec2()));
            }
            let there = cart::shafts_end(pose, kind).distance(to * tile) < cart::SLIPS_AT;
            (there, on_the_pier)
        };
        let (quay, pier) = (Vec2::new(4.0, 33.0), Vec2::new(31.0, 33.0));
        assert_eq!(
            drive(quay, Vec2::new(56.0, 33.0), true),
            (true, false),
            "down the quay"
        );
        let out = Vec2::new(31.0, 10.0);
        assert_eq!(drive(pier, out, true), (false, false), "kept off the pier");
        assert_eq!(
            drive(pier, out, false),
            (true, true),
            "a pier is wide enough for a wagon"
        );
    }

    #[test]
    fn a_pinnace_berths_in_clear_water_alongside_a_quay_or_a_pier() {
        let site = harbour();
        let berths = |low: IVec2, along_x: bool| site.berths_on(low, along_x, |_| true, |_| true);
        assert!(berths(IVec2::new(2, 24), true), "alongside the quay");
        assert!(berths(IVec2::new(22, 6), false), "alongside the pier");
        assert!(
            !site.berths_on(IVec2::new(22, 6), false, |_| true, |_| false),
            "shallow at both ends"
        );
        assert!(!berths(IVec2::new(20, 24), true), "the pier stands in it");
        assert!(!berths(IVec2::new(2, 10), true), "out in the stream");
        assert!(!berths(IVec2::new(2, 27), true), "half ashore");
    }

    /// Whether a wall stands across the middle of the edge from `a` to `b`.
    fn walled(walls: &[(Vec2, Vec2)], a: IVec2, b: IVec2) -> bool {
        let middle = (a.as_vec2() + b.as_vec2()) / 2.0;
        walls
            .iter()
            .any(|(low, high)| middle.cmpge(*low).all() && middle.cmple(*high).all())
    }

    #[test]
    fn a_pit_is_dug_its_depth_down_and_a_ramp_slopes_down_to_it() {
        let site = pit_site();
        let (pit, ramp) = (&site.grounds[0], &site.grounds[1]);
        let floor = crate::height::LEVEL_RISE as f32;
        assert_eq!(pit.dug_corner(IVec2::new(3, 5), IVec2::ONE), Some(floor));
        assert_eq!(
            ramp.dug_corner(IVec2::new(3, 1), IVec2::ZERO),
            Some(0.0),
            "level with the ground at its head"
        );
        assert_eq!(
            ramp.dug_corner(IVec2::new(3, 3), IVec2::Y),
            Some(floor),
            "level with the floor at its foot"
        );
        assert_eq!(pit.dug_corner(IVec2::new(9, 9), IVec2::ZERO), None);
    }

    #[test]
    fn a_pit_is_walled_but_where_its_ramp_meets_it() {
        let walls = pit_site().dug_walls();
        let edge = |x0, y0, x1, y1| walled(&walls, IVec2::new(x0, y0), IVec2::new(x1, y1));
        assert!(edge(2, 4, 3, 4), "the pit's rim beside the ramp");
        assert!(edge(6, 5, 6, 6), "the pit's east rim");
        assert!(!edge(3, 4, 4, 4), "the ramp's foot opens onto the floor");
        assert!(!edge(3, 1, 4, 1), "the ramp's head opens onto the ground");
        assert!(edge(3, 2, 3, 3), "the ramp's west side");
        assert!(!edge(4, 5, 4, 6), "nothing across the floor");
    }

    fn row(slug: &str) -> &'static BuildingRow {
        building(RowId::of(slug))
    }

    /// The ground as it was laid before its ways stood on their own: every
    /// rectangle tile by tile, a gutter down the middle of its long way.
    fn laid_as_rectangles(settlement: &SettlementRow) -> Vec<(String, Vec2, f32)> {
        let middle = |tile: IVec2| tile.as_vec2() + Vec2::splat(0.5);
        let built = Estate::rows().footprints(settlement);
        let mut laid: Vec<(String, Vec2, f32)> = Vec::new();
        for ground in &settlement.grounds {
            let gutter = match ground.size.x >= ground.size.y {
                true => (1, ground.size.y / 2, "street_gutter_x"),
                false => (0, ground.size.x / 2, "street_gutter_y"),
            };
            for y in 0..ground.size.y {
                for x in 0..ground.size.x {
                    let tile = ground.low + IVec2::new(x, y);
                    if settlement.built_on(&built, tile) {
                        continue;
                    }
                    let piece = match ground.kind {
                        Lay::Paving => "cobble",
                        Lay::Garden => "garden",
                        Lay::Street if [x, y][gutter.0] == gutter.1 => gutter.2,
                        Lay::Street => "street",
                        Lay::Water => "water",
                        Lay::Bridge(_) => deck_piece(ground),
                        Lay::Pit(_) | Lay::Ramp(..) => "cobble",
                        Lay::Quay => "quay_flags",
                        Lay::Pier(span) => pier_deck(span),
                        Lay::Lane | Lay::Alley | Lay::Grass => continue,
                    };
                    let up = match ground.kind {
                        Lay::Water => -RIVER,
                        Lay::Bridge(_) => {
                            deck_of(ground).map_or(0.0, |span| span.height_at(middle(tile)))
                        }
                        _ => 0.0,
                    };
                    laid.push((piece.to_string(), middle(tile), up));
                }
            }
            if let Lay::Bridge(span) = ground.kind {
                laid.extend(
                    bridge(ground, span)
                        .into_iter()
                        .map(|(p, at, up)| (p.to_string(), at, up)),
                );
            }
            if let Lay::Pier(span) = ground.kind {
                laid.extend(
                    pier(ground, span)
                        .into_iter()
                        .map(|(p, at, up)| (p.to_string(), at, up)),
                );
            }
            if let Some(gates) = &ground.fence {
                laid.extend(
                    fence(ground, gates)
                        .into_iter()
                        .map(|(p, at)| (p.to_string(), at, 0.0)),
                );
            }
        }
        laid.extend(
            settlement
                .banks(
                    &settlement
                        .grounds
                        .iter()
                        .filter_map(deck_of)
                        .flat_map(crate::bridge::Span::abutments)
                        .collect::<Vec<_>>(),
                )
                .into_iter()
                .map(|(p, at, up)| (p.to_string(), at, up)),
        );
        laid.extend(
            settlement
                .props
                .iter()
                .map(|prop| (prop.piece.clone(), prop.at, prop.up)),
        );
        laid
    }

    /// With nothing swapped, the ground laid from a settlement's ways is the
    /// ground its rectangles laid, piece for piece and in the same order,
    /// and every tile is covered and trodden as it was.
    #[test]
    fn ways_seeded_from_the_rows_lay_the_ground_tile_for_tile() {
        let generated: Vec<std::sync::Arc<crate::generated::Place>> =
            crate::settle_gen::sites_near(IVec2::ZERO, 2)
                .into_iter()
                .filter_map(|site| crate::generated::place(site.seed))
                .take(6)
                .collect();
        assert!(!generated.is_empty());
        let rows = settlements()
            .iter()
            .chain(generated.iter().map(|place| &place.row));
        crate::estate::scoped(Estate::rows(), || {
            for settlement in rows {
                let now: Vec<(String, Vec2, f32)> = settlement
                    .laid_up_in(&Estate::rows())
                    .into_iter()
                    .map(|(p, at, up)| (p.to_string(), at, up))
                    .collect();
                assert_eq!(now, laid_as_rectangles(settlement), "{}", settlement.slug);
                let (low, high) = (
                    settlement.origin - IVec2::ONE,
                    settlement.origin + settlement.extent + IVec2::ONE,
                );
                for y in low.y..high.y {
                    for x in low.x..high.x {
                        let tile = IVec2::new(x, y);
                        let rect = |ground: &Ground| {
                            tile.cmpge(ground.low).all()
                                && tile.cmplt(ground.low + ground.size).all()
                        };
                        let covered = settlement.within(tile)
                            && (settlement.grounds.iter().any(rect)
                                || settlement.walls.iter().any(|wall| wall.holds(tile))
                                || settlement
                                    .props
                                    .iter()
                                    .any(|prop| prop.at.floor().as_ivec2() == tile));
                        let trodden = settlement.within(tile)
                            && (settlement.walls.iter().any(|wall| wall.holds(tile))
                                || settlement.grounds.iter().any(|ground| {
                                    !matches!(ground.kind, Lay::Grass | Lay::Garden) && rect(ground)
                                }));
                        assert_eq!(
                            settlement.covers(tile),
                            covered,
                            "{} {tile}",
                            settlement.slug
                        );
                        assert_eq!(
                            settlement.trodden(tile),
                            trodden,
                            "{} {tile}",
                            settlement.slug
                        );
                    }
                }
            }
        });
    }

    #[test]
    fn every_building_row_converts_to_a_plan() {
        for row in buildings() {
            assert_eq!(row.plan().err(), None, "{}", row.slug);
        }
        let tower = row("tower").plan().unwrap();
        assert_eq!(tower.cover, Cover::Flat);
        assert_eq!(tower.storeys(), 4);
        assert!(tower.openings.iter().any(|opening| opening.onto_walk));
        let cathedral = row("cathedral").plan().unwrap();
        assert!(matches!(cathedral.cover, Cover::Sections(sections) if sections.len() == 4));
        assert!(cathedral.rooms.iter().any(|room| room.height == 3));
        assert_eq!(cathedral.storeys(), 5);
        assert!(
            row("gatehouse")
                .plan()
                .unwrap()
                .openings
                .iter()
                .any(|opening| opening.gap == Gap::GreatArch)
        );
        let bakery = row("bakery").plan().unwrap();
        assert_eq!((bakery.roof, bakery.ridge), ("thatch", Ridge::NorthSouth));
        let chapel = row("chapel").plan().unwrap();
        assert_eq!(chapel.roof, "slate");
        assert!(chapel.outside.iter().any(|piece| piece.piece == "bellcote"));
        let smithy = row("smithy").plan().unwrap();
        assert!(
            smithy
                .openings
                .iter()
                .any(|opening| opening.gap == Gap::Open)
        );
    }

    /// The three houses keep the ids they had as consts, and the village's
    /// lots stand after them in the row's order.
    #[test]
    fn long_field_raises_every_house_on_its_lots() {
        let field = |slug: &str| slug == "long-field-village";
        let stood: Vec<(&str, IVec2, u16)> = standing()
            .filter(|house| field(&house.settlement.slug))
            .map(|house| (house.building.slug.as_str(), house.lot.corner, house.house))
            .collect();
        assert_eq!(
            stood,
            [
                ("cottage", IVec2::new(-37, 5), 0),
                ("townhouse", IVec2::new(-19, 36), 1),
                ("inn", IVec2::new(-30, 22), 2),
                ("general-store", IVec2::new(-14, 5), 3),
                ("bakery", IVec2::new(-37, 21), 4),
                ("bothy", IVec2::new(-37, 37), 5),
                ("chapel", IVec2::new(-43, 51), 6),
                ("hall-house", IVec2::new(-26, 52), 7),
                ("timber-townhouse", IVec2::new(-14, 52), 8),
                ("smithy", IVec2::new(-2, 52), 9),
                ("bothy", IVec2::new(-51, 51), 10),
                ("farmhouse", IVec2::new(-51, 35), 11),
                ("mill", IVec2::new(-5, 17), 12),
            ]
        );
        let waiting: Vec<&str> = unbuilt()
            .filter(|(settlement, ..)| field(&settlement.slug))
            .map(|(_, lot, _)| lot.id.as_str())
            .collect();
        assert!(waiting.is_empty(), "{waiting:?}");
    }

    /// Every lot of a walled city stands, its terraces and all.
    #[test]
    fn a_walled_city_stands_whole() {
        let city = rareford();
        assert!(city.walled);
        assert_eq!(city.walls.len(), 26);
        assert_eq!(city.lots.len(), 94);
        for lot in &city.lots {
            assert!(
                standing().any(|house| std::ptr::eq(house.lot, lot)),
                "{}",
                lot.id
            );
        }
        assert!(unbuilt().next().is_none());
    }

    /// A body in Rare Port's basin beside its East Quay swims, is kept off
    /// the quay's face, climbs out by the nearest steps, and goes back down
    /// them into the water: by the walk rule both ends move a body by.
    #[test]
    fn a_swimmer_in_the_basin_climbs_out_by_the_steps_and_back_down() {
        use crate::chunk::TILE_SIZE;
        const FEET: f32 = 3.5;
        let port = settlements()
            .iter()
            .find(|settlement| settlement.slug == "rare-port")
            .expect("no Rare Port");
        let tile = |x: f32, y: f32| port.origin.as_vec2() + Vec2::new(x, y);
        let world = |at: Vec2| at * TILE_SIZE as f32;
        let walk = |from: Vec2, to: Vec2| {
            let (mut at, goal) = (world(from), world(to));
            let now = crate::WorldTime::default();
            let storey = crate::structures::Storey::GROUND;
            for _ in 0..2000 {
                let way = (goal - at).clamp_length_max(1.0);
                if way.length() < 0.01 {
                    break;
                }
                let slid = crate::height::slide(at, way, FEET);
                at = crate::structures::step_on(at, slid, storey, FEET, now).0;
            }
            at / TILE_SIZE as f32
        };
        // Beside the East Quay, and off the East Pier's end.
        for (swimming, ashore) in [
            (tile(206.5, 75.5), tile(195.5, 75.5)),
            (tile(213.5, 107.5), tile(213.5, 113.0)),
        ] {
            assert!(swum(swimming.floor().as_ivec2()), "the basin is swum");
            assert!(crate::height::walkable(swimming.floor().as_ivec2()));
            let at_the_face = walk(swimming, ashore);
            assert!(
                swum(at_the_face.floor().as_ivec2()),
                "climbed the face at {at_the_face}"
            );
            let (out, up) = port
                .ways_out()
                .into_iter()
                .min_by(|a, b| {
                    a.0.distance_squared(swimming)
                        .total_cmp(&b.0.distance_squared(swimming))
                })
                .expect("no way out");
            let below = out - up.as_vec2() * 1.5;
            let above = out + up.as_vec2() * 1.5;
            let landed = walk(walk(swimming, below), above);
            assert!(
                landed.distance(above) < 0.3 && !swum(landed.floor().as_ivec2()),
                "out at {out}: on {landed}"
            );
            let back = walk(landed, below);
            assert!(
                back.distance(below) < 0.3 && swum(back.floor().as_ivec2()),
                "back down to {back}"
            );
        }
    }

    /// The router keeps to the harbour walls the walk rule does: from Rare
    /// Port's basin beside the East Quay the straight line ashore is blocked,
    /// and the way the router lays leaves the water only up a way out.
    #[test]
    fn a_route_out_of_the_basin_goes_by_a_way_out() {
        use crate::chunk::TILE_SIZE;
        use crate::route::{Field, ROUTE_CAP, Unknown, Walker, blocked, passable};
        let port = settlements()
            .iter()
            .find(|settlement| settlement.slug == "rare-port")
            .expect("no Rare Port");
        let tile = |x: f32, y: f32| (port.origin.as_vec2() + Vec2::new(x, y)).floor().as_ivec2();
        let middle = |tile: IVec2| (tile.as_vec2() + Vec2::splat(0.5)) * TILE_SIZE as f32;
        let (swimming, ashore) = (tile(206.5, 75.5), tile(195.5, 75.5));
        assert!(swum(swimming) && !swum(ashore));
        assert!(
            blocked(middle(swimming), middle(ashore), &Unknown),
            "the straight line up the quay's face was taken as clear"
        );

        let field = Field::spread(ashore, ROUTE_CAP, &Unknown);
        let ways = port.ways_out();
        let mut here = swimming;
        let mut climbed = None;
        for _ in 0..400 {
            if here == ashore {
                break;
            }
            let next = [
                IVec2::X,
                -IVec2::X,
                IVec2::Y,
                -IVec2::Y,
                IVec2::ONE,
                -IVec2::ONE,
                IVec2::new(1, -1),
                IVec2::new(-1, 1),
            ]
            .into_iter()
            .filter(|way| passable(here, *way, Walker::Folk))
            .filter_map(|way| Some((here + way, field.reach(middle(here + way))?)))
            .min_by_key(|(_, cost)| *cost)
            .map(|(next, _)| next)
            .expect("the route stopped in the water");
            if swum(here) && !swum(next) {
                climbed = Some((here, next));
            }
            here = next;
        }
        assert_eq!(here, ashore, "never got ashore");
        let (wet, dry) = climbed.expect("never left the water");
        let edge = (wet.as_vec2() + dry.as_vec2()) / 2.0 + Vec2::splat(0.5);
        assert!(
            ways.iter().any(|(at, _)| at.distance(edge) < 1.0),
            "climbed out at {edge}, which is no way out"
        );
    }

    /// Rare Port stands on its harbour: a pinnace berths beside its piers,
    /// out to where the sea is deep, the airship's tower is one of its lots,
    /// and each of its gatehouses drops a portcullis.
    #[test]
    fn rare_port_stands_on_its_harbour() {
        let port = settlements()
            .iter()
            .find(|settlement| settlement.slug == "rare-port")
            .expect("no Rare Port");
        assert!(port.walled);
        let at = |x: i32, y: i32| port.origin + IVec2::new(x, y);
        for (low, along_x, beside) in [
            (at(131, 214), false, "the Long Pier"),
            (at(202, 116), true, "the East Pier"),
        ] {
            assert!(port.berths(low, along_x), "no berth by {beside}");
        }
        let towers = port
            .lots
            .iter()
            .filter(|lot| {
                building(lot.building)
                    .slug
                    .starts_with(crate::transport::airship::DOCK_TOWER)
            })
            .count();
        assert_eq!(towers, 1);
        assert!(
            crate::transport::airship::docks()
                .iter()
                .any(|dock| dock.row == "rare-port" && dock.city),
            "Rare Port's tower is no city's dock"
        );
        let gatehouses: Vec<u16> = standing()
            .filter(|house| std::ptr::eq(house.settlement, port))
            .filter(|house| house.building.slug.contains("gatehouse"))
            .map(|house| house.house)
            .collect();
        assert_eq!(gatehouses.len(), 3, "the west, south and castle gates");
        for house in gatehouses {
            let portcullised = crate::great_doors::doors().iter().any(|door| {
                let crate::great_doors::Kind::Portcullis { house: hung, .. } = door.kind else {
                    return false;
                };
                door.town == port.id && hung == house
            });
            assert!(portcullised, "house {house} hangs no portcullis");
        }
    }

    fn rareford() -> &'static SettlementRow {
        settlements()
            .iter()
            .find(|settlement| settlement.slug == "rareford")
            .expect("no Rareford")
    }

    /// A curtain wall faces the country, and a castle's wall the town it is
    /// walled off from.
    #[test]
    fn a_wall_faces_out_of_what_it_walls_in() {
        let city = rareford();
        let faces = |name: &str| -> Vec<Side> {
            city.walls
                .iter()
                .filter(|wall| wall.name.as_deref() == Some(name))
                .map(|wall| wall.outward)
                .collect()
        };
        for (name, side) in [
            ("south wall", Side::South),
            ("north wall", Side::North),
            ("west wall", Side::West),
            ("east wall", Side::East),
        ] {
            let all = faces(name);
            assert!(
                !all.is_empty() && all.iter().all(|s| *s == side),
                "{name}: {all:?}"
            );
        }
        let castle: Vec<(bool, Side)> = city
            .walls
            .iter()
            .filter(|wall| wall.name.as_deref() == Some("castle wall"))
            .map(|wall| (wall.along_x, wall.outward))
            .collect();
        assert_eq!(
            castle,
            [
                (true, Side::South),
                (false, Side::East),
                (false, Side::East)
            ]
        );
        // Every run stands on storeys of its own and is walked on top.
        for wall in &city.walls {
            assert_eq!((wall.storeys, wall.walk), (2, true));
            assert_eq!(wall.size.min_element(), kbve_registry::site::WALL_THICK);
        }
    }

    /// A bank is cut where a bridge's abutment stands on it, and only there:
    /// the moat is coped either side of its drawbridge.
    #[test]
    fn a_bank_gives_way_to_an_abutment() {
        let city = rareford();
        let laid = city.laid_up();
        let abutments: Vec<Vec2> = crate::estate::current()
            .grounds(city)
            .iter()
            .filter_map(deck_of)
            .flat_map(crate::bridge::Span::abutments)
            .collect();
        assert!(abutments.len() >= 6, "the river, moat and ward bridges");
        let banks: Vec<Vec2> = laid
            .iter()
            .filter(|(piece, ..)| piece.starts_with("bank_") && *piece != "bank_corner")
            .map(|(_, at, _)| *at)
            .collect();
        for at in &abutments {
            assert!(
                !banks.iter().any(|bank| bank.distance(*at) < 0.1),
                "a bank under the abutment at {at}"
            );
        }
        let at = |x: f32, y: f32| city.origin.as_vec2() + Vec2::new(x, y);
        for (x, y) in [(174.0, 95.5), (174.0, 111.5), (169.0, 95.5), (169.0, 111.5)] {
            assert!(
                banks.iter().any(|bank| bank.distance(at(x, y)) < 0.1),
                "no bank beside the drawbridge at {x}, {y}"
            );
        }
    }

    /// The water is solid but where a bridge crosses it, and so are the
    /// walls, from the ground; a bridge's deck is laid over the water, and
    /// no ground is laid under a building.
    #[test]
    fn the_water_is_solid_but_where_a_bridge_crosses_it() {
        let city = rareford();
        let solids = city.solids();
        let solid = |tile: IVec2| {
            let middle = tile.as_vec2() + Vec2::splat(0.5);
            solids
                .iter()
                .any(|(low, high)| middle.cmpge(*low).all() && middle.cmplt(*high).all())
        };
        let at = |x: i32, y: i32| city.origin + IVec2::new(x, y);
        assert!(solid(at(24, 16)), "the river");
        assert!(!solid(at(92, 16)), "the river bridge");
        assert!(solid(at(171, 61)), "the east moat");
        assert!(!solid(at(171, 103)), "the moat bridge");
        assert!(solid(at(24, 30)), "the south wall");
        assert!(!solid(at(24, 38)), "Wall Street");
        assert!(city.covers(at(24, 30)) && city.covers(at(24, 16)));
        assert!(city.trodden(at(24, 38)) && city.trodden(at(24, 16)));
        assert!(
            city.trodden(at(24, 30)) && !city.trodden(at(105, 166)),
            "the close"
        );
        let laid = city.laid_up();
        let deck = laid
            .iter()
            .find(|(piece, ..)| *piece == "bridge_deck")
            .expect("no deck");
        assert_eq!(deck.2, 0.0);
        assert!(
            laid.iter()
                .any(|(piece, _, up)| *piece == "water" && *up == -RIVER)
        );
        assert!(laid.iter().any(|(piece, ..)| *piece == "bank_x"));
        assert!(
            laid.iter()
                .any(|(piece, ..)| piece.starts_with("bridge_arch_"))
        );
        // The bailey's cobbles stop at the keep's walls.
        let keep = city.lots.iter().find(|lot| lot.id == "keep").unwrap();
        let under = keep.corner.as_vec2() + Vec2::splat(1.5);
        assert!(!laid.iter().any(|(_, at, _)| *at == under));
    }

    /// Each of Long Field's buildings stands facing any way: its rooms and
    /// furniture all there, its footprint across and deep swapped for a
    /// quarter turn, and its way in turned with it to where a settlement
    /// laid out by [`crate::settle_gen`] expects its door.
    #[test]
    fn long_field_stands_at_every_facing() {
        use crate::settle_gen::{turned_side, turned_size, turned_tile};
        let field = settlements()
            .iter()
            .find(|settlement| settlement.slug == "long-field-village")
            .expect("no Long Field");
        for lot in &field.lots {
            let row = building(lot.building);
            let written = row.plan().unwrap();
            for facing in FACINGS {
                let turned = row.facing(facing).unwrap();
                let slug = &row.slug;
                assert_eq!(
                    turned.size(),
                    turned_size(written.size(), facing),
                    "{slug} {facing:?}"
                );
                assert_eq!(turned.storeys(), written.storeys(), "{slug} {facing:?}");
                assert_eq!(turned.rooms.len(), written.rooms.len());
                assert_eq!(turned.furnish.len(), written.furnish.len());
                assert_eq!(turned.stairs.len(), written.stairs.len());
                let (was, now) = (written.entrance().unwrap(), turned.entrance().unwrap());
                assert_eq!(now.side, turned_side(was.side, facing), "{slug} {facing:?}");
                assert_eq!(
                    now.tile,
                    turned_tile(was.tile, written.size(), facing),
                    "{slug} {facing:?}"
                );
                let ridge_turns = matches!(facing, Side::East | Side::West);
                assert_eq!(
                    turned.ridge != written.ridge,
                    ridge_turns,
                    "{slug} {facing:?}"
                );
            }
        }
    }

    #[test]
    fn long_field_keeps_trees_off_its_open_ground() {
        let field = settlements()
            .iter()
            .find(|settlement| settlement.slug == "long-field-village")
            .expect("no Long Field");
        let square = field
            .grounds
            .iter()
            .find(|ground| ground.kind == Lay::Paving)
            .expect("no square");
        assert!(
            square.holds(IVec2::new(-21, 8)),
            "the well is off the square"
        );
        assert!(field.props.iter().any(|prop| prop.piece == "well"));
        assert!(
            covers(IVec2::new(-21, 8)),
            "nothing keeps a tree off the well"
        );
        assert!(
            covers(IVec2::new(-40, 7)),
            "nothing keeps a tree off the garden"
        );
        assert!(
            !covers(IVec2::new(-60, 3)),
            "the village reaches past its site"
        );
    }

    #[test]
    fn every_lot_is_a_building_with_a_size() {
        for settlement in settlements() {
            for lot in &settlement.lots {
                let row = building(lot.building);
                assert!(
                    row.size.cmpgt(IVec2::ZERO).all(),
                    "{} has no size",
                    row.slug
                );
            }
        }
        assert!(row("inn").beds() > 0, "an inn with no beds");
    }

    #[cfg(feature = "bevy")]
    #[test]
    fn a_world_spawns_its_settlements_once_however_often_asked() {
        use bevy_ecs::prelude::*;

        let mut world = World::new();
        let mut schedule = Schedule::default();
        schedule.add_systems((spawn, spawn));
        schedule.run(&mut world);
        schedule.run(&mut world);

        let mut built = world.query::<(&Building, &Services, &InSettlement)>();
        assert_eq!(built.iter(&world).count(), standing().count());
        let mut settled = world.query::<(Entity, &Settlement, &Buildings)>();
        let (field, _, houses) = settled
            .iter(&world)
            .find(|(_, settlement, _)| settlement.id == RowId::of("long-field-village"))
            .expect("Long Field was not spawned");
        assert_eq!(houses.iter().count(), 13);
        let inn = built
            .iter(&world)
            .find(|(building, ..)| building.id == RowId::of("inn"))
            .expect("no inn");
        assert_eq!(inn.2.0, field);
        assert_eq!(inn.0.house, 2);
        assert!(inn.1.0.iter().any(|service| service.kind == Offer::Sleep));
    }
}
