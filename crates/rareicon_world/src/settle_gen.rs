//! Settlements laid out from the ground they stand on: a function of the site
//! alone, so every end lays the same village unsent. It makes the
//! [`SettlementLayout`] a `docs/mapdb` row bakes to, and [`check`] is the
//! bake's own.

use bevy_math::{IVec2, Vec2};
use kbve_proto::kbve::map::v1::{
    BuildingLayout, EdgeGap, FenceGate, GroundArea, GroundFence, GroundKind, GroundProp,
    LayoutSide, PlaceTier, PlacementMode, PlacementRegion, RoomPurpose, SettlementLayout,
    SettlementLot, SettlementPlacement, StreetWidth,
};
use kbve_registry::site::spacing::{DETACHED_GAP, LANE, MAIN_STREET, STREET, YARD};
use kbve_registry::site::{self, SiteFault, check_site};

use crate::built_index::BuiltIndex;
use crate::chunk::TILE_SIZE;
use crate::gates::{ARRIVE, POSTS};
use crate::height::{height, is_face, is_lip, walkable};
use crate::noise::hash;
use crate::settle::{self, Kind, node, region_of, road_at, under_gate};
use crate::settlement::{BuildingRow, Offer, buildings, settlements};
use crate::structures::Side;
use crate::terrain::{is_damp, is_water};
use crate::transport::airship::baked_docks;
use once_cell::race::OnceBox;

/// How big a place is.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Tier {
    /// A few houses on a lane.
    Hamlet,
    /// A street, a square, an inn.
    Village,
    /// A grid of lanes round a market.
    Town,
    /// A town grown a ring of wide streets.
    City,
}

impl Tier {
    /// Every tier, smallest first.
    pub const ALL: [Tier; 4] = [Tier::Hamlet, Tier::Village, Tier::Town, Tier::City];

    /// The tier a [`crate::settle`] node is built to, if anything is: a
    /// crossroads is not. `settle` has no cities; [`site_of`] makes some
    /// towns one.
    pub fn of(kind: Kind) -> Option<Tier> {
        match kind {
            Kind::Crossroads => None,
            Kind::Hamlet => Some(Tier::Hamlet),
            Kind::Village => Some(Tier::Village),
            Kind::Town => Some(Tier::Town),
        }
    }

    /// Tiles from the middle of the site to the edge of its streets.
    pub fn reach(self) -> i32 {
        self.shape().reach
    }

    /// Tiles from the middle of the site to the edge of all it takes: its
    /// streets and the fields round them.
    pub fn takes(self) -> i32 {
        self.shape().reach + self.shape().fields
    }

    /// The share of its households who work in the realm's capital at its
    /// door, and the tiles from the capital past which none do.
    pub fn commute(self) -> (f32, i32) {
        let shape = self.shape();
        (shape.commute_share as f32 / 100.0, shape.commute_reach)
    }

    /// The `docs/mapdb` row it is laid out by.
    pub fn slug(self) -> &'static str {
        match self {
            Tier::Hamlet => "tier-hamlet",
            Tier::Village => "tier-village",
            Tier::Town => "tier-town",
            Tier::City => "tier-city",
        }
    }

    /// What a place of this tier grows into: a hamlet a village, a village
    /// a town. A town is made a city by its roll, never by growing.
    pub fn grows_into(self) -> Option<Tier> {
        match self {
            Tier::Hamlet => Some(Tier::Village),
            Tier::Village => Some(Tier::Town),
            Tier::Town | Tier::City => None,
        }
    }

    /// What a place of this tier shrinks back to: a tier smaller.
    pub fn shrinks_into(self) -> Option<Tier> {
        match self {
            Tier::Hamlet => None,
            Tier::Village => Some(Tier::Hamlet),
            Tier::Town => Some(Tier::Village),
            Tier::City => Some(Tier::Town),
        }
    }

    fn shape(self) -> &'static Shape {
        static SHAPES: OnceBox<[Shape; 4]> = OnceBox::new();
        &SHAPES.get_or_init(|| Box::new(Tier::ALL.map(Shape::read)))[self as usize]
    }
}

/// What a building is for, as laying a place out needs to know it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Role {
    /// Lived in and nothing else.
    House,
    /// Meals and beds.
    Inn,
    /// Buying and selling.
    Store,
    /// Bread, sold.
    Bakery,
    /// Work, and nothing offered.
    Smithy,
    /// Mending.
    Chapel,
    /// A guild's hall.
    Guild,
    /// A covered market.
    Market,
    /// Where a town's watch sleeps, eats and is mended.
    Barracks,
    /// Where a city keeps its coin.
    Bank,
    /// What a city keeps in common.
    Storehouse,
    /// A house at the head of a field, where a plough is kept: laid out in
    /// the belt round a town, never on a street.
    Farm,
    /// Where a place's magi are trained, and muster.
    WizardTower,
    /// Hides cured on racks, and a tanner working them.
    Tannery,
    /// An inn with a stable bay, for whoever comes in off the road.
    CoachingInn,
    /// A friars' church and its infirmary.
    Friary,
    /// Grain ground to flour, for the bakery.
    Mill,
    /// Where a woodcutter fells from.
    Lodge,
    /// Where a miner digs from.
    MineHead,
    /// Beasts, their hides and their wool.
    Byre,
    /// Wool and flax woven into cloth.
    Weavery,
}

impl Role {
    /// The role a tier row names in what it wants.
    pub fn named(slug: &str) -> Option<Role> {
        ROLES
            .iter()
            .find(|(named, _)| *named == slug)
            .map(|(_, role)| *role)
    }

    /// The role a row plays, from what it offers and what it is built with;
    /// or from its ref, for the roles nothing tells apart. `None` for a row
    /// whose services and rooms say no one thing: a keep offers healing,
    /// food and beds and is no chapel, inn or bakery.
    pub fn of(row: &BuildingRow) -> Option<Role> {
        if let Some((_, role)) = NAMED.iter().find(|(slug, _)| *slug == row.slug) {
            return Some(*role);
        }
        if HAND_PLACED.contains(&row.slug.as_str()) {
            return None;
        }
        let has = |offer| row.offers(offer).is_some();
        let room = |purpose: RoomPurpose| {
            row.layout
                .rooms
                .iter()
                .any(|room| room.purpose == purpose as i32)
        };
        let piece = |name: &str| row.layout.furnish.iter().any(|it| it.piece == name);
        if row
            .services
            .iter()
            .any(|service| matches!(service.kind, Offer::Other(_)))
        {
            None
        } else if has(Offer::Bank) {
            Some(Role::Bank)
        } else if has(Offer::Healing) {
            room(RoomPurpose::Nave).then_some(Role::Chapel)
        } else if has(Offer::Food) && has(Offer::Sleep) {
            room(RoomPurpose::Kitchen).then_some(Role::Inn)
        } else if has(Offer::Food) {
            piece("oven").then_some(Role::Bakery)
        } else if has(Offer::Merchant) {
            Some(Role::Store)
        } else if has(Offer::Storage) && !has(Offer::Sleep) {
            Some(Role::Storehouse)
        } else if has(Offer::Sleep) && piece("plough") {
            Some(Role::Farm)
        } else if has(Offer::Sleep) {
            Some(Role::House)
        } else if row.services.is_empty() {
            piece("forge").then_some(Role::Smithy)
        } else {
            None
        }
    }

    /// Its name in a lot's id.
    pub fn name(self) -> &'static str {
        match self {
            Role::House => "house",
            Role::Inn => "inn",
            Role::Store => "store",
            Role::Bakery => "bakery",
            Role::Smithy => "smithy",
            Role::Chapel => "chapel",
            Role::Guild => "guild",
            Role::Market => "market",
            Role::Farm => "farm",
            Role::Bank => "bank",
            Role::Barracks => "barracks",
            Role::Storehouse => "storehouse",
            Role::WizardTower => "wizard_tower",
            Role::Tannery => "tannery",
            Role::CoachingInn => "coaching_inn",
            Role::Friary => "friary",
            Role::Mill => "mill",
            Role::Lodge => "lodge",
            Role::MineHead => "mine_head",
            Role::Byre => "byre",
            Role::Weavery => "weavery",
        }
    }
}

/// Every role by the name a tier row wants it by.
const ROLES: [(&str, Role); 21] = [
    ("house", Role::House),
    ("inn", Role::Inn),
    ("store", Role::Store),
    ("bakery", Role::Bakery),
    ("smithy", Role::Smithy),
    ("chapel", Role::Chapel),
    ("guild", Role::Guild),
    ("market", Role::Market),
    ("barracks", Role::Barracks),
    ("bank", Role::Bank),
    ("storehouse", Role::Storehouse),
    ("farm", Role::Farm),
    ("wizard-tower", Role::WizardTower),
    ("tannery", Role::Tannery),
    ("coaching-inn", Role::CoachingInn),
    ("friary", Role::Friary),
    ("mill", Role::Mill),
    ("lodge", Role::Lodge),
    ("mine-head", Role::MineHead),
    ("byre", Role::Byre),
    ("weavery", Role::Weavery),
];

/// Rows only ever placed by hand, whatever they offer: a city hall banks,
/// and is no city's bank.
const HAND_PLACED: [&str; 1] = ["city-hall"];

/// The buildings of a city's market corner, laid round the first of them.
const CORNER: [Role; 3] = [Role::Bank, Role::Storehouse, Role::Guild];

/// Rows whose role their ref says rather than what they offer. A row with no
/// layout yet is never laid.
const NAMED: [(&str, Role); 12] = [
    ("merchants-guild", Role::Guild),
    ("market", Role::Market),
    ("barracks", Role::Barracks),
    ("wizard-tower", Role::WizardTower),
    ("tannery", Role::Tannery),
    ("coaching-inn", Role::CoachingInn),
    ("friary", Role::Friary),
    ("mill", Role::Mill),
    ("woodcutters-lodge", Role::Lodge),
    ("mine-head", Role::MineHead),
    ("byre", Role::Byre),
    ("weavers-house", Role::Weavery),
];

/// A building row as laying out needs it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    /// Its row's ref.
    pub slug: String,
    /// Tiles across and deep, as its plan is written.
    pub size: IVec2,
    /// How many storeys.
    pub storeys: u8,
    /// What it is for.
    pub role: Role,
    /// How many it sleeps.
    pub beds: i32,
    /// Its way in: the first door on the ground storey's outer wall, its
    /// plan's tile inside it, and the side it opens on.
    pub door: (IVec2, Side),
}

impl Entry {
    /// `row` as an entry, if a generated place can build it: one the game
    /// raises, that stands alone, plays a role and has a way in. Not one with
    /// a door onto a wall walk, a blank wall either side or a roof in
    /// sections, which are placed by hand.
    pub fn of(row: &BuildingRow) -> Option<Entry> {
        let named = NAMED.iter().any(|(slug, _)| *slug == row.slug);
        let landmark = !row.layout.roof_sections.is_empty() && !named;
        if row.plan().is_err() || on_a_wall(row) || in_a_terrace(row) || landmark {
            return None;
        }
        Some(Entry {
            slug: row.slug.clone(),
            size: row.size,
            storeys: row.storeys,
            role: Role::of(row)?,
            beds: row.beds(),
            door: way_in(row)?,
        })
    }
}

fn on_a_wall(row: &BuildingRow) -> bool {
    row.layout
        .openings
        .iter()
        .any(|opening| opening.onto_walk == Some(true))
}

fn in_a_terrace(row: &BuildingRow) -> bool {
    let blank = |toward: LayoutSide| {
        !row.layout
            .openings
            .iter()
            .any(|opening| opening.side == toward as i32 && site::outer(&row.layout, opening))
    };
    blank(LayoutSide::East) && blank(LayoutSide::West)
}

/// Every building row a place can be built from, in ref order.
pub fn catalogue() -> Vec<Entry> {
    buildings().iter().filter_map(Entry::of).collect()
}

/// A door on the south side if there is one, since that is the plan as
/// drawn; otherwise the first.
fn way_in(row: &BuildingRow) -> Option<(IVec2, Side)> {
    let indoors = |tile: IVec2| {
        row.layout.rooms.iter().any(|room| {
            room.storey == 0
                && (room.x..room.x + room.w).contains(&tile.x)
                && (room.y..room.y + room.d).contains(&tile.y)
        })
    };
    // A door, or with none an arch, as the house rule goes out by: an arcade
    // open along its front is walked into under its arches.
    let ways = |kinds: &[EdgeGap]| -> Vec<(IVec2, Side)> {
        row.layout
            .openings
            .iter()
            .filter(|opening| {
                opening.storey == 0
                    && EdgeGap::try_from(opening.gap).is_ok_and(|gap| kinds.contains(&gap))
            })
            .map(|opening| (IVec2::new(opening.x, opening.y), side(opening.side)))
            .filter(|(tile, side)| !indoors(*tile + side.out()))
            .collect()
    };
    let mut doors = ways(&[EdgeGap::Door, EdgeGap::DoubleDoor, EdgeGap::OpenBay]);
    if doors.is_empty() {
        doors = ways(&[EdgeGap::Arch]);
    }
    doors
        .iter()
        .find(|(_, side)| *side == Side::South)
        .or_else(|| doors.first())
        .copied()
}

/// Where a place is laid out, how big, and what it is hashed from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Site {
    /// The world tile the square is looked for round.
    pub centre: IVec2,
    /// How big.
    pub tier: Tier,
    /// What every choice is hashed from, beside where it is made, and what
    /// its layout is keyed by. A node's is its square, so two nodes never lay
    /// out alike and a place's buildings are keyed by the region it is in.
    pub seed: IVec2,
}

/// Share of towns built up into a city.
const CITIES: f32 = 0.4;

/// The site a [`crate::settle`] node is built on, which is the rule for which
/// nodes generate and to what:
///
/// | node | built as |
/// |---|---|
/// | crossroads | nothing: roads meet and nobody lives |
/// | hamlet | a hamlet |
/// | village | a village |
/// | town | a town, or two in five a city -- never a gate's town |
///
/// and nothing at all for a node whose site reaches a baked settlement: a
/// hand-made place keeps its ground, and its region goes without a generated
/// one rather than have two places on one site. A generated city has no
/// curtain wall: walls are written by hand, on a row.
pub fn site_of(region: IVec2) -> Option<Site> {
    site_at(region, tier_of(region)?)
}

