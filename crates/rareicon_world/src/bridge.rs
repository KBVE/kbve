//! Where a way crosses water, it crosses on a bridge: a straight deck of
//! whole tiles, both its ends on dry ground.
//!
//! The rule for walking one is here alone, for both ends. Its deck is ground,
//! at the ground's storey and lifted by [`height`]; its sides are rails no
//! step crosses; the water under it is still water to
//! [`crate::terrain::is_water`].
//!
//! A kind is a `docs/mapdb` row whose `sub_kind` is `bridge`, and its pieces,
//! never code. In the country `settle::network` lays them, a function of the
//! net and so the same on every end; in a town a bridge is one of its ways,
//! changed by a [`BridgeSwap`] and never a way's swap. Each is keyed by its
//! deck's south-west tile as seeded ([`BridgeAt`]).
//!
//! A drawbridge's leaf is a function of the world's clock alone
//! ([`Kind::leaf`]), so nothing about it is sent. Routes are priced without
//! the moment, and may stop at a raised leaf's bank until dawn.

use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::Arc;

use bevy_math::{IVec2, Vec2};
use kbve_proto::kbve::map::v1::{BridgeMaterial, BridgeWay};
use once_cell::race::OnceBox;

use crate::chunk::{TILE_SIZE, world_to_tile};
use crate::clock::WorldTime;
use crate::estate::Stamp;

/// A kind of bridge, by its row's ref hashed as every row's id is.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct KindId(pub u64);

impl KindId {
    /// The id of the row whose ref is `slug`.
    pub const fn of(slug: &str) -> KindId {
        KindId(crate::sheet::NpcId::of(slug).0)
    }
}

/// What a bridge carries over.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Carries {
    /// A lane or a track.
    Lane,
    /// A road out to a village.
    Road,
    /// A highway between towns.
    Highway,
    /// A settlement's own way.
    Street,
}

/// What a bridge's deck or sides are made of.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Material {
    /// Dressed stone.
    Stone,
    /// A timber frame.
    Timber,
    /// Loose planks.
    Plank,
}

/// A kind of bridge, as its row has it.
#[derive(Clone, Debug, PartialEq)]
pub struct Kind {
    /// Its id.
    pub id: KindId,
    /// Its row's ref.
    pub slug: String,
    /// What crosses on it.
    pub carries: Vec<Carries>,
    /// Tiles of deck from end to end, at most.
    pub max_span: i32,
    /// How high its sides stand over the deck, in tiles.
    pub parapet: f32,
    /// What its deck is laid in.
    pub deck_material: Material,
    /// What its sides and footings are built of.
    pub side_material: Material,
    /// Its deck's piece, a tile.
    pub deck: String,
    /// Its sides' piece, without its axis.
    pub side: String,
    /// Where each end meets the bank, without its axis.
    pub abutment: String,
    /// The arches it stands on, without their bay and axis.
    pub arch: Option<String>,
    /// The posts it stands on where it has no arches.
    pub post: Option<String>,
    /// How high its crown stands over the water it crosses, in tiles.
    pub rise: f32,
    /// Tiles at each end over which its deck climbs to its crown.
    pub ramp: i32,
    /// How its leaf is drawn up, if it is a drawbridge.
    pub draw: Option<Draw>,
}

/// How a drawbridge's leaf is drawn up.
#[derive(Clone, Debug, PartialEq)]
pub struct Draw {
    /// How far it stands up once raised, in radians.
    pub raised: f32,
    /// World seconds it takes to rise or to fall.
    pub seconds: f32,
    /// A run of its chain's piece.
    pub chain: String,
}

impl Kind {
    /// How far its leaf stands up from its deck at `now`, in radians: nought
    /// for a kind that is not drawn, and for a drawbridge let down.
    pub fn leaf(&self, now: WorldTime) -> f32 {
        let Some(draw) = &self.draw else {
            return 0.0;
        };
        let clock = now.clock();
        let night = crate::clock::is_night(clock);
        let from = match night {
            true => crate::clock::NIGHT_FALLS,
            false => crate::clock::DAWN_BREAKS,
        };
        let since = f64::from((clock - from).rem_euclid(1.0)) * crate::clock::DAY_SECONDS;
        let swung = (since / f64::from(draw.seconds.max(f32::EPSILON))).clamp(0.0, 1.0) as f32;
        let eased = swung * swung * (3.0 - 2.0 * swung);
        draw.raised
            * match night {
                true => eased,
                false => 1.0 - eased,
            }
    }
}

fn material(code: i32) -> Option<Material> {
    match BridgeMaterial::try_from(code).ok()? {
        BridgeMaterial::Stone => Some(Material::Stone),
        BridgeMaterial::Timber => Some(Material::Timber),
        BridgeMaterial::Plank => Some(Material::Plank),
        BridgeMaterial::Unspecified => None,
    }
}

fn carried(code: i32) -> Option<Carries> {
    match BridgeWay::try_from(code).ok()? {
        BridgeWay::Lane => Some(Carries::Lane),
        BridgeWay::Road => Some(Carries::Road),
        BridgeWay::Highway => Some(Carries::Highway),
        BridgeWay::Street => Some(Carries::Street),
        BridgeWay::Unspecified => None,
    }
}

/// Every kind of bridge the rows have, by ref.
pub fn kinds() -> &'static [Kind] {
    static KINDS: OnceBox<Vec<Kind>> = OnceBox::new();
    KINDS.get_or_init(|| {
        let mut kinds: Vec<Kind> = crate::settlement::registry()
            .object_defs
            .iter()
            .filter_map(|def| {
                let spec = def.bridge.as_ref()?;
                Some(Kind {
                    id: KindId::of(&def.r#ref),
                    slug: def.r#ref.clone(),
                    carries: spec.ways.iter().filter_map(|way| carried(*way)).collect(),
                    max_span: spec.max_span,
                    parapet: spec.parapet_height,
                    deck_material: material(spec.deck_material)?,
                    side_material: material(spec.side_material)?,
                    deck: spec.deck.clone(),
                    side: spec.side.clone(),
                    abutment: spec.abutment.clone(),
                    arch: spec.arch.clone(),
                    post: spec.post.clone(),
                    rise: spec.deck_rise,
                    ramp: spec.ramp,
                    draw: spec.draw.as_ref().map(|draw| Draw {
                        raised: draw.raised.to_radians(),
                        seconds: draw.seconds,
                        chain: draw.chain.clone(),
                    }),
                })
            })
            .collect();
        kinds.sort_by(|a, b| a.slug.cmp(&b.slug));
        Box::new(kinds)
    })
}

/// The kind with `id`.
pub fn kind(id: KindId) -> Option<&'static Kind> {
    kinds().iter().find(|kind| kind.id == id)
}

/// The kind a crossing of `carries` is built as: the first by ref that
/// carries it and stands still. A drawbridge is only ever a row's choice.
pub fn kind_for(carries: Carries) -> Option<&'static Kind> {
    kinds()
        .iter()
        .find(|kind| kind.carries.contains(&carries) && kind.draw.is_none())
}

/// The kind a town's drawn way is built as: the first by ref that carries a
/// street and is drawn.
pub fn drawn_for_streets() -> Option<&'static Kind> {
    kinds()
        .iter()
        .find(|kind| kind.carries.contains(&Carries::Street) && kind.draw.is_some())
}

/// How far either side of a rail's line it is solid, in tiles.
const RAIL_HALF: f32 = 0.15;

/// A bridge's deck: its kind, its south-west tile, how many tiles it runs
/// and how many across, and which way. Every tile of it, its rails and its
/// pieces are worked out from these.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Span {
    /// What it is built as.
    pub kind: KindId,
    /// Its south-west tile.
    pub low: IVec2,
    /// Tiles from end to end.
    pub length: u16,
    /// Tiles across.
    pub width: u8,
    /// Whether it runs along x; along y otherwise.
    pub along_x: bool,
}

impl Span {
    /// The deck of `width` tiles across from the point `from` to `to`, two
    /// tile corners on one grid line.
    pub fn between(kind: KindId, from: Vec2, to: Vec2, width: u8) -> Span {
        let along_x = (to.y - from.y).abs() < 0.5;
        let (a, b) = (
            from.min(to).round().as_ivec2(),
            from.max(to).round().as_ivec2(),
        );
        let half = i32::from(width / 2);
        let (low, length) = match along_x {
            true => (IVec2::new(a.x, a.y - half), b.x - a.x),
            false => (IVec2::new(a.x - half, a.y), b.y - a.y),
        };
        Span {
            kind,
            low,
            length: length.max(0) as u16,
            width,
            along_x,
        }
    }

    /// Tiles across and deep.
    pub fn size(self) -> IVec2 {
        let (along, across) = (i32::from(self.length), i32::from(self.width));
        match self.along_x {
            true => IVec2::new(along, across),
            false => IVec2::new(across, along),
        }
    }

    /// The tile past its north-east one.
    pub fn high(self) -> IVec2 {
        self.low + self.size()
    }

    /// Whether `tile` is on its deck.
    pub fn holds(self, tile: IVec2) -> bool {
        tile.cmpge(self.low).all() && tile.cmplt(self.high()).all()
    }

    /// Whether `at`, in tiles, is on its deck.
    pub fn holds_point(self, at: Vec2) -> bool {
        at.cmpge(self.low.as_vec2()).all() && at.cmplt(self.high().as_vec2()).all()
    }

    /// Every tile of its deck, south-west first, row by row.
    pub fn tiles(self) -> impl Iterator<Item = IVec2> {
        let size = self.size();
        (0..size.y).flat_map(move |y| (0..size.x).map(move |x| self.low + IVec2::new(x, y)))
    }

    /// The middle of each end, in tiles, low end first: where the way comes
    /// onto it.
    pub fn ends(self) -> (Vec2, Vec2) {
        let (low, high) = (self.low.as_vec2(), self.high().as_vec2());
        let middle = (low + high) / 2.0;
        match self.along_x {
            true => (Vec2::new(low.x, middle.y), Vec2::new(high.x, middle.y)),
            false => (Vec2::new(middle.x, low.y), Vec2::new(middle.x, high.y)),
        }
    }

    /// The middle of its deck, in tiles.
    pub fn middle(self) -> Vec2 {
        (self.low + self.high()).as_vec2() / 2.0
    }

    /// The two lines its rails stand on, in tiles: each its two ends.
    pub fn rail_lines(self) -> [(Vec2, Vec2); 2] {
        let (low, high) = (self.low.as_vec2(), self.high().as_vec2());
        match self.along_x {
            true => [
                (low, Vec2::new(high.x, low.y)),
                (Vec2::new(low.x, high.y), high),
            ],
            false => [
                (low, Vec2::new(low.x, high.y)),
                (Vec2::new(high.x, low.y), high),
            ],
        }
    }

    /// What of it is solid, in tiles from each low corner to its high one:
    /// its rails.
    pub fn rails(self) -> [(Vec2, Vec2); 2] {
        let thick = match self.along_x {
            true => Vec2::new(0.0, RAIL_HALF),
            false => Vec2::new(RAIL_HALF, 0.0),
        };
        self.rail_lines().map(|(a, b)| (a - thick, b + thick))
    }

    /// Whether a step from tile `from` to tile `to` crosses one of its rails.
    pub fn crosses_rail(self, from: IVec2, to: IVec2) -> bool {
        let (low, high) = (self.low, self.high());
        let (along, across, first, last, lines) = match self.along_x {
            true => (
                (from.x, to.x),
                (from.y, to.y),
                low.x,
                high.x,
                [low.y, high.y],
            ),
            false => (
                (from.y, to.y),
                (from.x, to.x),
                low.y,
                high.y,
                [low.x, high.x],
            ),
        };
        let on = |at: i32| (first..last).contains(&at);
        (on(along.0) || on(along.1))
            && lines.iter().any(|line| {
                let (a, b) = (across.0.min(across.1), across.0.max(across.1));
                a < *line && *line <= b
            })
    }

    /// A town's bridge way's deck, built as a street's bridge is.
    pub fn of_way(way: &crate::streets::Way) -> Option<Span> {
        let crate::settlement::Lay::Bridge(side) = way.lay() else {
            return None;
        };
        let along_x = matches!(
            side,
            crate::structures::Side::East | crate::structures::Side::West
        );
        let (low, high) = way.bounds();
        let size = high - low;
        let (length, width) = match along_x {
            true => (size.x, size.y),
            false => (size.y, size.x),
        };
        let kind = match way.paving {
            crate::streets::Paving::Drawn => drawn_for_streets()?,
            _ => kind_for(Carries::Street)?,
        };
        Some(Span {
            kind: kind.id,
            low,
            length: u16::try_from(length).ok()?,
            width: u8::try_from(width).ok()?,
            along_x,
        })
    }