/// The site [`site_of`] would give a region's node built to `tier`: none
/// where that would stand at sea, across the water or over a baked place.
pub fn site_at(region: IVec2, tier: Tier) -> Option<Site> {
    let here = node(region);
    // A square out at sea has no dry spot for its node, which stands in the
    // water at its middle.
    if crate::coast::at_sea(here.at) {
        return None;
    }
    // Nor a town across the water, which no road reaches to stand its dock by.
    if tier >= Tier::Town && crate::coast::across_the_water(here.at) {
        return None;
    }
    let site = Site {
        centre: here.at.floor().as_ivec2(),
        tier,
        seed: region,
    };
    let (low, high) = site.bounds();
    let baked = settlements()
        .iter()
        .any(|row| low.cmplt(row.origin + row.extent).all() && row.origin.cmplt(high).all());
    (!baked).then_some(site)
}

/// The tier [`site_of`] builds a region's node to, if it builds one, asked
/// of the hashes alone: the node's spot asks the ground, and what a region
/// would build is asked of many regions that are never built.
pub fn tier_of(region: IVec2) -> Option<Tier> {
    let tier = Tier::of(crate::settle::kind(region))?;
    let at_gate = POSTS.iter().any(|post| {
        region_of(
            ((post.stands + ARRIVE) / TILE_SIZE as f32)
                .floor()
                .as_ivec2(),
        ) == region
    });
    if tier == Tier::Town && !at_gate && unit(roll(region, CITY_SALT, 0)) < CITIES {
        return Some(Tier::City);
    }
    Some(tier)
}

impl Site {
    /// The south-west world tile of its streets, and the tile past their
    /// north-east one: what the roads keep off, and run up to. Its fields
    /// round them are farmland a road crosses.
    pub fn streets(&self) -> (IVec2, IVec2) {
        let reach = self.tier.reach();
        (
            self.centre - IVec2::splat(reach),
            self.centre + IVec2::splat(reach),
        )
    }

    /// Its south-west world tile, and the tile past its north-east one,
    /// fields and all.
    pub fn bounds(&self) -> (IVec2, IVec2) {
        let reach = self.tier.takes();
        (
            self.centre - IVec2::splat(reach),
            self.centre + IVec2::splat(reach),
        )
    }
}

/// What a place was laid out as, and what it went without.
#[derive(Clone, Debug, PartialEq)]
pub struct Generated {
    /// The tier it was built to: its site's, or smaller where the ground
    /// would take no inn.
    pub tier: Tier,
    /// The layout, as a settlement row bakes to.
    pub layout: SettlementLayout,
    /// Buildings its tier asks for that no row is written for, or no ground
    /// would take, one entry for each missing.
    pub wanting: Vec<Role>,
}

/// One building of a generated place, as anything kept about it -- who owns
/// it, what was taken from it -- is keyed: the region its place was laid out
/// for, and the lot's place in that layout. Both ends lay a region out alike,
/// so the key needs no table to agree on, as a baked row's house number does.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct LotKey {
    /// The region.
    pub region: IVec2,
    /// The lot's index in its layout's `lots`.
    pub lot: u16,
}

impl Generated {
    /// The region it was laid out for, as its placement carries it.
    pub fn region(&self) -> IVec2 {
        let region = self
            .layout
            .placement
            .as_ref()
            .and_then(|placement| placement.region)
            .unwrap_or_default();
        IVec2::new(region.x, region.y)
    }

    /// Each lot, with its key.
    pub fn keyed(&self) -> impl Iterator<Item = (LotKey, &SettlementLot)> {
        let region = self.region();
        self.layout.lots.iter().enumerate().map(move |(at, lot)| {
            (
                LotKey {
                    region,
                    lot: at as u16,
                },
                lot,
            )
        })
    }
}

/// `site` laid out from the baked building rows.
pub fn generate(site: &Site) -> Generated {
    generate_with(site, &catalogue())
}

/// `site` laid out from `catalogue`. A place whose ground takes no inn, or no
/// more homes than workshops, is built a tier smaller, down to a hamlet, but
/// keeps the site it was meant to have.
pub fn generate_with(site: &Site, catalogue: &[Entry]) -> Generated {
    let inns = catalogue.iter().any(|entry| entry.role == Role::Inn);
    let homes = catalogue.iter().any(|entry| entry.role == Role::House);
    let role_of = |lot: &SettlementLot| {
        catalogue
            .iter()
            .find(|entry| entry.slug == lot.building_ref)
            .map(|entry| entry.role)
    };
    let mut tier = site.tier;
    loop {
        let made = crate::built_index::as_made(|| {
            lay(&Site { tier, ..*site }, catalogue, site.tier.reach())
        });
        let houses = made
            .layout
            .lots
            .iter()
            .filter(|lot| role_of(lot) == Some(Role::House))
            .count();
        let unhoused = homes && houses * 2 <= made.layout.lots.len();
        let wanted = tier
            .shape()
            .wants
            .iter()
            .find(|(role, _)| *role == Role::Inn)
            .map_or(0, |(_, n)| *n);
        let short = made
            .wanting
            .iter()
            .filter(|role| **role == Role::Inn)
            .count() as i32;
        let below = Tier::ALL.iter().rev().find(|lower| **lower < tier);
        match below {
            Some(lower) if (inns && wanted > 0 && short == wanted) || unhoused => tier = *lower,
            _ => return made,
        }
    }
}

fn lay(site: &Site, catalogue: &[Entry], reach: i32) -> Generated {
    let mut laying = Laying::new(site, reach);
    if laying.square() {
        laying.streets();
        laying.hook();
        laying.corners();
        laying.civic(catalogue);
        laying.houses(catalogue);
        laying.gardens(catalogue);
        laying.props(catalogue);
        laying.fields(catalogue);
    } else {
        laying.wanting = laying
            .shape
            .wants
            .iter()
            .flat_map(|(role, n)| std::iter::repeat_n(*role, *n as usize))
            .collect();
    }
    laying.finish(catalogue)
}

/// A tier's proportions.
struct Shape {
    reach: i32,
    /// The square or green, across and deep, before jitter.
    square: IVec2,
    main_wide: i32,
    lane_wide: i32,
    /// Street middle to street middle on the grid: a street, and a row and
    /// its yard either side, back to back with the next street's.
    block: i32,
    /// A lane crosses the main street through the square.
    through: bool,
    /// Cross lanes either side of the square, a block apart.
    crosses: i32,
    /// Lanes along the main street either side of it, a block apart.
    parallels: i32,
    /// Only one side's parallel is laid: a village's back lane.
    one_side: bool,
    /// The grid line, counted out from the middle, built as wide as the main
    /// street: a city's ring. Nought for none.
    ring: i32,
    /// Tiles kept between neighbouring buildings.
    gap: i32,
    /// The least and most houses.
    houses: (i32, i32),
    /// Quarters of houses given a garden behind.
    gardens: u32,
    /// What it cannot do without, and how many of each.
    wants: Vec<(Role, i32)>,
    /// Weights for a house of two storeys or more, and for one of one.
    dense: u32,
    loose: u32,
    /// Tiles of fields round the town's own reach, with farmhouses at their
    /// heads. Counted in what the place takes, so roads and lookups reach
    /// round them too.
    fields: i32,
    /// A house weighed by how many it sleeps as well: a town's lots are its
    /// street fronts, and a front holds more people under a deep house than
    /// a wide one.
    by_beds: bool,
    commute_share: i32,
    commute_reach: i32,
}

impl Shape {
    fn read(tier: Tier) -> Shape {
        let row: &PlaceTier = crate::settlement::registry()
            .object_defs
            .iter()
            .find(|def| def.r#ref == tier.slug())
            .and_then(|def| def.place_tier.as_ref())
            .unwrap_or_else(|| panic!("no place_tier row {}", tier.slug()));
        let width = |code: i32| match StreetWidth::try_from(code) {
            Ok(StreetWidth::Lane) => LANE,
            Ok(StreetWidth::Street) => STREET,
            Ok(StreetWidth::MainStreet) => MAIN_STREET,
            _ => panic!("{}: a street of no width", tier.slug()),
        };
        Shape {
            reach: row.reach,
            square: IVec2::new(row.square_across, row.square_deep),
            main_wide: width(row.main_street),
            lane_wide: width(row.lane),
            block: row.block,
            through: row.through,
            crosses: row.crosses,
            parallels: row.parallels,
            one_side: row.one_side,
            ring: row.ring,
            gap: row.gap,
            houses: (row.houses_least, row.houses_most),
            gardens: row.gardens as u32,
            wants: row
                .wants
                .iter()
                .map(|want| {
                    let role = Role::named(&want.role).unwrap_or_else(|| {
                        panic!("{} wants a role nothing plays: {}", tier.slug(), want.role)
                    });
                    (role, want.count)
                })
                .collect(),
            dense: row.dense as u32,
            loose: row.loose as u32,
            fields: row.fields,
            by_beds: row.by_beds,
            commute_share: row.commute_share,
            commute_reach: row.commute_reach,
        }
    }
}

/// The furthest any tier's place reaches from its node, in tiles: what every
/// lookup round a tile is sized by. A test holds it to the rows.
pub const MOST_REACH: i32 = 88;

/// Tiles of level, open, dry ground a house keeps round its walls, as
/// `house.rs`'s placement test holds every house to.
pub const RING: i32 = 2;

/// Tiles a house's middle keeps from a dock tower.
const CLEAR_OF_DOCK: f32 = 12.0;

/// Tiles a house stands back from a street across a road's verge, at most:
/// a road is two either side of its line, and a street down it at least two
/// wide.
const SETBACK: i32 = 3;

/// Shortest stretch of street worth laying.
const LEAST_LINE: i32 = 4;

/// Tiles back from a crossing's corner kept open, a triangle each way: a
/// wagon's tail swings across it as the wagon is pulled round.
const CUT_BACK: i32 = 8;

/// Tiles of street a coaching inn keeps clear before its stable bay.
const BAY: i32 = 6;

/// Tiles between lanterns along a wide street.
const LAMP_EVERY: i32 = 9;

// Salts keep each decision off the others' hashes, as `settle`'s do.
const CITY_SALT: IVec2 = IVec2::new(92_821, -7_901);
const AXIS: IVec2 = IVec2::new(-31_013, 15_511);
const SQUARE: IVec2 = IVec2::new(4_099, 87_383);
const JITTER: IVec2 = IVec2::new(-60_013, -3_571);
const SIDE: IVec2 = IVec2::new(17_389, 71_119);
const HOUSE: IVec2 = IVec2::new(-27_947, 40_009);
const COUNT: IVec2 = IVec2::new(33_013, -94_351);
const PICK: IVec2 = IVec2::new(8_111, 22_501);
const GARDEN: IVec2 = IVec2::new(-77_773, -1_231);

/// A hash of `n`th decision of a kind at a site.
fn roll(seed: IVec2, salt: IVec2, n: i32) -> u32 {
    hash(IVec2::new(
        hash(seed.wrapping_add(salt)) as i32,
        n.wrapping_mul(7_919),
    ))
}

/// A hash of a decision at a tile.
fn roll_at(seed: IVec2, salt: IVec2, tile: IVec2) -> u32 {
    hash(tile.wrapping_add(IVec2::splat(hash(seed.wrapping_add(salt)) as i32)))
}

fn unit(h: u32) -> f32 {
    crate::noise::unit(h)
}

/// The four sides, clockwise from north: turning a plan a quarter is a step
/// along this.
const TURN: [Side; 4] = [Side::North, Side::East, Side::South, Side::West];

fn index(of: Side) -> usize {
    match of {
        Side::North => 0,
        Side::East => 1,
        Side::South => 2,
        Side::West => 3,
    }
}

fn toward(step: IVec2) -> Side {
    match (step.x.signum(), step.y.signum()) {
        (0, 1) => Side::North,
        (1, 0) => Side::East,
        (-1, 0) => Side::West,
        _ => Side::South,
    }
}

fn side(proto: i32) -> Side {
    match LayoutSide::try_from(proto) {
        Ok(LayoutSide::North) => Side::North,
        Ok(LayoutSide::East) => Side::East,
        Ok(LayoutSide::West) => Side::West,
        _ => Side::South,
    }
}

fn layout_side(of: Side) -> LayoutSide {
    match of {
        Side::North => LayoutSide::North,
        Side::East => LayoutSide::East,
        Side::South => LayoutSide::South,
        Side::West => LayoutSide::West,
    }
}

fn proto(of: Side) -> i32 {
    layout_side(of) as i32
}

/// The facing that turns a plan's `door` side to open `toward`.
pub fn facing_for(door: Side, toward: Side) -> Side {
    let turns = (index(toward) + 4 - index(door)) % 4;
    TURN[(index(Side::South) + turns) % 4]
}

/// Where `side` of a plan ends up once the plan faces `facing`: the site
/// check's convention, which the bake holds every lot to.
pub fn turned_side(of: Side, facing: Side) -> Side {
    side(site::turned_side(layout_side(of), layout_side(facing)) as i32)
}

/// A plan of `size` as it stands facing `facing`: across and deep swap for a
/// quarter turn.
pub fn turned_size(size: IVec2, facing: Side) -> IVec2 {
    let (w, d) = site::turned_size((size.x, size.y), layout_side(facing));
    IVec2::new(w, d)
}

/// A plan's tile, from the south-west corner of its footprint once turned.
/// Facing east is a quarter turn counter-clockwise.
pub fn turned_tile(tile: IVec2, size: IVec2, facing: Side) -> IVec2 {
    let (x, y) = site::turned_tile((tile.x, tile.y), (size.x, size.y), layout_side(facing));
    IVec2::new(x, y)
}

/// The tile in front of a lot's way in, in its site's frame.
pub fn door_step(lot: &SettlementLot, entry: &Entry) -> IVec2 {
    let facing = side(lot.facing);
    let (tile, opens) = entry.door;
    IVec2::new(lot.x, lot.y)
        + turned_tile(tile, entry.size, facing)
        + turned_side(opens, facing).out()
}

/// Whether a house of `size` can stand with its south-west corner on
/// `corner`: its footprint and [`RING`] tiles round it walkable, level and
/// dry, no gate, road or dock tower in the way. Roads may come within the
/// ring, unlike `house.rs`'s: a house on a street stands on its verge.
pub fn stands_clear(corner: IVec2, size: IVec2) -> bool {
    let level = height(corner);
    let ground = (-RING..size.y + RING).all(|y| {
        (-RING..size.x + RING).all(|x| {
            let tile = corner + IVec2::new(x, y);
            let middle = tile.as_vec2() + Vec2::splat(0.5);
            let under = (0..size.x).contains(&x) && (0..size.y).contains(&y);
            walkable(tile)
                && !is_face(tile)
                && !is_lip(tile)
                && height(tile) == level
                && [IVec2::ZERO, IVec2::X, IVec2::Y, IVec2::ONE]
                    .iter()
                    .all(|c| !is_water(tile + *c) && !is_damp(tile + *c))
                && !(under && road_at(middle) > 0.0)
                && !under_gate(middle)
        })
    });
    ground && clear_of_docks(corner, size)
}

fn clear_of_docks(corner: IVec2, size: IVec2) -> bool {
    let tile = TILE_SIZE as f32;
    let middle = (corner.as_vec2() + size.as_vec2() / 2.0) * tile;
    baked_docks()
        .iter()
        .all(|dock| middle.distance_squared(dock.stands) > (CLEAR_OF_DOCK * tile).powi(2))
}

/// The ground over a site, asked once a tile.
struct Survey {
    low: IVec2,
    size: IVec2,
    /// Walkable, dry, and nothing built or baked on it: a street may run here.
    passable: Vec<bool>,
    /// Wet or damp, with nothing built or baked on it: a street crosses it
    /// only on a bridge.
    wet: Vec<bool>,
    /// Under the water itself.
    water: Vec<bool>,
    /// Part of a road.
    road: Vec<bool>,
    height: Vec<i32>,
    /// Running counts, from the south-west, of road and of open tiles at each
    /// level, so a house's ring is asked in a few reads.
    roads: Vec<u32>,
    flat: Vec<Vec<u32>>,
}

impl Survey {
    fn of(low: IVec2, size: IVec2) -> Survey {
        let corners = size + IVec2::ONE;
        let dry: Vec<bool> = (0..corners.y)
            .flat_map(|y| (0..corners.x).map(move |x| low + IVec2::new(x, y)))
            .map(|corner| !is_water(corner) && !is_damp(corner))
            .collect();
        let baked: Vec<(IVec2, IVec2)> = settlements()
            .iter()
            .map(|row| (row.origin, row.origin + row.extent))
            .collect();
        let count = (size.x * size.y) as usize;
        let mut passable = Vec::with_capacity(count);
        let mut wet = Vec::with_capacity(count);
        let mut water = Vec::with_capacity(count);
        let mut road = Vec::with_capacity(count);
        let mut heights = Vec::with_capacity(count);
        let mut open = Vec::with_capacity(count);
        for y in 0..size.y {
            for x in 0..size.x {
                let tile = low + IVec2::new(x, y);
                let middle = tile.as_vec2() + Vec2::splat(0.5);
                let at = |dx: i32, dy: i32| dry[((y + dy) * corners.x + x + dx) as usize];
                let dry = at(0, 0) && at(1, 0) && at(0, 1) && at(1, 1);
                let clear = !under_gate(middle)
                    // The baked world's alone: what covers a generated
                    // place is answered by laying it out with this.
                    && !BuiltIndex::world().covers(tile)
                    && !baked
                        .iter()
                        .any(|(low, high)| tile.cmpge(*low).all() && tile.cmplt(*high).all());
                let can = walkable(tile) && dry && clear;
                passable.push(can);
                wet.push(!dry && clear);
                water.push(is_water(tile));
                road.push(road_at(middle) > 0.0);
                heights.push(height(tile));
                open.push(can && !is_lip(tile));
            }
        }
        let summed = |bit: &dyn Fn(usize) -> bool| {
            let wide = (size.x + 1) as usize;
            let mut sum = vec![0u32; wide * (size.y + 1) as usize];
            for y in 0..size.y as usize {
                for x in 0..size.x as usize {
                    sum[(y + 1) * wide + x + 1] = u32::from(bit(y * size.x as usize + x))
                        + sum[y * wide + x + 1]
                        + sum[(y + 1) * wide + x]
                        - sum[y * wide + x];
                }
            }
            sum
        };
        let roads = summed(&|i| road[i]);
        let flat = (0..crate::height::LEVELS)
            .map(|level| summed(&|i| open[i] && heights[i] == level))
            .collect();
        Survey {
            low,
            size,
            passable,
            wet,
            water,
            road,
            height: heights,
            roads,
            flat,
        }
    }

    fn slot(&self, tile: IVec2) -> Option<usize> {
        let at = tile - self.low;
        (at.cmpge(IVec2::ZERO).all() && at.cmplt(self.size).all())
            .then(|| (at.y * self.size.x + at.x) as usize)
    }

    fn passable(&self, tile: IVec2) -> bool {
        self.slot(tile).is_some_and(|at| self.passable[at])
    }

    fn road(&self, tile: IVec2) -> bool {
        self.slot(tile).is_some_and(|at| self.road[at])
    }

    fn wet(&self, tile: IVec2) -> bool {
        self.slot(tile).is_some_and(|at| self.wet[at])
    }

    fn water(&self, tile: IVec2) -> bool {
        self.slot(tile).is_some_and(|at| self.water[at])
    }

    fn height(&self, tile: IVec2) -> Option<i32> {
        self.slot(tile).map(|at| self.height[at])
    }

    fn count(&self, sum: &[u32], low: IVec2, high: IVec2) -> Option<u32> {
        let (a, b) = (low - self.low, high - self.low);
        if a.cmplt(IVec2::ZERO).any() || b.cmpgt(self.size).any() {
            return None;
        }
        let wide = self.size.x + 1;
        let at = |p: IVec2| sum[(p.y * wide + p.x) as usize];
        Some(at(b) + at(a) - at(IVec2::new(a.x, b.y)) - at(IVec2::new(b.x, a.y)))
    }

    /// [`stands_clear`], read off the survey, for everything but the docks.
    fn stands(&self, corner: IVec2, size: IVec2) -> bool {
        let (low, high) = (
            corner - IVec2::splat(RING),
            corner + size + IVec2::splat(RING),
        );
        let area = ((high - low).x * (high - low).y) as u32;
        let Some(level) = self.height(corner) else {
            return false;
        };
        self.count(&self.roads, corner, corner + size) == Some(0)
            && self.count(&self.flat[level as usize], low, high) == Some(area)
    }
}

/// A street, laid tile row by tile row out from where it starts.
#[derive(Clone, Debug)]
struct Line {
    /// The first row's tile on its low side.
    start: IVec2,
    /// One row further along.
    step: IVec2,
    /// One tile across, toward its high side. Always east or north.
    across: IVec2,
    wide: i32,
    len: i32,
    /// Laid as ground: a street. The square's sides are lines to front
    /// buildings on, and the square is laid on its own.
    laid: bool,
    name: Option<&'static str>,
    /// The rows it crosses water on, each from its first to the one past
    /// its last: its bridges.
    decks: Vec<(i32, i32)>,
}

impl Line {
    fn tile(&self, along: i32, across: i32) -> IVec2 {
        self.start + self.step * along + self.across * across
    }

    fn rect(&self) -> (IVec2, IVec2) {
        let (a, b) = (self.tile(0, 0), self.tile(self.len - 1, self.wide - 1));
        (a.min(b), a.max(b) + IVec2::ONE)
    }

    fn holds(&self, tile: IVec2) -> bool {
        let (low, high) = self.rect();
        tile.cmpge(low).all() && tile.cmplt(high).all()
    }

    /// Rows `from` to the one before `to`, as its low and high tiles.
    fn rows(&self, from: i32, to: i32) -> (IVec2, IVec2) {
        let (a, b) = (self.tile(from, 0), self.tile(to - 1, self.wide - 1));
        (a.min(b), a.max(b) + IVec2::ONE)
    }