    /// Its kind's row.
    pub fn kind(self) -> Option<&'static Kind> {
        kind(self.kind)
    }

    /// How far below the ground the water it crosses lies, in tiles: a
    /// settlement's own is sunk between banks, the country's lies level.
    pub fn sunk(self) -> f32 {
        let middle = self.middle().floor().as_ivec2();
        match crate::settlement::settlements()
            .iter()
            .any(|row| row.wet(middle))
        {
            true => crate::settlement::RIVER,
            false => 0.0,
        }
    }

    /// How high its crown stands over the ground, in tiles: its kind's rise
    /// over the water, less how far the water is sunk.
    pub fn crown(self) -> f32 {
        self.kind()
            .map_or(0.0, |kind| (kind.rise - self.sunk()).max(0.0))
    }

    /// How high its deck stands over the ground `along` tiles from its low
    /// end: nought on each bank, climbing over its kind's ramp, eased at
    /// both ends of the climb so the walk joins the ground and the crown
    /// without a kink, and level over the crown.
    pub fn rise_at(self, along: f32) -> f32 {
        let length = f32::from(self.length);
        let ramp = self
            .kind()
            .map_or(1.0, |kind| kind.ramp.max(1) as f32)
            .min(length / 2.0);
        let up = (along.min(length - along) / ramp).clamp(0.0, 1.0);
        self.crown() * up * up * (3.0 - 2.0 * up)
    }

    /// Whether it is a drawbridge whose leaf is not let down at `now`: drawn
    /// up by night, and let down again while a portcullis it is hung before
    /// stands open, so a gate lifted for a body is a way through.
    pub fn raised(self, now: WorldTime) -> bool {
        self.kind().is_some_and(|kind| kind.leaf(now) > 0.0)
            && self.gates().all(|door| !crate::great_doors::is_open(door))
    }

    /// The great doors whose portcullis it is hung before.
    pub fn gates(self) -> impl Iterator<Item = usize> {
        crate::great_doors::doors()
            .iter()
            .enumerate()
            .filter(move |(_, door)| hangs_before(self, door))
            .map(|(at, _)| at)
    }

    /// `at`, in world units, put off its deck by a body with footprint
    /// `feet`, along it onto whichever bank is nearer. Across it its rails
    /// already keep a body on or off.
    pub fn put_off(self, at: Vec2, feet: f32) -> Vec2 {
        let tile = TILE_SIZE as f32;
        let (low, high) = (self.low.as_vec2() * tile, self.high().as_vec2() * tile);
        let (along, across) = match self.along_x {
            true => (0, 1),
            false => (1, 0),
        };
        let inside = at[along] > low[along] - feet
            && at[along] < high[along] + feet
            && at[across] >= low[across]
            && at[across] < high[across];
        if !inside {
            return at;
        }
        let mut out = at;
        out[along] = match at[along] - low[along] <= high[along] - at[along] {
            true => low[along] - feet,
            false => high[along] + feet,
        };
        out
    }

    /// The end its leaf is hinged at, in tiles, if it is drawn: the one
    /// nearer the middle of the town it stands in.
    pub fn hinge(self) -> Vec2 {
        let (start, end) = self.ends();
        let middle = crate::settlement::settlements()
            .iter()
            .find(|row| {
                let reach = self.middle().floor().as_ivec2() - row.origin;
                reach.cmpge(IVec2::ZERO).all() && reach.cmplt(row.extent).all()
            })
            .map_or(start, |row| {
                row.origin.as_vec2() + row.extent.as_vec2() / 2.0
            });
        match start.distance_squared(middle) <= end.distance_squared(middle) {
            true => start,
            false => end,
        }
    }

    /// How high its deck stands over the ground at `at`, in tiles.
    pub fn height_at(self, at: Vec2) -> f32 {
        let along = match self.along_x {
            true => at.x - self.low.x as f32,
            false => at.y - self.low.y as f32,
        };
        self.rise_at(along)
    }

    /// It as a town's bridge way, called `name`.
    pub fn as_way(self, name: Option<String>) -> Option<crate::streets::Way> {
        let side = match self.along_x {
            true => crate::structures::Side::East,
            false => crate::structures::Side::North,
        };
        let way = crate::streets::Way::of_ground(&crate::settlement::Ground {
            kind: crate::settlement::Lay::Bridge(side),
            low: self.low,
            size: self.size(),
            name,
            fence: None,
            way: None,
            farm: None,
        })?;
        Some(match self.kind().is_some_and(|kind| kind.draw.is_some()) {
            true => crate::streets::Way {
                paving: crate::streets::Paving::Drawn,
                ..way
            },
            false => way,
        })
    }

    /// Every kit piece it is drawn by, at its origin in world tiles and how
    /// far above the ground: the deck and its sides, an abutment across each
    /// end, and arches or posts reaching up to it.
    pub fn pieces(self) -> Vec<(&'static str, Vec2, f32)> {
        let Some(kind) = self.kind() else {
            return Vec::new();
        };
        let axis = if self.along_x { "x" } else { "y" };
        let mut pieces: Vec<(&'static str, Vec2, f32)> = self
            .tiles()
            .map(|tile| {
                let at = tile.as_vec2() + Vec2::splat(0.5);
                (name(&kind.deck), at, self.height_at(at))
            })
            .collect();
        let side = name(&format!("{}_{axis}", kind.side));
        let under = |at: Vec2| self.height_at(at) - crate::settlement::RIVER;
        for (a, b) in self.rail_lines() {
            for step in 0..self.length {
                let at = a.lerp(b, (f32::from(step) + 0.5) / f32::from(self.length));
                pieces.push((side, at, self.height_at(at)));
                if let Some(arch) = &kind.arch {
                    let bay = ["l", "m", "r"][usize::from(step) % 3];
                    pieces.push((name(&format!("{arch}_{bay}_{axis}")), at, under(at)));
                } else if let Some(post) = &kind.post
                    && step % 2 == 0
                {
                    pieces.push((name(post), at, under(at)));
                }
            }
        }
        let cross = if self.along_x { "y" } else { "x" };
        let abutment = name(&format!("{}_{cross}", kind.abutment));
        pieces.extend(self.abutments().map(|at| (abutment, at, 0.0)));
        pieces
    }

    /// Where its abutments stand, in world tiles: the middle of each tile
    /// edge across both its ends.
    pub fn abutments(self) -> impl Iterator<Item = Vec2> {
        let (start, end) = self.ends();
        let across = match self.along_x {
            true => Vec2::Y,
            false => Vec2::X,
        };
        let width = self.width;
        [start, end].into_iter().flat_map(move |end| {
            (0..width).map(move |k| end + across * (f32::from(k) + 0.5 - f32::from(width) / 2.0))
        })
    }

    /// The chunks its deck and rails are drawn in.
    pub fn chunks(self) -> Vec<IVec2> {
        let tiles = crate::chunk::CHUNK_TILES as i32;
        let (low, high) = (
            (self.low - IVec2::ONE).div_euclid(IVec2::splat(tiles)),
            (self.high() + IVec2::ONE).div_euclid(IVec2::splat(tiles)),
        );
        (low.y..=high.y)
            .flat_map(|y| (low.x..=high.x).map(move |x| IVec2::new(x, y)))
            .collect()
    }
}

/// A piece name made of parts, kept for the life of the program.
pub(crate) fn name(made: &str) -> &'static str {
    thread_local! {
        static NAMES: RefCell<HashMap<String, &'static str>> = RefCell::new(HashMap::new());
    }
    NAMES.with_borrow_mut(|names| {
        *names
            .entry(made.to_string())
            .or_insert_with(|| Box::leak(made.to_string().into_boxed_str()))
    })
}

/// A bridge, by its deck's south-west tile as the net or its row first
/// laid it: what a swap names it by, wherever it is moved to since.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct BridgeAt(pub IVec2);

impl BridgeAt {
    /// The region it belongs to.
    pub fn region(self) -> IVec2 {
        crate::settle::region_of(self.0)
    }
}

/// A change asked of a bridge, and what is sent of one: built as `to`, or
/// taken down.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct BridgeSwap {
    /// The bridge.
    pub at: BridgeAt,
    /// What it is built as, or nothing.
    pub to: Option<Span>,
}

impl BridgeSwap {
    /// The swap that puts `at` back as the net has it, unless what the net
    /// has there is not known yet.
    pub fn undoing(at: BridgeAt) -> Option<BridgeSwap> {
        known_seeded(at).map(|to| BridgeSwap { at, to })
    }

    /// Whether it is known to be what the net already says.
    pub fn is_rows(self) -> bool {
        known_seeded(self.at) == Some(self.to)
    }
}

/// Why a bridge swap is refused.
#[derive(Clone, Debug, PartialEq)]
pub enum BridgeRefused {
    /// What the net has there is not known yet: asked again later, it may be
    /// made.
    Unknown,
    /// No kind of bridge has the id.
    NoKind(KindId),
    /// The deck is no shape a bridge can be: empty, or narrower than a tile.
    Shape,
    /// Its deck runs this many tiles, past its kind's span.
    TooLong(u16),
    /// Its deck is over no water at all.
    Dry,
    /// One of its ends is in the water, at this tile.
    Wet(IVec2),
    /// A way that crossed on it is left in the water, at this tile.
    Strands(IVec2),
    /// A body stands on the deck it would take away, at this point.
    Occupied(Vec2),
    /// It is built as a kind that does not carry what crosses it.
    Carries(KindId),
    /// A town's ways would not stand it: see [`crate::streets::check`].
    Ways(crate::streets::WayRefused),
}

/// Whether `tile` is under water: the country's, or a settlement's own.
pub fn wet(tile: IVec2) -> bool {
    crate::terrain::is_water(tile)
        || crate::settlement::settlements()
            .iter()
            .any(|row| row.wet(tile))
}

/// The bridge ways of `row`, each its index among the row's ways and its
/// deck as the row lays it.
pub(crate) fn row_bridges(row: &crate::settlement::SettlementRow) -> Vec<(u16, Span)> {
    crate::streets::row_ways(row)
        .enumerate()
        .filter_map(|(at, way)| Some((u16::try_from(at).ok()?, Span::of_way(&way)?)))
        .collect()
}

/// The bridges `town`'s rows lay, each its way's index and its deck.
pub fn town_seeded(town: crate::estate::Town) -> Vec<(u16, Span)> {
    match town {
        crate::estate::Town::Row(id) => crate::settlement::settlements()
            .iter()
            .find(|row| row.id == id)
            .map(row_bridges),
        crate::estate::Town::Region(region) => {
            crate::generated::place(region).map(|place| row_bridges(&place.row))
        }
    }
    .unwrap_or_default()
}

/// The towns whose ground could hold `at`, in tiles: each baked row whose
/// site holds it, and each generated place laid out round it.
fn towns_at(at: Vec2) -> Vec<crate::estate::Town> {
    // A frame works out no sites: until they are known it goes without the
    // places' bridges, and what asked keeps nothing that did.
    let known = crate::settle::network::may_build()
        || crate::generated::sites_known(at * TILE_SIZE as f32, 0);
    if !known {
        crate::memo::went_without();
    }
    let tile = at.floor().as_ivec2();
    let mut towns: Vec<crate::estate::Town> = crate::settlement::settlements()
        .iter()
        .filter(|row| {
            let reach = tile - row.origin;
            reach.cmpge(IVec2::ZERO).all() && reach.cmplt(row.extent).all()
        })
        .map(|row| crate::estate::Town::Row(row.id))
        .collect();
    if known {
        towns.extend(
            crate::generated::places_at(tile)
                .into_iter()
                .map(|place| crate::estate::Town::Region(place.region)),
        );
    }
    towns
}

/// The town way the bridge `at` is, if it is a town's.
pub fn town_way(at: BridgeAt) -> Option<crate::streets::WayRef> {
    towns_at(at.0.as_vec2() + Vec2::splat(0.5))
        .into_iter()
        .find_map(|town| {
            town_seeded(town)
                .into_iter()
                .find(|(_, span)| span.low == at.0)
                .map(|(way, _)| crate::streets::WayRef { town, way })
        })
}

/// [`town_way`] as a tick or a frame may ask it, which lays no town out:
/// `None` while one that could hold `at` is not laid out or not known of.
#[cfg(feature = "bevy")]
fn known_town_way(at: BridgeAt) -> Option<Option<crate::streets::WayRef>> {
    let (way, missed) = crate::memo::noting(|| town_way(at));
    (way.is_some() || !missed).then_some(way)
}

/// The bridge seeded at `at`, if one is: the net's or a town's whose deck
/// starts there.
pub fn seeded(at: BridgeAt) -> Option<Span> {
    crate::settle::bridges_round(at.0.as_vec2(), 1.0)
        .into_iter()
        .find(|span| span.low == at.0)
        .or_else(|| {
            let way = town_way(at)?;
            town_seeded(way.town)
                .into_iter()
                .find(|(index, _)| *index == way.way)
                .map(|(_, span)| span)
        })
}

/// [`seeded`] as a tick or a frame may ask it, which works no roads out and
/// lays no town out: `None` while either could still hold a bridge at `at`.
pub fn known_seeded(at: BridgeAt) -> Option<Option<Span>> {
    let (span, missed) = crate::memo::noting(|| seeded(at));
    (span.is_some() || !missed).then_some(span)
}

/// `region`'s middle, in tiles, and how far round it its bridges are asked for.
fn square(region: IVec2) -> (Vec2, f32) {
    let half = crate::settle::REGION / 2;
    let middle = region * crate::settle::REGION + IVec2::splat(half);
    (middle.as_vec2(), half as f32 + 1.0)
}

/// The provinces whose roads [`seeded_in`] reads for `region`.
#[cfg(feature = "bevy")]
fn provinces_of(region: IVec2) -> impl Iterator<Item = IVec2> {
    let (middle, reach) = square(region);
    crate::settle::network::reaching(middle, reach)
}

/// Every bridge the net seeds in `region`: each whose deck starts there.
pub fn seeded_in(region: IVec2) -> Vec<Span> {
    let (middle, reach) = square(region);
    let mut spans: Vec<Span> = crate::settle::bridges_round(middle, reach)
        .into_iter()
        .filter(|span| crate::settle::region_of(span.low) == region)
        .collect();
    spans.sort_by_key(|span| (span.low.y, span.low.x, span.along_x));
    spans.dedup();
    spans
}

/// Tiles from a portcullis's line within which a drawbridge's end is hung
/// before it: across a gatehouse's bay and the bank to the moat.
pub const GATE_REACH: i32 = 6;

/// Whether `span` is a drawbridge hung before `door`'s portcullis: running
/// out through its passage, an end within [`GATE_REACH`] of its line. Both
/// ends read it of the world's rows alone.
pub fn hangs_before(span: Span, door: &crate::great_doors::GreatDoor) -> bool {
    if !matches!(door.kind, crate::great_doors::Kind::Portcullis { .. })
        || door.along_x() == span.along_x
        || !span.kind().is_some_and(|kind| kind.draw.is_some())
    {
        return false;
    }
    let (along, across) = match span.along_x {
        true => (0, 1),
        false => (1, 0),
    };
    let (low, high) = (span.low, span.high());
    let line = door.low[along];
    let reach = (line - low[along]).abs().min((line - high[along]).abs());
    reach <= GATE_REACH
        && low[across] < door.low[across] + door.size[across]
        && high[across] > door.low[across]
}