    /// Its stretches in order, each its rows and whether it is a bridge.
    fn stretches(&self) -> Vec<(i32, i32, bool)> {
        let mut out = Vec::new();
        let mut at = 0;
        for (from, to) in &self.decks {
            if *from > at {
                out.push((at, *from, false));
            }
            out.push((*from, *to, true));
            at = *to;
        }
        if at < self.len {
            out.push((at, self.len, false));
        }
        out
    }
}

/// A building placed, in world tiles.
#[derive(Clone, Debug)]
struct Placed {
    entry: usize,
    role: Role,
    corner: IVec2,
    size: IVec2,
    facing: Side,
    door_step: IVec2,
    /// Which line it fronts, and on which side.
    line: usize,
    back: IVec2,
}

#[derive(Clone, Debug)]
struct Garden {
    low: IVec2,
    size: IVec2,
    gate: (Side, i32),
    /// For a field, the corner of the farmhouse at the head of its plot.
    farm: Option<IVec2>,
}

const GROUND: u8 = 1;
const BUILT: u8 = 2;
const PROP: u8 = 4;
const STEP: u8 = 8;
const KEPT: u8 = 16;
const YARDS: u8 = 32;

/// The yard behind a building at `corner` of `size` whose back is toward
/// `back`, as its low and high tiles.
fn yard_behind(corner: IVec2, size: IVec2, back: IVec2) -> (IVec2, IVec2) {
    strip(corner, size, back, YARD)
}

/// The `deep` tiles along a building's side toward `out`.
fn strip(corner: IVec2, size: IVec2, out: IVec2, deep: i32) -> (IVec2, IVec2) {
    let high = corner + size;
    match toward(out) {
        Side::North => (
            IVec2::new(corner.x, high.y),
            IVec2::new(high.x, high.y + deep),
        ),
        Side::South => (
            IVec2::new(corner.x, corner.y - deep),
            IVec2::new(high.x, corner.y),
        ),
        Side::East => (
            IVec2::new(high.x, corner.y),
            IVec2::new(high.x + deep, high.y),
        ),
        Side::West => (
            IVec2::new(corner.x - deep, corner.y),
            IVec2::new(corner.x, high.y),
        ),
    }
}

/// Whether a building fronting a street that lies `street` of it stands
/// between that street and the camera, which looks from the south-east.
fn hides_street(street: IVec2) -> bool {
    matches!(toward(street), Side::North | Side::West)
}

struct Laying<'a> {
    site: &'a Site,
    shape: &'static Shape,
    origin: IVec2,
    extent: IVec2,
    survey: Survey,
    marks: Vec<u8>,
    along_x: bool,
    square: (IVec2, IVec2),
    lines: Vec<Line>,
    placed: Vec<Placed>,
    gardens: Vec<Garden>,
    props: Vec<(&'static str, IVec2)>,
    wanting: Vec<Role>,
    belt: Option<Belt>,
}

/// The lot id the `nth` farmhouse of a belt is laid as.
fn farm_id(nth: usize) -> String {
    match nth {
        0 => Role::Farm.name().to_string(),
        _ => format!("{}_{}", Role::Farm.name(), nth + 1),
    }
}

/// The fields round a town, and the farmhouses at their heads, laid once the
/// town is: in a ring outside everything the town itself lays out, so a
/// town's streets are the same with fields round it as without.
struct Belt {
    origin: IVec2,
    extent: IVec2,
    fields: Vec<Garden>,
    farms: Vec<(usize, IVec2, Side)>,
    /// Each a farmhouse's way to the town's streets or a road, as straight
    /// runs two tiles wide.
    tracks: Vec<(IVec2, IVec2)>,
}

/// Tiles along a town's edge a field and its farmhouse take, and between two.
const PLOT_RUN: i32 = 14;
const PLOT_GAP: i32 = 2;

/// Tiles along an edge a field is looked for again where one would not lie.
const SLIDE: i32 = 2;

/// The least depth a field is worth ploughing.
const LEAST_FIELD: i32 = 3;

impl<'a> Laying<'a> {
    fn new(site: &'a Site, reach: i32) -> Laying<'a> {
        let shape = site.tier.shape();
        let (origin, high) = (
            site.centre - IVec2::splat(reach),
            site.centre + IVec2::splat(reach),
        );
        let margin = IVec2::splat(RING + 1);
        Laying {
            site,
            shape,
            origin,
            extent: high - origin,
            survey: Survey::of(origin - margin, high - origin + margin * 2),
            marks: vec![0; ((high - origin).x * (high - origin).y) as usize],
            along_x: true,
            square: (IVec2::ZERO, IVec2::ZERO),
            lines: Vec::new(),
            placed: Vec::new(),
            gardens: Vec::new(),
            props: Vec::new(),
            wanting: Vec::new(),
            belt: None,
        }
    }

    fn slot(&self, tile: IVec2) -> Option<usize> {
        let at = tile - self.origin;
        (at.cmpge(IVec2::ZERO).all() && at.cmplt(self.extent).all())
            .then(|| (at.y * self.extent.x + at.x) as usize)
    }

    fn marked(&self, tile: IVec2, bits: u8) -> bool {
        self.slot(tile).is_some_and(|at| self.marks[at] & bits != 0)
    }

    fn mark(&mut self, low: IVec2, high: IVec2, bits: u8) {
        for y in low.y..high.y {
            for x in low.x..high.x {
                if let Some(at) = self.slot(IVec2::new(x, y)) {
                    self.marks[at] |= bits;
                }
            }
        }
    }

    fn inside(&self, low: IVec2, high: IVec2) -> bool {
        low.cmpge(self.origin).all() && high.cmple(self.origin + self.extent).all()
    }

    fn rect_passable(&self, low: IVec2, high: IVec2) -> bool {
        (low.y..high.y).all(|y| (low.x..high.x).all(|x| self.survey.passable(IVec2::new(x, y))))
    }

    fn rect_free(&self, low: IVec2, high: IVec2, bits: u8) -> bool {
        (low.y..high.y).all(|y| (low.x..high.x).all(|x| !self.marked(IVec2::new(x, y), bits)))
    }

    /// The square, on level open ground as near the hashed middle as it will
    /// go, smaller if it has to be. A place with nowhere level to gather is
    /// not laid out at all.
    fn square(&mut self) -> bool {
        let jitter = |n| roll(self.site.seed, SQUARE, n) % 3;
        let size = self.shape.square + IVec2::new(jitter(0) as i32, jitter(1) as i32) - IVec2::ONE;
        let reach = self.extent.x / 2;
        let search = reach / 2;
        let window = reach * 2 / 3;
        let mut offsets: Vec<IVec2> = (-search..=search)
            .flat_map(|y| (-search..=search).map(move |x| IVec2::new(x, y)))
            .collect();
        offsets.sort_by_key(|at| (at.abs().max_element(), at.length_squared(), at.y, at.x));
        let (site_low, site_high) = (self.origin, self.origin + self.extent);
        // Near the middle first; with nowhere level there, anywhere on the
        // site, or the place is kept and stands empty.
        let wide: Vec<IVec2> = {
            let far = reach - LEAST_LINE;
            let mut wide: Vec<IVec2> = (-far..=far)
                .flat_map(|y| (-far..=far).map(move |x| IVec2::new(x, y)))
                .filter(|at| at.abs().max_element() > search)
                .collect();
            wide.sort_by_key(|at| (at.abs().max_element(), at.length_squared(), at.y, at.x));
            wide
        };
        for (shrink, offsets) in (0..3)
            .map(|shrink| (shrink, &offsets))
            .chain((0..3).map(|shrink| (shrink, &wide)))
        {
            let size = (size - IVec2::splat(2 * shrink)).max(IVec2::splat(3));
            let mut best: Option<(i64, IVec2)> = None;
            for at in offsets {
                let low = self.site.centre + *at - size / 2;
                let high = low + size;
                let margin = IVec2::splat(LEAST_LINE);
                if !self.inside(low - margin, high + margin) || !self.rect_passable(low, high) {
                    continue;
                }
                let Some(level) = self.survey.height(low) else {
                    continue;
                };
                let flat = (low.y..high.y).all(|y| {
                    (low.x..high.x).all(|x| self.survey.height(IVec2::new(x, y)) == Some(level))
                });
                if !flat {
                    continue;
                }
                let middle = low + size / 2;
                let room = self
                    .survey
                    .count(
                        &self.survey.flat[level as usize],
                        (middle - IVec2::splat(window)).max(site_low),
                        (middle + IVec2::splat(window)).min(site_high),
                    )
                    .unwrap_or(0);
                let score = i64::from(room) - i64::from(at.abs().max_element() * window);
                if best.is_none_or(|(most, _)| score > most) {
                    best = Some((score, low));
                }
            }
            if let Some((_, low)) = best {
                self.square = (low, low + size);
                self.mark(low, low + size, GROUND);
                self.along_x = self.axis();
                return true;
            }
        }
        false
    }

    /// Whether the main street runs east-west: the way the level ground runs
    /// furthest, else out of the door the road comes in by, else hashed.
    fn axis(&self) -> bool {
        let (low, high) = self.square;
        let middle = (low + high) / 2;
        let level = self.survey.height(middle);
        let run = |step: IVec2| {
            (1..self.extent.max_element())
                .take_while(|k| {
                    let tile = middle + step * *k;
                    self.slot(tile).is_some()
                        && self.survey.passable(tile)
                        && self.survey.height(tile) == level
                })
                .count() as i32
        };
        let (x, y) = (
            run(IVec2::X) + run(IVec2::NEG_X),
            run(IVec2::Y) + run(IVec2::NEG_Y),
        );
        if x * 4 > y * 5 {
            true
        } else if y * 4 > x * 5 {
            false
        } else {
            match settle::way_in(self.site.seed) {
                Some(door) => door.out.x != 0,
                None => roll(self.site.seed, AXIS, 0).is_multiple_of(2),
            }
        }
    }

    /// A tile along the main axis and across it.
    fn at(&self, along: i32, across: i32) -> IVec2 {
        if self.along_x {
            IVec2::new(along, across)
        } else {
            IVec2::new(across, along)
        }
    }

    fn unit_along(&self) -> IVec2 {
        self.at(1, 0)
    }

    fn unit_across(&self) -> IVec2 {
        self.at(0, 1)
    }

    fn along_of(&self, tile: IVec2) -> i32 {
        if self.along_x { tile.x } else { tile.y }
    }

    fn across_of(&self, tile: IVec2) -> i32 {
        if self.along_x { tile.y } else { tile.x }
    }

    /// How far a street starting at `start` runs along `step` before
    /// something stops it, and the rows it crosses water on.
    fn reach(&self, start: IVec2, step: IVec2, across: IVec2, wide: i32) -> (i32, Vec<(i32, i32)>) {
        let margin = 1;
        let row = |len: i32| (0..wide).map(move |j| start + step * len + across * j);
        let on_site = |tile: IVec2| {
            let at = tile - self.origin;
            at.cmpge(IVec2::splat(margin)).all()
                && at.cmplt(self.extent - IVec2::splat(margin)).all()
        };
        let fits = |len: i32| {
            row(len).all(|tile| {
                on_site(tile) && self.survey.passable(tile) && !self.marked(tile, BUILT)
            })
        };
        let longest =
            crate::bridge::kind_for(crate::bridge::Carries::Street).map_or(0, |kind| kind.max_span);
        let over = |from: i32| -> Option<i32> {
            let level = self.survey.height(start + step * (from - 1));
            let mut over = 0;
            let mut water = false;
            while !fits(from + over) {
                if over >= longest
                    || !row(from + over).all(|tile| {
                        on_site(tile) && self.survey.wet(tile) && !self.marked(tile, BUILT)
                    })
                {
                    return None;
                }
                water |= row(from + over).any(|tile| self.survey.water(tile));
                over += 1;
            }
            let landing = self.survey.height(start + step * (from + over));
            (water && over > 0 && landing == level).then_some(over)
        };
        let mut len = 0;
        let mut decks = Vec::new();
        loop {
            if fits(len) {
                len += 1;
                continue;
            }
            match (len > 0).then(|| over(len)).flatten() {
                Some(over) => {
                    decks.push((len, len + over));
                    len += over;
                }
                None => return (len, decks),
            }
        }
    }

    /// A street from `start` both ways along `step`, or one way if the other
    /// is `None`; kept only where it runs far enough to front a building.
    fn lay(
        &mut self,
        starts: [Option<(IVec2, IVec2)>; 2],
        across: IVec2,
        wide: i32,
        name: Option<&'static str>,
    ) -> usize {
        let mut laid = 0;
        for (start, step) in starts.into_iter().flatten() {
            let (len, decks) = self.reach(start, step, across, wide);
            if len < LEAST_LINE {
                continue;
            }
            let line = Line {
                start,
                step,
                across,
                wide,
                len,
                laid: true,
                name,
                decks,
            };
            let (low, high) = line.rect();
            self.mark(low, high, GROUND);
            self.lines.push(line);
            laid += 1;
        }
        laid
    }

    fn jitter(&self, n: i32) -> i32 {
        (roll(self.site.seed, JITTER, n) % 5) as i32 - 2
    }

    fn streets(&mut self) {
        let (low, high) = self.square;
        let middle = (low + high) / 2;
        let (a, c) = (self.unit_along(), self.unit_across());
        // The square's own sides come first, so what fronts it is nearest.
        let size = high - low;
        for (step, across, len, wide) in [
            (a, c, self.along_of(size), self.across_of(size)),
            (c, a, self.across_of(size), self.along_of(size)),
        ] {
            self.lines.push(Line {
                start: low,
                step,
                across,
                wide,
                len,
                laid: false,
                name: None,
                decks: Vec::new(),
            });
        }

        let main = self.shape.main_wide;
        let row = self.across_of(middle) - main / 2;
        let (west, east) = (self.along_of(low) - 1, self.along_of(high));
        self.lay(
            [
                Some((self.at(east, row), a)),
                Some((self.at(west, row), -a)),
            ],
            c,
            main,
            Some("the high street"),
        );

        let mut crosses: Vec<(i32, IVec2)> = Vec::new();
        let mut cross =
            |laying: &mut Laying, k: i32, column: i32, wide: i32, from: Option<(i32, i32)>| {
                let column = column - wide / 2;
                let (south, north) =
                    from.unwrap_or((laying.across_of(low) - 1, laying.across_of(high)));
                let name = (k.abs() == laying.shape.ring && k != 0).then_some("the ring");
                if laying.lay(
                    [
                        Some((laying.at(column, north), c)),
                        Some((laying.at(column, south), -c)),
                    ],
                    a,
                    wide,
                    name,
                ) > 0
                {
                    crosses.push((k.abs(), laying.at(column, 0)));
                }
            };
        if self.shape.through {
            // A town's two ways through, its high street and this, both take
            // two wagons passing.
            let wide = match self.site.tier >= Tier::Town {
                true => main,
                false => self.shape.lane_wide,
            };
            cross(self, 0, self.along_of(middle), wide, None);
        }
        for k in (1..=self.shape.crosses).flat_map(|k| [k, -k]) {
            let column = self.along_of(middle) + k * self.shape.block + self.jitter(k);
            let wide = if k.abs() == self.shape.ring {
                main
            } else {
                self.shape.lane_wide
            };
            let on_main = self.at(column, row);
            if !self.marked(on_main, GROUND) {
                continue;
            }
            cross(self, k, column, wide, Some((row - 1, row + main)));
        }

        crosses.sort_by_key(|(k, _)| *k);
        let sides: Vec<i32> = if self.shape.one_side {
            vec![if roll(self.site.seed, SIDE, 0).is_multiple_of(2) {
                1
            } else {
                -1
            }]
        } else {
            (1..=self.shape.parallels).flat_map(|k| [k, -k]).collect()
        };
        for k in sides {
            let across = self.across_of(middle) + k * self.shape.block + self.jitter(100 + k);
            let wide = if k.abs() == self.shape.ring {
                main
            } else {
                self.shape.lane_wide
            };
            let row = across - wide / 2;
            let seed = crosses.iter().find_map(|(_, column)| {
                let column = self.along_of(*column);
                let hit = (0..self.shape.main_wide.max(self.shape.lane_wide))
                    .map(|j| self.at(column + j, across))
                    .find(|tile| self.marked(*tile, GROUND))?;
                let line = self
                    .lines
                    .iter()
                    .find(|line| line.laid && line.holds(hit))?;
                let (low, high) = line.rect();
                Some((self.along_of(low), self.along_of(high)))
            });
            let Some((west, east)) = seed else {
                continue;
            };
            let name = (k.abs() == self.shape.ring).then_some("the ring");
            self.lay(
                [
                    Some((self.at(east, row), a)),
                    Some((self.at(west - 1, row), -a)),
                ],
                c,
                wide,
                name,
            );
        }
    }

    /// Every crossing of two streets cut back at its corners, nothing built
    /// or set there.
    fn corners(&mut self) {
        let laid: Vec<(IVec2, IVec2)> = self
            .lines
            .iter()
            .filter(|line| line.laid)
            .map(Line::rect)
            .collect();
        for (k, a) in laid.iter().enumerate() {
            for b in &laid[k + 1..] {
                let (low, high) = (a.0.max(b.0), a.1.min(b.1));
                if low.cmpge(high).any() {
                    continue;
                }
                for (corner, out) in [
                    (low - IVec2::ONE, IVec2::NEG_ONE),
                    (IVec2::new(high.x, low.y - 1), IVec2::new(1, -1)),
                    (IVec2::new(low.x - 1, high.y), IVec2::new(-1, 1)),
                    (high, IVec2::ONE),
                ] {
                    for i in 0..CUT_BACK {
                        for j in 0..CUT_BACK - i {
                            let tile = corner + out * IVec2::new(i, j);
                            if self.survey.passable(tile) && !self.marked(tile, BUILT) {
                                self.mark(tile, tile + IVec2::ONE, GROUND | KEPT);
                            }
                        }
                    }
                }
            }
        }
    }

    /// A lane from the streets to the nearest road, where none reaches one:
    /// a square moved off the road to level ground is still on the way.
    fn hook(&mut self) {
        let sides = [IVec2::X, IVec2::Y, IVec2::NEG_X, IVec2::NEG_Y];
        let mut from = Vec::new();
        for y in 0..self.extent.y {
            for x in 0..self.extent.x {
                let tile = self.origin + IVec2::new(x, y);
                if self.marked(tile, GROUND) {
                    if sides.iter().any(|d| self.survey.road(tile + *d)) || self.survey.road(tile) {
                        return;
                    }
                    from.push(tile);
                }
            }
        }
        // Blocked tiles summed from the south-west, so a square's room is
        // four lookups: the way in keeps to ground a wagon can come through.
        let size = self.extent;
        let wide = (size.x + 1) as usize;
        let mut sum = vec![0u32; wide * (size.y + 1) as usize];
        for y in 0..size.y as usize {
            for x in 0..size.x as usize {
                let tile = self.origin + IVec2::new(x as i32, y as i32);
                let blocked = !self.survey.passable(tile) || self.marked(tile, BUILT);
                sum[(y + 1) * wide + x + 1] =
                    u32::from(blocked) + sum[y * wide + x + 1] + sum[(y + 1) * wide + x]
                        - sum[y * wide + x];
            }
        }
        let roomy = |tile: IVec2, r: i32| {
            let (low, high) = (
                tile - self.origin - IVec2::splat(r),
                tile - self.origin + IVec2::splat(r + 1),
            );
            if low.cmplt(IVec2::ZERO).any() || high.cmpgt(size).any() {
                return r == 0 && self.slot(tile).is_some();
            }
            let at = |p: IVec2| sum[p.y as usize * wide + p.x as usize];
            at(high) + at(low) == at(IVec2::new(low.x, high.y)) + at(IVec2::new(high.x, low.y))
        };
        let search = |r: i32| {
            let mut came: Vec<Option<IVec2>> = vec![None; self.marks.len()];
            let mut seen = vec![false; self.marks.len()];
            let mut frontier = std::collections::VecDeque::new();
            for tile in &from {
                if let Some(at) = self.slot(*tile) {
                    seen[at] = true;
                }
                frontier.push_back(*tile);
            }
            while let Some(at) = frontier.pop_front() {
                if self.survey.road(at) {
                    return Some((at, came));
                }
                for d in sides {
                    let next = at + d;
                    let Some(slot) = self.slot(next) else {
                        continue;
                    };
                    if seen[slot] || !(self.survey.road(next) || roomy(next, r)) {
                        continue;
                    }
                    seen[slot] = true;
                    came[slot] = Some(at);
                    frontier.push_back(next);
                }
            }
            None
        };
        let half = self.shape.main_wide / 2;
        let Some((mut at, came, roomy)) = [half, LANE / 2, 0]
            .into_iter()
            .find_map(|r| search(r).map(|(at, came)| (at, came, r > 0)))
        else {
            return;
        };
        let mut path = vec![at];
        while let Some(back) = self.slot(at).and_then(|slot| came[slot]) {
            if self.marked(back, GROUND) {
                break;
            }
            path.push(back);
            at = back;
        }
        path.reverse();
        let mut run = 0;
        while run < path.len() {
            let step = path.get(run + 1).map_or(IVec2::X, |next| *next - path[run]);
            let mut len = 1;
            while run + len < path.len() && path[run + len] - path[run + len - 1] == step {
                len += 1;
            }
            let across = if step.x != 0 { IVec2::Y } else { IVec2::X };
            let fits = |k: i32| {
                (0..len as i32).all(|i| {
                    let tile = path[run] + step * i + across * k;
                    self.slot(tile).is_some()
                        && self.survey.passable(tile)
                        && !self.marked(tile, BUILT)
                })
            };
            // As wide as the street it leads to, the path kept inside it where
            // the ground lets it be: a wagon comes in by it.
            let want = self.shape.main_wide;
            let (from, wide) = (0..want)
                .map(|back| {
                    let low = (-back..=0).rev().take_while(|k| fits(*k)).count() as i32;
                    let high = (1..want - back).take_while(|k| fits(*k)).count() as i32;
                    (1 - low, low + high)
                })
                .max_by_key(|(_, wide)| *wide)
                .unwrap_or((0, 1));
            let start = path[run] + across * from;
            let line = Line {
                start,
                step,
                across,
                wide,
                len: len as i32,
                laid: true,
                // Through ground no wagon gets by, it is a path and is laid as one.
                name: Some(if roomy { "the way in" } else { "the path in" }),
                decks: Vec::new(),
            };
            let (low, high) = line.rect();
            self.mark(low, high, GROUND);
            self.lines.push(line);
            run += len;
        }
    }

    /// Where `entry` would stand fronting `line` on its `side`, `along` tiles
    /// from its start, if it can.
    fn fit(
        &self,
        at: usize,
        side: i32,
        along: i32,
        entry: usize,
        catalogue: &[Entry],
    ) -> Option<Placed> {
        (0..=SETBACK).find_map(|back| self.fit_back(at, side, along, entry, catalogue, back))
    }

    /// [`Self::fit`], `back` tiles back from the street's edge: a street laid
    /// down a road is narrower than the road, and nothing is built on a road,
    /// so a house there stands back across the verge with its step on it.
    fn fit_back(
        &self,
        at: usize,
        side: i32,
        along: i32,
        entry: usize,
        catalogue: &[Entry],
        back: i32,
    ) -> Option<Placed> {
        let line = &self.lines[at];
        let it = &catalogue[entry];
        let street = if side > 0 { -line.across } else { line.across };
        let facing = facing_for(it.door.1, toward(street));
        let size = turned_size(it.size, facing);
        let (run, deep) = if line.step.x != 0 {
            (size.x, size.y)
        } else {
            (size.y, size.x)
        };
        if along + run > line.len {
            return None;
        }
        let (near, far) = if side > 0 {
            (line.wide + back, line.wide + back + deep - 1)
        } else {
            (-deep - back, -1 - back)
        };
        let (a, b) = (line.tile(along, near), line.tile(along + run - 1, far));
        let corner = a.min(b);
        let high = corner + size;
        let gap = IVec2::splat(self.shape.gap);
        let (yard_low, yard_high) = yard_behind(corner, size, -street);
        if !self.inside(corner, high)
            || !self.rect_free(corner, high, GROUND | BUILT | PROP | STEP | YARDS)
            || !self.rect_free(corner - gap, high + gap, BUILT)
            || !self.rect_free(yard_low, yard_high, GROUND | BUILT | STEP)
            || !self.survey.stands(corner, size)
            || !clear_of_docks(corner, size)
        {
            return None;
        }
        let door_step =
            corner + turned_tile(it.door.0, it.size, facing) + turned_side(it.door.1, facing).out();
        if self.marked(door_step, KEPT) {
            return None;
        }
        let mut walk = door_step;
        for _ in 0..back {
            let verge = self.survey.road(walk)
                && self.survey.passable(walk)
                && !self.marked(walk, BUILT | PROP);
            if !verge {
                return None;
            }
            walk += street;
        }
        if !line.holds(walk) {
            return None;
        }
        Some(Placed {
            entry,
            role: it.role,
            corner,
            size,
            facing,
            door_step,
            line: at,
            back: -street,
        })
    }

    /// Street a coaching inn's stable bay keeps open before it, nothing set
    /// or stepped onto there: a wagon is turned in off the street.
    fn apron(&self, placed: &Placed) -> (IVec2, IVec2) {
        strip(placed.corner, placed.size, -placed.back, BAY)
    }

    fn apron_clear(&self, placed: &Placed) -> bool {
        let (low, high) = self.apron(placed);
        self.inside(low, high)
            && (low.y..high.y).all(|y| {
                (low.x..high.x).all(|x| {
                    let tile = IVec2::new(x, y);
                    self.marked(tile, GROUND) && !self.marked(tile, BUILT | PROP | STEP)
                })
            })
    }

    fn put(&mut self, placed: Placed) {
        if placed.role == Role::CoachingInn && self.apron_clear(&placed) {
            let (low, high) = self.apron(&placed);
            self.mark(low, high, KEPT);
        }
        let (low, high) = (placed.corner, placed.corner + placed.size);
        self.mark(low, high, BUILT);
        let (yard_low, yard_high) = yard_behind(placed.corner, placed.size, placed.back);
        self.mark(yard_low, yard_high, YARDS);
        self.mark(placed.door_step, placed.door_step + IVec2::ONE, STEP);
        self.placed.push(placed);
    }

    /// How far a lot's middle is from the site's, in half tiles, the longer
    /// way: whole numbers, so every end ranks two lots alike.
    fn distance(&self, corner: IVec2, size: IVec2) -> i64 {
        let off = corner * 2 + size - self.site.centre * 2 - IVec2::ONE;
        i64::from(off.abs().max_element())
    }

    /// The buildings a tier cannot do without, each where its kind is wanted;
    /// a second of a kind away from the first.
    fn civic(&mut self, catalogue: &[Entry]) {
        let reach = i64::from(self.shape.reach) * 2;
        let mut n = 0;
        for &(role, count) in &self.shape.wants {
            let rows: Vec<usize> = (0..catalogue.len())
                .filter(|at| catalogue[*at].role == role)
                .collect();
            for _ in 0..count {
                n += 1;
                if rows.is_empty() {
                    self.wanting.push(role);
                    continue;
                }
                let entry = rows[roll(self.site.seed, PICK, n) as usize % rows.len()];
                let mut candidates = Vec::new();
                for (line, laid) in self.lines.iter().enumerate() {
                    for side in [1, -1] {
                        for along in 0..laid.len {
                            candidates.push((line, side, along));
                        }
                    }
                }
                // The market corner keeps together, round the first of it laid:
                // the bank by the square, its storehouse and guild beside it.
                let corner: Vec<(IVec2, IVec2)> = match CORNER.contains(&role) {
                    true => self
                        .placed
                        .iter()
                        .filter(|placed| CORNER.contains(&placed.role))
                        .map(|placed| (placed.corner, placed.size))
                        .collect(),
                    false => Vec::new(),
                };
                let same: Vec<(IVec2, IVec2)> = self
                    .placed
                    .iter()
                    .filter(|placed| placed.role == role)
                    .map(|placed| (placed.corner, placed.size))
                    .collect();
                let mut best: Option<(i64, Placed)> = None;
                for (line, side, along) in candidates {
                    let Some(placed) = self.fit(line, side, along, entry, catalogue) else {
                        continue;
                    };
                    let d = self.distance(placed.corner, placed.size);
                    let hides = catalogue[entry].storeys >= 2 && hides_street(-placed.back);
                    let fronts = &self.lines[placed.line];
                    let through = fronts.laid && fronts.wide >= self.shape.main_wide;
                    // A town's ways through carry its traffic and its trade; a
                    // tower, a friary or a tannery keeps off them, on a lane.
                    let off_its_street = match role {
                        Role::CoachingInn => !through || !self.apron_clear(&placed),
                        Role::WizardTower | Role::Friary | Role::Tannery => !fronts.laid || through,
                        _ => false,
                    };
                    let beside = corner
                        .iter()
                        .map(|(corner, size)| {
                            let off = (placed.corner * 2 + placed.size) - (*corner * 2 + *size);
                            i64::from(off.abs().max_element())
                        })
                        .min();
                    let mut score = match (role, beside) {
                        (_, Some(beside)) => beside,
                        (Role::Chapel | Role::WizardTower | Role::Friary, _) => {
                            (d - reach * 2 / 5).abs()
                        }
                        (Role::Smithy, _) => (d - reach * 3 / 5).abs(),
                        _ => d,
                    };
                    if let Some(apart) = same
                        .iter()
                        .map(|(corner, size)| {
                            let off = (placed.corner * 2 + placed.size) - (*corner * 2 + *size);
                            i64::from(off.abs().max_element())
                        })
                        .min()
                    {
                        score -= apart.min(reach);
                    }
                    if hides {
                        score += reach * 4;
                    }
                    if off_its_street {
                        score += reach * 4;
                    }
                    if best.as_ref().is_none_or(|(least, _)| score < *least) {
                        best = Some((score, placed));
                    }
                }
                match best {
                    Some((_, placed)) => self.put(placed),
                    None => self.wanting.push(role),
                }
            }
        }
    }

    /// Houses along every street, the nearest free frontage to the square
    /// filled first, so a place that runs out of houses before frontage has
    /// built inward rather than down one street.
    fn houses(&mut self, catalogue: &[Entry]) {
        let homes: Vec<usize> = (0..catalogue.len())
            .filter(|at| catalogue[*at].role == Role::House)
            .collect();
        if homes.is_empty() {
            return;
        }
        let (least, most) = self.shape.houses;
        let wanted = least + (roll(self.site.seed, COUNT, 0) % (most - least + 1) as u32) as i32;
        let weight = |entry: &Entry| {
            let storeys = if entry.storeys >= 2 {
                self.shape.dense
            } else {
                self.shape.loose
            };
            match self.shape.by_beds {
                true => storeys * entry.beds.max(1) as u32,
                false => storeys,
            }
        };
        let weights: Vec<u32> = homes.iter().map(|at| weight(&catalogue[*at])).collect();
        let total: u32 = weights.iter().sum();
        if total == 0 {
            return;
        }
        let mut fronts: Vec<(usize, i32, i32)> = (0..self.lines.len())
            .flat_map(|line| [(line, 1, 0), (line, -1, 0)])
            .collect();
        let mut built = 0;
        while built < wanted {
            let next = fronts
                .iter()
                .enumerate()
                .filter(|(_, (line, _, along))| *along < self.lines[*line].len)
                .min_by_key(|(at, (line, side, along))| {
                    let tile = self.lines[*line].tile(
                        *along,
                        if *side > 0 {
                            self.lines[*line].wide
                        } else {
                            -1
                        },
                    );
                    (self.distance(tile, IVec2::ONE), *at)
                })
                .map(|(at, _)| at);
            let Some(next) = next else {
                break;
            };
            let (line, side, along) = fronts[next];
            let here = self.lines[line].tile(along, 0);
            let across = self.lines[line].across;
            let low = hides_street(if side > 0 { -across } else { across });
            let mut pick = roll_at(self.site.seed, HOUSE, here) % total;
            let first = weights
                .iter()
                .position(|w| {
                    if pick < *w {
                        true
                    } else {
                        pick -= w;
                        false
                    }
                })
                .unwrap_or(0);
            let order = std::iter::once(first).chain((0..homes.len()).filter(|at| *at != first));
            let placed = order
                .filter(|at| weights[*at] > 0 && !(low && catalogue[homes[*at]].storeys >= 2))
                .find_map(|at| self.fit(line, side, along, homes[at], catalogue));
            match placed {
                Some(placed) => {
                    let run = if self.lines[line].step.x != 0 {
                        placed.size.x
                    } else {
                        placed.size.y
                    };
                    fronts[next].2 += run + self.shape.gap;
                    self.put(placed);
                    built += 1;
                }
                None => fronts[next].2 += 1,
            }
        }
        if built < least {
            self.wanting
                .extend(std::iter::repeat_n(Role::House, (least - built) as usize));
        }
    }

    /// A fenced garden behind some houses, its gate toward the house.
    fn gardens(&mut self, catalogue: &[Entry]) {
        for at in 0..self.placed.len() {
            let placed = self.placed[at].clone();
            if catalogue[placed.entry].role != Role::House
                || roll_at(self.site.seed, GARDEN, placed.corner) % 4 >= self.shape.gardens
            {
                continue;
            }
            let back = placed.back;
            let run = if back.x != 0 {
                placed.size.y
            } else {
                placed.size.x
            };
            let run = run.min(6);
            let deep = 3 + (roll_at(self.site.seed, GARDEN, placed.corner + IVec2::ONE) % 2) as i32;
            let size = if back.x != 0 {
                IVec2::new(deep, run)
            } else {
                IVec2::new(run, deep)
            };
            let low = match toward(back) {
                Side::North => IVec2::new(placed.corner.x, placed.corner.y + placed.size.y + 1),
                Side::South => IVec2::new(placed.corner.x, placed.corner.y - 1 - deep),
                Side::East => IVec2::new(placed.corner.x + placed.size.x + 1, placed.corner.y),
                Side::West => IVec2::new(placed.corner.x - 1 - deep, placed.corner.y),
            };
            let high = low + size;
            let fits = self.inside(low, high)
                && self.rect_passable(low, high)
                && self.rect_free(low, high, GROUND | BUILT | PROP | STEP)
                && self.rect_free(low - IVec2::ONE, high + IVec2::ONE, GROUND | STEP)
                && (low.y..high.y)
                    .all(|y| (low.x..high.x).all(|x| !self.survey.road(IVec2::new(x, y))));
            if !fits {
                continue;
            }
            let gate_side = toward(-back);
            let along = match gate_side {
                Side::North | Side::South => size.x,
                Side::East | Side::West => size.y,
            };
            self.mark(low, high, GROUND);
            self.gardens.push(Garden {
                low,
                size,
                gate: (gate_side, along / 2),
                farm: None,
            });
        }
    }

    /// Fields along each edge of the town, outward from a tile past it, each
    /// on level dry ground off every road and as deep as that goes; each deep
    /// enough with a farmhouse at its head, its door to the town and its
    /// field behind it.
    fn fields(&mut self, catalogue: &[Entry]) {
        let wide = self.shape.fields;
        if wide <= 0 {
            return;
        }
        let (low, high) = (self.origin, self.origin + self.extent);
        let (outer_low, outer_high) = (low - IVec2::splat(wide), high + IVec2::splat(wide));
        let margin = IVec2::splat(RING + 1);
        let survey = Survey::of(outer_low - margin, outer_high - outer_low + margin * 2);
        let farm = catalogue.iter().position(|entry| entry.role == Role::Farm);
        let deep = wide - 2;
        // The town's own lots, their gaps and their yards are kept clear of.
        let gap = IVec2::splat(DETACHED_GAP);
        let mut taken: Vec<(IVec2, IVec2)> = self
            .placed
            .iter()
            .flat_map(|placed| {
                [
                    (placed.corner - gap, placed.corner + placed.size + gap),
                    yard_behind(placed.corner, placed.size, placed.back),
                ]
            })
            .collect();
        let mut belt = Belt {
            origin: outer_low,
            extent: outer_high - outer_low,
            fields: Vec::new(),
            farms: Vec::new(),
            tracks: Vec::new(),
        };
        let clear = |taken: &[(IVec2, IVec2)], a: IVec2, b: IVec2| {
            taken
                .iter()
                .all(|(c, d)| !(a.cmplt(*d).all() && c.cmplt(b).all()))
        };
        let level = |a: IVec2, b: IVec2| {
            let area = ((b - a).x * (b - a).y) as u32;
            survey.height(a).is_some_and(|at| {
                survey.count(&survey.roads, a, b) == Some(0)
                    && survey.count(&survey.flat[at as usize], a, b) == Some(area)
            })
        };
        // Each edge: the town's side it faces, where its first field starts
        // along it, how far it runs, and which way is out.
        let edges = [
            (
                Side::North,
                IVec2::new(outer_low.x, low.y - 2),
                IVec2::X,
                IVec2::NEG_Y,
            ),
            (
                Side::South,
                IVec2::new(outer_low.x, high.y + 1),
                IVec2::X,
                IVec2::Y,
            ),
            (
                Side::East,
                IVec2::new(low.x - 2, low.y),
                IVec2::Y,
                IVec2::NEG_X,
            ),
            (
                Side::West,
                IVec2::new(high.x + 1, low.y),
                IVec2::Y,
                IVec2::X,
            ),
        ];
        for (to_town, start, along, out) in edges {
            let span = match along.x != 0 {
                true => outer_high.x - outer_low.x,
                false => high.y - low.y,
            };
            let mut at = 0;
            while at + PLOT_RUN <= span {
                let head = start + along * at;
                // As deep as the ground lets it, out to the belt's edge: a slope
                // or a road part way out leaves a shorter field rather than none.
                let plot = (LEAST_FIELD..=deep).rev().find_map(|d| {
                    let tail = head + along * (PLOT_RUN - 1) + out * (d - 1);
                    let (a, b) = (head.min(tail), head.max(tail) + IVec2::ONE);
                    (level(a, b) && clear(&taken, a, b)).then_some((d, a, b))
                });
                let Some((deep, a, b)) = plot else {
                    at += SLIDE;
                    continue;
                };
                at += PLOT_RUN + PLOT_GAP;
                let mut field_from = 0;
                let mut headed = None;
                // Deep enough for a farmhouse and a field of its own behind.
                let room_for = farm.map(|entry| {
                    let it = &catalogue[entry];
                    let size = turned_size(it.size, facing_for(it.door.1, to_town));
                    let house_deep = if along.x != 0 { size.y } else { size.x };
                    house_deep + gap.x + LEAST_FIELD <= deep
                });
                if let Some(entry) = farm.filter(|_| room_for == Some(true)) {
                    let it = &catalogue[entry];
                    let facing = facing_for(it.door.1, to_town);
                    let size = turned_size(it.size, facing);
                    let (house_run, house_deep) = match along.x != 0 {
                        true => (size.x, size.y),
                        false => (size.y, size.x),
                    };
                    let far = head + out * (house_deep - 1) + along * (house_run - 1);
                    let corner = head.min(far);
                    let fits = corner.cmpge(a).all()
                        && (corner + size).cmple(b).all()
                        && survey.stands(corner, size)
                        && clear_of_docks(corner, size);
                    let fits = fits && clear(&taken, corner - gap, corner + size + gap);
                    if fits {
                        belt.farms.push((entry, corner, facing));
                        headed = Some(corner);
                        taken.push((corner - gap, corner + size + gap));
                        taken.push(yard_behind(corner, size, out));
                        field_from = house_deep + gap.x;
                    }
                }
                let field_deep = deep - field_from;
                if field_deep < LEAST_FIELD {
                    continue;
                }
                let near = head + out * field_from;
                let far = near + along * (PLOT_RUN - 1) + out * (field_deep - 1);
                let (field_low, field_high) = (near.min(far), near.max(far) + IVec2::ONE);
                let size = field_high - field_low;
                let gate_along = if out.y != 0 { size.x } else { size.y };
                taken.push((field_low, field_high));
                belt.fields.push(Garden {
                    low: field_low,
                    size,
                    gate: (to_town, gate_along / 2),
                    farm: headed,
                });
            }
        }
        self.tracks(&mut belt, &survey, catalogue);
        self.belt = Some(belt);
    }

    /// A track from each farmhouse's door to the nearest way: a town street,
    /// a road, or a track laid already. A farmhouse no track reaches is not
    /// built, and its field is left.
    fn tracks(&self, belt: &mut Belt, survey: &Survey, catalogue: &[Entry]) {
        let (low, high) = (belt.origin, belt.origin + belt.extent);
        let in_town = |tile: IVec2| self.slot(tile).is_some();
        let fields: Vec<(IVec2, IVec2)> = belt
            .fields
            .iter()
            .map(|field| (field.low, field.low + field.size))
            .collect();
        let farms: Vec<(usize, IVec2, Side)> = belt.farms.clone();
        let footprint = |entry: usize, corner: IVec2, facing: Side| {
            let size = turned_size(catalogue[entry].size, facing);
            (corner, corner + size)
        };
        let holds = |rect: &(IVec2, IVec2), tile: IVec2| {
            tile.cmpge(rect.0).all() && tile.cmplt(rect.1).all()
        };
        let open = |tile: IVec2, built: &[(IVec2, IVec2)]| {
            tile.cmpge(low).all()
                && tile.cmplt(high).all()
                && survey.passable(tile)
                && !(in_town(tile) && self.marked(tile, BUILT | YARDS | PROP))
                && !fields.iter().any(|rect| holds(rect, tile))
                && !built.iter().any(|rect| holds(rect, tile))
        };
        let mut kept = Vec::new();
        let mut laid: Vec<(IVec2, IVec2)> = Vec::new();
        let sides = [IVec2::X, IVec2::Y, IVec2::NEG_X, IVec2::NEG_Y];
        for (entry, corner, facing) in farms {
            let it = &catalogue[entry];
            let step = corner
                + turned_tile(it.door.0, it.size, facing)
                + turned_side(it.door.1, facing).out();
            let built: Vec<(IVec2, IVec2)> = belt
                .farms
                .iter()
                .flat_map(|(e, c, f)| {
                    let (a, b) = footprint(*e, *c, *f);
                    let behind = -turned_side(catalogue[*e].door.1, *f).out();
                    [(a, b), yard_behind(a, b - a, behind)]
                })
                .collect();
            let reached = |tile: IVec2| {
                let (square_low, square_high) = self.square;
                self.lines.iter().any(|line| line.laid && line.holds(tile))
                    || (tile.cmpge(square_low).all() && tile.cmplt(square_high).all())
                    || (survey.road(tile) && survey.passable(tile))
                    || laid.iter().any(|rect| holds(rect, tile))
            };
            if !open(step, &built) {
                continue;
            }
            let mut came: std::collections::HashMap<IVec2, IVec2> = Default::default();
            let mut frontier = std::collections::VecDeque::from([step]);
            came.insert(step, step);
            let mut found = None;
            while let Some(at) = frontier.pop_front() {
                if at != step && reached(at) {
                    found = Some(at);
                    break;
                }
                for d in sides {
                    let next = at + d;
                    let on_site = next.cmpge(low).all() && next.cmplt(high).all();
                    if !on_site
                        || came.contains_key(&next)
                        || !(reached(next) || open(next, &built))
                    {
                        continue;
                    }
                    came.insert(next, at);
                    frontier.push_back(next);
                }
            }
            let Some(end) = found else {
                continue;
            };
            let mut path = Vec::new();
            let mut at = came[&end];
            while at != step {
                path.push(at);
                at = came[&at];
            }
            path.push(step);
            path.reverse();
            let mut runs = Vec::new();
            let mut run = 0;
            let mut whole = true;
            while run < path.len() {
                let toward = path
                    .get(run + 1)
                    .map_or(end - path[run], |next| *next - path[run]);
                let mut len = 1;
                while run + len < path.len() && path[run + len] - path[run + len - 1] == toward {
                    len += 1;
                }
                let across = if toward.x != 0 { IVec2::Y } else { IVec2::X };
                let start = path[run];
                let side = [across, -across].into_iter().find(|side| {
                    (0..=len as i32).all(|i| {
                        let tile = start + toward * i + *side;
                        let on_site = tile.cmpge(low).all() && tile.cmplt(high).all();
                        on_site && (open(tile, &built) || reached(tile))
                    })
                });
                let Some(side) = side else {
                    whole = false;
                    break;
                };
                // On into the next run's first tile, or the way it meets, so no
                // run is narrower than a lane however short it is.
                let last = start + toward * len as i32;
                let (a, b) = (
                    start.min(last).min(start + side),
                    start.max(last).max(last + side),
                );
                runs.push((a, b + IVec2::ONE));
                run += len;
            }
            if !whole {
                continue;
            }
            laid.extend(runs);
            kept.push((entry, corner, facing));
        }
        belt.farms = kept;
        belt.tracks = laid;
    }

    /// Open ground a prop may stand on: on the site, walkable and dry, off
    /// every road, and in nobody's way in.
    fn prop_ok(&self, tile: IVec2) -> bool {
        self.slot(tile).is_some()
            && self.survey.passable(tile)
            && !self.survey.road(tile)
            && !self.marked(tile, BUILT | PROP | STEP | KEPT)
            && [IVec2::X, IVec2::Y, IVec2::NEG_X, IVec2::NEG_Y]
                .iter()
                .all(|d| !self.marked(tile + *d, STEP))
    }

    fn prop(&mut self, piece: &'static str, tile: IVec2) -> bool {
        if !self.prop_ok(tile) {
            return false;
        }
        self.mark(tile, tile + IVec2::ONE, PROP);
        self.props.push((piece, tile));
        true
    }

    fn props(&mut self, catalogue: &[Entry]) {
        let (low, high) = self.square;
        // Where a street meets the square is kept open, or a stall stands in
        // the way in.
        for y in low.y..high.y {
            for x in low.x..high.x {
                let tile = IVec2::new(x, y);
                let mouth = [IVec2::X, IVec2::Y, IVec2::NEG_X, IVec2::NEG_Y]
                    .iter()
                    .map(|d| tile + *d)
                    .any(|next| {
                        (next.cmplt(low).any() || next.cmpge(high).any())
                            && self.marked(next, GROUND)
                    });
                if mouth {
                    self.mark(tile, tile + IVec2::ONE, KEPT);
                }
            }
        }
        let middle = (low + high) / 2;
        // Off the road where one crosses the square.
        [
            IVec2::ZERO,
            IVec2::X,
            IVec2::NEG_X,
            IVec2::Y,
            IVec2::NEG_Y,
            IVec2::new(2, 0),
            IVec2::new(-2, 0),
        ]
        .iter()
        .any(|off| self.prop("well", middle + *off));
        let last = high - IVec2::ONE;
        for corner in [
            low,
            last,
            IVec2::new(low.x, last.y),
            IVec2::new(last.x, low.y),
        ] {
            self.prop("lantern", corner);
        }
        if self.site.tier >= Tier::Village {
            let wares = ["crate", "sack", "barrel"];
            let mut n = 0;
            for y in (low.y + 2..last.y - 1).step_by(3) {
                if self.prop("stall_e", IVec2::new(low.x, y)) {
                    self.prop(wares[n % 3], IVec2::new(low.x, y + 1));
                    n += 1;
                }
            }
            if self.site.tier >= Tier::Town {
                for x in (low.x + 2..last.x - 1).step_by(3) {
                    if self.prop("stall_s", IVec2::new(x, low.y)) {
                        self.prop(wares[n % 3], IVec2::new(x + 1, low.y));
                        n += 1;
                    }
                }
            }
        }
        // Lamps down every street wide enough to keep a way past them.
        let lamps: Vec<IVec2> = self
            .lines
            .iter()
            .filter(|line| line.laid && line.wide >= 3)
            .flat_map(|line| {
                (LAMP_EVERY / 2..line.len)
                    .step_by(LAMP_EVERY as usize)
                    .map(move |along| line.tile(along, 0))
            })
            .collect();
        for lamp in lamps {
            let crossing = self
                .lines
                .iter()
                .filter(|line| line.laid && line.holds(lamp))
                .count()
                > 1;
            if !crossing {
                self.prop("lantern", lamp);
            }
        }
        // A forge is fed and cooled beside its door.
        let forges: Vec<Placed> = self
            .placed
            .iter()
            .filter(|placed| catalogue[placed.entry].role == Role::Smithy)
            .cloned()
            .collect();
        for forge in forges {
            let street = -forge.back;
            let line = &self.lines[forge.line];
            let ends = [line.step, -line.step];
            for (end, piece) in ends.into_iter().zip(["trough_x", "woodpile_x"]) {
                let front = if street.x + street.y > 0 {
                    forge.corner + forge.size - IVec2::ONE
                } else {
                    forge.corner
                };
                let beyond = if end.x + end.y > 0 {
                    forge.corner + forge.size - IVec2::ONE
                } else {
                    forge.corner
                };
                let tile = if end.x != 0 {
                    IVec2::new(beyond.x + end.x, front.y)
                } else {
                    IVec2::new(front.x, beyond.y + end.y)
                };
                self.prop(piece, tile);
            }
        }
        self.post_boxes(catalogue);
    }

    /// A town's post box on its square's east edge, and a city's second by
    /// its inn's door, else on the square's north edge. Never on a way: a
    /// wagon is walked round every corner and down every street.
    fn post_boxes(&mut self, catalogue: &[Entry]) {
        if self.site.tier < Tier::Town {
            return;
        }
        let (low, high) = self.square;
        let (last, middle) = (high - IVec2::ONE, (low + high) / 2);
        // Out from the middle, past the high street a square is crossed by.
        let reach = self.shape.main_wide / 2 + 3;
        let slide: Vec<i32> = (0..=reach).flat_map(|k| [k, -k]).skip(1).collect();
        let east: Vec<IVec2> = slide
            .iter()
            .map(|k| IVec2::new(last.x, middle.y + k))
            .collect();
        let north: Vec<IVec2> = slide
            .iter()
            .map(|k| IVec2::new(middle.x + k, last.y))
            .collect();
        self.post_box(&east);
        if self.site.tier < Tier::City {
            return;
        }
        let by_inn: Vec<IVec2> = self
            .placed
            .iter()
            .filter(|placed| catalogue[placed.entry].role == Role::Inn)
            .flat_map(|inn| {
                let along = self.lines[inn.line].step;
                [2, -2, 3, -3].map(|k| inn.door_step + along * k)
            })
            .collect();
        if !self.post_box(&by_inn) {
            self.post_box(&north);
        }
    }

    fn post_box(&mut self, tiles: &[IVec2]) -> bool {
        tiles.iter().any(|tile| {
            !self.lines.iter().any(|line| line.laid && line.holds(*tile))
                && self.prop("post_box", *tile)
        })
    }

    fn finish(self, catalogue: &[Entry]) -> Generated {
        let (origin, extent) = match &self.belt {
            Some(belt) => (belt.origin, belt.extent),
            None => (self.origin, self.extent),
        };
        let local = |tile: IVec2| tile - origin;
        let mut counts: Vec<(Role, i32)> = Vec::new();
        let catalogue_ids: Vec<String> = self
            .placed
            .iter()
            .map(|placed| {
                let n = match counts.iter_mut().find(|(role, _)| *role == placed.role) {
                    Some((_, n)) => {
                        *n += 1;
                        *n
                    }
                    None => {
                        counts.push((placed.role, 1));
                        1
                    }
                };
                if n == 1 {
                    placed.role.name().to_string()
                } else {
                    format!("{}_{n}", placed.role.name())
                }
            })
            .collect();
        let square_name = match self.site.tier {
            Tier::Hamlet => "the green",
            Tier::Village => "the square",
            Tier::Town | Tier::City => "the market square",
        };
        let mut grounds = Vec::new();
        if self.square.1 != self.square.0 {
            let (low, high) = self.square;
            grounds.push(GroundArea {
                kind: GroundKind::Paving as i32,
                x: local(low).x,
                y: local(low).y,
                w: (high - low).x,
                d: (high - low).y,
                name: Some(square_name.to_string()),
                fence: None,
                span: None,
                depth: None,
                bridge: None,
                farm: None,
            });
        }
        for line in self.lines.iter().filter(|line| line.laid) {
            let crossing = proto(toward(line.step.abs()));
            for (from, to, deck) in line.stretches() {
                let (low, high) = line.rows(from, to);
                let area = |kind: GroundKind, name: Option<String>, span: Option<i32>| GroundArea {
                    kind: kind as i32,
                    x: local(low).x,
                    y: local(low).y,
                    w: (high - low).x,
                    d: (high - low).y,
                    name,
                    fence: None,
                    span,
                    depth: None,
                    bridge: None,
                    farm: None,
                };
                let kind = match (line.wide >= MAIN_STREET, line.name) {
                    (true, _) => GroundKind::Street,
                    (false, Some("the path in")) => GroundKind::Alley,
                    (false, _) => GroundKind::Lane,
                };
                match deck {
                    false => grounds.push(area(kind, line.name.map(str::to_string), None)),
                    true => {
                        grounds.push(area(GroundKind::Water, None, None));
                        grounds.push(area(
                            GroundKind::Bridge,
                            Some("the bridge".to_string()),
                            Some(crossing),
                        ));
                    }
                }
            }
        }
        // A farm's track is a path to its door, walked and not driven.
        for (low, high) in self.belt.iter().flat_map(|belt| belt.tracks.iter()) {
            grounds.push(GroundArea {
                kind: GroundKind::Alley as i32,
                x: local(*low).x,
                y: local(*low).y,
                w: (*high - *low).x,
                d: (*high - *low).y,
                name: None,
                fence: None,
                span: None,
                depth: None,
                bridge: None,
                farm: None,
            });
        }
        // A field's farm by the id its farmhouse's lot is given below, if the
        // farmhouse at its head was kept.
        let farm_of = |corner: IVec2| {
            self.belt
                .iter()
                .flat_map(|belt| belt.farms.iter())
                .position(|(_, at, _)| *at == corner)
                .map(farm_id)
        };
        let fields = self.belt.iter().flat_map(|belt| belt.fields.iter());
        for garden in self.gardens.iter().chain(fields) {
            grounds.push(GroundArea {
                kind: GroundKind::Garden as i32,
                x: local(garden.low).x,
                y: local(garden.low).y,
                w: garden.size.x,
                d: garden.size.y,
                name: None,
                fence: Some(GroundFence {
                    gates: vec![FenceGate {
                        side: proto(garden.gate.0),
                        at: garden.gate.1,
                    }],
                }),
                span: None,
                depth: None,
                bridge: None,
                farm: garden.farm.and_then(farm_of),
            });
        }
        Generated {
            tier: self.site.tier,
            layout: SettlementLayout {
                placement: Some(SettlementPlacement {
                    mode: PlacementMode::Generated as i32,
                    x: origin.x,
                    y: origin.y,
                    region: Some(PlacementRegion {
                        x: self.site.seed.x,
                        y: self.site.seed.y,
                    }),
                }),
                width: extent.x,
                depth: extent.y,
                lots: self
                    .placed
                    .iter()
                    .zip(catalogue_ids)
                    .map(|(placed, id)| SettlementLot {
                        id,
                        building_ref: catalogue[placed.entry].slug.clone(),
                        x: local(placed.corner).x,
                        y: local(placed.corner).y,
                        facing: proto(placed.facing),
                        terrace: None,
                        for_sale: None,
                    })
                    .chain(
                        self.belt
                            .iter()
                            .flat_map(|belt| belt.farms.iter())
                            .enumerate()
                            .map(|(nth, (entry, corner, facing))| SettlementLot {
                                id: farm_id(nth),
                                building_ref: catalogue[*entry].slug.clone(),
                                x: local(*corner).x,
                                y: local(*corner).y,
                                facing: proto(*facing),
                                terrace: None,
                                for_sale: None,
                            }),
                    )
                    .collect(),
                grounds,
                props: self
                    .props
                    .iter()
                    .map(|(piece, tile)| GroundProp {
                        piece: piece.to_string(),
                        x: local(*tile).x as f32 + 0.5,
                        y: local(*tile).y as f32 + 0.5,
                        z: None,
                    })
                    .collect(),
                walls: Vec::new(),
                wall_storeys: None,
                gates: Vec::new(),
                terraces: Vec::new(),
                sold_at: None,
            },
            wanting: self.wanting,
        }
    }
}

/// Whether a layout keeps every rule a `docs/mapdb` settlement row is baked
/// to, its lots built from the baked rows: the bake's own check, run here.
pub fn check(layout: &SettlementLayout) -> Result<(), SiteFault> {
    check_with(layout, |slug| {
        buildings()
            .iter()
            .find(|row| row.slug == slug)
            .map(|row| &row.layout)
    })
}

/// [`check`], its lots built from whatever `building` names.
pub fn check_with<'a>(
    layout: &SettlementLayout,
    building: impl Fn(&str) -> Option<&'a BuildingLayout>,
) -> Result<(), SiteFault> {
    check_site(layout, building)
}

/// The sites of every node in the `span` squares either way of `middle`, in
/// square order: what the world would build round there.
pub fn sites_near(middle: IVec2, span: i32) -> Vec<Site> {
    let home = region_of(middle);
    (-span..=span)
        .flat_map(|y| (-span..=span).map(move |x| home + IVec2::new(x, y)))
        .filter_map(site_of)
        .collect()
}

#[cfg(test)]
mod tests {
    use std::collections::{HashMap, HashSet, VecDeque};
    use std::time::Instant;

    use super::*;

    /// Every tier is counted in what the world looks round a tile by: one
    /// left out would reach past what roads and lookups allow for.
    #[test]
    fn no_tier_reaches_past_the_furthest_counted() {
        assert!(Tier::ALL.iter().all(|tier| tier.takes() <= MOST_REACH));
        assert!(Tier::ALL.iter().any(|tier| tier.takes() == MOST_REACH));
    }

    /// A role a tier row wants is named once, and every tier has its row.
    #[test]
    fn every_role_is_named_once_and_every_tier_has_its_row() {
        let roles: HashSet<Role> = ROLES.iter().map(|(_, role)| *role).collect();
        let names: HashSet<&str> = ROLES.iter().map(|(name, _)| *name).collect();
        assert_eq!((roles.len(), names.len()), (ROLES.len(), ROLES.len()));
        for (name, role) in ROLES {
            assert_eq!(Role::named(name), Some(role));
        }
        for tier in Tier::ALL {
            assert!(tier.reach() > 0, "{tier:?}");
        }
    }

    /// The first `n` sites of a tier found walking out from the spawn, and a
    /// city made of a town's node where no square has rolled one nearby.
    fn sites(tier: Tier, n: usize) -> Vec<Site> {
        let mut found = Vec::new();
        for span in 0i32..12 {
            for y in -span..=span {
                for x in -span..=span {
                    if x.abs().max(y.abs()) != span {
                        continue;
                    }
                    let Some(site) = site_of(IVec2::new(x, y)) else {
                        continue;
                    };
                    let wanted =
                        site.tier == tier || (tier == Tier::City && site.tier == Tier::Town);
                    if wanted && found.len() < n {
                        found.push(Site { tier, ..site });
                    }
                }
            }
        }
        assert_eq!(found.len(), n, "too few {tier:?} nodes near the spawn");
        found
    }