/// Tiles along each side of the patch bridges are kept by.
pub(crate) const PATCH: i32 = 32;

type Near = Arc<[(BridgeAt, Span)]>;

thread_local! {
    static PATCHES: RefCell<crate::memo::TileMap<(Stamp, IVec2), Near>> = RefCell::new(crate::memo::TileMap::default());
}

/// Every thread's patches, by the estate they were made of.
static PATCHES_SHARED: crate::memo::Shared<(Stamp, IVec2), Near> =
    crate::memo::Shared::new(PATCHES_KEPT * 4);

/// How many patches a thread keeps before starting again.
const PATCHES_KEPT: usize = 4_096;

/// Every bridge whose deck or rails come within a tile of the patch `tile`
/// is in, as the estate stands them.
pub fn near(tile: IVec2) -> Near {
    let patch = tile.div_euclid(IVec2::splat(PATCH));
    let stamp = crate::estate::stamp();
    PATCHES_SHARED.recall(&PATCHES, PATCHES_KEPT, (stamp, patch), || patch_near(patch))
}

fn patch_near(patch: IVec2) -> Near {
    patch_of(patch, true)
}

/// Every bridge a town lays or a swap changed whose deck or rails come within
/// a tile of the patch `tile` is in, and none the country's roads lay: what
/// asks for a drawbridge alone, which no road is laid as (see [`kind_for`]),
/// without working out the roads of every province it is asked in. Not kept.
pub fn near_towns(tile: IVec2) -> Near {
    patch_of(tile.div_euclid(IVec2::splat(PATCH)), false)
}

fn patch_of(patch: IVec2, country: bool) -> Near {
    let low = (patch * PATCH - IVec2::ONE).as_vec2();
    let high = ((patch + IVec2::ONE) * PATCH + IVec2::ONE).as_vec2();
    let touches = |span: &Span| {
        span.low.as_vec2().cmplt(high).all() && span.high().as_vec2().cmpgt(low).all()
    };
    let estate = crate::estate::current();
    let mut found: Vec<(BridgeAt, Span)> = match country {
        true => crate::settle::bridges_round((low + high) / 2.0, PATCH as f32 / 2.0 + 2.0)
            .into_iter()
            .filter(touches)
            .map(|span| (BridgeAt(span.low), span))
            .filter(|(at, _)| !estate.bridge_changed(*at))
            .collect(),
        false => Vec::new(),
    };
    let mut towns: Vec<crate::estate::Town> = Vec::new();
    // Every place is wider than half a patch, so one that meets the patch
    // holds one of these.
    let samples = (0..3).flat_map(|y| (0..3).map(move |x| Vec2::new(x as f32, y as f32) / 2.0));
    for share in samples {
        for town in towns_at(low + (high - low) * share) {
            if !towns.contains(&town) {
                towns.push(town);
            }
        }
    }
    let mut town_ats: Vec<BridgeAt> = Vec::new();
    for town in towns {
        for (_, seeded) in town_seeded(town) {
            let at = BridgeAt(seeded.low);
            town_ats.push(at);
            // The estate asked only for a change, as `town_bridges` asks it:
            // asked for the deck as it stands, it seeded it again from the
            // country's network.
            let span = match estate.bridge_changed(at) {
                true => estate.bridge(at),
                false => Some(seeded),
            };
            if let Some(span) = span.filter(touches) {
                found.push((at, span));
            }
        }
    }
    found.extend(
        estate
            .bridge_swaps()
            .into_iter()
            .filter(|swap| !town_ats.contains(&swap.at))
            .filter_map(|swap| Some((swap.at, swap.to?)))
            .filter(|(_, span)| touches(span)),
    );
    found.sort_by_key(|(at, span)| (at.0.y, at.0.x, span.low.y, span.low.x));
    found.dedup();
    found.into()
}

/// The bridge whose deck `tile` is on, if any.
pub fn deck(tile: IVec2) -> Option<Span> {
    near(tile)
        .iter()
        .map(|(_, span)| *span)
        .find(|span| span.holds(tile))
}

/// How high the deck under a point in world units stands over the ground,
/// in tiles: nought off every deck. What a body on the ground's storey is
/// lifted by, on every end.
pub fn height(at: Vec2) -> f32 {
    let tiles = at / TILE_SIZE as f32;
    near(world_to_tile(at))
        .iter()
        .find(|(_, span)| span.holds_point(tiles))
        .map_or(0.0, |(_, span)| span.height_at(tiles))
}

/// Whether a point in world units is on a bridge's deck.
pub fn on_deck(at: Vec2) -> bool {
    let tiles = at / TILE_SIZE as f32;
    near(world_to_tile(at))
        .iter()
        .any(|(_, span)| span.holds_point(tiles))
}

/// Whether a step from `here` by `way`, a tile at most each way, is let
/// past every bridge's rails.
pub fn lets(here: IVec2, way: IVec2) -> bool {
    lets_in(&near(here), here, way)
}

/// [`lets`], asked of `near`, the patch `here` is in: for a caller asking it
/// of every tile of one patch, which reads the patch once.
pub fn lets_in(near: &[(BridgeAt, Span)], here: IVec2, way: IVec2) -> bool {
    !near
        .iter()
        .any(|(_, span)| span.crosses_rail(here, here + way))
}

/// `at`, in world units, pushed off every bridge's rails by a body with
/// footprint `feet`, and at `now` off every drawbridge's leaf that is not
/// let down, onto the nearer bank: a raised leaf is no ground, and nobody is
/// left on one as it rises.
pub fn clear(at: Vec2, feet: f32, now: Option<WorldTime>) -> Vec2 {
    let tile = TILE_SIZE as f32;
    let mut out = at;
    for (_, span) in near(world_to_tile(at)).iter() {
        if now.is_some_and(|now| span.raised(now)) {
            out = span.put_off(out, feet);
        }
        for (low, high) in span.rails() {
            let (low, high) = (
                low * tile - Vec2::splat(feet),
                high * tile + Vec2::splat(feet),
            );
            if !(out.cmpgt(low).all() && out.cmplt(high).all()) {
                continue;
            }
            out = [
                (out.x - low.x, Vec2::new(low.x, out.y)),
                (high.x - out.x, Vec2::new(high.x, out.y)),
                (out.y - low.y, Vec2::new(out.x, low.y)),
                (high.y - out.y, Vec2::new(out.x, high.y)),
            ]
            .into_iter()
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .map_or(out, |(_, side)| side);
        }
    }
    out
}

/// Why `swap` cannot be made of `estate` with `bodies` standing where they
/// are, in world units, if it cannot: the kind's span, dry ends, nobody left
/// in the water, and a town's bridge stood by the town as any way laid again.
pub fn check(
    estate: &crate::estate::Estate,
    swap: BridgeSwap,
    bodies: &[Vec2],
) -> Result<(), BridgeRefused> {
    let seeded = known_seeded(swap.at).ok_or(BridgeRefused::Unknown)?;
    let was = estate.bridge(swap.at);
    let town = town_way(swap.at);
    if let Some(span) = swap.to {
        let kind = span.kind().ok_or(BridgeRefused::NoKind(span.kind))?;
        if span.length == 0 || span.width == 0 {
            return Err(BridgeRefused::Shape);
        }
        if i32::from(span.length) > kind.max_span {
            return Err(BridgeRefused::TooLong(span.length));
        }
        let carries = match (town, seeded.and_then(Span::kind)) {
            (Some(_), _) => Some(Carries::Street),
            (None, Some(was)) => was.carries.first().copied(),
            (None, None) => None,
        };
        if carries.is_some_and(|carries| !kind.carries.contains(&carries)) {
            return Err(BridgeRefused::Carries(span.kind));
        }
        if !span.tiles().any(wet) {
            return Err(BridgeRefused::Dry);
        }
        let (start, end) = span.ends();
        let across = match span.along_x {
            true => Vec2::Y,
            false => Vec2::X,
        };
        let out = (end - start).normalize();
        for (at, away) in [(start, -out), (end, out)] {
            for k in 0..i32::from(span.width) {
                let off = (k as f32 - f32::from(span.width) / 2.0 + 0.5) * across;
                let tile = (at + away * 0.5 + off).floor().as_ivec2();
                if wet(tile) {
                    return Err(BridgeRefused::Wet(tile));
                }
            }
        }
    }
    let Some(was) = was else {
        return Ok(());
    };
    let gone = |tile: IVec2| was.holds(tile) && swap.to.is_none_or(|span| !span.holds(tile));
    let tile = TILE_SIZE as f32;
    if let Some(at) = bodies
        .iter()
        .find(|at| gone((**at / tile).floor().as_ivec2()))
    {
        return Err(BridgeRefused::Occupied(*at));
    }
    if let Some(way) = town {
        let name = estate.way(way).and_then(|way| way.name);
        let to = match swap.to {
            Some(span) => Some(
                span.as_way(name.map(|name| name.as_str().to_string()))
                    .ok_or(BridgeRefused::Shape)?,
            ),
            None => None,
        };
        return match way.town {
            crate::estate::Town::Row(_) => {
                crate::streets::check_laid(estate, crate::streets::WaySwap { way, to })
                    .map_err(BridgeRefused::Ways)
            }
            crate::estate::Town::Region(_) => match swap.to {
                Some(_) => Ok(()),
                None => Err(BridgeRefused::Strands(was.middle().floor().as_ivec2())),
            },
        };
    }
    for road in crate::settle::roads_round(was.middle(), f32::from(was.length)) {
        for pair in road.points.windows(2) {
            let steps = (pair[0].distance(pair[1]).ceil() as i32 * 4).max(1);
            for step in 0..=steps {
                let at = pair[0].lerp(pair[1], step as f32 / steps as f32);
                let tile = at.floor().as_ivec2();
                if gone(tile) && crate::terrain::is_water(tile) {
                    return Err(BridgeRefused::Strands(tile));
                }
            }
        }
    }
    Ok(())
}

#[cfg(feature = "bevy")]
pub use ecs::*;

#[cfg(feature = "bevy")]
mod ecs {
    use std::collections::HashMap;

    use bevy_app::{App, Plugin, Update};
    use bevy_ecs::prelude::*;
    use bevy_math::{IVec2, Vec2};

    use super::{
        BridgeAt, BridgeRefused, BridgeSwap, Carries, Span, known_seeded, known_town_way,
        provinces_of, row_bridges, seeded_in, town_seeded,
    };
    use crate::estate::{Bodies, Estate, Following, Town, change_bridge, current, undo_bridge};
    use crate::generated::Asker;
    use crate::settle::network::is_built;
    use crate::settlement::Settlement;
    use crate::streets::Street;

    /// A bridge, on an entity of its own: which it is, its deck as the
    /// estate builds it, what crosses on it, and how high its deck stands
    /// over the ground. A town's is a child of its settlement through
    /// [`BridgeOf`]; the country's is spawned with its region.
    #[derive(Component, Clone, Copy, Debug, PartialEq)]
    pub struct Bridge {
        /// Which bridge.
        pub at: BridgeAt,
        /// Its deck, kind and all.
        pub span: Span,
        /// What crosses on it.
        pub carries: Carries,
        /// How far over the ground its deck stands, in tiles.
        pub deck: f32,
    }

    /// The region a country bridge was spawned with.
    #[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
    pub struct InRegion(pub IVec2);

    /// The settlement a town's bridge is of.
    #[derive(Component, Debug, PartialEq, Eq)]
    #[relationship(relationship_target = TownBridges)]
    pub struct BridgeOf(pub Entity);

    /// A settlement's bridges, which go with it.
    #[derive(Component, Debug, Default, PartialEq, Eq)]
    #[relationship_target(relationship = BridgeOf, linked_spawn)]
    pub struct TownBridges(Vec<Entity>);