    #[test]
    fn a_site_lays_out_the_same_however_often_asked() {
        let catalogue = catalogue();
        for tier in Tier::ALL {
            for site in sites(tier, 2) {
                assert_eq!(
                    generate_with(&site, &catalogue),
                    generate_with(&site, &catalogue),
                    "{site:?} laid out two ways"
                );
            }
        }
    }

    #[test]
    fn another_seed_lays_out_another_place() {
        let catalogue = catalogue();
        for tier in Tier::ALL {
            let site = sites(tier, 1)[0];
            let other = Site {
                seed: site.seed + IVec2::new(101, -37),
                ..site
            };
            assert_ne!(
                generate_with(&site, &catalogue).layout,
                generate_with(&other, &catalogue).layout,
                "{tier:?} ignored its seed"
            );
        }
    }

    #[test]
    fn every_layout_passes_the_bakes_check() {
        let catalogue = catalogue();
        for tier in Tier::ALL {
            for site in sites(tier, 3) {
                let made = generate_with(&site, &catalogue);
                check(&made.layout).unwrap_or_else(|why| panic!("{site:?}: {why}"));
            }
        }
    }

    #[test]
    fn a_town_has_a_post_box_a_city_two_and_a_hamlet_none() {
        let catalogue = catalogue();
        for tier in Tier::ALL {
            for site in sites(tier, 3) {
                let made = generate_with(&site, &catalogue);
                let boxes = made
                    .layout
                    .props
                    .iter()
                    .filter(|prop| prop.piece == "post_box")
                    .count();
                let wanted = match made.tier {
                    Tier::Hamlet | Tier::Village => 0..=0,
                    Tier::Town => 1..=1,
                    Tier::City => 1..=2,
                };
                assert!(wanted.contains(&boxes), "{boxes} post boxes in {site:?}");
            }
        }
    }

    #[test]
    fn the_check_refuses_what_the_bake_refuses() {
        let catalogue = catalogue();
        let made = generate_with(&sites(Tier::Village, 1)[0], &catalogue).layout;
        assert!(made.lots.len() >= 2);
        let mut crowded = made.clone();
        crowded.lots[1].x = crowded.lots[0].x;
        crowded.lots[1].y = crowded.lots[0].y;
        assert!(check(&crowded).is_err());
        let mut unknown = made.clone();
        unknown.lots[0].building_ref = "castle-in-the-air".into();
        assert!(check(&unknown).is_err());
        let mut outside = made.clone();
        outside.lots[0].x = outside.width;
        assert!(check(&outside).is_err());
        let mut twice = made.clone();
        twice.lots[1].id = twice.lots[0].id.clone();
        assert!(check(&twice).is_err());
        let mut unkeyed = made;
        if let Some(placement) = unkeyed.placement.as_mut() {
            placement.region = None;
        }
        assert_eq!(
            check(&unkeyed).map_err(|fault| fault.field),
            Err("placement.region".to_string())
        );
    }

    /// Asked of the world directly rather than the survey, so a survey that
    /// read the ground wrong fails here.
    #[test]
    fn every_lot_stands_on_open_level_dry_ground() {
        let catalogue = catalogue();
        for tier in Tier::ALL {
            for site in sites(tier, 3) {
                let made = generate_with(&site, &catalogue).layout;
                let origin = origin_of(&made);
                for lot in &made.lots {
                    let entry = entry_of(&catalogue, lot);
                    let corner = origin + IVec2::new(lot.x, lot.y);
                    let size = turned_size(entry.size, side(lot.facing));
                    assert!(
                        stands_clear(corner, size),
                        "{} at {corner} in {site:?}",
                        lot.id
                    );
                    for y in 0..size.y {
                        for x in 0..size.x {
                            let tile = corner + IVec2::new(x, y);
                            // The baked world's: `structures::covers` holds the
                            // generated places too, this one among them.
                            assert!(
                                !BuiltIndex::world().covers(tile),
                                "{} over a structure",
                                lot.id
                            );
                            assert!(
                                !crate::settlement::covers(tile),
                                "{} in a baked place",
                                lot.id
                            );
                        }
                    }
                }
            }
        }
    }

    fn origin_of(made: &SettlementLayout) -> IVec2 {
        let placed = made.placement.expect("a generated site is placed");
        IVec2::new(placed.x, placed.y)
    }