    impl TownBridges {
        /// Each bridge's entity.
        pub fn iter(&self) -> impl Iterator<Item = Entity> + '_ {
            self.0.iter().copied()
        }
    }

    /// A bridge swap the authority made, on an entity of its own: what a
    /// server replicates, and every end follows. Its entity gone, the swap
    /// is undone.
    #[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
    #[derive(Component, Clone, Copy, Debug, PartialEq)]
    pub struct BridgeSwapped(pub BridgeSwap);

    /// A bridge swap asked of the end that holds authority.
    #[derive(Message, Clone, Copy, Debug)]
    pub struct RebuildBridge(pub BridgeSwap);

    /// A bridge swap the authority would not make, and why.
    #[derive(Message, Clone, Debug)]
    pub struct BridgeRefusal {
        /// What was asked.
        pub swap: BridgeSwap,
        /// Why not.
        pub why: BridgeRefused,
    }

    /// A bridge swap this end's estate took, and the chunks its deck covered
    /// before and after: all that is walked, routed or drawn again.
    #[derive(Message, Clone, Debug)]
    pub struct BridgeRebuilt {
        /// The swap; one undone is to nothing while what the net has there is
        /// not known.
        pub swap: BridgeSwap,
        /// The chunks.
        pub chunks: Vec<IVec2>,
        /// The town whose bridge it is, if it is a town's.
        pub town: Option<Town>,
    }

    #[derive(Resource, Default)]
    struct FollowedBridges(HashMap<Entity, BridgeSwap>);

    /// Each region's country bridges spawned, and which ends want them.
    #[derive(Resource, Default)]
    struct Streamed(HashMap<IVec2, Stood>);

    /// A streamed region's bridges, which ends want it, and what was not known
    /// when it was last asked for: the provinces whose roads were not worked
    /// out, and the bridges [`is_known`] says are not. It is asked for again
    /// once one of them is.
    #[derive(Default)]
    struct Stood {
        spawned: Vec<Entity>,
        askers: u8,
        unbuilt: Vec<IVec2>,
        unknown: Vec<BridgeAt>,
    }

    /// Whether what stands at `at`, and whose it is, is known.
    fn is_known(estate: &Estate, at: BridgeAt) -> bool {
        known_town_way(at).is_some() && (estate.bridge_changed(at) || known_seeded(at).is_some())
    }

    /// Every end's half: the messages, each `BridgeSwapped` followed into
    /// this end's estate and its bridges, and each settlement given its
    /// bridges.
    pub struct BridgePlugin;

    impl Plugin for BridgePlugin {
        fn build(&self, app: &mut App) {
            app.add_message::<RebuildBridge>()
                .add_message::<BridgeRefusal>()
                .add_message::<BridgeRebuilt>()
                .init_resource::<FollowedBridges>()
                .init_resource::<Streamed>()
                .add_systems(
                    Update,
                    (follow_bridges, town_bridges).chain().in_set(Following),
                );
        }
    }

    impl Bridge {
        fn of(at: BridgeAt, span: Span) -> Option<Bridge> {
            let kind = span.kind()?;
            Some(Bridge {
                at,
                span,
                carries: *kind.carries.first()?,
                deck: span.crown(),
            })
        }
    }

    /// The authority's half, as `estate::rebuild_ways` is for ways: each
    /// asked checked against the estate as those before it this frame leave
    /// it and against `Bodies`, and made a `BridgeSwapped`, or that one
    /// undone, or refused. Runs before [`Following`].
    pub fn rebuild_bridges(
        mut commands: Commands,
        mut asked: MessageReader<RebuildBridge>,
        bodies: Res<Bodies>,
        made: Query<(Entity, &BridgeSwapped)>,
        mut refused: MessageWriter<BridgeRefusal>,
    ) {
        let mut working: Option<crate::estate::Estate> = None;
        let mut spawned: HashMap<BridgeAt, Entity> = HashMap::new();
        for RebuildBridge(swap) in asked.read() {
            let estate = working.get_or_insert_with(|| current().as_ref().clone());
            if let Err(why) = estate.check_bridge(*swap, &bodies.0) {
                refused.write(BridgeRefusal { swap: *swap, why });
                continue;
            }
            estate.apply_bridge(*swap);
            let had = spawned.get(&swap.at).copied().or_else(|| {
                made.iter()
                    .find(|(_, made)| made.0.at == swap.at)
                    .map(|(entity, _)| entity)
            });
            match (had, swap.is_rows()) {
                (Some(entity), true) => {
                    commands.entity(entity).despawn();
                    spawned.remove(&swap.at);
                }
                (Some(entity), false) => {
                    commands.entity(entity).insert(BridgeSwapped(*swap));
                }
                (None, true) => {}
                (None, false) => {
                    spawned.insert(swap.at, commands.spawn(BridgeSwapped(*swap)).id());
                }
            }
        }
    }

    /// Every `BridgeSwapped` made, changed or gone, made of this end's
    /// estate; the country's `Bridge` entities of the regions it touched
    /// stood again, and a town's streets as its bridge now lays them; and
    /// the chunks it touched said.
    #[allow(clippy::too_many_arguments)]
    fn follow_bridges(
        mut commands: Commands,
        mut followed: ResMut<FollowedBridges>,
        swapped: Query<(Entity, &BridgeSwapped), Changed<BridgeSwapped>>,
        mut gone: RemovedComponents<BridgeSwapped>,
        mut streamed: ResMut<Streamed>,
        bridges: Query<(Entity, &Bridge), With<InRegion>>,
        settlements: Query<(Entity, &Settlement)>,
        streets: Query<(Entity, &Street)>,
        places: Option<Res<crate::generated::Streamed>>,
        mut rebuilt: MessageWriter<BridgeRebuilt>,
    ) {
        let undone: Vec<BridgeAt> = gone
            .read()
            .filter_map(|entity| followed.0.remove(&entity))
            .map(|swap| swap.at)
            .collect();
        // Each bridge changed, and to what: nothing where it is undone.
        let mut made: Vec<(BridgeAt, Option<BridgeSwap>)> = Vec::new();
        for (entity, BridgeSwapped(swap)) in &swapped {
            if followed.0.insert(entity, *swap) != Some(*swap) {
                made.push((swap.at, Some(*swap)));
            }
        }
        // One sent again on another entity is not undone with the first.
        made.extend(
            undone
                .into_iter()
                .filter(|at| !followed.0.values().any(|swap| swap.at == *at))
                .map(|at| (at, None)),
        );
        let mut towns: Vec<Town> = Vec::new();
        for (at, to) in made {
            let estate = current();
            let changed = estate.bridge_changed(at);
            // A busy lock hides a place that is laid out: one spawned is
            // asked itself.
            let place = places.as_ref().and_then(|places| places.bridged(at));
            let seeded = known_seeded(at).or_else(|| place.map(|(_, span)| Some(span)));
            let before = match changed {
                true => Some(estate.bridge(at)),
                false => seeded,
            };
            let swap = match to {
                Some(swap) if before == Some(swap.to) => continue,
                None if !changed => continue,
                Some(swap) => swap,
                None => BridgeSwap {
                    at,
                    to: seeded.flatten(),
                },
            };
            let owner = known_town_way(at);
            let town = match owner {
                Some(way) => way.map(|way| way.town),
                None => place.map(|(town, _)| town),
            };
            match to {
                Some(swap) => change_bridge(swap),
                None => undo_bridge(at),
            };
            let standing = bridges.iter().find(|(_, bridge)| bridge.at == at);
            let before = before.unwrap_or_else(|| standing.map(|(_, bridge)| bridge.span));
            let mut chunks: Vec<IVec2> = before.into_iter().flat_map(Span::chunks).collect();
            chunks.extend(swap.to.into_iter().flat_map(Span::chunks));
            chunks.sort_by_key(|chunk| (chunk.y, chunk.x));
            chunks.dedup();
            rebuilt.write(BridgeRebuilt { swap, chunks, town });
            if let Some(town) = town {
                if !towns.contains(&town) {
                    towns.push(town);
                }
                continue;
            }
            let region = swap.at.region();
            let Some(Stood {
                spawned, unknown, ..
            }) = streamed.0.get_mut(&region)
            else {
                continue;
            };
            if !is_known(&current(), at) && !unknown.contains(&at) {
                unknown.push(at);
            }
            match (standing, swap.to.and_then(|span| Bridge::of(swap.at, span))) {
                (Some((entity, _)), Some(now)) => {
                    commands.entity(entity).insert(now);
                }
                (Some((entity, _)), None) => {
                    commands.entity(entity).despawn();
                    spawned.retain(|kept| *kept != entity);
                }
                (None, Some(_)) if owner.is_none() => {}
                (None, Some(now)) => {
                    spawned.push(commands.spawn((now, InRegion(region))).id());
                }
                (None, None) => {}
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

    /// Each settlement's bridges stood as its own entities under it, as the
    /// estate builds them: when it is spawned or changed, and when one of its
    /// bridges is swapped.
    fn town_bridges(
        mut commands: Commands,
        mut rebuilt: MessageReader<BridgeRebuilt>,
        settlements: Query<(Entity, Ref<Settlement>, Option<&TownBridges>)>,
        bridges: Query<&Bridge, With<BridgeOf>>,
        mut held_up: Local<Vec<Town>>,
    ) {
        let swapped: Vec<Town> = rebuilt.read().filter_map(|rebuilt| rebuilt.town).collect();
        for (entity, settlement, had) in &settlements {
            let town = settlement.town;
            if !settlement.is_changed() && !swapped.contains(&town) && !held_up.contains(&town) {
                continue;
            }
            // Peeked rather than asked for, which could lay the place out on
            // this frame. Tried again next frame.
            let seeded = match town {
                Town::Region(region) => match crate::generated::laid(region) {
                    Some(place) => row_bridges(&place.row),
                    None => {
                        if !held_up.contains(&town) {
                            held_up.push(town);
                        }
                        continue;
                    }
                },
                Town::Row(_) => town_seeded(town),
            };
            // The estate peeked too: the first asked for is laid out from the
            // rows, which a frame waited on for over a second.
            let Some(estate) = crate::estate::ready() else {
                if !held_up.contains(&town) {
                    held_up.push(town);
                }
                continue;
            };
            held_up.retain(|held| *held != town);
            let mut wanted: Vec<Bridge> = seeded
                .into_iter()
                // The estate asked only for a change: asked for the deck as
                // it stands, it seeded it again from the country's network,
                // which a frame waited on for half a second a town.
                .filter_map(|(_, seeded)| {
                    let at = BridgeAt(seeded.low);
                    let span = match estate.bridge_changed(at) {
                        true => estate.bridge(at)?,
                        false => seeded,
                    };
                    Bridge::of(at, span)
                })
                .map(|bridge| Bridge {
                    carries: Carries::Street,
                    ..bridge
                })
                .collect();
            for child in had.into_iter().flat_map(TownBridges::iter) {
                let Ok(standing) = bridges.get(child) else {
                    continue;
                };
                match wanted.iter().position(|bridge| bridge.at == standing.at) {
                    Some(at) => {
                        let now = wanted.swap_remove(at);
                        if now != *standing {
                            commands.entity(child).insert(now);
                        }
                    }
                    None => {
                        commands.entity(child).despawn();
                    }
                }
            }
            for bridge in wanted {
                commands.spawn((bridge, BridgeOf(entity)));
            }
        }
    }

    /// The regions whose square comes within `reach` tiles of any of
    /// `bodies`, in world units: a bridge stands in open country, where no
    /// place need be.
    fn round(bodies: &[Vec2], reach: i32, near: &mut Vec<IVec2>) {
        let size = crate::settle::REGION;
        near.clear();
        for at in bodies {
            let tile = (*at / crate::chunk::TILE_SIZE as f32).floor().as_ivec2();
            let home = crate::settle::region_of(tile);
            let rings = reach / size + 1;
            for y in -rings..=rings {
                for x in -rings..=rings {
                    let region = home + IVec2::new(x, y);
                    let (low, high) = (region * size, region * size + IVec2::splat(size - 1));
                    let off = (low - tile).max(tile - high).max(IVec2::ZERO);
                    if off.max_element() <= reach && !near.contains(&region) {
                        near.push(region);
                    }
                }
            }
        }
    }

    fn bit(asker: Asker) -> u8 {
        match asker {
            Asker::Server => 1,
            Asker::Client => 2,
        }
    }

    /// The country's bridges `asker` wants for bodies standing at `bodies`,
    /// in world units, spawned by region as the estate builds them, and
    /// those no end wants despawned: as `generated::stream` streams places.
    pub fn stream(world: &mut World, asker: Asker, bodies: &[Vec2]) {
        let (mut wanted, mut kept, mut held) = SCRATCH.take();
        round(bodies, crate::generated::COME_IN, &mut wanted);
        round(bodies, crate::generated::GO_OUT, &mut kept);
        world.init_resource::<Streamed>();
        let bit = bit(asker);
        held.clear();
        held.extend(
            world
                .resource::<Streamed>()
                .0
                .iter()
                .map(|(region, stood)| (*region, stood.askers)),
        );
        for &(region, askers) in &held {
            if askers & bit == 0 || kept.contains(&region) {
                continue;
            }
            let left = askers & !bit;
            let mut streamed = world.resource_mut::<Streamed>();
            if left != 0 {
                if let Some(stood) = streamed.0.get_mut(&region) {
                    stood.askers = left;
                }
                continue;
            }
            if let Some(stood) = streamed.0.remove(&region) {
                for entity in stood.spawned {
                    world.despawn(entity);
                }
            }
        }
        for &region in &wanted {
            let known = world
                .resource_mut::<Streamed>()
                .0
                .get_mut(&region)
                .map(|stood| {
                    stood.askers |= bit;
                    stood.unbuilt.iter().any(|province| is_built(*province))
                        || stood.unknown.iter().any(|at| is_known(&current(), *at))
                });
            if known == Some(false) {
                continue;
            }
            // Read before the bridges are: a province built meanwhile is asked
            // for once more rather than missed.
            let unbuilt: Vec<IVec2> = provinces_of(region)
                .filter(|province| !is_built(*province))
                .collect();
            let estate = current();
            let mut ats: Vec<BridgeAt> = seeded_in(region)
                .into_iter()
                .map(|span| BridgeAt(span.low))
                .collect();
            let mut unknown: Vec<BridgeAt> = Vec::new();
            for swap in estate.bridge_swaps() {
                if swap.at.region() != region || ats.contains(&swap.at) {
                    continue;
                }
                match known_town_way(swap.at) {
                    Some(None) => ats.push(swap.at),
                    Some(Some(_)) => {}
                    None => unknown.push(swap.at),
                }
            }
            let mut stood = world
                .resource_mut::<Streamed>()
                .0
                .remove(&region)
                .unwrap_or_default();
            for entity in &stood.spawned {
                if let Some(bridge) = world.get::<Bridge>(*entity) {
                    ats.retain(|at| *at != bridge.at);
                }
            }
            stood.spawned.extend(
                ats.into_iter()
                    .filter_map(|at| Bridge::of(at, estate.bridge(at)?))
                    .map(|bridge| world.spawn((bridge, InRegion(region))).id()),
            );
            stood.askers |= bit;
            stood.unbuilt = unbuilt;
            unknown.extend(
                (stood.unknown.iter().copied())
                    .filter(|at| !estate.bridge_changed(*at) && !is_known(&estate, *at)),
            );
            stood.unknown = unknown;
            world.resource_mut::<Streamed>().0.insert(region, stood);
        }
        SCRATCH.set((wanted, kept, held));
    }

    thread_local! {
        /// [`stream`]'s lists, kept from call to call.
        static SCRATCH: std::cell::RefCell<Scratch> = std::cell::RefCell::default();
    }

    type Scratch = (Vec<IVec2>, Vec<IVec2>, Vec<(IVec2, u8)>);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::clock::WorldTime;
    #[cfg(feature = "bevy")]
    use crate::generated::Asker;
    use crate::structures::{Storey, apart, elevation, step_on, storey_at};

    const FEET: f32 = 3.5;
    const TILE: f32 = TILE_SIZE as f32;

    /// A bridge the net builds near the spawn, searched for rather than
    /// written down, so retuning the net does not break what is asked of it.
    fn a_bridge() -> Span {
        (-3..3)
            .flat_map(|y| (-3..3).map(move |x| IVec2::new(x, y)))
            .flat_map(|province| crate::settle::roads_in(province).to_vec())
            .flat_map(|road| road.bridges)
            .next()
            .expect("a bridge near the spawn")
    }

    /// From two tiles short of one end to two past the other, along its
    /// middle, in world units.
    fn across(span: Span) -> (Vec2, Vec2) {
        let (start, end) = span.ends();
        let out = (end - start).normalize();
        ((start - out * 2.0) * TILE, (end + out * 2.0) * TILE)
    }

    /// Walked a few pixels at a time toward `to` by `walk`, until there or
    /// stopped: where it got to, and the furthest it was put off the line.
    fn walked(from: Vec2, to: Vec2, walk: impl Fn(Vec2, Vec2) -> Vec2) -> (Vec2, f32) {
        let mut at = from;
        let mut strayed: f32 = 0.0;
        let line = (to - from).normalize();
        for _ in 0..4_000 {
            if at.distance(to) < 0.5 {
                break;
            }
            let step = (to - at).clamp_length_max(2.0);
            at = walk(at, at + step);
            let off = (at - from) - line * (at - from).dot(line);
            strayed = strayed.max(off.length());
        }
        (at, strayed)
    }

    /// Both ends walk a body as a step of the built rule, and the server
    /// slides it by the rock's first: either way a deck is walked from one
    /// bank to the other and back, straight, never put off it.
    #[test]
    fn a_deck_is_walked_from_bank_to_bank_both_ways() {
        let now = WorldTime::default();
        let span = a_bridge();
        let (a, b) = across(span);
        let built = |from: Vec2, to: Vec2| step_on(from, to, Storey::GROUND, FEET, now).0;
        let served = |from: Vec2, to: Vec2| {
            let slid = crate::height::slide(from, to - from, FEET);
            step_on(from, slid, Storey::GROUND, FEET, now).0
        };
        for (from, to) in [(a, b), (b, a)] {
            for (name, walk) in [
                ("built", &built as &dyn Fn(Vec2, Vec2) -> Vec2),
                ("served", &served),
            ] {
                let (got, strayed) = walked(from, to, walk);
                assert!(
                    got.distance(to) < 0.5,
                    "{name}: stopped at {got} short of {to}"
                );
                assert!(strayed < 0.01, "{name}: put {strayed} off the deck's line");
            }
        }
        for tile in span.tiles() {
            let middle = tile.as_vec2() + Vec2::splat(0.5);
            let at = middle * TILE;
            assert!(on_deck(at));
            assert_eq!(storey_at(at), Storey::GROUND);
            assert_eq!(elevation(at, Storey::GROUND, now), span.height_at(middle));
            assert!(crate::height::walkable(tile));
        }
        let ((start, end), now) = (span.ends(), WorldTime::default());
        let (start, end) = (start * TILE, end * TILE);
        assert!((apart(start, end, now) - start.distance(end)).abs() < 1e-3);
    }

    /// Every kind stands its deck up off the water, a stone arch highest --
    /// high enough that its arches stand clear of the country's water -- and
    /// a footbridge lowest.
    #[test]
    fn every_kind_stands_its_deck_over_the_water() {
        let rise = |carries| kind_for(carries).expect("a kind").rise;
        assert!(rise(Carries::Lane) > 0.0);
        assert!(rise(Carries::Lane) < rise(Carries::Road));
        assert!(rise(Carries::Road) < rise(Carries::Highway));
        assert!(rise(Carries::Highway) >= crate::settlement::RIVER);
        for kind in kinds() {
            assert!(kind.ramp >= 1, "{} climbs at once", kind.slug);
        }
    }

    /// A country deck rises from nought on each bank to its crown and back,
    /// never by more than a step's worth between two points a few pixels
    /// apart, and a body is lifted by it as it walks, on both the built and
    /// the served walk; its pieces stand on it, and its `Bridge` says it.
    #[test]
    fn a_deck_rises_from_its_banks_to_its_crown() {
        let now = WorldTime::default();
        let span = a_bridge();
        let crown = span.crown();
        let kind = span.kind().expect("a kind");
        assert_eq!(span.sunk(), 0.0, "the country's water is not sunk");
        assert_eq!(crown, kind.rise);
        let (a, b) = across(span);
        let length = a.distance(b);
        let mut last = 0.0;
        let mut highest: f32 = 0.0;
        let steps = (length / 2.0) as usize;
        for step in 0..=steps {
            let at = a.lerp(b, step as f32 / steps as f32);
            let lifted = elevation(at, Storey::GROUND, now);
            assert!(
                (lifted - last).abs() <= crown * 0.25,
                "a {} jump at {at}",
                lifted - last
            );
            highest = highest.max(lifted);
            last = lifted;
        }
        assert_eq!(last, 0.0, "the far bank is the ground");
        let full = 2 * kind.ramp <= i32::from(span.length);
        assert!(highest <= crown + 1e-4);
        assert!(
            !full || (highest - crown).abs() < 1e-4,
            "never reaches its crown"
        );
        let middle = span.middle() * TILE;
        assert!((height(middle) - span.height_at(span.middle())).abs() < 1e-5);
        let (start, end) = span.ends();
        assert_eq!(span.height_at(start), 0.0);
        assert_eq!(span.height_at(end), 0.0);
        for (piece, at, up) in span.pieces() {
            let on = span.height_at(at);
            if piece.contains(&kind.deck) || piece.starts_with(&kind.side) {
                assert!((up - on).abs() < 1e-5, "{piece} at {at} off the deck");
            }
            if kind
                .arch
                .as_deref()
                .is_some_and(|arch| piece.starts_with(arch))
            {
                assert!((up + crate::settlement::RIVER - on).abs() < 1e-5);
            }
        }
    }

    /// A body on the crown is that much further from one in the water
    /// beside it than the ground between them: every reach is measured
    /// through the air, by the one rule both ends ask.
    #[test]
    fn a_body_on_the_crown_is_measured_through_the_air() {
        let now = WorldTime::default();
        let span = a_bridge();
        let across = match span.along_x {
            true => Vec2::Y,
            false => Vec2::X,
        };
        let on = span.middle() * TILE;
        let below = (span.middle() + across * (f32::from(span.width) / 2.0 + 1.0)) * TILE;
        assert!(!on_deck(below));
        let rise = height(on) * TILE;
        assert!(rise > 0.0);
        let measured = apart(on, below, now);
        assert!((measured - on.distance(below).hypot(rise)).abs() < 1e-2);
        assert_eq!(measured, apart(below, on, now));
        assert!(!crate::structures::within(
            on,
            below,
            on.distance(below),
            now
        ));
    }

    /// Over a town's sunk water a stone deck lies level with its streets, as
    /// Rareford's do; over the country's water a generated place's stands up
    /// off it as the net's do.
    #[test]
    fn a_towns_deck_lies_level_over_its_sunk_water() {
        let (_, _, river) = river_bridge();
        assert_eq!(river.sunk(), crate::settlement::RIVER);
        assert_eq!(river.crown(), 0.0);
        let raised = wet_places()
            .into_iter()
            .flat_map(town_seeded)
            .map(|(_, span)| span)
            .next()
            .expect("a generated place's bridge");
        assert_eq!(raised.sunk(), 0.0);
        assert!(raised.crown() > 0.0);
    }

    /// A route prices a deck as dry ground and finds its way over it from
    /// bank to bank, where the water either side of it is dear.
    #[test]
    fn a_route_crosses_on_the_deck_at_a_dry_price() {
        use crate::route::{Field, STEP, Unknown, crossing};

        let span = a_bridge();
        let wet: Vec<IVec2> = span
            .tiles()
            .filter(|tile| crate::terrain::is_water(*tile))
            .collect();
        assert!(!wet.is_empty(), "a bridge over no water");
        for tile in &wet {
            assert_eq!(
                crossing(*tile),
                STEP,
                "the deck at {tile} is priced as water"
            );
        }
        let (a, b) = across(span);
        let field = Field::spread(world_to_tile(a), STEP * 80, &Unknown);
        let cost = field.reach(b).expect("the far bank is reached");
        let straight = a.distance(b) as u32;
        assert!(
            cost <= straight + STEP * 4,
            "{cost} to cross {straight} by the deck"
        );
    }

    /// Its rails are solid: no step crosses one, a body walked at one from
    /// the deck stays on the deck, and one in the water beside it stays off.
    #[test]
    fn a_deck_is_solid_at_its_rails() {
        let now = WorldTime::default();
        let span = a_bridge();
        let across = match span.along_x {
            true => IVec2::Y,
            false => IVec2::X,
        };
        let middle = span.middle().floor().as_ivec2();
        let inner = [
            middle + across * (i32::from(span.width) / 2 - 1),
            middle - across * (i32::from(span.width) / 2),
        ];
        for (edge, out) in inner.into_iter().zip([across, -across]) {
            assert!(span.holds(edge) && !span.holds(edge + out));
            assert!(!lets(edge, out), "a step off the deck at {edge}");
            assert!(
                !lets(edge + out, -out),
                "a step onto the deck's side at {edge}"
            );
            assert!(!crate::route::passable(
                edge,
                out,
                crate::route::Walker::Folk
            ));
            let at = (edge.as_vec2() + Vec2::splat(0.5)) * TILE;
            let (got, _) = walked(at, at + out.as_vec2() * TILE * 2.0, |from, to| {
                step_on(from, to, Storey::GROUND, FEET, now).0
            });
            assert!(on_deck(got), "walked off the deck over its rail to {got}");
            let beside = ((edge + out * 2).as_vec2() + Vec2::splat(0.5)) * TILE;
            let (got, _) = walked(beside, beside - out.as_vec2() * TILE * 2.0, |from, to| {
                step_on(from, to, Storey::GROUND, FEET, now).0
            });
            assert!(!on_deck(got), "climbed over a rail onto the deck at {got}");
        }
        assert!(lets(middle, IVec2::X) && lets(middle, IVec2::Y));
    }

    /// The water under a deck is still water to whatever asks.
    #[test]
    fn the_water_under_a_deck_is_still_water() {
        let span = a_bridge();
        assert!(span.tiles().any(crate::terrain::is_water));
        for tile in span.tiles().filter(|tile| crate::terrain::is_water(*tile)) {
            assert!(deck(tile).is_some());
        }
    }

    /// A bridge laid across a region's edge is the one bridge, asked of from
    /// either side of it, and walked over the edge without a break.
    #[test]
    fn a_bridge_is_one_across_a_regions_edge() {
        let region = crate::settle::REGION;
        let kind = kind_for(Carries::Highway).expect("a highway's bridge");
        let found = (-8..8)
            .flat_map(|k| (-800..800).map(move |y| (k * region, y)))
            .find_map(|(edge, y)| {
                let wet = |x: i32| crate::terrain::is_water(IVec2::new(x, y));
                if !wet(edge) || !wet(edge - 1) {
                    return None;
                }
                let first = (edge - 30..edge).rev().find(|x| !wet(*x))? + 1;
                let last = (edge..edge + 30).find(|x| !wet(*x))?;
                let span = Span {
                    kind: kind.id,
                    low: IVec2::new(first - 1, y - 1),
                    length: (last - first + 2) as u16,
                    width: 2,
                    along_x: true,
                };
                (i32::from(span.length) <= kind.max_span
                    && check(&crate::estate::Estate::rows(), swap(span), &[]).is_ok())
                .then_some(span)
            })
            .expect("water across a region's edge");
        let mut estate = crate::estate::Estate::rows();
        estate.apply_bridge(swap(found));
        crate::estate::scoped(estate, || {
            let (start, end) = found.ends();
            let regions: std::collections::HashSet<IVec2> =
                found.tiles().map(crate::settle::region_of).collect();
            assert!(regions.len() > 1);
            for tile in found.tiles() {
                assert_eq!(deck(tile), Some(found), "{tile} is not on the bridge");
            }
            let now = WorldTime::default();
            let (from, to) = (start * TILE, end * TILE);
            let (got, _) = walked(from, to, |a, b| step_on(a, b, Storey::GROUND, FEET, now).0);
            assert!(
                got.distance(to) < 0.5,
                "stopped at {got} crossing a region's edge"
            );
        });
    }

    #[cfg(feature = "bevy")]
    fn an_end(authority: bool) -> bevy_app::App {
        use bevy_ecs::prelude::*;
        use bevy_ecs::schedule::SingleThreadedExecutor;
        let mut app = bevy_app::App::new();
        app.add_plugins(crate::estate::EstatePlugin);
        if authority {
            app.add_systems(
                bevy_app::Update,
                rebuild_bridges.before(crate::estate::Following),
            );
        }
        app.edit_schedule(bevy_app::Update, |schedule| {
            schedule.set_executor(SingleThreadedExecutor::new());
        });
        app.update();
        app
    }

    #[cfg(feature = "bevy")]
    fn standing(app: &mut bevy_app::App) -> Vec<Bridge> {
        let mut bridges: Vec<Bridge> = app
            .world_mut()
            .query::<&Bridge>()
            .iter(app.world())
            .copied()
            .collect();
        bridges.sort_by_key(|bridge| (bridge.at.0.y, bridge.at.0.x));
        bridges
    }

    #[cfg(feature = "bevy")]
    fn ask(app: &mut bevy_app::App, swap: BridgeSwap) -> Vec<BridgeRebuilt> {
        app.world_mut().write_message(RebuildBridge(swap));
        app.update();
        app.world_mut()
            .resource_mut::<bevy_ecs::message::Messages<BridgeRebuilt>>()
            .drain()
            .collect()
    }

    #[cfg(feature = "bevy")]
    fn refused(app: &mut bevy_app::App, swap: BridgeSwap) -> BridgeRefused {
        app.world_mut().write_message(RebuildBridge(swap));
        app.update();
        let why: Vec<BridgeRefusal> = app
            .world_mut()
            .resource_mut::<bevy_ecs::message::Messages<BridgeRefusal>>()
            .drain()
            .collect();
        why.into_iter().next().expect("refused").why
    }

    /// The bridge narrowed by a tile each side: its way still crosses on it.
    #[cfg(feature = "bevy")]
    fn narrowed(span: Span) -> Span {
        let across = match span.along_x {
            true => IVec2::Y,
            false => IVec2::X,
        };
        Span {
            low: span.low + across,
            width: span.width - 2,
            ..span
        }
    }

    /// A region asked for by a tick before its provinces' roads are worked out
    /// shows its bridges once they are, each once, a changed one as changed
    /// once no town can be found to own it.
    /// Region [205, -199] is far from every other test's ground.
    #[cfg(feature = "bevy")]
    #[test]
    fn a_region_asked_before_its_roads_are_laid_shows_its_bridges_once_they_are() {
        use crate::settle::network::{as_a_frame, build, is_built};
        std::thread::Builder::new()
            .stack_size(64 << 20)
            .spawn(|| {
                let region = IVec2::new(205, -199);
                let provinces: Vec<IVec2> = provinces_of(region).collect();
                assert!(!provinces.iter().any(|at| is_built(*at)), "built already");
                let middle = (region * crate::settle::REGION).as_vec2()
                    + Vec2::splat(crate::settle::REGION as f32 / 2.0);
                let changed = BridgeAt(middle.as_ivec2());
                let to = Span {
                    kind: kind_for(Carries::Lane).expect("a footbridge").id,
                    low: changed.0,
                    length: 3,
                    width: 2,
                    along_x: true,
                };
                let mut estate = crate::estate::Estate::rows();
                as_a_frame(|| {
                    estate.apply_bridge(BridgeSwap {
                        at: changed,
                        to: Some(to),
                    });
                });
                crate::estate::scoped(estate, || {
                    let mut app = an_end(true);
                    let asked = |app: &mut bevy_app::App| {
                        as_a_frame(|| stream(app.world_mut(), Asker::Server, &[middle * TILE]));
                        let mut found: Vec<Bridge> = standing(app);
                        found.retain(|bridge| bridge.at.region() == region);
                        found
                    };
                    let cold = asked(&mut app);
                    assert!(cold.is_empty(), "stood before its owner is known: {cold:?}");
                    crate::generated::work_out_sites_round(middle * TILE);
                    let early = asked(&mut app);
                    assert_eq!(early.len(), 1, "more than the changed bridge: {early:?}");
                    assert_eq!(early[0].span, to);
                    for province in &provinces {
                        build(*province);
                        let found = asked(&mut app);
                        let mut ats: Vec<BridgeAt> = found.iter().map(|it| it.at).collect();
                        ats.sort_by_key(|at| (at.0.y, at.0.x));
                        ats.dedup();
                        assert_eq!(ats.len(), found.len(), "stood twice: {found:?}");
                    }
                    let found = asked(&mut app);
                    let seeded = seeded_in(region);
                    assert!(!seeded.is_empty(), "no bridge is seeded in {region}");
                    for span in &seeded {
                        assert!(
                            found.iter().any(|bridge| bridge.span == *span),
                            "{span:?} is not stood once its roads are laid"
                        );
                    }
                    assert!(found.iter().any(|bridge| bridge.span == to));
                    assert_eq!(found.len(), seeded.len() + 1);
                });
            })
            .expect("a thread")
            .join()
            .expect("the region streamed");
    }

    /// Asked, a bridge swap is checked, made a `BridgeSwapped`, followed into
    /// the estate and the bridge's own entity, and said with the chunks its
    /// deck covered and nothing more; asked back, all of it is undone.
    #[cfg(feature = "bevy")]
    #[test]
    fn a_bridge_swap_is_made_followed_said_and_undone() {
        let span = a_bridge();
        let at = BridgeAt(span.low);
        crate::estate::scoped(crate::estate::Estate::rows(), || {
            let mut app = an_end(true);
            stream(app.world_mut(), Asker::Server, &[span.middle() * TILE]);
            let rows = standing(&mut app);
            assert!(
                rows.iter()
                    .any(|bridge| bridge.at == at && bridge.span == span)
            );
            let narrow = narrowed(span);
            let said = ask(
                &mut app,
                BridgeSwap {
                    at,
                    to: Some(narrow),
                },
            );
            assert_eq!(said.len(), 1);
            let mut chunks = span.chunks();
            chunks.extend(narrow.chunks());
            chunks.sort_by_key(|chunk| (chunk.y, chunk.x));
            chunks.dedup();
            assert_eq!(said[0].chunks, chunks, "drawn again past what it touched");
            assert_eq!(crate::estate::current().bridge(at), Some(narrow));
            let now = standing(&mut app);
            assert_eq!(now.len(), rows.len());
            assert!(
                now.iter()
                    .any(|bridge| bridge.at == at && bridge.span == narrow)
            );
            let edge = span.tiles().find(|tile| !narrow.holds(*tile)).unwrap();
            assert_eq!(deck(edge), None, "the deck taken up is still walked");
            assert!(deck(narrow.middle().floor().as_ivec2()).is_some());

            ask(&mut app, undoing(at));
            assert_eq!(
                app.world_mut()
                    .query::<&BridgeSwapped>()
                    .iter(app.world())
                    .count(),
                0
            );
            assert!(crate::estate::current().bridge_swaps().is_empty());
            assert_eq!(standing(&mut app), rows);
            assert_eq!(deck(edge), Some(span));
        });
    }

    /// The authority refuses a deck past its kind's span, one ending in the
    /// water, one taken from under a way that crosses on it, and one taken
    /// from under a body standing on it.
    #[cfg(feature = "bevy")]
    #[test]
    fn a_bridge_swap_that_overreaches_strands_or_drops_a_body_is_refused() {
        let span = a_bridge();
        let at = BridgeAt(span.low);
        let plank = kind_for(Carries::Lane).expect("a footbridge");
        crate::estate::scoped(crate::estate::Estate::rows(), || {
            let mut app = an_end(true);
            let past = u16::try_from(plank.max_span + 1).unwrap();
            let long = Span {
                kind: plank.id,
                length: span.length.max(past),
                ..span
            };
            assert_eq!(
                refused(&mut app, BridgeSwap { at, to: Some(long) }),
                BridgeRefused::TooLong(long.length)
            );
            assert!(matches!(
                refused(&mut app, BridgeSwap { at, to: None }),
                BridgeRefused::Strands(_)
            ));
            let short = Span {
                length: span.length / 2,
                ..span
            };
            assert!(matches!(
                refused(
                    &mut app,
                    BridgeSwap {
                        at,
                        to: Some(short)
                    }
                ),
                BridgeRefused::Wet(_) | BridgeRefused::Strands(_)
            ));
            let narrow = narrowed(span);
            let edge = span.tiles().find(|tile| !narrow.holds(*tile)).unwrap();
            app.world_mut().resource_mut::<crate::estate::Bodies>().0 =
                vec![(edge.as_vec2() + Vec2::splat(0.5)) * TILE];
            assert!(matches!(
                refused(
                    &mut app,
                    BridgeSwap {
                        at,
                        to: Some(narrow)
                    }
                ),
                BridgeRefused::Occupied(_)
            ));
            assert!(crate::estate::current().bridge_swaps().is_empty());
        });
    }

    /// The server swaps a bridge and a client is sent only its
    /// `BridgeSwapped`: the two stand the same bridges and walk the same
    /// decks.
    #[cfg(feature = "bevy")]
    #[test]
    fn a_client_sent_the_servers_bridge_swaps_builds_what_the_server_does() {
        let span = a_bridge();
        let at = BridgeAt(span.low);
        let probe = move |app: &mut bevy_app::App| {
            let decks: Vec<bool> = span.tiles().map(|tile| deck(tile).is_some()).collect();
            (standing(app), decks, crate::estate::current().bridge(at))
        };
        let body = span.middle() * TILE;
        let (sent, server) = std::thread::spawn(move || {
            crate::estate::scoped(crate::estate::Estate::rows(), || {
                let mut app = an_end(true);
                stream(app.world_mut(), Asker::Server, &[body]);
                ask(
                    &mut app,
                    BridgeSwap {
                        at,
                        to: Some(narrowed(span)),
                    },
                );
                let sent: Vec<BridgeSwapped> = app
                    .world_mut()
                    .query::<&BridgeSwapped>()
                    .iter(app.world())
                    .copied()
                    .collect();
                (sent, probe(&mut app))
            })
        })
        .join()
        .unwrap();
        let client = std::thread::spawn(move || {
            crate::estate::scoped(crate::estate::Estate::rows(), || {
                let mut app = an_end(false);
                stream(app.world_mut(), Asker::Client, &[body]);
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
        assert_eq!(server.2, Some(narrowed(span)));
    }

    /// A town's bridges are held to the same rule as the country's: built
    /// as the street kind, within its span, with the same sides and
    /// abutments laid, and the same rails solid.
    #[test]
    fn a_towns_bridges_are_built_by_the_same_rule() {
        let street = kind_for(Carries::Street).expect("a street's bridge");
        let town = crate::settlement::settlements()
            .iter()
            .find(|row| row.slug == "rareford")
            .expect("rareford");
        let estate = crate::estate::current();
        let spans: Vec<Span> = estate
            .grounds(town)
            .iter()
            .filter_map(|ground| Span::of_way(&ground.way?))
            .collect();
        assert!(spans.len() >= 3, "the river, moat and ward bridges");
        let laid = town.laid_up();
        let solids = town.solids();
        for span in spans {
            let kind = span.kind().expect("a known kind");
            assert!(kind.carries.contains(&Carries::Street));
            assert!(span.kind == street.id || kind.draw.is_some());
            assert!(i32::from(span.length) <= kind.max_span);
            for piece in span.pieces() {
                assert!(laid.contains(&piece), "{piece:?} is not laid");
            }
            for rail in span.rails() {
                assert!(solids.contains(&rail), "a rail at {rail:?} is not solid");
            }
        }
    }

    /// A client's frame on a deck with the sites round it cold leaves the
    /// server's patch whole. Region [73, 120]'s street bridge is shared with
    /// no country bridge and no other test.
    #[test]
    fn a_frame_asking_cold_leaves_the_patch_kept_whole() {
        fn apart<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> T {
            std::thread::Builder::new()
                .stack_size(64 << 20)
                .spawn(work)
                .expect("a thread")
                .join()
                .expect("the work done")
        }
        let deck = IVec2::new(9455, 15412);
        let on = (deck.as_vec2() + Vec2::new(4.0, 0.5)) * crate::chunk::TILE_SIZE as f32;
        apart(crate::estate::current);
        crate::generated::forget_sites();
        PATCHES_SHARED.forget();
        apart(move || {
            if crate::generated::sites_known(on, 0) {
                on_deck(on);
            }
        });
        let kept = apart(move || {
            near(world_to_tile(on))
                .iter()
                .any(|(_, span)| span.low == deck)
        });
        assert!(kept, "the town's bridge is kept for its patch");
    }

    /// A patch asked for before its town is laid out goes without the town's
    /// bridges, and shows them once it is. Region [-122, -117]'s street
    /// bridge is shared with no country bridge and no other test.
    #[test]
    fn a_patch_asked_before_its_town_is_laid_shows_it_once_it_is() {
        fn apart<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> T {
            std::thread::Builder::new()
                .stack_size(64 << 20)
                .spawn(work)
                .expect("a thread")
                .join()
                .expect("the work done")
        }
        let region = IVec2::new(-122, -117);
        let deck = IVec2::new(-15548, -14908);
        let on = (deck.as_vec2() + Vec2::new(3.5, 0.5)) * crate::chunk::TILE_SIZE as f32;
        let asked = move || {
            apart(move || {
                crate::settle::network::as_a_frame(|| {
                    near(world_to_tile(on))
                        .iter()
                        .any(|(_, span)| span.low == deck)
                })
            })
        };
        apart(crate::estate::current);
        assert!(
            !apart(move || crate::generated::is_laid(region)),
            "laid already"
        );
        assert!(!asked(), "a frame found the town before it was laid out");
        // A held lock is a miss, for a site kept as for one asked, and other
        // tests hold it as they go.
        let shown = (0..200).any(|_| {
            apart(move || {
                crate::generated::place(region);
                crate::generated::work_out_sites_round(on);
            });
            asked() || {
                std::thread::sleep(std::time::Duration::from_millis(5));
                false
            }
        });
        assert!(
            shown,
            "the town's bridge is in its patch once it is laid out"
        );
    }

    /// Every deck a town's rows lay is the one the net seeds where it starts:
    /// `town_bridges` builds a town's unchanged bridges from its rows alone.
    #[test]
    fn a_towns_rows_lay_the_decks_the_net_seeds() {
        let rareford = crate::settlement::settlements()
            .iter()
            .find(|row| row.slug == "rareford")
            .expect("rareford");
        let decks = town_seeded(crate::estate::Town::Row(rareford.id));
        assert!(!decks.is_empty());
        for (_, deck) in decks {
            assert_eq!(seeded(BridgeAt(deck.low)), Some(deck));
        }
    }

    /// The process's estate takes a bridge swap whose province nobody has
    /// asked for yet: asking whether it is the net's routes the net, and
    /// routing reads the estate, so it is asked before the estate is held.
    /// Far from every other test's ground, and undone.
    #[test]
    fn the_process_estate_takes_a_swap_in_a_province_never_asked_for() {
        let far = Vec2::new(9_000.0, -9_000.0);
        let at = BridgeAt(far.as_ivec2());
        let span = Span {
            kind: kind_for(Carries::Lane).expect("a footbridge").id,
            low: at.0,
            length: 3,
            width: 2,
            along_x: true,
        };
        let (said, heard) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            crate::estate::change_bridge(BridgeSwap { at, to: Some(span) });
            let made = crate::estate::current().bridge(at);
            crate::estate::change_bridge(undoing(at));
            let _ = said.send(made);
        });
        // Waited on rather than spun on: a test spinning a core while the
        // net is routed starved it on a loaded machine, past the bound. A
        // held estate never answers, however long it is given.
        let made = heard
            .recv_timeout(std::time::Duration::from_secs(600))
            .expect("the estate is held while the net is routed");
        assert_eq!(made, Some(span));
        assert!(!crate::estate::current().bridge_changed(at));
    }

    /// The generated places within ten regions of the spawn with water on
    /// their sites: laying out every place would turn over the ones a process
    /// keeps, under tests that count layings out.
    fn wet_places() -> Vec<crate::estate::Town> {
        // On a thread with room: a place laid out lays the roads round it, and
        // they the places they meet, and once went deeper than a test's stack.
        std::thread::Builder::new()
            .stack_size(64 << 20)
            .spawn(wet_places_here)
            .expect("a thread to lay the places on")
            .join()
            .expect("the places laid")
    }

    fn wet_places_here() -> Vec<crate::estate::Town> {
        crate::settle_gen::sites_near(IVec2::ZERO, 10)
            .into_iter()
            .filter(|site| {
                let (low, high) = site.bounds();
                (low.y..high.y).step_by(2).any(|y| {
                    (low.x..high.x)
                        .step_by(2)
                        .any(|x| crate::terrain::is_water(IVec2::new(x, y)))
                })
            })
            .filter_map(|site| crate::generated::place(site.seed))
            .map(|place| crate::estate::Town::Region(place.region))
            .collect()
    }

    /// Rareford, and its river bridge's way and deck.
    fn river_bridge() -> (crate::estate::Town, crate::streets::WayRef, Span) {
        let town = crate::estate::Town::Row(
            crate::settlement::settlements()
                .iter()
                .find(|row| row.slug == "rareford")
                .expect("rareford")
                .id,
        );
        let (way, span) = town_seeded(town)
            .into_iter()
            .find(|(way, _)| {
                crate::streets::seeded(crate::streets::WayRef { town, way: *way })
                    .and_then(|way| way.name)
                    .is_some_and(|name| name.as_str() == "the river bridge")
            })
            .expect("the river bridge");
        (town, crate::streets::WayRef { town, way }, span)
    }

    /// A settlement's way meets water only on one of its bridges, a baked
    /// row's or a generated place's, and each of those is built to the rule
    /// a country bridge is: a known kind, within its span, ends dry, walked
    /// as a deck. Some generated place bridges the water a street meets.
    #[test]
    fn no_town_way_enters_water_but_on_its_bridges() {
        use crate::estate::Town;
        let estate = crate::estate::Estate::rows();
        let mut towns: Vec<Town> = crate::settlement::settlements()
            .iter()
            .map(|row| Town::Row(row.id))
            .collect();
        towns.extend(wet_places());
        let mut generated = 0;
        for town in towns {
            let decks: Vec<Span> = town_seeded(town)
                .into_iter()
                .map(|(_, span)| span)
                .collect();
            if matches!(town, Town::Region(_)) {
                generated += decks.len();
            }
            for (_, way) in estate.ways(town) {
                if way.kind == crate::streets::WayKind::Bridge {
                    continue;
                }
                for tile in way.tiles().into_iter().filter(|tile| wet(*tile)) {
                    assert!(
                        decks.iter().any(|deck| deck.holds(tile)),
                        "{town:?}'s {:?} enters the water at {tile}",
                        way.name
                    );
                }
            }
            for deck in decks {
                let kind = deck.kind().expect("a known kind");
                assert!(kind.carries.contains(&Carries::Street));
                assert!(i32::from(deck.length) <= kind.max_span);
                assert_eq!(
                    check(&estate, swap(deck), &[]),
                    Ok(()),
                    "{town:?} at {}",
                    deck.low
                );
                for tile in deck.tiles() {
                    assert_eq!(
                        crate::estate::scoped(estate.clone(), || super::deck(tile)),
                        Some(deck)
                    );
                }
            }
        }
        assert!(generated > 0, "no generated place bridges the water");
    }

    /// A town's bridge is changed only as a bridge is: a way's swap that
    /// moves it is refused, and a bridge's swap past its kind's span, of a
    /// kind that does not carry a street, ending in the water, taking it
    /// from under the town's ways or from under a body is refused too.
    #[test]
    fn a_towns_bridge_swap_that_overreaches_strands_or_drops_a_body_is_refused() {
        let (_, way, span) = river_bridge();
        let estate = crate::estate::Estate::rows();
        let at = BridgeAt(span.low);
        let moved = estate.way(way).expect("the river bridge");
        assert_eq!(
            estate.check_way(crate::streets::WaySwap {
                way,
                to: Some(moved),
            }),
            Err(crate::streets::WayRefused::Bridge)
        );
        let refused = |to: Option<Span>, bodies: &[Vec2]| {
            check(&estate, BridgeSwap { at, to }, bodies).unwrap_err()
        };
        let plank = kind_for(Carries::Lane).expect("a footbridge");
        assert_eq!(
            refused(
                Some(Span {
                    kind: plank.id,
                    ..span
                }),
                &[]
            ),
            BridgeRefused::Carries(plank.id)
        );
        assert!(matches!(
            refused(Some(Span { length: 40, ..span }), &[]),
            BridgeRefused::TooLong(40)
        ));
        let along = match span.along_x {
            true => IVec2::X,
            false => IVec2::Y,
        };
        assert!(matches!(
            refused(
                Some(Span {
                    low: span.low + along * 2,
                    ..span
                }),
                &[]
            ),
            BridgeRefused::Wet(_)
        ));
        assert!(matches!(refused(None, &[]), BridgeRefused::Ways(_)));
        let narrow = Span { width: 2, ..span };
        let edge = span.tiles().find(|tile| !narrow.holds(*tile)).unwrap();
        assert!(matches!(
            refused(Some(narrow), &[(edge.as_vec2() + Vec2::splat(0.5)) * TILE]),
            BridgeRefused::Occupied(_)
        ));
        assert_eq!(
            check(
                &estate,
                BridgeSwap {
                    at,
                    to: Some(narrow)
                },
                &[]
            ),
            Ok(())
        );
    }

    #[cfg(feature = "bevy")]
    fn a_town_end(authority: bool) -> bevy_app::App {
        use bevy_ecs::prelude::*;
        use bevy_ecs::schedule::SingleThreadedExecutor;
        let mut app = bevy_app::App::new();
        app.add_plugins(crate::estate::EstatePlugin)
            .add_systems(bevy_app::Startup, crate::settlement::spawn);
        if authority {
            app.add_systems(
                bevy_app::Update,
                rebuild_bridges.before(crate::estate::Following),
            );
        }
        app.edit_schedule(bevy_app::Update, |schedule| {
            schedule.set_executor(SingleThreadedExecutor::new());
        });
        app.update();
        app.update();
        app
    }

    /// Each of `town`'s bridges standing under it, and its ways.
    #[cfg(feature = "bevy")]
    fn town_standing(
        app: &mut bevy_app::App,
        town: crate::estate::Town,
    ) -> (Vec<Bridge>, Vec<(u16, crate::streets::Way)>) {
        let world = app.world_mut();
        let settlement = world
            .query::<(bevy_ecs::entity::Entity, &crate::settlement::Settlement)>()
            .iter(world)
            .find(|(_, settlement)| settlement.town == town)
            .map(|(entity, _)| entity)
            .expect("the town stands");
        let mut bridges: Vec<Bridge> = world
            .query::<(&Bridge, &BridgeOf)>()
            .iter(world)
            .filter(|(_, of)| of.0 == settlement)
            .map(|(bridge, _)| *bridge)
            .collect();
        bridges.sort_by_key(|bridge| (bridge.at.0.y, bridge.at.0.x));
        let mut ways: Vec<(u16, crate::streets::Way)> = world
            .query::<&crate::streets::Street>()
            .iter(world)
            .filter(|street| street.at.town == town)
            .map(|street| (street.at.way, street.way))
            .collect();
        ways.sort_by_key(|(way, _)| *way);
        (bridges, ways)
    }

    /// Rareford's bridges stand as its own entities under it; one swapped is
    /// followed everywhere, and asked back, all of it is undone.
    #[cfg(feature = "bevy")]
    #[test]
    fn a_towns_bridge_swap_is_made_followed_and_undone() {
        let (town, way, span) = river_bridge();
        let at = BridgeAt(span.low);
        let narrow = Span { width: 2, ..span };
        let edge = span.tiles().find(|tile| !narrow.holds(*tile)).unwrap();
        let row = crate::settlement::settlements()
            .iter()
            .find(|row| crate::estate::Town::Row(row.id) == town)
            .unwrap();
        let (sent, server) = std::thread::spawn(move || {
            crate::estate::scoped(crate::estate::Estate::rows(), || {
                let mut app = a_town_end(true);
                let (rows, streets) = town_standing(&mut app, town);
                assert_eq!(rows.len(), town_seeded(town).len());
                assert!(rows.len() >= 3, "the river, moat and ward bridges");
                assert!(rows.iter().all(|bridge| bridge.carries == Carries::Street));
                assert!(
                    rows.iter()
                        .any(|bridge| bridge.at == at && bridge.span == span)
                );
                let said = ask(&mut app, swap(narrow));
                assert_eq!(said.len(), 1);
                assert_eq!(said[0].town, Some(town));
                let estate = crate::estate::current();
                assert_eq!(estate.way(way).map(|way| way.wide), Some(2));
                assert!(
                    estate
                        .grounds(row)
                        .iter()
                        .filter_map(|ground| Span::of_way(&ground.way?))
                        .any(|laid| laid == narrow)
                );
                let (now, now_streets) = town_standing(&mut app, town);
                assert_eq!(now.len(), rows.len());
                assert!(
                    now.iter()
                        .any(|bridge| bridge.at == at && bridge.span == narrow)
                );
                assert_eq!(
                    now_streets
                        .iter()
                        .find(|(at, _)| *at == way.way)
                        .map(|(_, way)| way.wide),
                    Some(2)
                );
                assert_eq!(super::deck(edge), None, "the deck taken up is still walked");
                let solids = row.solids();
                for rail in narrow.rails() {
                    assert!(
                        solids.contains(&rail),
                        "the new rail at {rail:?} is not solid"
                    );
                }
                let sent: Vec<BridgeSwapped> = app
                    .world_mut()
                    .query::<&BridgeSwapped>()
                    .iter(app.world())
                    .copied()
                    .collect();
                let server = town_standing(&mut app, town);
                ask(&mut app, undoing(at));
                assert!(crate::estate::current().bridge_swaps().is_empty());
                assert_eq!(town_standing(&mut app, town), (rows, streets));
                assert_eq!(super::deck(edge), Some(span));
                (sent, server)
            })
        })
        .join()
        .unwrap();
        let client = std::thread::spawn(move || {
            crate::estate::scoped(crate::estate::Estate::rows(), || {
                let mut app = a_town_end(false);
                for swapped in sent {
                    app.world_mut().spawn(swapped);
                }
                app.update();
                app.update();
                town_standing(&mut app, town)
            })
        })
        .join()
        .unwrap();
        assert_eq!(client, server);
    }

    /// Rareford's gate bridges, each a drawbridge: its ward bridge and its
    /// moat bridge, as their rows name them, each hung before a gate whose
    /// portcullis is let down on this thread, as by night with nobody by.
    fn drawbridges() -> Vec<Span> {
        let (town, _, _) = river_bridge();
        let drawn: Vec<Span> = town_seeded(town)
            .into_iter()
            .map(|(_, span)| span)
            .filter(|span| span.kind().is_some_and(|kind| kind.draw.is_some()))
            .collect();
        assert_eq!(drawn.len(), 2, "the moat and ward bridges are drawn");
        for span in &drawn {
            let gates: Vec<usize> = span.gates().collect();
            assert!(!gates.is_empty(), "{span:?} is hung before no gate");
            for gate in gates {
                crate::great_doors::set_open(gate, false);
            }
        }
        drawn
    }

    /// By night a drawbridge is let down while a gate it is hung before
    /// stands open, and walked bank to bank; shut, it is drawn up again.
    #[test]
    fn a_drawbridge_is_let_down_by_night_for_its_gate() {
        let night = at_hour(0.0, 0.0);
        for span in drawbridges() {
            assert!(span.raised(night));
            let gate = span.gates().next().unwrap();
            crate::great_doors::set_open(gate, true);
            assert!(!span.raised(night), "{span:?} stayed up for its open gate");
            let (a, b) = across(span);
            for (from, to) in [(a, b), (b, a)] {
                let (got, _) = walked(from, to, |x, y| {
                    step_on(x, y, Storey::GROUND, FEET, night).0
                });
                assert!(
                    got.distance(to) < 0.5,
                    "stopped at {got} with the gate open"
                );
            }
            crate::great_doors::set_open(gate, false);
            assert!(span.raised(night));
        }
    }

    /// At `hour`, a fraction of the day, `seconds` past it.
    fn at_hour(hour: f32, seconds: f64) -> WorldTime {
        WorldTime {
            elapsed: WorldTime::from_days(3.0 + f64::from(hour)).elapsed + seconds,
        }
    }

    /// A drawbridge is let down by day and drawn up by night, swinging over
    /// its kind's seconds from nightfall and from dawn, never jumping; a
    /// country bridge and a stone one never move.
    #[test]
    fn a_drawbridge_is_drawn_up_by_night_and_let_down_by_day() {
        use crate::clock::{DAWN_BREAKS, NIGHT_FALLS};
        let span = drawbridges()[0];
        let kind = span.kind().unwrap();
        let draw = kind.draw.as_ref().unwrap();
        assert_eq!(kind.leaf(at_hour(0.5, 0.0)), 0.0, "raised at noon");
        assert!(!span.raised(at_hour(0.5, 0.0)));
        assert!((kind.leaf(at_hour(0.0, 0.0)) - draw.raised).abs() < 1e-5);
        assert!(span.raised(at_hour(0.0, 0.0)));
        let seconds = f64::from(draw.seconds);
        let half = kind.leaf(at_hour(NIGHT_FALLS, seconds / 2.0));
        assert!(half > 0.0 && half < draw.raised);
        let mut last = kind.leaf(at_hour(NIGHT_FALLS, -1.0));
        assert_eq!(last, 0.0);
        for step in 0..=40 {
            let now = kind.leaf(at_hour(NIGHT_FALLS, seconds * f64::from(step) / 30.0));
            assert!(now >= last && now - last <= draw.raised / 10.0);
            last = now;
        }
        assert!((last - draw.raised).abs() < 1e-5);
        for step in 0..=40 {
            let now = kind.leaf(at_hour(DAWN_BREAKS, seconds * f64::from(step) / 30.0));
            assert!(now <= last && last - now <= draw.raised / 10.0);
            last = now;
        }
        assert_eq!(last, 0.0);
        let (_, _, river) = river_bridge();
        assert!(!river.raised(at_hour(0.0, 0.0)));
        assert!(!a_bridge().raised(at_hour(0.0, 0.0)));
        assert!(drawbridges().iter().all(|span| span.crown() == 0.0));
    }

    /// Let down, a drawbridge is walked from bank to bank; drawn up, a body
    /// walked at it from either bank is stopped on the bank, never on the
    /// leaf nor in the moat.
    #[test]
    fn a_drawbridge_raised_stops_a_body_and_let_down_is_walked() {
        for span in drawbridges() {
            let (a, b) = across(span);
            for (from, to) in [(a, b), (b, a)] {
                let day = at_hour(0.5, 0.0);
                // By day its gates stand drawn up, as the authority has them.
                span.gates()
                    .for_each(|gate| crate::great_doors::set_open(gate, true));
                let (got, _) = walked(from, to, |x, y| step_on(x, y, Storey::GROUND, FEET, day).0);
                assert!(got.distance(to) < 0.5, "stopped at {got} by day");
                span.gates()
                    .for_each(|gate| crate::great_doors::set_open(gate, false));
                let night = at_hour(0.0, 0.0);
                let (got, _) = walked(from, to, |x, y| {
                    step_on(x, y, Storey::GROUND, FEET, night).0
                });
                assert!(
                    !span.holds_point(got / TILE),
                    "walked onto the raised leaf to {got}"
                );
                assert!(got.distance(from) < (f32::from(span.length) * TILE) / 2.0);
            }
        }
    }

    /// A body standing on a drawbridge as night falls holds every gate it is
    /// hung before drawn up, so its leaf stays let down under it: nobody is
    /// left on one as it rises, nor put off into a gate let down behind.
    #[test]
    fn nobody_is_trapped_on_a_drawbridge_as_it_rises() {
        use crate::clock::NIGHT_FALLS;
        use crate::great_doors::{About, doors};
        for span in drawbridges() {
            let rising = at_hour(NIGHT_FALLS, 0.5);
            assert!(span.raised(rising));
            let (start, end) = span.ends();
            for share in [0.05, 0.5, 0.95] {
                let at = start.lerp(end, share) * TILE;
                let standing = [at];
                let about = About {
                    standing: &standing,
                    ..About::default()
                };
                for gate in span.gates() {
                    assert!(
                        doors()[gate].in_the_way(&about),
                        "{span:?}'s gate {gate} would be let down on {at}"
                    );
                }
            }
        }
    }

    /// The leaf is the clock's alone: a server and a client, each on its own
    /// thread and estate, read the same leaf and put the same body off it
    /// at every moment of a night's swing.
    #[test]
    fn a_client_and_the_server_read_the_same_leaf() {
        use crate::clock::NIGHT_FALLS;
        let read = || {
            std::thread::spawn(|| {
                crate::estate::scoped(crate::estate::Estate::rows(), || {
                    let span = drawbridges()[0];
                    let at = span.middle() * TILE;
                    (0..24)
                        .map(|k| {
                            let now = at_hour(NIGHT_FALLS, f64::from(k));
                            let kind = span.kind().unwrap();
                            (kind.leaf(now), step_on(at, at, Storey::GROUND, FEET, now).0)
                        })
                        .collect::<Vec<(f32, Vec2)>>()
                })
            })
            .join()
            .unwrap()
        };
        assert_eq!(read(), read());
    }

    /// Every bridge standing at `at`: its deck, and whether it is a town's.
    #[cfg(feature = "bevy")]
    fn stood_at(app: &mut bevy_app::App, at: BridgeAt) -> Vec<(Span, bool)> {
        let world = app.world_mut();
        world
            .query::<(&Bridge, Option<&BridgeOf>, Option<&InRegion>)>()
            .iter(world)
            .filter(|(bridge, ..)| bridge.at == at)
            .map(|(bridge, of, region)| {
                assert_ne!(of.is_some(), region.is_some(), "{bridge:?}");
                (bridge.span, of.is_some())
            })
            .collect()
    }

    /// A town's bridge is one entity, the town's, whichever end streams its
    /// region, and whether the swap or the settlement comes before or after.
    #[cfg(feature = "bevy")]
    #[test]
    fn a_towns_swapped_bridge_is_one_entity() {
        let (_, _, span) = river_bridge();
        let at = BridgeAt(span.low);
        let narrow = Span { width: 2, ..span };
        let body = span.middle() * TILE;
        for askers in [
            &[Asker::Server][..],
            &[Asker::Client],
            &[Asker::Server, Asker::Client],
        ] {
            let streamed = |app: &mut bevy_app::App| {
                for asker in askers {
                    stream(app.world_mut(), *asker, &[body]);
                }
                app.update();
                stood_at(app, at)
            };
            crate::estate::scoped(crate::estate::Estate::rows(), || {
                let mut app = a_town_end(true);
                assert_eq!(streamed(&mut app), [(span, true)]);
                ask(&mut app, swap(narrow));
                assert_eq!(
                    streamed(&mut app),
                    [(narrow, true)],
                    "swapped once streamed"
                );
                stream(app.world_mut(), Asker::Server, &[]);
                stream(app.world_mut(), Asker::Client, &[]);
                assert_eq!(
                    streamed(&mut app),
                    [(narrow, true)],
                    "streamed once swapped"
                );
                ask(&mut app, undoing(at));
                assert_eq!(streamed(&mut app), [(span, true)], "undone");
            });
            crate::estate::scoped(crate::estate::Estate::rows(), || {
                let mut app = an_end(true);
                assert_eq!(streamed(&mut app), []);
                ask(&mut app, swap(narrow));
                assert_eq!(
                    streamed(&mut app),
                    [],
                    "the country's before its town stands"
                );
                bevy_ecs::system::RunSystemOnce::run_system_once(
                    app.world_mut(),
                    crate::settlement::spawn,
                )
                .expect("the settlements spawned");
                app.update();
                assert_eq!(streamed(&mut app), [(narrow, true)]);
            });
        }
    }

    /// A generated town's swapped bridge is stood by nobody while the town is
    /// not laid out, which no tick or frame does, and by the town alone once
    /// it is. Region [148, 56] is far from every other test's ground.
    #[cfg(feature = "bevy")]
    #[test]
    fn a_swapped_bridge_waits_for_its_town_to_be_laid_out() {
        use crate::settle::network::as_a_frame;
        let region = IVec2::new(148, 56);
        let span = Span {
            kind: kind_for(Carries::Street).expect("a street's bridge").id,
            low: IVec2::new(19_005, 7_236),
            length: 7,
            width: 6,
            along_x: false,
        };
        let at = BridgeAt(span.low);
        let body = span.middle() * TILE;
        let work = move || {
            for swapped_first in [true, false] {
                crate::estate::scoped(crate::estate::Estate::rows(), || {
                    let mut app = an_end(false);
                    let streamed = |app: &mut bevy_app::App| {
                        as_a_frame(|| {
                            crate::generated::stream(
                                app.world_mut(),
                                Asker::Client,
                                &[body],
                                crate::generated::is_ready,
                            );
                            stream(app.world_mut(), Asker::Client, &[body]);
                            app.update();
                        });
                        stood_at(app, at)
                    };
                    let sent = BridgeSwapped(BridgeSwap {
                        at,
                        to: Some(narrowed(span)),
                    });
                    if !swapped_first {
                        streamed(&mut app);
                    }
                    let swapped = app.world_mut().spawn(sent).id();
                    if swapped_first {
                        assert!(!crate::generated::is_laid(region), "laid already");
                        assert_eq!(streamed(&mut app), [], "its town is not known of");
                        crate::generated::work_out_sites_round(body);
                        assert_eq!(streamed(&mut app), [], "its town is not laid out");
                        assert!(!crate::generated::is_laid(region), "laid by a frame");
                        crate::generated::make_ready(region);
                        assert_eq!(town_seeded(crate::estate::Town::Region(region))[0].1, span);
                    }
                    // A lock another test holds is a miss, asked again.
                    let settled = |app: &mut bevy_app::App, wanted: Span| {
                        (0..200).any(|_| {
                            let stood = streamed(app);
                            assert!(stood.iter().all(|(_, town)| *town), "{stood:?}");
                            stood == [(wanted, true)] || {
                                std::thread::sleep(std::time::Duration::from_millis(5));
                                false
                            }
                        })
                    };
                    assert!(settled(&mut app, narrowed(span)), "the town's as swapped");
                    app.world_mut().despawn(swapped);
                    assert!(settled(&mut app, span), "the town's as laid");
                });
            }
        };
        std::thread::Builder::new()
            .stack_size(64 << 20)
            .spawn(work)
            .expect("a thread")
            .join()
            .expect("the town streamed");
    }

    /// `span` told to a client as taken down before `lay` makes its ground,
    /// which no tick or frame does: gone once it is made, whether the client
    /// came near before the news or after, and standing where it was undone.
    #[cfg(feature = "bevy")]
    fn is_down_once_laid(span: Span, of_town: bool, lay: fn(Span)) {
        use crate::estate::{Estate, current, scoped};
        use crate::settle::network::as_a_frame;
        let at = BridgeAt(span.low);
        let body = span.middle() * TILE;
        let down = BridgeSwapped(BridgeSwap { at, to: None });
        let streamed = move |app: &mut bevy_app::App| {
            as_a_frame(|| {
                crate::generated::stream(
                    app.world_mut(),
                    Asker::Client,
                    &[body],
                    crate::generated::is_ready,
                );
                stream(app.world_mut(), Asker::Client, &[body]);
                app.update();
            });
            stood_at(app, at)
        };
        // A lock another test holds is a miss, asked again.
        let stands = move |app: &mut bevy_app::App| {
            (0..200).any(|_| {
                streamed(app) == [(span, of_town)] || {
                    std::thread::sleep(std::time::Duration::from_millis(5));
                    false
                }
            })
        };
        let walked = move || as_a_frame(|| deck(span.middle().floor().as_ivec2()));
        let work = move || {
            scoped(Estate::rows(), || {
                as_a_frame(|| {
                    assert_eq!(BridgeSwap::undoing(at), None);
                    assert_eq!(
                        current().check_bridge(down.0, &[]),
                        Err(BridgeRefused::Unknown)
                    );
                });
            });
            let ends: Vec<_> = [(true, false), (false, false), (true, true), (false, true)]
                .into_iter()
                .map(|(told_first, undone)| {
                    scoped(Estate::rows(), || {
                        let mut app = an_end(false);
                        if !told_first {
                            assert_eq!(streamed(&mut app), [], "its ground is made already");
                        }
                        let told = app.world_mut().spawn(down).id();
                        assert_eq!(streamed(&mut app), []);
                        if undone {
                            app.world_mut().despawn(told);
                        }
                        crate::generated::work_out_sites_round(body);
                        assert_eq!(streamed(&mut app), [], "its ground is made already");
                        (app, told, undone, current().as_ref().clone())
                    })
                })
                .collect();
            lay(span);
            for (mut app, told, undone, estate) in ends {
                scoped(estate, || {
                    if !undone {
                        for _ in 0..10 {
                            assert_eq!(streamed(&mut app), [], "taken down");
                        }
                        assert_eq!(walked(), None, "taken down and walked");
                        app.world_mut().despawn(told);
                    }
                    assert!(stands(&mut app), "undone: {:?}", stood_at(&mut app, at));
                    assert_eq!(walked(), Some(span));
                    let told = app.world_mut().spawn(down).id();
                    assert_eq!(streamed(&mut app), [], "taken down once laid");
                    app.world_mut().despawn(told);
                    app.world_mut().spawn(down);
                    assert_eq!(streamed(&mut app), [], "told again on another entity");
                    assert_eq!(walked(), None);
                });
            }
        };
        std::thread::Builder::new()
            .stack_size(64 << 20)
            .spawn(work)
            .expect("a thread")
            .join()
            .expect("the bridge followed");
    }

    /// Region [-257, 243] is far from every other test's ground.
    #[cfg(feature = "bevy")]
    #[test]
    fn a_towns_bridge_taken_down_before_the_town_is_laid_out_stays_down() {
        let span = Span {
            kind: kind_for(Carries::Street).expect("a street's bridge").id,
            low: IVec2::new(-32_811, 31_146),
            length: 4,
            width: 6,
            along_x: false,
        };
        is_down_once_laid(span, true, |span| {
            crate::generated::make_ready(crate::settle::region_of(span.low));
        });
    }

    /// Region [243, 252] is far from every other test's ground.
    #[cfg(feature = "bevy")]
    #[test]
    fn a_country_bridge_taken_down_before_its_roads_are_worked_out_stays_down() {
        let span = Span {
            kind: kind_for(Carries::Street).expect("a street's bridge").id,
            low: IVec2::new(31_127, 32_312),
            length: 7,
            width: 6,
            along_x: false,
        };
        is_down_once_laid(span, false, |span| {
            for province in provinces_of(crate::settle::region_of(span.low)) {
                crate::settle::network::build(province);
            }
        });
    }

    fn undoing(at: BridgeAt) -> BridgeSwap {
        BridgeSwap::undoing(at).expect("the net is known there")
    }

    fn swap(span: Span) -> BridgeSwap {
        BridgeSwap {
            at: BridgeAt(span.low),
            to: Some(span),
        }
    }
}