    fn entry_of<'a>(catalogue: &'a [Entry], lot: &SettlementLot) -> &'a Entry {
        catalogue
            .iter()
            .find(|entry| entry.slug == lot.building_ref)
            .unwrap_or_else(|| panic!("{} names no entry", lot.id))
    }

    /// Lots clear of every street, square and garden, and each other.
    #[test]
    fn nothing_is_built_on_open_ground() {
        let catalogue = catalogue();
        for tier in Tier::ALL {
            for site in sites(tier, 3) {
                let made = generate_with(&site, &catalogue).layout;
                for lot in &made.lots {
                    let size = turned_size(entry_of(&catalogue, lot).size, side(lot.facing));
                    for ground in &made.grounds {
                        let apart = lot.x + size.x <= ground.x
                            || ground.x + ground.w <= lot.x
                            || lot.y + size.y <= ground.y
                            || ground.y + ground.d <= lot.y;
                        assert!(apart, "{} on {:?} in {site:?}", lot.id, ground.name);
                    }
                }
            }
        }
    }

    /// From the middle of the square every building's door is walked to, with
    /// room between what a place builds.
    #[test]
    fn a_place_keeps_its_room() {
        use kbve_registry::site::spacing::{
            ALLEY, SQUARE_DEPTH_MOST, SQUARE_PER_STOREY, STREET as STREET_WIDE,
        };
        for tier in Tier::ALL {
            let shape = tier.shape();
            let tallest = if tier == Tier::Hamlet { 1 } else { 2 };
            let deep = (SQUARE_PER_STOREY * tallest).min(SQUARE_DEPTH_MOST);
            // Jitter takes up to a tile off.
            assert!(shape.square.min_element() > deep, "{tier:?}'s square");
            assert!(shape.gap >= DETACHED_GAP, "{tier:?}");
            assert!(shape.main_wide >= shape.lane_wide && shape.lane_wide >= LANE);
            if tier >= Tier::Town {
                assert!((shape.main_wide, shape.lane_wide) >= (MAIN_STREET, STREET_WIDE));
            }
        }
        let catalogue = catalogue();
        let meets =
            |a: (IVec2, IVec2), b: (IVec2, IVec2)| a.0.cmplt(b.1).all() && b.0.cmplt(a.1).all();
        for tier in Tier::ALL {
            for site in sites(tier, 3) {
                let made = generate_with(&site, &catalogue).layout;
                let rects: Vec<(IVec2, IVec2)> = made
                    .lots
                    .iter()
                    .map(|lot| {
                        let low = IVec2::new(lot.x, lot.y);
                        (
                            low,
                            low + turned_size(entry_of(&catalogue, lot).size, side(lot.facing)),
                        )
                    })
                    .collect();
                let ways: Vec<(IVec2, IVec2)> = made
                    .grounds
                    .iter()
                    .filter(|ground| ground.kind != GroundKind::Garden as i32)
                    .map(|ground| {
                        let low = IVec2::new(ground.x, ground.y);
                        (low, low + IVec2::new(ground.w, ground.d))
                    })
                    .collect();
                for ground in &made.grounds {
                    if !matches!(ground.name.as_deref(), Some("the way in" | "the path in")) {
                        assert!(
                            ground.w.min(ground.d) >= ALLEY,
                            "{:?} in {site:?}",
                            ground.name
                        );
                    }
                }
                for (at, lot) in made.lots.iter().enumerate() {
                    let (low, high) = rects[at];
                    let apart = (
                        low - IVec2::splat(DETACHED_GAP),
                        high + IVec2::splat(DETACHED_GAP),
                    );
                    for (other, rect) in rects.iter().enumerate() {
                        assert!(
                            other == at || !meets(apart, *rect),
                            "{} crowds in {site:?}",
                            lot.id
                        );
                    }
                    let entry = entry_of(&catalogue, lot);
                    let front = turned_side(entry.door.1, side(lot.facing));
                    let yard = yard_behind(low, high - low, -front.out());
                    for (other, rect) in rects.iter().enumerate() {
                        assert!(
                            other == at || !meets(yard, *rect),
                            "{}'s yard in {site:?}",
                            lot.id
                        );
                    }
                    for way in &ways {
                        assert!(!meets(yard, *way), "{}'s yard is a way in {site:?}", lot.id);
                    }
                    if entry.role == Role::House && entry.storeys >= 2 {
                        assert!(
                            !hides_street(front.out()),
                            "{} hides its street in {site:?}",
                            lot.id
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn every_door_is_walked_to_from_the_square() {
        let catalogue = catalogue();
        for tier in Tier::ALL {
            for site in sites(tier, 3) {
                let made = generate_with(&site, &catalogue).layout;
                let origin = origin_of(&made);
                let mut way: HashSet<IVec2> = HashSet::new();
                for ground in made
                    .grounds
                    .iter()
                    .filter(|ground| ground.kind != GroundKind::Garden as i32)
                {
                    for y in ground.y..ground.y + ground.d {
                        for x in ground.x..ground.x + ground.w {
                            way.insert(IVec2::new(x, y));
                        }
                    }
                }
                for y in 0..made.depth {
                    for x in 0..made.width {
                        let tile = IVec2::new(x, y);
                        if road_at((origin + tile).as_vec2() + Vec2::splat(0.5)) > 0.0
                            && walkable(origin + tile)
                        {
                            way.insert(tile);
                        }
                    }
                }
                let square = &made.grounds[0];
                let start = IVec2::new(square.x + square.w / 2, square.y + square.d / 2);
                let mut reached = HashSet::from([start]);
                let mut frontier = VecDeque::from([start]);
                while let Some(at) = frontier.pop_front() {
                    for step in [IVec2::X, IVec2::Y, IVec2::NEG_X, IVec2::NEG_Y] {
                        let next = at + step;
                        if way.contains(&next) && walkable(origin + next) && reached.insert(next) {
                            frontier.push_back(next);
                        }
                    }
                }
                for lot in &made.lots {
                    let step = door_step(lot, entry_of(&catalogue, lot));
                    assert!(
                        reached.contains(&step),
                        "{}'s door at {step} is cut off in {site:?}",
                        lot.id
                    );
                }
            }
        }
    }

    #[test]
    fn a_place_has_what_its_tier_wants() {
        let catalogue = catalogue();
        let missing: Vec<Role> = [Role::Guild, Role::Market]
            .into_iter()
            .filter(|role| catalogue.iter().all(|entry| entry.role != *role))
            .collect();
        for tier in Tier::ALL {
            for site in sites(tier, 3) {
                let made = generate_with(&site, &catalogue);
                let mut have: HashMap<Role, i32> = HashMap::new();
                for lot in &made.layout.lots {
                    *have.entry(entry_of(&catalogue, lot).role).or_default() += 1;
                }
                for &(role, n) in &made.tier.shape().wants {
                    let short = made.wanting.iter().filter(|it| **it == role).count() as i32;
                    assert_eq!(
                        have.get(&role).copied().unwrap_or(0) + short,
                        n,
                        "{role:?} in {site:?}"
                    );
                    if !missing.contains(&role) && matches!(role, Role::Inn) {
                        assert_eq!(short, 0, "no room for an inn in {site:?}");
                    }
                }
                let houses = have.get(&Role::House).copied().unwrap_or(0);
                let trades: i32 = have
                    .iter()
                    .filter(|(role, _)| **role != Role::House)
                    .map(|(_, n)| n)
                    .sum();
                assert!(
                    houses > trades,
                    "{houses} houses and {trades} trades in {site:?}"
                );
                let short = made.wanting.iter().filter(|it| **it == Role::House).count() as i32;
                assert!(
                    houses + short >= made.tier.shape().houses.0,
                    "{houses} houses and no word of the rest in {site:?}"
                );
                assert!(houses > 0, "a place with nobody living in it at {site:?}");
            }
        }
    }

    #[test]
    fn a_trade_fronts_the_street_its_traffic_wants() {
        let catalogue = catalogue();
        let (mut through, mut lanes, mut inns, mut quiet) = (0, 0, 0, 0);
        for tier in [Tier::Town, Tier::City] {
            for site in sites(tier, 6) {
                let mut laying = Laying::new(&site, site.tier.reach());
                if !laying.square() {
                    continue;
                }
                laying.streets();
                laying.hook();
                laying.corners();
                laying.civic(&catalogue);
                for placed in &laying.placed {
                    let line = &laying.lines[placed.line];
                    let wide = line.laid && line.wide >= laying.shape.main_wide;
                    match placed.role {
                        Role::CoachingInn => {
                            inns += 1;
                            through += i32::from(wide);
                            let (low, high) = laying.apron(placed);
                            let kept = (low.y..high.y).all(|y| {
                                (low.x..high.x).all(|x| laying.marked(IVec2::new(x, y), KEPT))
                            });
                            assert!(!wide || kept, "a bay left open to the lamps in {site:?}");
                        }
                        Role::WizardTower | Role::Friary | Role::Tannery => {
                            quiet += 1;
                            lanes += i32::from(line.laid && !wide);
                        }
                        _ => {}
                    }
                }
            }
        }
        assert!(inns > 0 && quiet > 0);
        assert!(
            through * 5 >= inns * 4,
            "{through} of {inns} inns on a way through"
        );
        assert!(lanes * 5 >= quiet * 4, "{lanes} of {quiet} on a lane");
    }

    #[test]
    fn a_layout_reaches_its_roads() {
        let catalogue = catalogue();
        for tier in Tier::ALL {
            for site in sites(tier, 3) {
                let made = generate_with(&site, &catalogue).layout;
                let origin = origin_of(&made);
                // On it or beside it, as `hook` asks of a way before laying one to it.
                let on_or_by = |tile: IVec2| {
                    [IVec2::ZERO, IVec2::X, IVec2::Y, IVec2::NEG_X, IVec2::NEG_Y]
                        .into_iter()
                        .any(|d| road_at((tile + d).as_vec2() + Vec2::splat(0.5)) > 0.0)
                };
                let meets = made.grounds.iter().any(|ground| {
                    (ground.y..ground.y + ground.d).any(|y| {
                        (ground.x..ground.x + ground.w).any(|x| on_or_by(origin + IVec2::new(x, y)))
                    })
                });
                assert!(meets, "{site:?} is laid out off the road");
            }
        }
    }

    #[test]
    fn a_city_is_laid_out_quickly() {
        let catalogue = catalogue();
        // The nearest city with room for one: a river either side of a site leaves a town.
        let site = sites(Tier::City, 10)
            .into_iter()
            .find(|site| generate_with(site, &catalogue).layout.lots.len() > 30)
            .expect("no city near the spawn has room");
        let began = Instant::now();
        let made = generate_with(&site, &catalogue);
        let took = began.elapsed();
        assert!(made.layout.lots.len() > 30);
        assert!(took.as_millis() < 1_500, "a city took {took:?}");
    }

    #[test]
    fn a_turned_door_opens_the_way_it_was_turned() {
        for facing in TURN {
            let size = IVec2::new(10, 6);
            let tile = IVec2::new(9, 2);
            let turned = turned_tile(tile, size, facing);
            let footprint = turned_size(size, facing);
            assert!(turned.cmpge(IVec2::ZERO).all() && turned.cmplt(footprint).all());
            let out = turned + turned_side(Side::East, facing).out();
            assert!(
                out.cmplt(IVec2::ZERO).any() || out.cmpge(footprint).any(),
                "a door on the outer wall opens indoors facing {facing:?}"
            );
        }
        for door in TURN {
            for want in TURN {
                assert_eq!(turned_side(door, facing_for(door, want)), want);
            }
        }
    }

    #[test]
    fn a_generated_place_is_keyed_by_its_region() {
        let catalogue = catalogue();
        let site = sites(Tier::Village, 1)[0];
        let made = generate_with(&site, &catalogue);
        let placement = made.layout.placement.expect("a place with no placement");
        assert_eq!(placement.mode, PlacementMode::Generated as i32);
        assert_eq!(made.region(), site.seed);
        let keys: Vec<LotKey> = made.keyed().map(|(key, _)| key).collect();
        assert_eq!(keys.len(), made.layout.lots.len());
        assert!(keys.iter().enumerate().all(|(at, key)| *key
            == LotKey {
                region: site.seed,
                lot: at as u16
            }));
    }

    #[test]
    fn a_node_generates_by_its_kind() {
        let gates: Vec<IVec2> = POSTS
            .iter()
            .map(|post| {
                region_of(
                    ((post.stands + ARRIVE) / TILE_SIZE as f32)
                        .floor()
                        .as_ivec2(),
                )
            })
            .collect();
        for y in -6..=6 {
            for x in -6..=6 {
                let region = IVec2::new(x, y);
                let kind = node(region).kind;
                let Some(site) = site_of(region) else {
                    continue;
                };
                match (kind, site.tier) {
                    (Kind::Hamlet, Tier::Hamlet)
                    | (Kind::Village, Tier::Village)
                    | (Kind::Town, Tier::Town) => {}
                    (Kind::Town, Tier::City) => {
                        assert!(
                            !gates.contains(&region),
                            "{region}: a gate's town is a city"
                        )
                    }
                    other => panic!("{region}: {other:?}"),
                }
                let (low, high) = site.bounds();
                for row in settlements() {
                    assert!(
                        !(low.cmplt(row.origin + row.extent).all() && row.origin.cmplt(high).all()),
                        "{region} is laid out over {}",
                        row.slug
                    );
                }
            }
        }
    }

    #[test]
    fn a_place_is_built_only_of_rows_that_stand_alone() {
        let slugs: Vec<String> = catalogue().into_iter().map(|entry| entry.slug).collect();
        for walled in ["tower", "corner-tower", "gatehouse", "keep", "cathedral"] {
            assert!(
                !slugs.iter().any(|slug| slug == walled),
                "{walled} in {slugs:?}"
            );
        }
        for terraced in ["row-house", "row-house-wide", "row-shop"] {
            assert!(
                !slugs.iter().any(|slug| slug == terraced),
                "{terraced} in {slugs:?}"
            );
        }
        for village in [
            "cottage",
            "inn",
            "bakery",
            "smithy",
            "chapel",
            "general-store",
        ] {
            assert!(
                slugs.iter().any(|slug| slug == village),
                "no {village} in {slugs:?}"
            );
        }
        let barracks = buildings()
            .iter()
            .find(|row| row.slug == "barracks")
            .expect("no barracks");
        assert_eq!(
            Role::of(barracks),
            Some(Role::Barracks),
            "a barracks is no chapel"
        );
    }
}
