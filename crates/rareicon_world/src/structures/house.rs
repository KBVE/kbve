//! Walk-in houses: a plan of rooms raised once into the kit pieces that draw
//! it and the walls a body is kept by, which a test holds together. A wall
//! stands on a tile edge.
//!
//! A stair is a ramp with two mouths. On it a body's height runs with how far
//! along it is, whatever its storey, and its storey changes only as it leaves
//! by a mouth, so one that arrives a frame early or late never puts it on
//! air.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use bevy_math::{IVec2, Vec2};

use super::{Area, Held, Kept, Placed, Storey};
use crate::chunk::{TILE_SIZE, world_to_tile};
use crate::estate::{self, Estate};
use crate::route::Walker;
use crate::settle_gen::{facing_for, turned_side, turned_tile};
use crate::sizing::{
    CORRIDOR, DOOR_HIGH, LINTEL, LIVING_LONG, LIVING_SHORT, ROOM_LONG, ROOM_SHORT, STAIR_RISE,
    WALKWAY,
};
pub use crate::sizing::{STOREY, WALL};

/// How many tiles a stair runs to climb a storey.
pub const FLIGHT: i32 = (STOREY / STAIR_RISE) as i32;
const _: () = assert!(FLIGHT == kbve_registry::site::FLIGHT);

/// A side of a tile, or of a house.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Side {
    /// The back, out of the camera's sight from outside.
    North,
    /// Toward the camera.
    East,
    /// Toward the camera.
    South,
    /// The back.
    West,
}

impl Side {
    const ALL: [Side; 4] = [Side::North, Side::East, Side::South, Side::West];

    /// Whether the camera sees this side's outer face, and so whether it
    /// stands between the camera and whoever is inside.
    pub fn faces_the_camera(self) -> bool {
        matches!(self, Side::East | Side::South)
    }

    /// One tile out across this side.
    pub fn out(self) -> IVec2 {
        match self {
            Side::North => IVec2::Y,
            Side::East => IVec2::X,
            Side::South => IVec2::NEG_Y,
            Side::West => IVec2::NEG_X,
        }
    }

    fn slot(self) -> usize {
        Side::ALL
            .iter()
            .position(|side| *side == self)
            .unwrap_or_default()
    }

    fn clockwise(self) -> Side {
        Side::ALL[(self.slot() + 1) % 4]
    }

    fn opposite(self) -> Side {
        match self {
            Side::North => Side::South,
            Side::East => Side::West,
            Side::South => Side::North,
            Side::West => Side::East,
        }
    }

    /// The kit's suffix for a piece along this side's edge.
    fn axis(self) -> &'static str {
        match self {
            Side::North | Side::South => "x",
            Side::East | Side::West => "y",
        }
    }
}

/// What a room is for, which decides how much floor it needs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Purpose {
    /// Lived and eaten in: a living room, an inn's common room.
    Living,
    /// Cooked in.
    Kitchen,
    /// Slept in.
    Bedroom,
    /// Walked through: a landing, a corridor.
    Passage,
    /// Sold from, across a counter.
    Shop,
    /// A trade worked at a fire: a forge.
    Work,
    /// Gathered in to worship.
    Nave,
    /// Goods kept in.
    Store,
    /// Open to the sky behind a parapet, on top: a tower's, a keep's.
    Walk,
}

impl Purpose {
    /// The least clear floor a room for this needs, its short way and its
    /// long, in tiles.
    pub fn least(self) -> (f32, f32) {
        match self {
            Purpose::Living | Purpose::Shop | Purpose::Work | Purpose::Nave => {
                (LIVING_SHORT, LIVING_LONG)
            }
            Purpose::Kitchen | Purpose::Bedroom | Purpose::Store => (ROOM_SHORT, ROOM_LONG),
            Purpose::Passage => (CORRIDOR, CORRIDOR),
            Purpose::Walk => (WALKWAY, WALKWAY),
        }
    }
}

/// A rectangle of floor on one storey, in tiles from the house's south-west
/// inside tile. A storey's floor is all its rooms, and two rooms that meet
/// are parted by a wall but where a door is put in it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Room {
    /// Which storey, the ground's nought.
    pub storey: u8,
    /// What it is for.
    pub purpose: Purpose,
    /// Its south-west tile.
    pub low: IVec2,
    /// Tiles across and deep.
    pub size: IVec2,
    /// How many storeys it stands through: a nave's air is its own above its
    /// floor, so nothing else stands in it there.
    pub height: u8,
    /// Whether its row gives a reason for it being smaller than its use and
    /// any flight in it need.
    pub cramped: bool,
    /// Whether the wounded are put to bed in it rather than a household.
    pub tends: bool,
}

impl Room {
    /// `w` by `d` tiles from `(x, y)` on `storey`, for `purpose`.
    pub const fn new(storey: u8, purpose: Purpose, x: i32, y: i32, w: i32, d: i32) -> Self {
        Room {
            storey,
            purpose,
            low: IVec2::new(x, y),
            size: IVec2::new(w, d),
            height: 1,
            cramped: false,
            tends: false,
        }
    }

    /// It, standing through `height` storeys.
    pub const fn through(self, height: u8) -> Self {
        Room { height, ..self }
    }

    /// It, let stand smaller than the rule for a reason its row gives.
    pub const fn cramped(self, cramped: bool) -> Self {
        Room { cramped, ..self }
    }

    /// It, as a room the wounded are put to bed in, or not.
    pub const fn tending(self, tends: bool) -> Self {
        Room { tends, ..self }
    }

    fn holds(self, tile: IVec2) -> bool {
        tile.cmpge(self.low).all() && tile.cmplt(self.low + self.size).all()
    }

    /// Whether it takes `storey`, as its floor or as the air over it.
    fn on(self, storey: u8) -> bool {
        (self.storey..self.storey + self.height).contains(&storey)
    }

    fn tiles(self) -> impl Iterator<Item = IVec2> {
        (0..self.size.y)
            .flat_map(move |y| (0..self.size.x).map(move |x| self.low + IVec2::new(x, y)))
    }
}

/// What fills a gap in an outer wall.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Gap {
    /// Walked through.
    Door,
    /// Seen through and walked into, as a wall is.
    Window,
    /// A window served across, its sill a counter: a wall to walk by.
    Shop,
    /// A tall narrow window in stone.
    Lancet,
    /// No wall at all: a side left open on posts, walked through anywhere
    /// along it.
    Open,
    /// One leaf of a doorway two tiles wide, beside its partner.
    DoubleDoor,
    /// One bay of an arch three tiles wide, walked through as an open side
    /// is.
    Arch,
    /// An arrow slit in stone.
    Slit,
    /// One bay of a great arch: a city gate's, one arch over its whole run
    /// with no pier between, walked through as an arch is.
    GreatArch,
}

impl Gap {
    /// Whether a body walks through it.
    pub fn walked(self) -> bool {
        matches!(
            self,
            Gap::Door | Gap::Open | Gap::DoubleDoor | Gap::Arch | Gap::GreatArch
        )
    }

    /// Whether it is a bay of an arch, either kind.
    fn arched(self) -> bool {
        matches!(self, Gap::Arch | Gap::GreatArch)
    }

    fn door(self) -> bool {
        matches!(self, Gap::Door | Gap::DoubleDoor)
    }
}

/// Which way a roof's ridge runs, and so which walls are carried up as
/// gables.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Ridge {
    /// East-west, gables on the west and east walls.
    #[default]
    EastWest,
    /// North-south, gables on the south and north walls.
    NorthSouth,
}

/// A piece fixed to a house's outside: a sign on a front wall, a bellcote on
/// a gable's apex, a banner, a buttress. Where, in tiles from the house's
/// corner.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Outside {
    /// Which piece.
    pub piece: &'static str,
    /// Where on the plan: an edge's middle for a sign, a gable's for a
    /// bellcote.
    pub at: Vec2,
    /// How high its origin is above the ground storey's floor, in tiles;
    /// `None` for where its kind is drawn from.
    pub up: Option<f32>,
}

/// The chimney breast by its name against each wall: north, east, south,
/// west. It is built, not furnished, so it has no row.
const CHIMNEY: [&str; 4] = [
    "chimney_stack",
    "chimney_stack_e",
    "chimney_stack_s",
    "chimney_stack_w",
];

/// Everything that backs onto a wall, by its name against each: the rows
/// that stand against one, and the chimney breast. The kit draws each against
/// one wall only, so a plan turned to a lot's facing takes the one for the
/// wall it ends up against.
fn backed_all() -> impl Iterator<Item = &'static [&'static str; 4]> {
    std::iter::once(&CHIMNEY).chain(crate::items::against_walls())
}

/// The wall `piece` backs onto, with its name against each.
fn backed(piece: &str) -> Option<(Side, &'static [&'static str; 4])> {
    backed_all().find_map(|names| {
        let at = names.iter().position(|name| *name == piece)?;
        Some((Side::ALL[at], names))
    })
}

/// The wall a piece of furniture backs onto, if it stands against one.
pub fn backs_onto(piece: &str) -> Option<Side> {
    backed(piece).map(|(wall, _)| wall)
}

/// Whether a piece burns, and so stands against a wall with clear floor
/// before it and carries a chimney up through every storey over it.
pub fn fire(piece: &str) -> bool {
    crate::items::placed_as(piece)
        .is_some_and(|(row, _)| row.place.as_ref().is_some_and(|place| place.flue()))
}

/// The breast a fire against `wall` carries up the storeys above it.
fn chimney_stack(wall: Side) -> &'static str {
    CHIMNEY[wall.slot()]
}

/// A sign's wall by its suffix: hung out of a south wall `_x` and an east one
/// `_y`, as the kit first drew them, and the back walls by their letter.
const SIGN: [(Side, &str); 4] = [
    (Side::North, "_n"),
    (Side::East, "_y"),
    (Side::South, "_x"),
    (Side::West, "_w"),
];

/// What hangs on one wall and is named for it as a sign is.
const HUNG: [&str; 6] = [
    "sign_",
    "banner_",
    "rose_",
    "portcullis_",
    "hoist_",
    "loft_door_",
];

/// A buttress's wall by its letter.
const BUTTRESS: [(Side, &str); 4] = [
    (Side::North, "buttress_n"),
    (Side::East, "buttress_e"),
    (Side::South, "buttress_s"),
    (Side::West, "buttress_w"),
];

/// The wall a sign, a banner or a buttress is fixed to, by its suffix.
fn sign_wall(piece: &str) -> Option<Side> {
    if let Some((wall, _)) = BUTTRESS.iter().find(|(_, name)| *name == piece) {
        return Some(*wall);
    }
    HUNG.iter().find(|hung| piece.starts_with(*hung))?;
    SIGN.iter()
        .find(|(_, end)| piece.ends_with(end))
        .map(|(wall, _)| *wall)
}

/// A point of a plan of `size`, in tiles from its corner, in the plan turned
/// to `facing`: about the same tiles [`turned_tile`] turns.
fn turned_point(at: Vec2, size: IVec2, facing: Side) -> Vec2 {
    let half = Vec2::splat(0.5);
    turn_vec(at - half, facing) + turned_tile(IVec2::ZERO, size, facing).as_vec2() + half
}

/// A vector in a plan's frame, in the frame of that plan turned to `facing`.
fn turn_vec(v: Vec2, facing: Side) -> Vec2 {
    turned_side(Side::East, facing).out().as_vec2() * v.x
        + turned_side(Side::North, facing).out().as_vec2() * v.y
}

/// `piece`'s name once its plan is turned to `facing`: one against a wall
/// takes that wall's, one laid along an axis takes the other axis's on a
/// quarter turn, and one with no front keeps its own.
fn turned_piece(piece: &'static str, facing: Side) -> &'static str {
    if let Some((wall, names)) = backed(piece) {
        return names[turned_side(wall, facing).slot()];
    }
    let quarter = matches!(facing, Side::East | Side::West);
    if let Some(wall) = sign_wall(piece) {
        let to = turned_side(wall, facing);
        if let Some((_, name)) = BUTTRESS.iter().find(|(wall, _)| *wall == to)
            && piece.starts_with("buttress_")
        {
            return name;
        }
        let stem = &piece[..piece.len() - 2];
        let end = SIGN
            .iter()
            .find(|(wall, _)| *wall == to)
            .map_or("_x", |(_, end)| end);
        return name(&format!("{stem}{end}"));
    }
    match piece {
        "bellcote" if quarter => "bellcote_y",
        "bellcote_y" if quarter => "bellcote",
        _ if quarter => match (piece.strip_suffix("_x"), piece.strip_suffix("_y")) {
            (Some(stem), _) => name(&format!("{stem}_y")),
            (_, Some(stem)) => name(&format!("{stem}_x")),
            _ => piece,
        },
        _ => piece,
    }
}

/// A gap in the wall on one side of one tile: an outer wall, or the one
/// between two rooms, named from either.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Opening {
    /// Which storey's wall.
    pub storey: u8,
    /// The tile inside it.
    pub tile: IVec2,
    /// Which side of the tile.
    pub side: Side,
    /// What fills it.
    pub gap: Gap,
    /// Whether it is a door out of an upper storey onto a wall walk, which
    /// the settlement's walls stand under: the one way out above the ground.
    pub onto_walk: bool,
    /// Whether it is an open gap in a dock tower's top walk onto its lift's
    /// cars or its gangway, which the tower's own rules walk.
    pub onto_dock: bool,
}

impl Opening {
    /// A door in `side` of `(x, y)` on `storey`.
    pub const fn door(storey: u8, x: i32, y: i32, side: Side) -> Self {
        Opening {
            storey,
            tile: IVec2::new(x, y),
            side,
            gap: Gap::Door,
            onto_walk: false,
            onto_dock: false,
        }
    }

    /// A window, as [`Opening::door`].
    pub const fn window(storey: u8, x: i32, y: i32, side: Side) -> Self {
        Opening {
            storey,
            tile: IVec2::new(x, y),
            side,
            gap: Gap::Window,
            onto_walk: false,
            onto_dock: false,
        }
    }
}

/// What covers a house.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Cover {
    /// One gable over the whole plan, of [`Plan::roof`] along [`Plan::ridge`].
    Gable,
    /// Nothing: the top storey is a walk.
    Flat,
    /// Roofs over parts of the plan, each standing on the walls of the storey
    /// under its own: a nave's gable and its aisles' lean-tos.
    Sections(&'static [Section]),
}

/// A roof over part of a plan.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Section {
    /// Its shape.
    pub shape: Shape,
    /// What it is of, by the kit's prefix.
    pub material: &'static str,
    /// Its south-west tile.
    pub low: IVec2,
    /// Tiles across and deep.
    pub size: IVec2,
    /// The storey it stands at the floor of: on the walls of the one below.
    pub storey: u8,
}

/// A roof section's shape.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shape {
    /// Two slopes up to a ridge running this way.
    Gable(Ridge),
    /// One slope, falling toward this side.
    Lean(Side),
    /// A broach spire over the whole section.
    Spire,
}

/// A flight of [`FLIGHT`] rows of `wide` tiles from `foot`, each row a tile
/// further `climbs` and its tiles running clockwise of that, from storey
/// `from` to the one above.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Stair {
    /// The storey it climbs from.
    pub from: u8,
    /// Its first tile.
    pub foot: IVec2,
    /// Which way it climbs.
    pub climbs: Side,
    /// How many tiles across.
    pub wide: i32,
}

impl Stair {
    fn across(self) -> IVec2 {
        self.climbs.clockwise().out()
    }

    /// Its first row.
    fn feet(self) -> impl Iterator<Item = IVec2> {
        (0..self.wide).map(move |j| self.foot + self.across() * j)
    }

    /// Its last row.
    fn tops(self) -> impl Iterator<Item = IVec2> {
        self.feet()
            .map(move |foot| foot + self.climbs.out() * (FLIGHT - 1))
    }

    fn tiles(self) -> impl Iterator<Item = IVec2> {
        (0..FLIGHT).flat_map(move |k| self.feet().map(move |foot| foot + self.climbs.out() * k))
    }

    fn holds(self, tile: IVec2) -> bool {
        self.tiles().any(|on| on == tile)
    }

    /// The edges it is left by at the top, with the storey above's.
    fn heads(self) -> impl Iterator<Item = Edge> {
        self.tops()
            .map(move |top| Edge::of(self.from + 1, top, self.climbs))
    }

    /// The tiles its head opens onto.
    fn landings(self) -> impl Iterator<Item = IVec2> {
        self.tops().map(move |top| top + self.climbs.out())
    }
}

/// A piece of furniture on a tile.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Furnish {
    /// Which storey.
    pub storey: u8,
    /// Which piece. A `"hearth"` carries its chimney up every storey above.
    pub piece: &'static str,
    /// The tile it stands in the middle of.
    pub tile: IVec2,
}

impl Furnish {
    /// `piece` on `(x, y)` of `storey`.
    pub const fn new(storey: u8, piece: &'static str, x: i32, y: i32) -> Self {
        Furnish {
            storey,
            piece,
            tile: IVec2::new(x, y),
        }
    }
}

/// What a house is built as: its rooms storey by storey, the gaps in their
/// walls, the stairs between them, the roof over the top one and what stands
/// inside. Everything else -- which edges are walls, which are railed, which
/// tiles of an upper storey are floor -- is worked out from these.
#[derive(Clone, Copy, Debug)]
pub struct Plan {
    /// Rooms on each storey. The ground's are the house's footprint.
    pub rooms: &'static [Room],
    /// Doors and windows.
    pub openings: &'static [Opening],
    /// Stairs.
    pub stairs: &'static [Stair],
    /// What each storey's walls are of, by the kit's prefix: `"st"` stone,
    /// `"tf"` timber frame. A storey past the end is of the last.
    pub walls: &'static [&'static str],
    /// What the roof is of, by the kit's prefix: `"clay"`, `"slate"`,
    /// `"thatch"`.
    pub roof: &'static str,
    /// Which way its ridge runs.
    pub ridge: Ridge,
    /// What stands inside.
    pub furnish: &'static [Furnish],
    /// What is fixed to its outside.
    pub outside: &'static [Outside],
    /// What covers it.
    pub cover: Cover,
    /// Which way its south side faces: south as its row writes it.
    pub facing: Side,
}

impl Plan {
    /// Tiles across and deep: the ground storey's extent.
    pub fn size(&self) -> IVec2 {
        self.rooms
            .iter()
            .filter(|room| room.storey == 0)
            .map(|room| room.low + room.size)
            .fold(IVec2::ZERO, IVec2::max)
    }

    /// How many storeys it stands.
    pub fn storeys(&self) -> u8 {
        self.rooms
            .iter()
            .map(|room| room.storey + room.height)
            .max()
            .unwrap_or(1)
    }

    /// Whether `tile` of `storey` is in a room the wounded are put to bed in.
    pub fn tends_at(&self, storey: u8, tile: IVec2) -> bool {
        self.rooms
            .iter()
            .any(|room| room.tends && room.storey == storey && room.holds(tile))
    }

    /// The tile inside its first outer door on the ground, which is the way
    /// in; for a house with none, its first open side.
    pub fn door(&self) -> IVec2 {
        self.entrance().map_or(IVec2::ZERO, |door| door.tile)
    }

    /// Every way out of it on the ground: each door, open side or arch in an
    /// outer wall, in the order its row writes them.
    pub fn ways_out(&self) -> impl Iterator<Item = Opening> + '_ {
        self.openings.iter().copied().filter(|opening| {
            opening.storey == 0
                && opening.gap.walked()
                && !self.in_room(0, opening.tile + opening.side.out())
        })
    }

    /// Its way in: the first outer door on the ground, else the first open
    /// side or arch.
    pub fn entrance(&self) -> Option<Opening> {
        let out = |gap: fn(Gap) -> bool| {
            self.openings.iter().copied().find(|opening| {
                opening.storey == 0
                    && gap(opening.gap)
                    && !self.in_room(0, opening.tile + opening.side.out())
            })
        };
        out(Gap::door).or_else(|| out(|gap| gap == Gap::Open || gap.arched()))
    }

    /// It turned so its south side faces `facing`: tiles from the south-west
    /// corner of the turned footprint, by [`turned_tile`]. Leaked, as a
    /// plan's parts are `'static`, once for each facing of a row.
    pub fn turned(&self, facing: Side) -> Plan {
        if facing == Side::South {
            return *self;
        }
        let size = self.size();
        let tile = |at: IVec2| turned_tile(at, size, facing);
        let rooms: Vec<Room> = self
            .rooms
            .iter()
            .map(|room| {
                let (a, b) = (tile(room.low), tile(room.low + room.size - IVec2::ONE));
                Room {
                    low: a.min(b),
                    size: (a - b).abs() + IVec2::ONE,
                    ..*room
                }
            })
            .collect();
        let openings: Vec<Opening> = self
            .openings
            .iter()
            .map(|opening| Opening {
                tile: tile(opening.tile),
                side: turned_side(opening.side, facing),
                ..*opening
            })
            .collect();
        let stairs: Vec<Stair> = self
            .stairs
            .iter()
            .map(|stair| Stair {
                foot: tile(stair.foot),
                climbs: turned_side(stair.climbs, facing),
                ..*stair
            })
            .collect();
        let furnish: Vec<Furnish> = self
            .furnish
            .iter()
            .map(|furnish| Furnish {
                piece: turned_piece(furnish.piece, facing),
                tile: tile(furnish.tile),
                ..*furnish
            })
            .collect();
        let outside: Vec<Outside> = self
            .outside
            .iter()
            .map(|outside| Outside {
                piece: turned_piece(outside.piece, facing),
                at: turned_point(outside.at, size, facing),
                ..*outside
            })
            .collect();
        let ridge = |ridge: Ridge| match (ridge, facing) {
            (ridge, Side::North | Side::South) => ridge,
            (Ridge::EastWest, _) => Ridge::NorthSouth,
            (Ridge::NorthSouth, _) => Ridge::EastWest,
        };
        let cover = match self.cover {
            Cover::Sections(sections) => {
                let turned: Vec<Section> = sections
                    .iter()
                    .map(|section| {
                        let (a, b) = (
                            tile(section.low),
                            tile(section.low + section.size - IVec2::ONE),
                        );
                        Section {
                            low: a.min(b),
                            size: (a - b).abs() + IVec2::ONE,
                            shape: match section.shape {
                                Shape::Gable(along) => Shape::Gable(ridge(along)),
                                Shape::Lean(face) => Shape::Lean(turned_side(face, facing)),
                                Shape::Spire => Shape::Spire,
                            },
                            ..*section
                        }
                    })
                    .collect();
                Cover::Sections(turned.leak())
            }
            cover => cover,
        };
        Plan {
            rooms: rooms.leak(),
            openings: openings.leak(),
            stairs: stairs.leak(),
            furnish: furnish.leak(),
            outside: outside.leak(),
            ridge: ridge(self.ridge),
            cover,
            facing: turned_side(self.facing, facing),
            ..*self
        }
    }

    /// A grid point of it where the plan as its row writes it has it.
    fn as_written(&self, point: IVec2) -> IVec2 {
        let back = facing_for(self.facing, Side::South);
        turned_point(point.as_vec2(), self.size(), back)
            .round()
            .as_ivec2()
    }

    fn in_room(&self, storey: u8, tile: IVec2) -> bool {
        self.room_of(storey, tile).is_some()
    }

    fn purpose(&self, storey: u8, tile: IVec2) -> Option<Purpose> {
        self.room_of(storey, tile)
            .map(|room| self.rooms[room].purpose)
    }

    fn room_of(&self, storey: u8, tile: IVec2) -> Option<usize> {
        self.rooms
            .iter()
            .position(|room| room.on(storey) && room.holds(tile))
    }

    /// Whether a wall stands between `tile` and the one beyond its `side`
    /// for their being two rooms, a door or not.
    fn parted(&self, storey: u8, tile: IVec2, side: Side) -> bool {
        match (
            self.room_of(storey, tile),
            self.room_of(storey, tile + side.out()),
        ) {
            (Some(here), Some(there)) => here != there,
            _ => false,
        }
    }

    /// Storeys a great arch on `side` of `tile` rises through: as tall as
    /// the lower of the rooms either side of it.
    fn great_rise(&self, storey: u8, tile: IVec2, side: Side) -> u8 {
        let height = |tile| {
            self.room_of(storey, tile)
                .map(|room| self.rooms[room].height)
        };
        match (height(tile), height(tile + side.out())) {
            (Some(here), Some(there)) => here.min(there),
            (here, there) => here.or(there).unwrap_or(1),
        }
    }

    /// Whether `side` of `tile` on `storey` is the air a great arch from a
    /// storey below rises through, drawn there from below.
    fn over_great_arch(&self, storey: u8, tile: IVec2, side: Side) -> bool {
        (0..storey).any(|low| {
            self.opening(low, tile, side) == Some(Gap::GreatArch)
                && low + self.great_rise(low, tile, side) > storey
        })
    }

    /// A portcullis behind each run of great arch in an outer wall that
    /// rises [`PORTCULLIS_RISE`] storeys: an outer gate's.
    pub fn portcullises(&self) -> Vec<Portcullis> {
        let great = |tile: IVec2, side: Side| self.opening(0, tile, side) == Some(Gap::GreatArch);
        self.openings
            .iter()
            .filter(|o| {
                let along = o.side.out().perp().abs();
                o.storey == 0
                    && o.gap == Gap::GreatArch
                    && !great(o.tile - along, o.side)
                    && !self.in_room(0, o.tile + o.side.out())
                    && self.great_rise(0, o.tile, o.side) == PORTCULLIS_RISE
            })
            .map(|o| {
                let along = o.side.out().perp().abs();
                let bays = (0..)
                    .take_while(|k| great(o.tile + along * *k, o.side))
                    .count();
                Portcullis {
                    low: o.tile,
                    bays: bays as i32,
                    side: o.side,
                }
            })
            .collect()
    }

    /// Whether `tile` of `storey` is floor a body stands on: in a room on its
    /// own storey rather than the air over a tall one's floor, and not a
    /// stairwell coming up from below.
    fn floored(&self, storey: u8, tile: IVec2) -> bool {
        self.room_of(storey, tile)
            .is_some_and(|room| self.rooms[room].storey == storey)
            && !self
                .stairs
                .iter()
                .any(|stair| stair.from + 1 == storey && stair.holds(tile))
    }

    fn opening(&self, storey: u8, tile: IVec2, side: Side) -> Option<Gap> {
        let beyond = tile + side.out();
        self.openings
            .iter()
            .find(|o| {
                o.storey == storey
                    && ((o.tile == tile && o.side == side)
                        || (o.tile == beyond && o.side == side.opposite()))
            })
            .map(|o| o.gap)
    }

    fn walls_of(&self, storey: u8) -> &'static str {
        let last = self.walls.len().saturating_sub(1);
        self.walls
            .get(usize::from(storey).min(last))
            .copied()
            .unwrap_or("st")
    }
}

/// What a cutaway does with a piece.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Part {
    /// Shown up to the storey cut at: floors, back walls, railings, stairs,
    /// what stands inside.
    Body,
    /// The walls between the camera and the room: gone on the storey cut at.
    Front,
    /// There only on the storey cut at: the foot of each front wall, so the
    /// room still reads as walled.
    Stub,
    /// The roof, its gables and the chimney's top: gone whenever the house
    /// is cut.
    Roof,
}

/// Which storey of a house a piece belongs to, and what a cutaway does with
/// it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Layer {
    /// The storey, or for the roof the one above the top.
    pub storey: u8,
    /// See [`Part`].
    pub part: Part,
}

/// A unit edge between two tiles of one storey, kept as the south or the west
/// edge of a tile so each has one name.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Edge {
    /// Which storey.
    pub storey: u8,
    /// The tile it is the south or west edge of.
    pub tile: IVec2,
    /// Whether it runs east-west, as a tile's south edge does.
    pub along_x: bool,
}

impl Edge {
    /// The edge on `side` of `tile`.
    pub fn of(storey: u8, tile: IVec2, side: Side) -> Edge {
        let (tile, along_x) = match side {
            Side::South => (tile, true),
            Side::North => (tile + IVec2::Y, true),
            Side::West => (tile, false),
            Side::East => (tile + IVec2::X, false),
        };
        Edge {
            storey,
            tile,
            along_x,
        }
    }

    /// Its middle, in tiles from the house's corner.
    pub fn middle(self) -> Vec2 {
        let at = self.tile.as_vec2();
        match self.along_x {
            true => at + Vec2::new(0.5, 0.0),
            false => at + Vec2::new(0.0, 0.5),
        }
    }

    fn same_place(self, other: Edge) -> bool {
        (self.tile, self.along_x) == (other.tile, other.along_x)
    }

    /// The ground a wall on it takes, in tiles from the house's corner.
    fn wall(self) -> Area {
        let half = WALL / 2.0;
        let middle = self.middle();
        let reach = match self.along_x {
            true => Vec2::new(0.5, half),
            false => Vec2::new(half, 0.5),
        };
        Area {
            low: middle - reach,
            high: middle + reach,
        }
    }

    pub(super) fn ends(self) -> [IVec2; 2] {
        let along = match self.along_x {
            true => IVec2::X,
            false => IVec2::Y,
        };
        [self.tile, self.tile + along]
    }
}

/// What stands on a solid edge.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fill {
    /// A wall.
    Wall,
    /// A wall with a window in it.
    Window,
    /// A railing round an upper floor's open edge.
    Rail,
    /// A walk's crenellated parapet: a rail a body is kept by, open above.
    Parapet,
    /// A wall shared with the next house of a terrace, which draws it.
    Party,
    /// A stair's side, under it or beside it: its own treads draw it.
    Stair,
}

/// A stair as the walk rule reads it, in the world.
struct Ramp {
    from: u8,
    area: Area,
    climbs: Vec2,
    /// How far along `climbs` its foot is, and how far it runs, in world units.
    start: f32,
    long: f32,
    /// What keeps a body on it: its sides, open at its mouths.
    walls: Vec<Area>,
    /// The middles of its first row, its last, the row its head opens onto
    /// and the tile its foot does.
    foot: Vec2,
    top: Vec2,
    head: Vec2,
    mouth: Vec2,
    /// Its first row, and the row its head opens onto: a flight two wide is
    /// at its foot from either column.
    feet: Area,
    landing: Area,
}

impl Ramp {
    /// Whether a body on `storey` at `at` is on it: one of the two storeys it
    /// joins, standing on its tiles.
    fn carries(&self, at: Vec2, storey: Storey) -> bool {
        self.area.holds(at) && (storey.0 == self.from || storey.0 == self.from + 1)
    }

    fn along(&self, at: Vec2) -> f32 {
        ((at.dot(self.climbs) - self.start) / self.long).clamp(0.0, 1.0)
    }

    /// How high it is at `at`, in tiles.
    fn height(&self, at: Vec2) -> f32 {
        (f32::from(self.from) + self.along(at)) * STOREY
    }

    /// Which way a body at `at` steps onto its foot, where `at` is the foot
    /// or the tile it opens onto: from behind, or in from the side.
    fn inward_at(&self, at: Vec2) -> Option<Vec2> {
        if !self.feet.holds(at) && world_to_tile(at) != world_to_tile(self.mouth) {
            return None;
        }
        let off = self.foot - self.mouth;
        let ahead = off.dot(self.climbs);
        Some(match ahead > TILE_SIZE as f32 / 2.0 {
            true => self.climbs,
            false => (off - self.climbs * ahead).normalize_or(self.climbs),
        })
    }

    /// Whether `at` is out past its head, onto the storey above.
    fn past_head(&self, at: Vec2) -> bool {
        at.dot(self.climbs) >= self.start + self.long
    }
}

/// Everything a house's plan comes to, raised once and kept: what draws it,
/// what is solid on each storey, and its stairs.
pub struct Raised {
    /// The pieces, in tiles from [`House::origin`], and what a cutaway does
    /// with each.
    pub pieces: Vec<(Placed, Layer)>,
    edges: Vec<(Edge, Fill)>,
    /// Every solid edge, for asking after one.
    shut: HashSet<Edge>,
    /// Each storey's tiles a piece of furniture stands in the middle of.
    furnished: HashSet<(u8, IVec2)>,
    /// What a body on each storey is kept out of, in the world.
    solid: Vec<Vec<Area>>,
    /// Each storey's floor, by tile from the house's corner.
    floored: Vec<Vec<IVec2>>,
    ramps: Vec<Ramp>,
}

/// Houses, each with what its plan raises to: every house in the world, or
/// a test's own street of them.
struct Houses(
    Vec<(House, Arc<Raised>)>,
    HashMap<IVec2, Vec<usize>>,
    HashMap<u16, usize>,
);

/// Tiles a side of a cell [`Houses`] are filed by.
const CELL: i32 = 8;

/// How far round a house it is filed, in tiles: further than any body's
/// feet reach past the tile round its walls a stride asks after.
const FILED: i32 = 2;

fn cell(at: Vec2) -> IVec2 {
    world_to_tile(at).div_euclid(IVec2::splat(CELL))
}

thread_local! {
    static RAISED_HELD: RefCell<Held<Houses>> = const { RefCell::new((None, None)) };
}

/// The rows' houses and the estate's.
static RAISED: Kept<Houses> = Kept::new(&RAISED_HELD);

/// `ask` put to every house and what it raises to: the walk rule asks on
/// every stride of every body.
fn raised<T>(ask: impl FnOnce(&Houses) -> T) -> T {
    let houses = RAISED.get(
        || Houses::of(&Estate::rows(), None),
        |rows, estate| Houses::of(estate, Some(rows)),
    );
    ask(&houses)
}

/// Every house raised, for a worker: most of a second, which a frame asking
/// first waited out.
pub fn raise_houses() {
    raised(|_| ());
}

/// Whether [`raise_houses`] or anything else has raised them.
pub fn houses_raised() -> bool {
    RAISED.made()
}

/// A house where it stands.
#[derive(Clone, Copy, Debug)]
pub struct House {
    /// Which house, the same on both ends.
    pub id: u16,
    /// The south-west tile of its inside.
    pub corner: IVec2,
    /// What it is built as.
    pub plan: &'static Plan,
}

/// Every house in the world: each lot of a `docs/mapdb` settlement a house
/// stands on, built as its building row says.
pub fn houses() -> impl Iterator<Item = House> {
    crate::settlement::standing().map(|standing| House {
        id: standing.house,
        corner: standing.lot.corner,
        plan: standing.plan,
    })
}

/// A house as everything kept about it is keyed: its number, and for a
/// generated house the region it stands in, since a generated house's number
/// holds only the low bits of its region and repeats sixteen regions on.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct HouseKey {
    /// Its number.
    pub id: u16,
    /// Its region, for a generated house; none for a baked one, whose
    /// number is its own.
    pub region: Option<IVec2>,
}

impl House {
    /// What everything kept about it is keyed by: see [`HouseKey`].
    pub fn key(&self) -> HouseKey {
        HouseKey {
            id: self.id,
            region: crate::generated::key_of(self.id, world_to_tile(self.origin()))
                .map(|lot| lot.region),
        }
    }

    /// The south-west corner of its inside, in the world: where its pieces
    /// are placed from.
    pub fn origin(&self) -> Vec2 {
        self.corner.as_vec2() * TILE_SIZE as f32
    }

    /// Whether a household sleeps in it: a bed outside an infirmary, which
    /// is the wounded's, in a house not standing empty for sale.
    pub fn sleeps_a_household(&self) -> bool {
        !self.for_sale()
            && self.plan.furnish.iter().any(|furnish| {
                furnish.piece.starts_with("bed_head")
                    && !self.plan.tends_at(furnish.storey, furnish.tile)
            })
    }

    /// Whether its lot stands empty until a player buys it. A generated
    /// place's never does.
    pub fn for_sale(&self) -> bool {
        self.id < crate::generated::FIRST_HOUSE
            && crate::settlement::standing()
                .any(|standing| standing.house == self.id && standing.lot.for_sale)
    }

    /// Its inside, wall middle to wall middle.
    fn room(&self) -> Area {
        Area {
            low: self.origin(),
            high: self.origin() + self.plan.size().as_vec2() * TILE_SIZE as f32,
        }
    }

    /// The pieces, in tiles from [`House::origin`], and what a cutaway does
    /// with each.
    pub fn pieces(&self) -> Vec<(Placed, Layer)> {
        self.raised(|raised| raised.pieces.clone())
    }

    /// Every solid edge, storey by storey, in tiles from its corner: the one
    /// truth of where a wall is, which its pieces are raised from.
    pub fn edges(&self) -> Vec<(Edge, Fill)> {
        self.raised(|raised| raised.edges.clone())
    }

    /// `ask` put to what it raised to: a baked house's by its id, a
    /// generated one's from its place's.
    fn raised<T>(&self, ask: impl FnOnce(&Raised) -> T) -> T {
        if self.id < crate::generated::FIRST_HOUSE {
            let kept = raised(|all| {
                all.2
                    .get(&self.id)
                    .map(|at| &all.0[*at])
                    .filter(|(house, _)| {
                        house.corner == self.corner && std::ptr::eq(house.plan, self.plan)
                    })
                    .map(|(_, raised)| raised.clone())
            });
            // A house asked after from before a change it was changed by.
            let raised = kept.unwrap_or_else(|| Arc::new(Raised::of(self)));
            return ask(&raised);
        }
        let region = crate::generated::key_of(self.id, self.corner)
            .unwrap_or_else(|| panic!("house {} is no generated house", self.id))
            .region;
        let place = crate::generated::place(region)
            .unwrap_or_else(|| panic!("house {} has no place", self.id));
        let made = generated_of(&place);
        let (_, raised) = made
            .houses
            .0
            .iter()
            .find(|(house, _)| house.id == self.id)
            .unwrap_or_else(|| panic!("house {} is not in its place", self.id));
        ask(raised)
    }

    fn world(&self, area: Area) -> Area {
        let tile = TILE_SIZE as f32;
        Area {
            low: self.origin() + area.low * tile,
            high: self.origin() + area.high * tile,
        }
    }

    fn middle_of(&self, tile: IVec2) -> Vec2 {
        self.origin() + (tile.as_vec2() + Vec2::splat(0.5)) * TILE_SIZE as f32
    }

    fn tile_of(&self, at: Vec2) -> IVec2 {
        world_to_tile(at) - self.corner
    }
}

/// The ground a piece takes up about its origin, in tiles, if a body is kept
/// off it. Furniture only: what stands on an edge is solid by its edge. An
/// item's row is asked first; one against a wall the kit first drew against
/// another takes that one's, turned.
fn footprint(piece: &str) -> Option<(Vec2, Vec2)> {
    if let Some(row) = crate::items::footprint_of(piece) {
        return Some(row);
    }
    if let Some(drawn) = footprint_as_drawn(piece) {
        return Some(drawn);
    }
    let (wall, names) = backed(piece)?;
    names.iter().zip(Side::ALL).find_map(|(name, against)| {
        let (low, high) = footprint_as_drawn(name)?;
        let facing = facing_for(against, wall);
        let (a, b) = (turn_vec(low, facing), turn_vec(high, facing));
        Some((a.min(b), a.max(b)))
    })
}

fn footprint_as_drawn(piece: &str) -> Option<(Vec2, Vec2)> {
    match piece {
        "chimney_stack" => Some((Vec2::new(-0.3, -0.2), Vec2::new(0.3, 0.5))),
        // A hull on its stocks keeps a body off its keel's line only: the
        // tiles under its sides are the ones it is worked from.
        "hull_bow_y" | "hull_mid_y" | "hull_stern_y" => {
            Some((Vec2::new(-0.3, -0.5), Vec2::new(0.3, 0.5)))
        }
        "hull_bow_x" | "hull_mid_x" | "hull_stern_x" => {
            Some((Vec2::new(-0.5, -0.3), Vec2::new(0.5, 0.3)))
        }
        _ => None,
    }
}

/// Whether a piece is the one drawn on a solid edge.
#[cfg(test)]
fn stands_for_an_edge(piece: &str) -> bool {
    piece.contains("_wall_")
        || piece.contains("_window_")
        || piece.contains("_shop_")
        || piece.contains("_lancet_")
        || piece.contains("_slit_")
        || piece.starts_with("gal_rail_")
        || piece.starts_with("crenel_") && piece != "crenel_corner"
}

impl Raised {
    /// Raised standing alone, as a generated place's houses and a test's
    /// street of houses are.
    fn of(house: &House) -> Raised {
        Raised::with(house, &Party::new())
    }

    /// Raised beside the next houses of its terrace: each edge of `party` is
    /// one wall with a neighbour's, solid to both, drawn by one.
    fn with(house: &House, party: &Party) -> Raised {
        let plan = house.plan;
        let storeys = plan.storeys();
        let mut pieces = Vec::new();
        let mut edges: Vec<(Edge, Fill)> = Vec::new();
        let mut blocks: Vec<(u8, Area)> = Vec::new();
        let mut posts: Vec<(u8, IVec2)> = Vec::new();
        let mut piers: Vec<(u8, IVec2)> = Vec::new();
        let mut put = |piece, at: Vec2, up: f32, storey, part| {
            pieces.push((Placed { piece, at, up }, Layer { storey, part }));
        };
        let middle = |tile: IVec2| tile.as_vec2() + Vec2::splat(0.5);

        for storey in 0..storeys {
            let up = f32::from(storey) * STOREY;
            let walls = plan.walls_of(storey);
            let tiles: Vec<IVec2> = plan
                .rooms
                .iter()
                .filter(|room| room.on(storey))
                .flat_map(|room| room.tiles())
                .collect();
            let walk = |tile: IVec2| plan.purpose(storey, tile) == Some(Purpose::Walk);
            for &tile in &tiles {
                if storey == 0 {
                    // Flags where a fire is worked or a congregation stands.
                    let flagged = plan.room_of(0, tile).is_some_and(|room| {
                        matches!(plan.rooms[room].purpose, Purpose::Work | Purpose::Nave)
                    });
                    let floor = if flagged { "floor_flag" } else { "floor_in" };
                    put(floor, middle(tile), up, storey, Part::Body);
                } else if plan.floored(storey, tile) {
                    let floor = if walk(tile) { "roof_flag" } else { "floor_up" };
                    put(floor, middle(tile), up, storey, Part::Body);
                }
            }
            // The outer walls, which side each faces and what is in it, for
            // the corners; and a walk's parapets, for theirs.
            let mut outer: HashMap<(IVec2, bool), (Side, Option<Gap>)> = HashMap::new();
            let mut crenels: HashMap<(IVec2, bool), Side> = HashMap::new();
            for &tile in &tiles {
                for side in Side::ALL {
                    if plan.in_room(storey, tile + side.out()) {
                        // Raised once, from the room south or west of it.
                        if matches!(side, Side::North | Side::East)
                            && plan.parted(storey, tile, side)
                            && !plan.over_great_arch(storey, tile, side)
                        {
                            let edge = Edge::of(storey, tile, side);
                            let axis = side.axis();
                            // A partition stands between the camera and a
                            // room as much as a front wall does.
                            let gap = plan.opening(storey, tile, side);
                            if let Some(kind) = gap.filter(|gap| gap.arched()) {
                                let bay = arch(plan, storey, tile, side, kind);
                                put(bay, edge.middle(), up, storey, Part::Front);
                                if let Some(pier) = pier(bay) {
                                    put(pier, edge.middle(), up, storey, Part::Stub);
                                }
                            } else if gap.is_some_and(Gap::walked) {
                                let door = name(&format!("pt_door_{axis}"));
                                put(door, edge.middle(), up, storey, Part::Front);
                            } else {
                                edges.push((edge, Fill::Wall));
                                let wall = name(&format!("pt_wall_{axis}"));
                                put(wall, edge.middle(), up, storey, Part::Front);
                                let stub = name(&format!("pt_stub_{axis}"));
                                put(stub, edge.middle(), up, storey, Part::Stub);
                            }
                        }
                        continue;
                    }
                    let edge = Edge::of(storey, tile, side);
                    // A party wall is drawn by the house south or west of
                    // it, and has nothing opened in it.
                    let gap = match party.get(&edge) {
                        Some(false) => {
                            edges.push((edge, Fill::Party));
                            continue;
                        }
                        Some(true) => None,
                        None => plan.opening(storey, tile, side),
                    };
                    let axis = side.axis();
                    // A gate's inner arch is cut as its partition's is: kept
                    // as a back wall, it stands between the camera and
                    // whoever comes from the town. One with a portcullis
                    // behind it keeps to its wall.
                    let through = gap == Some(Gap::GreatArch)
                        && plan.great_rise(storey, tile, side) != PORTCULLIS_RISE;
                    let front = side.faces_the_camera() || through;
                    let part = if front { Part::Front } else { Part::Body };
                    if plan.over_great_arch(storey, tile, side) {
                        continue;
                    }
                    // A walk's every outer edge but a way out is its parapet,
                    // a body's rail and no wall.
                    if walk(tile) && !gap.is_some_and(Gap::walked) {
                        edges.push((edge, Fill::Parapet));
                        put(
                            name(&format!("crenel_{axis}")),
                            edge.middle(),
                            up,
                            storey,
                            part,
                        );
                        crenels.insert((edge.tile, edge.along_x), side);
                        continue;
                    }
                    let piece = match gap {
                        Some(Gap::Door) => format!("{walls}_door_{axis}"),
                        Some(Gap::Window) => format!("{walls}_window_{axis}"),
                        Some(Gap::Shop) => format!("{walls}_shop_{axis}"),
                        // The kit draws a lancet in stone only.
                        Some(Gap::Lancet) => format!("st_lancet_{axis}"),
                        Some(Gap::Open) => format!("open_{axis}"),
                        Some(kind @ (Gap::Arch | Gap::GreatArch)) => {
                            arch(plan, storey, tile, side, kind).to_string()
                        }
                        // The kit draws a slit in stone only.
                        Some(Gap::Slit) => format!("st_slit_{axis}"),
                        Some(Gap::DoubleDoor) => {
                            // The leaf with its partner along the edge toward
                            // the east or north is the low one.
                            let along = match side.axis() {
                                "x" => IVec2::X,
                                _ => IVec2::Y,
                            };
                            let low =
                                plan.opening(storey, tile + along, side) == Some(Gap::DoubleDoor);
                            let half = if low { "dleft" } else { "dright" };
                            format!("{walls}_{half}_{axis}")
                        }
                        None => format!("{walls}_wall_{axis}"),
                    };
                    match gap {
                        Some(gap) if gap.walked() => {}
                        Some(_) => edges.push((edge, Fill::Window)),
                        None => edges.push((edge, Fill::Wall)),
                    }
                    put(name(&piece), edge.middle(), up, storey, part);
                    // An arcade cut away leaves its piers, as a wall its foot.
                    if let Some(pier) = pier(&piece).filter(|_| front) {
                        put(pier, edge.middle(), up, storey, Part::Stub);
                    }
                    if front && !gap.is_some_and(Gap::walked) {
                        let stub = name(&format!("{walls}_stub_{axis}"));
                        put(stub, edge.middle(), up, storey, Part::Stub);
                    }
                    outer.insert((edge.tile, edge.along_x), (side, gap));
                }
            }
            // Corners close the runs, a wall's thickness square, wherever an
            // east-west run meets a north-south one. One that ends a front
            // wall is lifted with it, or a post a storey tall stands alone in
            // the cutaway; one between two back walls stays.
            let mut points: Vec<IVec2> = outer
                .keys()
                .flat_map(|(tile, along_x)| {
                    Edge {
                        storey,
                        tile: *tile,
                        along_x: *along_x,
                    }
                    .ends()
                })
                .collect();
            points.sort_by_key(|p| (p.y, p.x));
            points.dedup();
            let mut cornered = Vec::new();
            for point in points {
                let x = [point, point - IVec2::X]
                    .into_iter()
                    .find_map(|tile| outer.get(&(tile, true)));
                let y = [point, point - IVec2::Y]
                    .into_iter()
                    .find_map(|tile| outer.get(&(tile, false)));
                let (Some(&(x, x_gap)), Some(&(y, y_gap))) = (x, y) else {
                    continue;
                };
                let front = x.faces_the_camera() || y.faces_the_camera();
                cornered.push(point);
                // An arch's pier is as solid as the corner it is drawn as.
                if x_gap.is_some_and(Gap::arched) || y_gap.is_some_and(Gap::arched) {
                    piers.push((storey, point));
                }
                if x_gap == Some(Gap::Open) || y_gap == Some(Gap::Open) {
                    let part = if front { Part::Front } else { Part::Body };
                    put("open_post", point.as_vec2(), up, storey, part);
                    posts.push((storey, point));
                    continue;
                }
                let corner = name(&format!("{walls}_corner"));
                match front {
                    true => {
                        put(corner, point.as_vec2(), up, storey, Part::Front);
                        let stub = name(&format!("{walls}_corner_stub"));
                        put(stub, point.as_vec2(), up, storey, Part::Stub);
                    }
                    false => put(corner, point.as_vec2(), up, storey, Part::Body),
                }
            }
            let mut turns: Vec<IVec2> = crenels
                .keys()
                .flat_map(|(tile, along_x)| {
                    Edge {
                        storey,
                        tile: *tile,
                        along_x: *along_x,
                    }
                    .ends()
                })
                .collect();
            turns.sort_by_key(|p| (p.y, p.x));
            turns.dedup();
            for point in turns {
                let x = [point, point - IVec2::X]
                    .into_iter()
                    .find_map(|tile| crenels.get(&(tile, true)));
                let y = [point, point - IVec2::Y]
                    .into_iter()
                    .find_map(|tile| crenels.get(&(tile, false)));
                if let (Some(x), Some(y)) = (x, y) {
                    let front = x.faces_the_camera() || y.faces_the_camera();
                    let part = if front { Part::Front } else { Part::Body };
                    put("crenel_corner", point.as_vec2(), up, storey, part);
                }
            }
            // An open side's header is carried on a post at each end of its
            // run and at every third grid point along it, counted as its row
            // writes it, so a lot turned has the posts its row was drawn
            // with.
            let mut ends: HashMap<IVec2, Vec<Side>> = HashMap::new();
            for (&(tile, along_x), &(side, gap)) in &outer {
                if gap == Some(Gap::Open) {
                    let edge = Edge {
                        storey,
                        tile,
                        along_x,
                    };
                    for end in edge.ends() {
                        ends.entry(end).or_default().push(side);
                    }
                }
            }
            let mut ends: Vec<(IVec2, Vec<Side>)> = ends.into_iter().collect();
            ends.sort_by_key(|(p, _)| (p.y, p.x));
            for (point, sides) in ends {
                let written = plan.as_written(point);
                if cornered.contains(&point)
                    || !(sides.len() == 1 || (written.x + written.y) % 3 == 0)
                {
                    continue;
                }
                let part = match sides[0].faces_the_camera() {
                    true => Part::Front,
                    false => Part::Body,
                };
                put("open_post", point.as_vec2(), up, storey, part);
                posts.push((storey, point));
            }
            // An upper floor's open edges are railed, but for a stair's head.
            if storey > 0 {
                for &tile in &tiles {
                    if !plan.floored(storey, tile) {
                        continue;
                    }
                    for side in Side::ALL {
                        let beyond = tile + side.out();
                        if !plan.in_room(storey, beyond)
                            || plan.floored(storey, beyond)
                            || plan.parted(storey, tile, side)
                        {
                            continue;
                        }
                        let edge = Edge::of(storey, tile, side);
                        let head = plan.stairs.iter().any(|stair| {
                            stair.from + 1 == storey
                                && stair.heads().any(|head| head.same_place(edge))
                        });
                        if head {
                            continue;
                        }
                        edges.push((edge, Fill::Rail));
                        let axis = side.axis();
                        put(
                            name(&format!("floor_beam_{axis}")),
                            edge.middle(),
                            up,
                            storey,
                            Part::Body,
                        );
                        put(
                            name(&format!("gal_rail_{axis}")),
                            edge.middle(),
                            up,
                            storey,
                            Part::Body,
                        );
                    }
                }
            }
            // A stair is shut on its storey all round but at its foot: no
            // walking under it, or up its side, or through its head from
            // below.
            for stair in plan.stairs.iter().filter(|stair| stair.from == storey) {
                for (j, foot) in stair.feet().enumerate() {
                    // A stringer down each open side: a column between two
                    // others has none, the first only the side away from the
                    // rest, the last the other.
                    let edge = match (stair.wide, j as i32) {
                        (1, _) => "",
                        (_, 0) => "_l",
                        (wide, j) if j == wide - 1 => "_r",
                        _ => "_m",
                    };
                    let tread = name(&format!("stair_{}{edge}", side_letter(stair.climbs)));
                    for k in 0..FLIGHT {
                        put(
                            tread,
                            middle(foot + stair.climbs.out() * k),
                            up + k as f32 * STAIR_RISE,
                            storey,
                            Part::Body,
                        );
                    }
                }
                // Its head's floor, drawn with the flight while the storey
                // above is cut away, so it does not end in the air.
                let above = storey + 1;
                for head in stair.landings().filter(|head| plan.floored(above, *head)) {
                    let floor = match plan.purpose(above, head) == Some(Purpose::Walk) {
                        true => "roof_flag",
                        false => "floor_up",
                    };
                    put(floor, middle(head), up + STOREY, storey, Part::Stub);
                }
                let mouths = mouths(plan, *stair);
                for edge in perimeter(*stair, storey) {
                    let open = mouths.iter().any(|mouth| mouth.same_place(edge));
                    let walled = edges
                        .iter()
                        .any(|(had, _)| had.storey == storey && had.same_place(edge));
                    if !open && !walled {
                        edges.push((edge, Fill::Stair));
                    }
                }
            }
            for furnish in plan.furnish.iter().filter(|f| f.storey == storey) {
                let at = middle(furnish.tile);
                put(furnish.piece, at, up, storey, Part::Body);
                if let Some((low, high)) = footprint(furnish.piece) {
                    blocks.push((
                        storey,
                        Area {
                            low: at + low,
                            high: at + high,
                        },
                    ));
                }
                // A fire's breast goes up through every storey over it, and
                // its chimney out of the roof.
                if fire(furnish.piece) {
                    let stack = chimney_stack(backs_onto(furnish.piece).unwrap_or(Side::North));
                    for above in storey + 1..storeys {
                        let up = f32::from(above) * STOREY;
                        put(stack, at, up, above, Part::Body);
                        if let Some((low, high)) = footprint(stack) {
                            blocks.push((
                                above,
                                Area {
                                    low: at + low,
                                    high: at + high,
                                },
                            ));
                        }
                    }
                    put(
                        "chimney",
                        at,
                        f32::from(storeys) * STOREY,
                        storeys,
                        Part::Roof,
                    );
                }
            }
        }
        let top = f32::from(storeys) * STOREY;
        let ridge = match plan.cover {
            Cover::Gable => gable(
                plan,
                IVec2::ZERO,
                plan.size(),
                plan.ridge,
                plan.roof,
                storeys,
                &mut put,
            ),
            Cover::Flat => top,
            Cover::Sections(sections) => sections
                .iter()
                .map(|section| match section.shape {
                    Shape::Gable(ridge) => gable(
                        plan,
                        section.low,
                        section.size,
                        ridge,
                        section.material,
                        section.storey,
                        &mut put,
                    ),
                    Shape::Lean(face) => lean(plan, section, face, &mut put),
                    Shape::Spire => {
                        let at = section.low.as_vec2() + section.size.as_vec2() / 2.0;
                        let up = f32::from(section.storey) * STOREY;
                        put("spire", at, up, section.storey, Part::Roof);
                        up
                    }
                })
                .fold(top, f32::max),
        };
        for outside in plan.outside {
            match outside.piece {
                "bellcote" | "bellcote_y" => put(
                    outside.piece,
                    outside.at,
                    outside.up.unwrap_or(ridge - BELLCOTE_SUNK),
                    storeys,
                    Part::Roof,
                ),
                // A sign goes with the wall it hangs off: lifted with a
                // front wall, left with a back one. What stands free on top
                // goes with the storey it stands on.
                piece => {
                    let up = outside.up.unwrap_or(0.0);
                    let storey = ((up / STOREY).floor().max(0.0) as u8).min(storeys - 1);
                    let part = match sign_wall(piece).map(Side::faces_the_camera) {
                        Some(true) => Part::Front,
                        Some(false) => Part::Body,
                        None if outside.up.is_some() => Part::Body,
                        None => Part::Front,
                    };
                    put(piece, outside.at, up, storey, part)
                }
            }
        }
        blocks.extend(posts.into_iter().map(|(storey, point)| {
            let at = point.as_vec2();
            (
                storey,
                Area {
                    low: at - Vec2::splat(POST_HALF),
                    high: at + Vec2::splat(POST_HALF),
                },
            )
        }));
        blocks.extend(piers.into_iter().map(|(storey, point)| {
            let at = point.as_vec2();
            (
                storey,
                Area {
                    low: at - Vec2::splat(WALL / 2.0),
                    high: at + Vec2::splat(WALL / 2.0),
                },
            )
        }));

        let solid = (0..storeys)
            .map(|storey| {
                let on: Vec<Edge> = edges
                    .iter()
                    .filter(|(edge, _)| edge.storey == storey)
                    .map(|(edge, _)| *edge)
                    .collect();
                let mut areas: Vec<Area> =
                    walled(&on).into_iter().map(|a| house.world(a)).collect();
                areas.extend(
                    blocks
                        .iter()
                        .filter(|(on, _)| *on == storey)
                        .map(|(_, area)| house.world(*area)),
                );
                areas
            })
            .collect();
        let floored = (0..storeys)
            .map(|storey| {
                plan.rooms
                    .iter()
                    .filter(|room| room.storey == storey)
                    .flat_map(|room| room.tiles())
                    .filter(|tile| storey == 0 || plan.floored(storey, *tile))
                    .collect()
            })
            .collect();
        let ramps = plan
            .stairs
            .iter()
            .map(|stair| ramp(house, *stair))
            .collect();
        let shut = edges.iter().map(|(edge, _)| *edge).collect();
        let furnished = blocks
            .iter()
            .flat_map(|(storey, area)| {
                let (low, high) = (area.low.floor().as_ivec2(), area.high.floor().as_ivec2());
                (low.y..=high.y)
                    .flat_map(move |y| (low.x..=high.x).map(move |x| IVec2::new(x, y)))
                    .filter(move |tile| area.holds(middle(*tile)))
                    .map(move |tile| (*storey, tile))
            })
            .collect();
        Raised {
            pieces,
            edges,
            shut,
            furnished,
            solid,
            floored,
            ramps,
        }
    }

    /// [`leaves_ways_clear`], in tiles from `house`'s corner. A way in is
    /// floor with no wall on a side that leads off the floor: a door, an
    /// arch, a stair's mouth.
    fn leaves_ways_clear(&self, house: &House, storey: u8, tile: IVec2, taken: &[IVec2]) -> bool {
        let stair =
            |at: IVec2| {
                house.plan.stairs.iter().any(|stair| {
                    (stair.from == storey || stair.from + 1 == storey) && stair.holds(at)
                })
            };
        let floor: HashSet<IVec2> = self
            .floored
            .get(usize::from(storey))
            .into_iter()
            .flatten()
            .copied()
            .filter(|at| !stair(*at))
            .collect();
        let open = |at: IVec2| {
            floor.contains(&at) && !self.furnished.contains(&(storey, at)) && !taken.contains(&at)
        };
        let way_in = |at: IVec2| {
            Side::ALL.into_iter().any(|side| {
                !floor.contains(&(at + side.out()))
                    && !self.shut.contains(&Edge::of(storey, at, side))
            })
        };
        if !open(tile) || way_in(tile) {
            return false;
        }
        let parts = |without: Option<IVec2>| {
            let mut seen: HashSet<IVec2> = HashSet::new();
            let mut parts = 0;
            for start in floor.iter().copied() {
                if !open(start) || Some(start) == without || !seen.insert(start) {
                    continue;
                }
                parts += 1;
                let mut next = vec![start];
                while let Some(at) = next.pop() {
                    for side in Side::ALL {
                        let to = at + side.out();
                        if open(to)
                            && Some(to) != without
                            && self.passes(storey, at, to)
                            && seen.insert(to)
                        {
                            next.push(to);
                        }
                    }
                }
            }
            parts
        };
        parts(Some(tile)) <= parts(None)
    }

    /// Whether a body on `storey` gets from tile `from` to the next tile `to`
    /// across no wall, rail or stair's side. A diagonal goes round by both
    /// its sides, so it never cuts a door's jamb.
    fn passes(&self, storey: u8, from: IVec2, to: IVec2) -> bool {
        let open = |a: IVec2, b: IVec2| {
            Side::ALL
                .into_iter()
                .find(|side| a + side.out() == b)
                .is_some_and(|side| !self.shut.contains(&Edge::of(storey, a, side)))
        };
        let step = to - from;
        match (step.x.abs(), step.y.abs()) {
            (0, 0) => true,
            (1, 0) | (0, 1) => open(from, to),
            (1, 1) => [IVec2::new(step.x, 0), IVec2::new(0, step.y)]
                .into_iter()
                .all(|by| {
                    let corner = from + by;
                    self.floored(storey, corner) && open(from, corner) && open(corner, to)
                }),
            _ => false,
        }
    }

    fn floored(&self, storey: u8, tile: IVec2) -> bool {
        self.floored
            .get(usize::from(storey))
            .is_some_and(|tiles| tiles.contains(&tile))
    }

    /// Toward `goal` over `storey`'s floor from `from`: straight where
    /// nothing is across it, else to the middle of the next tile of the
    /// shortest way round. A rail, unlike a wall, does not slide a body along
    /// it.
    fn across(&self, house: &House, storey: u8, from: Vec2, goal: Vec2) -> Vec2 {
        let floor = |tile: IVec2| self.floored(storey, tile);
        // Round furniture as round a wall, but for the tiles it sets off
        // from and makes for.
        let (here, there) = (house.tile_of(from), house.tile_of(goal));
        let open = |tile: IVec2| {
            floor(tile)
                && (tile == here || tile == there || !self.furnished.contains(&(storey, tile)))
        };
        // A body's breadth either side of the line, not the line alone: a
        // line that grazes a rail's end is a body caught on it.
        let steps = (from.distance(goal) / (TILE_SIZE as f32 / 8.0))
            .ceil()
            .max(1.0) as i32;
        let aside = (goal - from).normalize_or_zero().perp() * TILE_SIZE as f32 / 3.0;
        let clear = [Vec2::ZERO, aside, -aside].into_iter().all(|off| {
            let mut was = house.tile_of(from + off);
            (0..=steps).all(|k| {
                let tile = house.tile_of(from.lerp(goal, k as f32 / steps as f32) + off);
                let on = open(tile) && self.passes(storey, was, tile);
                was = tile;
                on
            })
        });
        if clear {
            return goal;
        }
        // One search's scratch kept per thread: a body indoors searches
        // every tick its line is blocked.
        thread_local! {
            static SEARCH: RefCell<Search> = RefCell::new(Search::default());
        }
        SEARCH.with_borrow_mut(|Search { far, edge, next }| {
            far.clear();
            edge.clear();
            far.insert(there, 0);
            edge.push(there);
            while !edge.is_empty() && !far.contains_key(&here) {
                next.clear();
                for tile in edge.iter().copied() {
                    let cost = far[&tile] + 1;
                    for side in Side::ALL {
                        let beside = tile + side.out();
                        if open(beside)
                            && self.passes(storey, tile, beside)
                            && !far.contains_key(&beside)
                        {
                            far.insert(beside, cost);
                            next.push(beside);
                        }
                    }
                }
                std::mem::swap(edge, next);
            }
            Side::ALL
                .into_iter()
                .map(|side| here + side.out())
                .filter(|tile| self.passes(storey, here, *tile))
                .filter_map(|tile| far.get(&tile).map(|cost| (*cost, tile)))
                .min_by_key(|(cost, tile)| (*cost, tile.x, tile.y))
                .map_or(goal, |(_, tile)| house.middle_of(tile))
        })
    }

    fn ramp(&self, at: Vec2, storey: Storey) -> Option<&Ramp> {
        self.ramps.iter().find(|ramp| ramp.carries(at, storey))
    }

    /// The storey a body on `storey` at `at`, inside the house, stands on: its
    /// own while on its floor or a stair, else the highest floor under it.
    fn standing(&self, house: &House, at: Vec2, storey: Storey) -> Storey {
        if self.ramp(at, storey).is_some() {
            return storey;
        }
        let tile = house.tile_of(at);
        (1..=storey.0)
            .rev()
            .find(|on| self.floored(*on, tile))
            .map_or(Storey::GROUND, Storey)
    }

    /// What keeps a body on `storey` at `at`: its stair's sides while it is
    /// on one, its storey's walls while it is not. Outside, the walls of the
    /// storey it is on: one on a wall walk meets a tower's at the walk's
    /// height, and its door there.
    fn walls(&self, house: &House, at: Vec2, storey: Storey) -> &[Area] {
        if let Some(ramp) = self.ramp(at, storey) {
            return &ramp.walls;
        }
        let on = match house.room().holds(at) {
            true => self.standing(house, at, storey),
            false => storey,
        };
        self.solid
            .get(usize::from(on.0))
            .or(self.solid.first())
            .map_or(&[], Vec::as_slice)
    }
}

/// Storeys an outer gate's great arch rises through, the tallest: the one a
/// portcullis drops in.
pub const PORTCULLIS_RISE: u8 = 4;

/// How far under its arch's crown a portcullis drawn up hangs, in tiles: its
/// teeth and its lowest rail.
const SHOWS_DRAWN_UP: f32 = 0.4;

/// Tiles a portcullis is drawn lifted by in whole steps of: a grille slid a
/// fraction of an art pixel shimmers as it rises.
pub const LIFT_STEP: f32 = 1.0 / 32.0;

/// Half the clear span of a great arch `bays` tiles wide: its run's half,
/// less the pier left at each end.
pub fn great_span(bays: i32) -> f32 {
    bays as f32 / 2.0 - (1.5 - crate::sizing::ARCH_SPAN)
}

/// Where a great arch `bays` wide and `rise` storeys high springs from and
/// stands at its crown, in tiles over its sill: round where it is wide and
/// tall enough, flattened onto [`crate::sizing::GREAT_SPRING`] where not. The
/// kit draws its stone by this, and a portcullis is cut to it.
pub fn great_curve(bays: i32, rise: u8) -> (f32, f32) {
    let crown = f32::from(rise) * STOREY - crate::sizing::CROWN_UNDER;
    let spring = crate::sizing::GREAT_SPRING.max(crown - great_span(bays));
    (spring, crown)
}

/// How high a great arch's underside stands `along` tiles from its middle,
/// in tiles over its sill: nought past its span.
pub fn great_soffit(along: f32, span: f32, spring: f32, crown: f32) -> f32 {
    let u = (along.abs() / span).min(1.0);
    spring + (crown - spring) * (1.0 - u * u).max(0.0).sqrt()
}

/// A portcullis, hung in the gate bay just inside a great arch's face.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Portcullis {
    /// Its west or south tile, in tiles from its house's corner: the arch's
    /// first bay.
    pub low: IVec2,
    /// The bays it spans.
    pub bays: i32,
    /// The wall its arch is in.
    pub side: Side,
}

impl Portcullis {
    fn along(self) -> IVec2 {
        self.side.out().perp().abs()
    }

    /// Its tiles across and deep: one of them, its thickness.
    pub fn size(self) -> IVec2 {
        self.along() * self.bays + (IVec2::ONE - self.along())
    }

    /// Where its bay `k` from the west or south hangs, in tiles from its
    /// house's corner: on that bay's arch.
    pub fn at(self, k: i32) -> Vec2 {
        Edge::of(0, self.low + self.along() * k, self.side).middle()
    }

    /// The piece every bay of it is drawn as: one tile of its grille, in
    /// the slot through its arch's stone, the teeth at its foot. Cut to its
    /// arch where it is drawn, so one serves an arch of any span or rise.
    pub fn piece(self) -> &'static str {
        name(&format!("pgrid_{}", self.side.axis()))
    }

    /// Its arch's half span, spring and crown, in tiles.
    pub fn arch(self) -> (f32, f32, f32) {
        let (spring, crown) = great_curve(self.bays, PORTCULLIS_RISE);
        (great_span(self.bays), spring, crown)
    }

    /// How far it is lifted drawn all the way up, in tiles: into the slot
    /// over its arch, only its teeth showing under the crown. Drawn up any
    /// less it hung across the arch's top as a screen in front of it.
    pub fn drawn_up(self) -> f32 {
        let (_, _, crown) = self.arch();
        crown - SHOWS_DRAWN_UP
    }

    /// How far it is lifted `lifted` of the way up, eased in and out as its
    /// winches take the weight and let it settle, in whole [`LIFT_STEP`]s.
    pub fn lifted_by(self, lifted: f32) -> f32 {
        let lifted = lifted.clamp(0.0, 1.0);
        let eased = lifted * lifted * (3.0 - 2.0 * lifted);
        (eased * self.drawn_up() / LIFT_STEP).round() * LIFT_STEP
    }

    /// What a cutaway does with it: what any piece hung on its wall's face
    /// takes.
    pub fn layer(self) -> Layer {
        Layer {
            storey: 0,
            part: match self.side.faces_the_camera() {
                true => Part::Front,
                false => Part::Body,
            },
        }
    }
}

/// The piece for one bay of an arch on `side` of `tile`, by how far along
/// its run it is from the west or south: `l`, `m` or `r` of an arch three
/// tiles wide, or the `k`th of a great arch's `n` rising `h` storeys.
fn arch(plan: &Plan, storey: u8, tile: IVec2, side: Side, kind: Gap) -> &'static str {
    let along = side.out().perp().abs();
    let run = |way: IVec2| {
        (1..)
            .take_while(|k| plan.opening(storey, tile + way * *k, side) == Some(kind))
            .count()
    };
    let before = run(-along);
    if kind == Gap::GreatArch {
        let bays = before + 1 + run(along);
        let rise = plan.great_rise(storey, tile, side);
        return name(&format!("garch{bays}h{rise}_{before}_{}", side.axis()));
    }
    let bay = ["l", "m", "r"][before % 3];
    name(&format!("gate_{bay}_{}", side.axis()))
}

/// The stub an arch's end bay leaves standing when it is cut away: its pier.
/// A middle bay is the open way, and leaves nothing.
fn pier(bay: &str) -> Option<&'static str> {
    if let Some(great) = bay.strip_prefix("garch") {
        let mut parts = great.split('_');
        let bays: usize = parts.next()?.split('h').next()?.parse().ok()?;
        let at: usize = parts.next()?.parse().ok()?;
        let axis = parts.next()?;
        let end = match at {
            0 => "l",
            _ if at + 1 == bays => "r",
            _ => return None,
        };
        return Some(name(&format!("gate_stub_{end}_{axis}")));
    }
    let end = bay.strip_prefix("gate_")?;
    (end.starts_with("l_") || end.starts_with("r_")).then(|| name(&format!("gate_stub_{end}")))
}

/// A piece name made of parts, kept for the life of the program: the kit's
/// names are a few dozen, made once each when a house is raised.
fn name(made: &str) -> &'static str {
    thread_local! {
        static NAMES: std::cell::RefCell<HashMap<String, &'static str>> =
            std::cell::RefCell::new(HashMap::new());
    }
    NAMES.with(|names| {
        *names
            .borrow_mut()
            .entry(made.to_string())
            .or_insert_with(|| Box::leak(made.to_string().into_boxed_str()))
    })
}

fn side_letter(side: Side) -> &'static str {
    match side {
        Side::North => "n",
        Side::East => "e",
        Side::South => "s",
        Side::West => "w",
    }
}

/// The edges round a stair's tiles.
fn perimeter(stair: Stair, storey: u8) -> Vec<Edge> {
    stair
        .tiles()
        .flat_map(|tile| {
            Side::ALL
                .into_iter()
                .filter(move |side| !stair.holds(tile + side.out()))
                .map(move |side| Edge::of(storey, tile, side))
        })
        .collect()
}

/// The edges of a stair's first tile it is walked onto by from its own
/// storey: any but the way it climbs with that storey's floor beyond.
fn mouths(plan: &Plan, stair: Stair) -> Vec<Edge> {
    stair
        .feet()
        .flat_map(|foot| {
            Side::ALL
                .into_iter()
                .filter(move |side| *side != stair.climbs)
                .filter(move |side| {
                    let beyond = foot + side.out();
                    plan.in_room(stair.from, beyond)
                        && !plan.parted(stair.from, foot, *side)
                        && !plan
                            .stairs
                            .iter()
                            .any(|other| other.from == stair.from && other.holds(beyond))
                })
                .map(move |side| Edge::of(stair.from, foot, side))
        })
        .collect()
}

/// Walls on `edges`, and a wall's thickness square wherever two of them meet
/// across each other, so a corner has no notch to be pushed into.
pub(super) fn walled(edges: &[Edge]) -> Vec<Area> {
    let half = WALL / 2.0;
    let mut areas: Vec<Area> = edges.iter().map(|edge| edge.wall()).collect();
    let ends: Vec<(IVec2, bool)> = edges
        .iter()
        .flat_map(|edge| edge.ends().map(|end| (end, edge.along_x)))
        .collect();
    let mut corners: Vec<IVec2> = ends
        .iter()
        .filter(|(end, along_x)| ends.iter().any(|(other, x)| other == end && x != along_x))
        .map(|(end, _)| *end)
        .collect();
    corners.sort_by_key(|p| (p.y, p.x));
    corners.dedup();
    areas.extend(corners.into_iter().map(|point| Area {
        low: point.as_vec2() - Vec2::splat(half),
        high: point.as_vec2() + Vec2::splat(half),
    }));
    areas
}

fn ramp(house: &House, stair: Stair) -> Ramp {
    let plan = house.plan;
    let tile = TILE_SIZE as f32;
    let low = stair
        .tiles()
        .reduce(IVec2::min)
        .unwrap_or(stair.foot)
        .as_vec2();
    let high = stair
        .tiles()
        .reduce(IVec2::max)
        .unwrap_or(stair.foot)
        .as_vec2()
        + Vec2::ONE;
    let row = |tiles: &mut dyn Iterator<Item = IVec2>| {
        let tiles: Vec<IVec2> = tiles.collect();
        let low = tiles
            .iter()
            .copied()
            .reduce(IVec2::min)
            .unwrap_or(stair.foot);
        let high = tiles
            .iter()
            .copied()
            .reduce(IVec2::max)
            .unwrap_or(stair.foot);
        house.world(Area {
            low: low.as_vec2(),
            high: high.as_vec2() + Vec2::ONE,
        })
    };
    let middle = |tiles: &mut dyn Iterator<Item = IVec2>| {
        let (sum, n) = tiles.fold((Vec2::ZERO, 0.0), |(sum, n), tile| {
            (sum + house.middle_of(tile), n + 1.0)
        });
        sum / n
    };
    let climbs = stair.climbs.out().as_vec2();
    let back = Edge::of(stair.from, stair.foot, stair.climbs.opposite()).middle();
    let mouths = mouths(plan, stair);
    let heads: Vec<Edge> = stair.heads().collect();
    let sides: Vec<Edge> = perimeter(stair, stair.from)
        .into_iter()
        .filter(|edge| {
            !heads.iter().any(|head| head.same_place(*edge))
                && !mouths.iter().any(|m| m.same_place(*edge))
        })
        .collect();
    let mouth = mouths
        .first()
        .map(|edge| {
            let out = if stair.holds(edge.tile) {
                // The south or west edge of a foot: out the other way.
                match edge.along_x {
                    true => edge.tile - IVec2::Y,
                    false => edge.tile - IVec2::X,
                }
            } else {
                edge.tile
            };
            house.middle_of(out)
        })
        .unwrap_or_else(|| house.middle_of(stair.foot));
    Ramp {
        from: stair.from,
        area: house.world(Area { low, high }),
        climbs,
        start: (house.origin() + back * tile).dot(climbs),
        long: FLIGHT as f32 * tile,
        walls: walled(&sides).into_iter().map(|a| house.world(a)).collect(),
        foot: middle(&mut stair.feet()),
        top: middle(&mut stair.tops()),
        head: middle(&mut stair.landings()),
        mouth,
        feet: row(&mut stair.feet()),
        landing: row(&mut stair.landings()),
    }
}

/// How far into a gable's apex a bellcote's foot is set.
const BELLCOTE_SUNK: f32 = 0.45;

/// Half an open side's post, square.
const POST_HALF: f32 = 0.11;

/// A gable over `size` tiles from `low`, standing on the walls of the storey
/// under `storey`: rising a tile for a tile from the long walls to a ridge
/// running `ridge`, with the end walls carried up under it as gables. Its
/// ridge's height, in tiles.
fn gable(
    plan: &Plan,
    low: IVec2,
    size: IVec2,
    ridge: Ridge,
    roof: &str,
    storey: u8,
    put: &mut impl FnMut(&'static str, Vec2, f32, u8, Part),
) -> f32 {
    // Raised as an east-west ridge in a frame turned to it: `across` the
    // slopes, `along` the ridge.
    let (across, along) = match ridge {
        Ridge::EastWest => (size.y, size.x),
        Ridge::NorthSouth => (size.x, size.y),
    };
    let corner = low.as_vec2();
    let at = |a: f32, b: f32| match ridge {
        Ridge::EastWest => corner + Vec2::new(b, a),
        Ridge::NorthSouth => corner + Vec2::new(a, b),
    };
    // Faces low and high across, the cap's axis and the gables' axis and
    // rakes, by the ridge.
    let (low, high, cap, gable, rise_up, rise_down) = match ridge {
        Ridge::EastWest => ("s", "n", "x", "y", "rn", "rs"),
        Ridge::NorthSouth => ("w", "e", "y", "x", "re", "rw"),
    };
    let top = f32::from(storey) * STOREY;
    let gables = plan.walls_of(storey.saturating_sub(1));
    let odd = across % 2 == 1;
    for j in 0..across {
        let rise = j.min(across - 1 - j);
        let up = top + rise as f32;
        let a = j as f32 + 0.5;
        let (slopes, shape): (Vec<String>, &str) = if odd && j == across / 2 {
            (
                vec![
                    format!("{roof}_ridge_{low}"),
                    format!("{roof}_ridge_{high}"),
                ],
                "peak",
            )
        } else {
            let (face, rakes) = match j < across / 2 {
                true => (low, rise_up),
                false => (high, rise_down),
            };
            let eave = j == 0 || j == across - 1;
            let slope = if eave { "eave" } else { "roof" };
            (vec![format!("{roof}_{slope}_{face}")], rakes)
        };
        for i in 0..along {
            for slope in &slopes {
                put(name(slope), at(a, i as f32 + 0.5), up, storey, Part::Roof);
            }
            // An even span's ridge is capped along the row past it.
            if !odd && j == across / 2 {
                let piece = name(&format!("{roof}_cap_{cap}"));
                put(piece, at(a, i as f32 + 0.5), up + 1.0, storey, Part::Roof);
            }
        }
        for b in [0.0, along as f32] {
            for f in 0..rise {
                let fill = name(&format!("{gables}_gable_{gable}_fill"));
                put(fill, at(a, b), top + f as f32, storey, Part::Roof);
            }
            let piece = name(&format!("{gables}_gable_{gable}_{shape}"));
            put(piece, at(a, b), up, storey, Part::Roof);
        }
    }
    top + across as f32 / 2.0
}

/// A lean-to over `section`: one slope rising a tile for a tile away from
/// `face` to the wall it leans on, its two ends carried up under it as half
/// a gable's. Its top's height, in tiles.
fn lean(
    plan: &Plan,
    section: &Section,
    face: Side,
    put: &mut impl FnMut(&'static str, Vec2, f32, u8, Part),
) -> f32 {
    let roof = section.material;
    let (low, size) = (section.low.as_vec2(), section.size.as_vec2());
    // Rows counted from the eave at `face`, and across them along the ends.
    let (across, along) = match face {
        Side::South | Side::North => (section.size.y, section.size.x),
        Side::East | Side::West => (section.size.x, section.size.y),
    };
    let at = |row: f32, b: f32| match face {
        Side::South => low + Vec2::new(b, row),
        Side::North => low + Vec2::new(b, size.y - row),
        Side::West => low + Vec2::new(row, b),
        Side::East => low + Vec2::new(size.x - row, b),
    };
    let (gable, rake) = match face {
        Side::South => ("y", "rn"),
        Side::North => ("y", "rs"),
        Side::West => ("x", "re"),
        Side::East => ("x", "rw"),
    };
    let letter = side_letter(face);
    let top = f32::from(section.storey) * STOREY;
    let gables = plan.walls_of(section.storey.saturating_sub(1));
    for j in 0..across {
        let up = top + j as f32;
        let slope = if j == 0 { "eave" } else { "roof" };
        let piece = name(&format!("{roof}_{slope}_{letter}"));
        for i in 0..along {
            put(
                piece,
                at(j as f32 + 0.5, i as f32 + 0.5),
                up,
                section.storey,
                Part::Roof,
            );
        }
        for b in [0.0, along as f32] {
            for f in 0..j {
                let fill = name(&format!("{gables}_gable_{gable}_fill"));
                put(
                    fill,
                    at(j as f32 + 0.5, b),
                    top + f as f32,
                    section.storey,
                    Part::Roof,
                );
            }
            let piece = name(&format!("{gables}_gable_{gable}_{rake}"));
            put(piece, at(j as f32 + 0.5, b), up, section.storey, Part::Roof);
        }
    }
    top + across as f32
}

/// Which house `at` is inside, if any.
pub fn inside(at: Vec2) -> Option<u16> {
    houses()
        .find(|house| house.room().holds(at))
        .map(|house| house.id)
}

/// The room a body on `storey` at `at` is in, as the world tile at its
/// south-west and the one past its north-east: none on a stair, which joins
/// two floors and is in neither's room.
pub fn room_at(at: Vec2, storey: Storey) -> Option<(IVec2, IVec2)> {
    raised(|all| all.room_at(at, storey))
        .or_else(|| generated(at, |made| made.houses.room_at(at, storey)))
}

/// Whether a body on `storey` at `at` is out on a house's walk, open to the
/// sky on top of it: in the house, but under no roof to cut away.
pub fn on_a_walk(at: Vec2, storey: Storey) -> bool {
    raised(|all| all.on_a_walk(at, storey))
        .or_else(|| generated(at, |made| made.houses.on_a_walk(at, storey)))
        .unwrap_or(false)
}

/// Which way a body at `at` on the ground goes in, where that is the tile
/// either side of a house's outer door or the mouth or foot of its stair.
pub fn inward_at(at: Vec2) -> Option<Vec2> {
    raised(|all| all.inward_at(at)).or_else(|| generated(at, |made| made.houses.inward_at(at)))
}

/// The house `at` is inside, a baked one's or a generated place's.
pub fn house_at(at: Vec2) -> Option<House> {
    raised(|all| all.holding(at).map(|(house, _)| *house))
        .or_else(|| generated(at, |made| made.houses.holding(at).map(|(house, _)| *house)))
}

/// [`house_at`] of the baked world alone: what a sweep asks, which must not
/// lay a generated place out to answer.
pub fn baked_house_at(at: Vec2) -> Option<House> {
    raised(|all| all.holding(at).map(|(house, _)| *house))
}

/// Whether something solid standing on the world tile `tile` of `storey`,
/// beside what stands on `taken`, leaves its house as walkable as it was.
/// Outside every house, never.
pub fn leaves_ways_clear(tile: IVec2, storey: Storey, taken: &[IVec2]) -> bool {
    let middle = (tile.as_vec2() + Vec2::splat(0.5)) * TILE_SIZE as f32;
    let ask = |(house, raised): &(House, Arc<Raised>)| {
        let taken: Vec<IVec2> = taken.iter().map(|at| *at - house.corner).collect();
        raised.leaves_ways_clear(house, storey.0, tile - house.corner, &taken)
    };
    raised(|all| all.holding(middle).map(ask))
        .or_else(|| generated(middle, |made| made.houses.holding(middle).map(ask)))
        .unwrap_or(false)
}

/// Each piece `keep` picks on `storey` of the house `at` is in, at its origin
/// in the world.
pub fn furniture(
    at: Vec2,
    storey: Storey,
    keep: impl Fn(&str) -> bool,
) -> Vec<(&'static str, Vec2)> {
    let of = |(house, raised): &(House, Arc<Raised>)| {
        raised
            .pieces
            .iter()
            .filter(|(placed, layer)| layer.storey == storey.0 && keep(placed.piece))
            .map(|(placed, _)| (placed.piece, house.origin() + placed.at * TILE_SIZE as f32))
            .collect::<Vec<_>>()
    };
    raised(|all| all.holding(at).map(of))
        .or_else(|| generated(at, |made| made.houses.holding(at).map(of)))
        .unwrap_or_default()
}

/// What a trade's sign is called, by the trade its piece is named for.
const TRADES: [(&str, &str); 9] = [
    ("inn", "Inn"),
    ("smith", "Smithy"),
    ("bakery", "Bakery"),
    ("store", "Store"),
    ("guild", "Merchants' guild"),
    ("arms", "Hall of arms"),
    ("harbour", "Harbour master"),
    ("shipyard", "Shipyard"),
    ("fish", "Fish market"),
];

/// Tiles out from its wall the middle of a sign's board hangs, as the kit
/// draws it.
const BOARD_OUT: f32 = 0.78;

/// How high the top of a sign's board is over the floor it hangs from, in
/// tiles, as the kit draws it: its bracket under the storey's top beam.
const BOARD_TOP: f32 = DOOR_HIGH + LINTEL + 0.37;

/// A trade's sign hung out of a house's wall.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sign {
    /// What it is called.
    pub name: &'static str,
    /// The trade its piece is named for: `inn`, `store` and the rest.
    pub trade: &'static str,
    /// The south-west tile of its house's inside, which keys what the house
    /// keeps.
    pub house: IVec2,
    /// The ground under the middle of its board, in the world.
    pub at: Vec2,
    /// How high the top of its board is, in tiles.
    pub top: f32,
}

impl Sign {
    /// Whether the house keeps a shelf a customer buys from: an inn's
    /// larder, a store's drinks.
    pub fn sells(&self) -> bool {
        matches!(self.trade, "inn" | "store")
    }
}

/// Every sign hung on a house whose walls are near `at`.
pub fn signs_near(at: Vec2) -> Vec<Sign> {
    let tile = TILE_SIZE as f32;
    let mut found = Vec::new();
    let mut of = |houses: &Houses| {
        for (house, raised) in houses.near(at) {
            for (placed, _) in &raised.pieces {
                let Some(trade) = placed
                    .piece
                    .strip_prefix("sign_")
                    .and_then(|rest| rest.get(..rest.len().checked_sub(2)?))
                else {
                    continue;
                };
                let (Some((trade, name)), Some(wall)) = (
                    TRADES.iter().find(|(named, _)| *named == trade),
                    sign_wall(placed.piece),
                ) else {
                    continue;
                };
                found.push(Sign {
                    name,
                    trade,
                    house: house.corner,
                    at: house.origin() + (placed.at + wall.out().as_vec2() * BOARD_OUT) * tile,
                    top: placed.up + BOARD_TOP,
                });
            }
        }
    };
    raised(|all| of(all));
    each_generated(at, |made| of(&made.houses));
    found
}

/// The storey a body on `storey` at `at` stands on, if it is inside a house:
/// its own on that storey's floor or on a stair, else the highest floor under
/// it, which is how one put upstairs somewhere with no floor comes down.
pub(super) fn standing(at: Vec2, storey: Storey) -> Option<Storey> {
    raised(|all| all.standing(at, storey))
        .or_else(|| generated(at, |made| made.houses.standing(at, storey)))
}

/// What a generated place's houses raise to, as the walk rule and the router
/// read them.
struct Generated {
    houses: Houses,
    built: Built,
}

thread_local! {
    static GENERATED: RefCell<crate::memo::TileMap<(IVec2, crate::settle_gen::Tier), Arc<Generated>>> = RefCell::new(crate::memo::TileMap::default());
}

/// Each generated place's houses raised, by region, for every thread.
static GENERATED_SHARED: crate::memo::Shared<(IVec2, crate::settle_gen::Tier), Arc<Generated>> =
    crate::memo::Shared::new(GENERATED_KEPT * 8);

/// How many generated places a thread keeps raised.
const GENERATED_KEPT: usize = 32;

/// `place`'s houses raised, and as the router reads them with what stands on
/// its open ground.
fn generated_of(place: &crate::generated::Place) -> Arc<Generated> {
    // By its site's tier too: a place that grew is raised again as it stands.
    let key = (place.region, place.site.tier);
    GENERATED_SHARED.recall(&GENERATED, GENERATED_KEPT, key, || {
        let houses = Houses::raise(place.houses.iter().map(|raised| raised.house));
        let mut built = Built::of(&houses);
        let tile = TILE_SIZE as f32;
        let solids: Vec<Area> = place
            .row
            .solids()
            .into_iter()
            .map(|(low, high)| Area {
                low: low * tile,
                high: high * tile,
            })
            .collect();
        built.mark_solids(&solids);
        Arc::new(Generated { houses, built })
    })
}

/// `ask` put to each generated place's houses whose bounds hold `at`, until
/// it answers.
fn generated<T>(at: Vec2, mut ask: impl FnMut(&Generated) -> Option<T>) -> Option<T> {
    crate::generated::find(world_to_tile(at), |place| ask(&generated_of(place)))
}

/// `step` put to every generated place's houses whose bounds hold `at`, each
/// in turn. Two places' bounds overlap where a dock's row stands out toward
/// the next town, and the first alone kept no walls of the other's houses.
fn each_generated(at: Vec2, mut step: impl FnMut(&Generated)) {
    crate::generated::find::<()>(world_to_tile(at), |place| {
        step(&generated_of(place));
        None
    });
}

/// How high a body on `storey` at `at` stands in a house, in tiles: along its
/// stair while on one, else its floor's height. `None` outside every house.
pub(super) fn height(at: Vec2, storey: Storey) -> Option<f32> {
    raised(|all| all.height(at, storey))
        .or_else(|| generated(at, |made| made.houses.height(at, storey)))
}

/// Whether a body on `storey` at `at` is on a stair.
pub(super) fn on_a_stair(at: Vec2, storey: Storey) -> bool {
    raised(|all| all.on_a_stair(at, storey))
        || generated(at, |made| made.houses.on_a_stair(at, storey).then_some(())).is_some()
}

/// Whether a floor is between two bodies: in one house, on two storeys, and
/// neither on a stair, where the two storeys meet.
pub(super) fn floor_between(a: Vec2, on_a: Storey, b: Vec2, on_b: Storey) -> bool {
    // Only the ground: `standing` reads a body's floor off its tile, so two on
    // one upper storey can stand on different floors, across a stairwell.
    if on_a == Storey::GROUND && on_b == Storey::GROUND {
        return false;
    }
    parted(a, on_a, b, on_b)
}

/// [`floor_between`], asked of the houses.
fn parted(a: Vec2, on_a: Storey, b: Vec2, on_b: Storey) -> bool {
    let between = |all: &Houses| {
        let (Some(house), Some(other)) = (all.inside(a), all.inside(b)) else {
            return false;
        };
        house == other
            && all.standing(a, on_a) != all.standing(b, on_b)
            && !all.on_a_stair(a, on_a)
            && !all.on_a_stair(b, on_b)
    };
    raised(between) || generated(a, |made| between(&made.houses).then_some(())).is_some()
}

/// Whether a house, or the tile of ground kept clear round it, is on `tile`.
pub(super) fn covers(tile: IVec2) -> bool {
    houses().any(|house| {
        let (low, high) = (house.corner - IVec2::ONE, house.corner + house.plan.size());
        tile.cmpge(low).all() && tile.cmple(high).all()
    })
}

/// How far `at` is from the nearest house's walls, in world pixels; nought
/// inside one.
pub(super) fn distance(at: Vec2) -> f32 {
    houses()
        .map(|house| {
            house
                .room()
                .grown(WALL / 2.0 * TILE_SIZE as f32)
                .distance(at)
        })
        .fold(f32::INFINITY, f32::min)
}

/// How far a body may go in one push before the walls are asked again, in
/// world pixels: under half a wall's thickness, so no stride is ever more of
/// the way through a wall than back out of it.
const STRIDE: f32 = 1.5;

/// Pushes enough to clear a corner, where two walls meet and the way out of
/// one is into the other.
const PUSHES: usize = 4;

/// Where a body with footprint `feet` on `storey` stepping from `from` to
/// `to` ends up against the walls, and on which storey: walked in short
/// strides so no wall is stepped over at any frame rate, and each stride by
/// the walls of where it set off, so a stair's mouth is crossed once.
pub(super) fn through(from: Vec2, to: Vec2, storey: Storey, feet: f32) -> (Vec2, Storey) {
    let (mut to, mut storey) = raised(|all| all.through(from, to, storey, feet));
    each_generated(from, |made| {
        (to, storey) = made.houses.through(from, to, storey, feet);
    });
    (to, storey)
}

/// `at` pushed out of every wall of `storey`'s that it is in.
pub(super) fn clear_of_walls(at: Vec2, storey: Storey, feet: f32) -> Vec2 {
    let mut at = raised(|all| all.clear(at, at, storey, feet));
    each_generated(at, |made| at = made.houses.clear(at, at, storey, feet));
    at
}

/// How far into `area` a point is, from its nearest side.
fn depth(area: Area, at: Vec2) -> Option<f32> {
    let inside = at.cmpgt(area.low).all() && at.cmplt(area.high).all();
    inside.then(|| (at - area.low).min(area.high - at).min_element())
}

/// `at` pushed off every house's whole footprint, walls and all: for what
/// does not go indoors, a beast.
pub fn keep_out(at: Vec2, feet: f32) -> Vec2 {
    let mut at = raised(|all| all.keep_out(at, feet));
    each_generated(at, |made| at = made.houses.keep_out(at, feet));
    at
}

/// Where a follower on `storey` at `from` heads, when a house's floors stand
/// between it and its `leader` on `leads_on`. `None` where no house has a
/// say.
pub(super) fn way(
    from: Vec2,
    storey: Storey,
    goal: Vec2,
    leader: Vec2,
    leads_on: Storey,
) -> Option<Vec2> {
    raised(|all| all.way(from, storey, goal, leader, leads_on)).or_else(|| {
        generated(from, |made| {
            made.houses.way(from, storey, goal, leader, leads_on)
        })
        .or_else(|| {
            generated(leader, |made| {
                made.houses.way(from, storey, goal, leader, leads_on)
            })
        })
    })
}

/// A house's edges shared with the next houses of its terrace, and whether it
/// is the one that draws each.
type Party = HashMap<Edge, bool>;

/// Which terrace a house is of: its settlement's ref and the terrace's name.
type Terrace = Option<(&'static str, &'static str)>;

/// The edges each of `houses` shares with another of its terrace, on each
/// storey both have a room across it. The house south or west of an edge
/// draws it.
fn parties(houses: &[(House, Terrace)]) -> Vec<Party> {
    houses
        .iter()
        .map(|(house, terrace)| {
            let mut party = Party::new();
            let Some(terrace) = terrace else {
                return party;
            };
            let plan = house.plan;
            for (other, _) in houses
                .iter()
                .filter(|(other, of)| other.id != house.id && of.as_ref() == Some(terrace))
            {
                for storey in 0..plan.storeys() {
                    for room in plan.rooms.iter().filter(|room| room.on(storey)) {
                        for tile in room.tiles() {
                            for side in Side::ALL {
                                let beyond = house.corner + tile + side.out() - other.corner;
                                if plan.in_room(storey, tile + side.out())
                                    || !other.plan.in_room(storey, beyond)
                                {
                                    continue;
                                }
                                let draws = matches!(side, Side::North | Side::East);
                                party.insert(Edge::of(storey, tile, side), draws);
                            }
                        }
                    }
                }
            }
            party
        })
        .collect()
}

impl Houses {
    /// Every house `estate` stands, each raised beside its terrace's others:
    /// as it was in `rows` where it and its terrace are as they were there.
    fn of(estate: &Estate, rows: Option<&Houses>) -> Houses {
        let all: Vec<(House, Terrace)> = estate
            .standing()
            .iter()
            .map(|standing| {
                let house = House {
                    id: standing.house,
                    corner: standing.lot.corner,
                    plan: standing.plan,
                };
                let terrace = standing
                    .lot
                    .terrace
                    .as_deref()
                    .map(|terrace| (standing.settlement.slug.as_str(), terrace));
                (house, terrace)
            })
            .collect();
        let was = |house: &House| {
            let rows = rows?;
            let (old, raised) = &rows.0[*rows.2.get(&house.id)?];
            (old.corner == house.corner && std::ptr::eq(old.plan, house.plan)).then_some(raised)
        };
        // A terrace any house of which is changed is raised again whole: a
        // party wall is two houses'.
        let unsettled: HashSet<Terrace> = all
            .iter()
            .filter(|(house, _)| was(house).is_none())
            .map(|(_, terrace)| *terrace)
            .filter(Option::is_some)
            .collect();
        let parties = parties(&all);
        Houses::filed(
            all.iter()
                .zip(&parties)
                .map(|((house, terrace), party)| {
                    let kept = was(house).filter(|_| !unsettled.contains(terrace));
                    let raised = kept
                        .cloned()
                        .unwrap_or_else(|| Arc::new(Raised::with(house, party)));
                    (*house, raised)
                })
                .collect(),
        )
    }

    fn raise(houses: impl Iterator<Item = House>) -> Houses {
        Houses::filed(
            houses
                .map(|house| (house, Arc::new(Raised::of(&house))))
                .collect(),
        )
    }

    fn filed(all: Vec<(House, Arc<Raised>)>) -> Houses {
        let mut cells: HashMap<IVec2, Vec<usize>> = HashMap::new();
        for (at, (house, _)) in all.iter().enumerate() {
            let (low, high) = (
                (house.corner - IVec2::splat(FILED)).div_euclid(IVec2::splat(CELL)),
                (house.corner + house.plan.size() + IVec2::splat(FILED))
                    .div_euclid(IVec2::splat(CELL)),
            );
            for y in low.y..=high.y {
                for x in low.x..=high.x {
                    cells.entry(IVec2::new(x, y)).or_default().push(at);
                }
            }
        }
        let ids = all
            .iter()
            .enumerate()
            .map(|(at, (house, _))| (house.id, at))
            .collect();
        Houses(all, cells, ids)
    }

    /// The houses filed near `at`, lowest id first: every one whose walls a
    /// body there could touch.
    fn near(&self, at: Vec2) -> impl Iterator<Item = &(House, Arc<Raised>)> + '_ {
        self.1
            .get(&cell(at))
            .into_iter()
            .flatten()
            .map(|at| &self.0[*at])
    }

    /// The house `at` is in, and what it raised to.
    fn holding(&self, at: Vec2) -> Option<&(House, Arc<Raised>)> {
        self.near(at).find(|(house, _)| house.room().holds(at))
    }

    fn inside(&self, at: Vec2) -> Option<u16> {
        self.holding(at).map(|(house, _)| house.id)
    }

    fn standing(&self, at: Vec2, storey: Storey) -> Option<Storey> {
        self.holding(at)
            .map(|(house, raised)| raised.standing(house, at, storey))
    }

    fn on_a_walk(&self, at: Vec2, storey: Storey) -> Option<bool> {
        let (house, raised) = self.holding(at)?;
        let on = raised.standing(house, at, storey).0;
        Some(house.plan.purpose(on, house.tile_of(at)) == Some(Purpose::Walk))
    }

    fn room_at(&self, at: Vec2, storey: Storey) -> Option<(IVec2, IVec2)> {
        let (house, raised) = self.holding(at)?;
        if raised.ramp(at, storey).is_some() {
            return None;
        }
        let on = raised.standing(house, at, storey).0;
        let room = house.plan.rooms[house.plan.room_of(on, house.tile_of(at))?];
        Some((house.corner + room.low, house.corner + room.low + room.size))
    }

    fn height(&self, at: Vec2, storey: Storey) -> Option<f32> {
        self.holding(at)
            .map(|(house, raised)| match raised.ramp(at, storey) {
                Some(ramp) => ramp.height(at),
                None => f32::from(raised.standing(house, at, storey).0) * STOREY,
            })
    }

    fn inward_at(&self, at: Vec2) -> Option<Vec2> {
        self.near(at).find_map(|(house, raised)| {
            let tile = house.tile_of(at);
            house
                .plan
                .ways_out()
                .filter(|way| way.gap.door())
                .find(|way| tile == way.tile || tile == way.tile + way.side.out())
                .map(|way| -way.side.out().as_vec2())
                .or_else(|| {
                    raised
                        .ramps
                        .iter()
                        .filter(|ramp| ramp.from == 0)
                        .find_map(|ramp| ramp.inward_at(at))
                })
        })
    }

    fn on_a_stair(&self, at: Vec2, storey: Storey) -> bool {
        self.near(at)
            .any(|(_, raised)| raised.ramp(at, storey).is_some())
    }

    fn keep_out(&self, at: Vec2, feet: f32) -> Vec2 {
        // A beast's feet may reach further than a house is filed round.
        let all: Box<dyn Iterator<Item = &(House, Arc<Raised>)>> = match feet < TILE_SIZE as f32 {
            true => Box::new(self.near(at)),
            false => Box::new(self.0.iter()),
        };
        all.fold(at, |out, (house, _)| {
            house
                .room()
                .grown(WALL / 2.0 * TILE_SIZE as f32 + feet)
                .push_out(out)
        })
    }

    fn through(&self, from: Vec2, to: Vec2, storey: Storey, feet: f32) -> (Vec2, Storey) {
        let near = self.near(from).chain(self.near(to)).any(|(house, _)| {
            let round = house.room().grown(TILE_SIZE as f32 + feet);
            round.holds(to) || round.holds(from)
        });
        if !near {
            return (to, storey);
        }
        let strides = ((to - from).length() / STRIDE).ceil().max(1.0) as usize;
        let by = (to - from) / strides as f32;
        let (mut at, mut storey) = (from, storey);
        for _ in 0..strides {
            let next = self.clear(at + by, at, storey, feet);
            storey = self.crossed(at, next, storey);
            at = next;
        }
        (at, storey)
    }

    /// A body leaving a stair is on the storey of the mouth it left by.
    fn crossed(&self, was: Vec2, now: Vec2, storey: Storey) -> Storey {
        for (_, raised) in self.near(was) {
            if let Some(ramp) = raised.ramp(was, storey)
                && !ramp.area.holds(now)
            {
                return match ramp.past_head(now) {
                    true => Storey(ramp.from + 1),
                    false => Storey(ramp.from),
                };
            }
        }
        storey
    }

    /// `at` pushed out of every wall that keeps a body standing at `body` on
    /// `storey`, the deepest first: out of a corner by both its walls, not
    /// through one into the other.
    fn clear(&self, at: Vec2, body: Vec2, storey: Storey, feet: f32) -> Vec2 {
        let mut out = at;
        for (house, raised) in self.near(out) {
            if !house.room().grown(TILE_SIZE as f32 + feet).holds(out) {
                continue;
            }
            let walls = raised.walls(house, body, storey);
            for _ in 0..PUSHES {
                let deepest = walls
                    .iter()
                    .map(|wall| wall.grown(feet))
                    .filter_map(|wall| depth(wall, out).map(|depth| (wall, depth)))
                    .max_by(|a, b| a.1.total_cmp(&b.1));
                let Some((wall, _)) = deepest else { break };
                out = wall.push_out(out);
            }
        }
        out
    }

    fn way(
        &self,
        from: Vec2,
        storey: Storey,
        goal: Vec2,
        leader: Vec2,
        leads_on: Storey,
    ) -> Option<Vec2> {
        let (here, there) = (self.holding(from), self.holding(leader));
        let (house, raised) = here.or(there)?;
        let want = match there {
            Some((home, raised)) if home.id == house.id => {
                raised.standing(home, leader, leads_on).0
            }
            _ => 0,
        };
        let mine = match here {
            Some(_) => raised.standing(house, from, storey).0,
            None => 0,
        };
        // Drawn back toward the leader until it is on their floor: a place in
        // the line, worked out on the flat, falls through a wall or up a
        // stair.
        let home = there.is_some_and(|(home, _)| home.id == house.id);
        let fits = |at: Vec2| {
            house.room().holds(at)
                && raised.floored(want, house.tile_of(at))
                && raised.ramp(at, Storey(want)).is_none()
        };
        let drawn = || {
            (0..=DRAWN_IN)
                .map(|step| goal.lerp(leader, step as f32 / DRAWN_IN as f32))
                .find(|at| fits(*at))
                .unwrap_or(leader)
        };
        // On the ground the router lays the way: only the place is its to say.
        let on_the_ground = || (home && !fits(goal)).then(drawn);
        // At the foot of the flight it came down, bound further down: on that
        // floor, and away across it to the next flight, not out of this one's
        // first mouth only to be sent back over its foot.
        let ramp = raised
            .ramp(from, storey)
            .filter(|ramp| !(storey.0 == ramp.from && want < ramp.from && ramp.feet.holds(from)));
        if let Some(ramp) = ramp {
            if there.is_some_and(|(home, _)| home.id == house.id) && ramp.carries(leader, leads_on)
            {
                return Some(leader);
            }
            // On the foot of the next flight up, crossing the floor it stands
            // on toward a leader on that floor: the floor's way, not back out.
            let crossing = storey.0 == ramp.from && want == ramp.from;
            if crossing && ramp.feet.holds(from) {
                if want == 0 {
                    return on_the_ground();
                }
                return Some(raised.across(house, want, from, drawn()));
            }
            return Some(if want > ramp.from {
                ramp.head
            } else if !ramp.feet.holds(from) {
                ramp.foot
            } else {
                ramp.mouth
            });
        }
        if want == mine {
            if want == 0 {
                return on_the_ground();
            }
            return Some(raised.across(house, want, from, drawn()));
        }
        if want > mine {
            let ramp = raised.ramps.iter().find(|ramp| ramp.from == mine)?;
            // Upstairs, round the well of the flight it came up by; on the
            // ground the router lays the way.
            return Some(match mine {
                0 => ramp.foot,
                _ => raised.across(house, mine, from, ramp.foot),
            });
        }
        let ramp = raised.ramps.iter().find(|ramp| ramp.from + 1 == mine)?;
        Some(match ramp.landing.holds(from) {
            true => ramp.top,
            false => raised.across(house, mine, from, ramp.head),
        })
    }
}

/// In how many steps a follower's place is drawn from where the line put it
/// back toward its leader, looking for the leader's floor.
const DRAWN_IN: u32 = 8;

/// A tile no body on the ground stands in: furniture, a tower's core.
const SOLID: u8 = 1;
/// A tile a beast is kept off: a room, a lift's shaft.
const KEPT: u8 = 2;
/// A wall on the tile's south edge.
const SOUTH: u8 = 4;
/// A wall on the tile's west edge.
const WEST: u8 = 8;
/// Something solid at the tile's south-west corner, or a wall running into
/// it: no diagonal is cut past it.
const PINCH: u8 = 16;

/// Everything built, as the router reads it, surveyed off the ground storey
/// [`through`] and [`keep_out`] walk by. A body upstairs or on a stair walks
/// straight, by [`super::walks_straight`].
pub struct Built {
    /// Whether it is the world's, which reads the generated places' too.
    world: bool,
    lots: crate::memo::TileMap<IVec2, u8>,
    /// Tile bounds round each survey, so ground nowhere near anything built
    /// is answered without hashing.
    near: Near,
    /// While it is surveyed again where a change touched, those tiles, from
    /// each south-west one to the one past its north-east, and every mark
    /// outside them dropped.
    only: Option<Vec<(IVec2, IVec2)>>,
}

#[cfg(test)]
thread_local! {
    /// Every [`Near`] on this thread read through rather than by its filing:
    /// what it answered before, for a test to hold the filing to.
    static READ_THROUGH: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Tiles to a side of the squares [`Near`] files its bounds by.
const NEAR_FILED: i32 = 32;

/// Every tile within any of the bounds pushed, both corners included, as a
/// bit in a mask for each square of [`NEAR_FILED`] tiles: a list of every
/// house in every town was read through for every tile a router asked,
/// half of a server's tick.
#[derive(Default)]
struct Near {
    filed: crate::memo::TileMap<IVec2, Box<[u32; NEAR_FILED as usize]>>,
    #[cfg(test)]
    all: Vec<(IVec2, IVec2)>,
}

const _: () = assert!(NEAR_FILED == u32::BITS as i32);

impl Near {
    fn push(&mut self, bounds: (IVec2, IVec2)) {
        let (low, high) = bounds;
        let filed = IVec2::splat(NEAR_FILED);
        let (from, to) = (low.div_euclid(filed), high.div_euclid(filed));
        for y in from.y..=to.y {
            for x in from.x..=to.x {
                let square = IVec2::new(x, y);
                let origin = square * NEAR_FILED;
                let (a, b) = (
                    (low - origin).max(IVec2::ZERO),
                    (high - origin).min(IVec2::splat(NEAR_FILED - 1)),
                );
                if a.cmpgt(b).any() {
                    continue;
                }
                let span = (b.x - a.x + 1) as u32;
                let bits = match span {
                    u32::BITS => u32::MAX,
                    _ => ((1u32 << span) - 1) << a.x,
                };
                let rows = self
                    .filed
                    .entry(square)
                    .or_insert_with(|| Box::new([0; NEAR_FILED as usize]));
                for row in &mut rows[a.y as usize..=b.y as usize] {
                    *row |= bits;
                }
            }
        }
        #[cfg(test)]
        self.all.push(bounds);
    }

    fn holds(&self, tile: IVec2) -> bool {
        #[cfg(test)]
        if READ_THROUGH.get() {
            return self.holds_read_through(tile);
        }
        let filed = IVec2::splat(NEAR_FILED);
        let at = tile.rem_euclid(filed);
        self.filed
            .get(&tile.div_euclid(filed))
            .is_some_and(|rows| rows[at.y as usize] >> at.x & 1 == 1)
    }

    /// [`Self::holds`] as it was asked before the bounds were filed: every
    /// one read through.
    #[cfg(test)]
    fn holds_read_through(&self, tile: IVec2) -> bool {
        self.all
            .iter()
            .any(|(low, high)| tile.cmpge(*low).all() && tile.cmple(*high).all())
    }
}

thread_local! {
    static BUILT_HELD: RefCell<Held<Built>> = const { RefCell::new((None, None)) };
}

static BUILT: Kept<Built> = Kept::new(&BUILT_HELD);

impl House {
    /// `ask` put to everything built, the towers too, as the router reads it:
    /// a worker spreading a route and the frame walking one never wait on
    /// each other for it.
    pub fn built<T>(ask: impl FnOnce(&Built) -> T) -> T {
        let built = BUILT.get(
            || estate::scoped(Estate::rows(), Built::survey),
            |rows, estate| Built::standing(rows, &estate.touched()),
        );
        ask(&built)
    }
}

impl Built {
    /// The houses of `houses` alone, as the router reads them.
    fn of(houses: &Houses) -> Self {
        let mut built = Built {
            world: false,
            lots: crate::memo::TileMap::default(),
            near: Near::default(),
            only: None,
        };
        built.mark_houses(houses);
        built
    }

    /// The rows' survey, `rows`, as the estate this thread reads stands:
    /// surveyed again over `touched` and a margin round, and kept from
    /// `rows` everywhere else.
    fn standing(rows: &Built, touched: &[(IVec2, IVec2)]) -> Self {
        let only: Vec<(IVec2, IVec2)> = touched
            .iter()
            .map(|(low, high)| (*low - IVec2::splat(2), *high + IVec2::splat(2)))
            .collect();
        let mut built = Built::surveyed(Some(only));
        let within = |tile: &IVec2| built.heeds(*tile, *tile);
        let kept: Vec<(IVec2, u8)> = rows
            .lots
            .iter()
            .filter(|(tile, _)| !within(tile))
            .map(|(tile, bits)| (*tile, *bits))
            .collect();
        built.lots.extend(kept);
        built.only = None;
        built
    }

    /// Whether the tiles from `low` to `high`, both included, are any of
    /// what is being surveyed.
    fn heeds(&self, low: IVec2, high: IVec2) -> bool {
        self.only.as_ref().is_none_or(|only| {
            only.iter()
                .any(|(a, b)| low.cmplt(*b).all() && high.cmpge(*a).all())
        })
    }

    fn mark_houses(&mut self, houses: &Houses) {
        let built = self;
        let tile = TILE_SIZE as f32;
        for (house, raised) in &houses.0 {
            let solid = raised.solid.first().map_or(&[][..], Vec::as_slice);
            let held = |at: Vec2| solid.iter().any(|wall| wall.holds(at * tile));
            let room = house.room();
            let (low, high) = (house.corner - IVec2::ONE, house.corner + house.plan.size());
            built.near.push((low - IVec2::ONE, high + IVec2::ONE));
            if !built.heeds(low - IVec2::ONE, high + IVec2::ONE) {
                continue;
            }
            for y in low.y..=high.y {
                for x in low.x..=high.x {
                    let at = IVec2::new(x, y);
                    let corner = at.as_vec2();
                    if held(corner + Vec2::splat(0.5)) {
                        built.mark(at, SOLID);
                    }
                    if room.holds((corner + Vec2::splat(0.5)) * tile) {
                        built.mark(at, KEPT);
                    }
                    if held(corner + Vec2::new(0.5, 0.0)) {
                        built.mark(at, SOUTH | PINCH);
                        built.mark(at + IVec2::X, PINCH);
                    }
                    if held(corner + Vec2::new(0.0, 0.5)) {
                        built.mark(at, WEST | PINCH);
                        built.mark(at + IVec2::Y, PINCH);
                    }
                    if held(corner) {
                        built.mark(at, PINCH);
                    }
                }
            }
        }
    }

    /// What stands on a settlement's open ground: a fence along its edges, a
    /// well or a stall on its tile, its walls and its water, surveyed as a
    /// house's walls are, and looked at closely over its own span alone.
    fn mark_solids(&mut self, areas: &[Area]) {
        let tile = TILE_SIZE as f32;
        let mut bounds: Option<(IVec2, IVec2)> = None;
        for area in areas {
            let held = |at: Vec2| area.holds(at * tile);
            let (low, high) = (world_to_tile(area.low), world_to_tile(area.high));
            bounds = Some(match bounds {
                Some((a, b)) => (a.min(low), b.max(high)),
                None => (low, high),
            });
            if !self.heeds(low, high + IVec2::ONE) {
                continue;
            }
            for y in low.y..=high.y + 1 {
                for x in low.x..=high.x + 1 {
                    let at = IVec2::new(x, y);
                    let corner = at.as_vec2();
                    if held(corner + Vec2::splat(0.5)) {
                        self.mark(at, SOLID);
                    }
                    if held(corner + Vec2::new(0.5, 0.0)) {
                        self.mark(at, SOUTH | PINCH);
                        self.mark(at + IVec2::X, PINCH);
                    }
                    if held(corner + Vec2::new(0.0, 0.5)) {
                        self.mark(at, WEST | PINCH);
                        self.mark(at + IVec2::Y, PINCH);
                    }
                    if held(corner) {
                        self.mark(at, PINCH);
                    }
                }
            }
        }
        if let Some((low, high)) = bounds {
            self.near.push((low - IVec2::ONE, high + IVec2::ONE * 2));
        }
    }

    fn survey() -> Self {
        Built::surveyed(None)
    }

    /// Everything built, as the estate this thread reads stands it, marked
    /// only within `only` where it says.
    fn surveyed(only: Option<Vec<(IVec2, IVec2)>>) -> Self {
        let mut built = Built {
            world: true,
            lots: crate::memo::TileMap::default(),
            near: Near::default(),
            only,
        };
        raised(|houses| built.mark_houses(houses));
        let tile = TILE_SIZE as f32;
        super::laid(|laid| {
            for areas in &laid.areas {
                built.mark_solids(areas);
            }
        });
        // A great door opens only for those it is hung for: a route goes
        // round it, and the walk rule holds a body at it while it is shut.
        // A portcullis stands drawn up all day, and a route goes through.
        let doors: Vec<Area> = crate::great_doors::doors()
            .iter()
            .filter(|door| door.kind == crate::great_doors::Kind::Leaves)
            .map(|door| {
                let (low, high) = door.bounds();
                Area { low, high }
            })
            .collect();
        built.mark_solids(&doors);
        // A core is its house's, marked with the houses. A shaft is open to
        // whoever rides, by its mouth, when the car is down; a route has no
        // clock, and the walk rule holds a rider at the foot until it is.
        for structure in super::all() {
            for which in 0..super::CARS {
                let area = structure.shaft(which);
                let (low, high) = (world_to_tile(area.low), world_to_tile(area.high));
                for y in low.y..=high.y {
                    for x in low.x..=high.x {
                        let at = IVec2::new(x, y);
                        if area.holds((at.as_vec2() + Vec2::splat(0.5)) * tile) {
                            built.mark(at, KEPT);
                        }
                    }
                }
                let (low, high) = (low, world_to_tile(area.high - Vec2::splat(0.01)));
                let mouth = super::sides(which).mouth;
                for side in Side::ALL.into_iter().filter(|side| *side != mouth) {
                    let (from, to, bits, along) = match side {
                        Side::South => (low, IVec2::new(high.x, low.y), SOUTH, IVec2::X),
                        Side::North => (
                            IVec2::new(low.x, high.y + 1),
                            IVec2::new(high.x, high.y + 1),
                            SOUTH,
                            IVec2::X,
                        ),
                        Side::West => (low, IVec2::new(low.x, high.y), WEST, IVec2::Y),
                        Side::East => (
                            IVec2::new(high.x + 1, low.y),
                            IVec2::new(high.x + 1, high.y),
                            WEST,
                            IVec2::Y,
                        ),
                    };
                    let mut at = from;
                    while at.cmple(to).all() {
                        built.mark(at, bits | PINCH);
                        built.mark(at + along, PINCH);
                        at += along;
                    }
                }
                built.near.push((low - IVec2::ONE, high + IVec2::ONE * 2));
            }
        }
        built
    }

    fn mark(&mut self, tile: IVec2, bits: u8) {
        if !self.heeds(tile, tile) {
            return;
        }
        *self.lots.entry(tile).or_default() |= bits;
    }

    fn at(&self, tile: IVec2) -> u8 {
        let here = match self.near(tile) {
            true => self.lots.get(&tile).copied().unwrap_or(0),
            false => 0,
        };
        if !self.world {
            return here;
        }
        let mut there = 0;
        crate::generated::find::<()>(tile, |place| {
            there |= generated_of(place).built.at(tile);
            None
        });
        here | there
    }

    /// Whether `tile` is in or beside anything built.
    pub fn near(&self, tile: IVec2) -> bool {
        self.near.holds(tile)
    }

    /// [`Built::near`], and for the world's beside a generated place's houses
    /// too, which the start-up survey never saw.
    pub fn beside(&self, tile: IVec2) -> bool {
        self.near(tile)
            || (self.world
                && crate::generated::find(tile, |place| {
                    generated_of(place).built.near(tile).then_some(())
                })
                .is_some())
    }

    /// Whether `walker` may stand on `tile` for anything built on it.
    pub fn open(&self, tile: IVec2, walker: Walker) -> bool {
        Self::lot_open(self.at(tile), walker)
    }

    fn lot_open(lot: u8, walker: Walker) -> bool {
        lot & SOLID == 0 && (walker == Walker::Folk || lot & KEPT == 0)
    }

    /// [`Self::lets`] as it read before it asked the far tile once.
    #[cfg(test)]
    fn lets_as_was(&self, here: IVec2, way: IVec2, walker: Walker) -> bool {
        let there = here + way;
        if !self.open(there, walker) {
            return false;
        }
        if way.x != 0 && way.y != 0 {
            let corner = here + way.max(IVec2::ZERO);
            return self.at(corner) & PINCH == 0
                && self.open(here + IVec2::new(way.x, 0), walker)
                && self.open(here + IVec2::new(0, way.y), walker);
        }
        let (edge, wall) = match (way.x, way.y) {
            (1, _) => (there, WEST),
            (-1, _) => (here, WEST),
            (_, 1) => (there, SOUTH),
            _ => (here, SOUTH),
        };
        self.at(edge) & wall == 0
    }

    /// Whether `walker` may step from `here` one tile `way` for anything
    /// built: onto open ground, and not across a wall. A diagonal clears the
    /// two tiles either side of it as well, and is never cut past a wall's
    /// end, where the doorway's jambs are.
    pub fn lets(&self, here: IVec2, way: IVec2, walker: Walker) -> bool {
        Self::lets_by(here, way, walker, |tile| self.at(tile))
    }

    /// What [`Built::at`] answers for `tile`, for a spread to keep: it asks
    /// each tile from every side and diagonal of it, and each ask looks
    /// through the generated places round it.
    pub(crate) fn lot(&self, tile: IVec2) -> u8 {
        self.at(tile)
    }

    /// [`Built::lets`] with each tile's lot read by `lot`, which a spread
    /// answers from what it has kept of [`Built::lot`].
    pub(crate) fn lets_by(
        here: IVec2,
        way: IVec2,
        walker: Walker,
        mut lot: impl FnMut(IVec2) -> u8,
    ) -> bool {
        let there = here + way;
        let far = lot(there);
        if !Self::lot_open(far, walker) {
            return false;
        }
        if way.x != 0 && way.y != 0 {
            let corner = here + way.max(IVec2::ZERO);
            return lot(corner) & PINCH == 0
                && Self::lot_open(lot(here + IVec2::new(way.x, 0)), walker)
                && Self::lot_open(lot(here + IVec2::new(0, way.y)), walker);
        }
        // A wall on the far tile's edge is read from the lot already asked.
        match (way.x, way.y) {
            (1, _) => far & WEST == 0,
            (-1, _) => lot(here) & WEST == 0,
            (_, 1) => far & SOUTH == 0,
            _ => lot(here) & SOUTH == 0,
        }
    }
}

/// [`Plan::across`]'s search: each tile's steps from the goal, and the ring
/// being walked out from and the next.
#[derive(Default)]
struct Search {
    far: HashMap<IVec2, u32>,
    edge: Vec<IVec2>,
    next: Vec<IVec2>,
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Each tile's middle of `house`, in world pixels.
    fn middles(house: House) -> impl Iterator<Item = Vec2> {
        let size = house.plan.size();
        let tile = TILE_SIZE as f32;
        (0..size.y).flat_map(move |y| {
            (0..size.x).map(move |x| house.origin() + (Vec2::new(x as f32, y as f32) + 0.5) * tile)
        })
    }

    /// Every storied house, each tile against each: the ground is one floor
    /// wherever a body stands on it, stairs and all, and only on an upper
    /// storey does the tile say which floor a body is on.
    #[test]
    fn nothing_parts_two_on_the_ground_but_an_upper_storey_can_part_two() {
        let (mut asked, mut upstairs) = (0, 0);
        for house in houses()
            .filter(|house| !house.plan.stairs.is_empty())
            .take(40)
        {
            let tiles: Vec<Vec2> = middles(house).collect();
            for a in &tiles {
                for b in &tiles {
                    asked += 1;
                    assert!(
                        !parted(*a, Storey::GROUND, *b, Storey::GROUND),
                        "{a} and {b} in house {}",
                        house.id
                    );
                    upstairs += usize::from(parted(*a, Storey(1), *b, Storey(1)));
                }
            }
        }
        assert!(asked > 1000, "only {asked} pairs");
        assert!(upstairs > 0, "no two on one upper storey were ever parted");
    }

    #[test]
    fn a_piece_with_a_row_keeps_its_footprint_only_there() {
        for row in [
            "bench",
            "pew",
            "table",
            "long-table",
            "candelabrum-stand",
            "hearth",
            "oven",
            "barrel",
            "chest",
            "forge",
            "anvil",
            "bellows",
            "grindstone",
            "coal-heap",
            "workbench",
            "trough",
            "counter",
            "shelf",
            "bread-shelf",
            "bar",
            "crate",
            "sack",
            "woodpile",
            "altar",
            "lectern",
            "well",
            "market-stall",
            "hand-cart",
            "bed",
        ] {
            let key = crate::items::key_of(row).expect(row);
            let place = crate::items::get(key).place.as_ref().expect(row);
            let names: Vec<&str> = match place.turned.is_empty() {
                true => vec![place.piece.as_str()],
                false => place.turned.iter().map(String::as_str).collect(),
            };
            for name in names {
                assert!(footprint(name).is_some(), "{name} is kept off");
                assert_eq!(footprint_as_drawn(name), None, "{name} is written twice");
            }
        }
    }

    const FEET: f32 = 3.5;
    const TILE: f32 = TILE_SIZE as f32;

    /// Houses to hold the rules to: the world's as they stand, walked by the
    /// whole walk rule, or every building row turned to every facing on a
    /// street of their own, walked by their walls alone.
    struct Street {
        houses: Houses,
        /// Each house's row, the plan as its row writes it, and which way it
        /// was turned from that.
        rows: Vec<(&'static str, &'static Plan, Side)>,
        world: bool,
        /// Whether its houses stand as a generator laid them, packed as a
        /// hamlet is: no row need be on it, and the ground beside a house
        /// may be the next one's.
        packed: bool,
    }

    impl Street {
        fn world() -> Street {
            let standing: Vec<_> = crate::settlement::standing().collect();
            Street {
                houses: Houses::of(&estate::current(), None),
                rows: standing
                    .iter()
                    .map(|standing| {
                        let written = standing.building.plan().expect("a standing row converts");
                        (
                            standing.building.slug.as_str(),
                            written,
                            standing.lot.facing,
                        )
                    })
                    .collect(),
                world: true,
                packed: false,
            }
        }

        /// Every row at every facing, far from the world's own houses and
        /// well apart.
        fn turned() -> Street {
            let mut rows = Vec::new();
            for row in crate::settlement::buildings() {
                for facing in Side::ALL {
                    let (Ok(written), Ok(turned)) = (row.plan(), row.facing(facing)) else {
                        continue;
                    };
                    rows.push((row.slug.as_str(), written, facing, turned));
                }
            }
            let houses = rows
                .iter()
                .enumerate()
                .map(|(k, (_, _, _, plan))| House {
                    id: k as u16,
                    corner: IVec2::new(2000 + 40 * k as i32, 2000),
                    plan,
                })
                .collect::<Vec<_>>();
            Street {
                houses: Houses::raise(houses.into_iter()),
                rows: rows
                    .into_iter()
                    .map(|(slug, written, facing, _)| (slug, written, facing))
                    .collect(),
                world: false,
                packed: false,
            }
        }

        /// The houses of the generated places round the spawn, where they
        /// stand, walked by the whole walk rule as the world's are.
        fn generated() -> Street {
            let mut found = Vec::new();
            for y in -2..=2 {
                for x in -2..=2 {
                    if let Some(place) = crate::generated::place(IVec2::new(x, y)) {
                        for raised in &place.houses {
                            let written = raised.building.plan().expect("a raised row converts");
                            found.push((
                                raised.house,
                                (
                                    raised.building.slug.as_str(),
                                    written,
                                    raised.house.plan.facing,
                                ),
                            ));
                        }
                    }
                }
            }
            assert!(found.len() > 20, "only {} generated houses", found.len());
            let (houses, rows): (Vec<House>, Vec<_>) = found.into_iter().unzip();
            Street {
                houses: Houses::raise(houses.into_iter()),
                rows,
                world: true,
                packed: true,
            }
        }

        fn both() -> [Street; 3] {
            [Street::world(), Street::turned(), Street::generated()]
        }

        /// Which row `house` is built as, and which way it faces: for saying
        /// which one broke a rule.
        fn named(&self, house: &House) -> String {
            let at = self
                .houses
                .0
                .iter()
                .position(|(built, _)| built.id == house.id)
                .unwrap_or_default();
            let (slug, _, facing) = self.rows[at];
            format!("{} {slug} {facing:?}", house.id)
        }

        fn each(&self) -> impl Iterator<Item = (&House, &Raised)> {
            self.houses
                .0
                .iter()
                .map(|(house, raised)| (house, &**raised))
        }

        /// The houses built as the row `slug`, each with the plan its row
        /// writes and which way it was turned.
        fn built_as(&self, slug: &str) -> Vec<(&House, &Raised, &'static Plan, Side)> {
            let found: Vec<_> = self
                .houses
                .0
                .iter()
                .zip(&self.rows)
                .filter(|(_, (row, ..))| *row == slug)
                .map(|((house, raised), (_, written, facing))| {
                    (house, &**raised, *written, *facing)
                })
                .collect();
            assert!(self.packed || !found.is_empty(), "no {slug} stands");
            found
        }

        fn walked(&self, from: Vec2, to: Vec2) -> Vec2 {
            self.walked_on(from, Storey::GROUND, to).0
        }

        fn walked_on(&self, from: Vec2, storey: Storey, to: Vec2) -> (Vec2, Storey) {
            self.walked_at(from, storey, to, crate::WorldTime::default())
        }

        fn walked_at(
            &self,
            from: Vec2,
            storey: Storey,
            to: Vec2,
            now: crate::WorldTime,
        ) -> (Vec2, Storey) {
            let (mut here, mut storey) = (from, storey);
            // A run's stride a tick, as far as there is to go. In the world by
            // the whole walk rule, so what stands on open ground keeps a body
            // off as a wall does.
            for _ in 0..200 {
                let by = (to - here).clamp_length_max(3.0);
                let was = (here, storey);
                (here, storey) = match self.world {
                    true => super::super::step_on(here, here + by, storey, FEET, now),
                    false => self.houses.through(here, here + by, storey, FEET),
                };
                // Arrived, or stood against a wall: nothing more comes of it.
                if (here, storey) == was {
                    break;
                }
            }
            (here, storey)
        }

        fn through(&self, from: Vec2, to: Vec2, storey: Storey) -> (Vec2, Storey) {
            self.houses.through(from, to, storey, FEET)
        }

        /// How high a body stands, in tiles: off the ground in the world, off
        /// the house's floor on the street.
        fn elevation(&self, at: Vec2, storey: Storey) -> f32 {
            match self.world {
                true => super::super::elevation(at, storey, crate::WorldTime::default()),
                false => self.houses.height(at, storey).unwrap_or(0.0),
            }
        }

        fn built(&self) -> Built {
            match self.world {
                true => Built::survey(),
                false => Built::of(&self.houses),
            }
        }
    }

    /// Where `(x, y)` of the plan as its row writes it stands once turned to
    /// `facing`, in the world.
    fn at_turned(house: &House, written: &Plan, facing: Side, x: f32, y: f32) -> Vec2 {
        house.origin() + turned_at(written, facing, Vec2::new(x, y)) * TILE
    }

    /// A point of `written`'s, in tiles from its corner, turned to `facing`.
    fn turned_at(written: &Plan, facing: Side, at: Vec2) -> Vec2 {
        super::turned_point(at, written.size(), facing)
    }

    /// A tile edge's middle in the world, in tiles from the house's corner.
    fn at(house: &House, x: f32, y: f32) -> Vec2 {
        house.origin() + Vec2::new(x, y) * TILE
    }

    /// The house built as the `docs/mapdb` row `slug`, where it stands.
    fn built_as(slug: &str) -> House {
        houses()
            .zip(crate::settlement::standing())
            .find(|(_, standing)| standing.building.slug == slug)
            .map(|(house, _)| house)
            .unwrap_or_else(|| panic!("no {slug} stands"))
    }

    /// The house built as `slug` where it stands, with its row's plan as
    /// written and the way its lot turns it: for points named in the row's
    /// own frame, whichever way the lot faces.
    fn facing(slug: &str) -> (House, &'static Plan, Side) {
        crate::settlement::standing()
            .zip(houses())
            .find(|(standing, _)| standing.building.slug == slug)
            .map(|(standing, house)| {
                let written = standing.building.plan().expect("a standing row converts");
                (house, written, standing.lot.facing)
            })
            .unwrap_or_else(|| panic!("no {slug} stands"))
    }

    /// The row `slug`'s plan as written, raised alone far from the world:
    /// what the row says, whichever way its lots face.
    fn written(slug: &str) -> (House, Raised) {
        let row = crate::settlement::buildings()
            .iter()
            .find(|row| row.slug == slug)
            .unwrap_or_else(|| panic!("no {slug} row"));
        let house = House {
            id: 0,
            corner: IVec2::splat(4000),
            plan: row.plan().expect("the row converts"),
        };
        (house, Raised::of(&house))
    }

    #[test]
    fn the_walls_are_where_their_pieces_are() {
        for street in Street::both() {
            for (house, raised, ..) in street.built_as("cottage") {
                let size = house.plan.size();
                let (w, d) = (size.x as f32, size.y as f32);
                let walls = &raised.solid[0];
                let door = house.plan.entrance().unwrap();
                let doorway = Edge::of(0, door.tile, door.side).middle();
                // Every unit edge round the room is under a wall but the
                // doorway.
                let mut edges = Vec::new();
                for n in 0..size.x {
                    edges.push(Vec2::new(n as f32 + 0.5, 0.0));
                    edges.push(Vec2::new(n as f32 + 0.5, d));
                }
                for n in 0..size.y {
                    edges.push(Vec2::new(0.0, n as f32 + 0.5));
                    edges.push(Vec2::new(w, n as f32 + 0.5));
                }
                for middle in edges {
                    let walled = walls
                        .iter()
                        .any(|wall| wall.holds(at(house, middle.x, middle.y)));
                    assert_eq!(walled, middle != doorway, "{}: {middle}", house.id);
                }
                // And the corners, which close the runs.
                for (x, y) in [(0.0, 0.0), (w, 0.0), (0.0, d), (w, d)] {
                    let corner = at(house, x, y) - Vec2::splat(0.01);
                    assert!(walls.iter().any(|wall| wall.holds(corner)), "({x}, {y})");
                }
            }
        }
    }

    /// The drift guard: on every storey of every house each solid edge has
    /// the piece that draws it standing on it, at its storey's height, and
    /// each such piece has its edge.
    #[test]
    fn every_solid_edge_is_drawn_and_every_drawn_one_is_solid() {
        for street in Street::both() {
            for (house, raised) in street.each() {
                let drawn: Vec<(u8, Vec2)> = raised
                    .pieces
                    .iter()
                    .filter(|(placed, layer)| {
                        layer.part != Part::Stub && stands_for_an_edge(placed.piece)
                    })
                    .map(|(placed, layer)| {
                        assert_eq!(placed.up, f32::from(layer.storey) * STOREY, "{placed:?}");
                        (layer.storey, placed.at)
                    })
                    .collect();
                let solid: Vec<(u8, Vec2)> = raised
                    .edges
                    .iter()
                    .filter(|(_, fill)| !matches!(fill, Fill::Stair | Fill::Party))
                    .map(|(edge, _)| (edge.storey, edge.middle()))
                    .collect();
                for edge in &solid {
                    assert_eq!(
                        drawn.iter().filter(|d| *d == edge).count(),
                        1,
                        "{}: {edge:?} undrawn",
                        house.id
                    );
                }
                for piece in &drawn {
                    assert!(solid.contains(piece), "{piece:?} drawn over no wall");
                }
                // A stair's own sides are drawn by its treads.
                for (edge, fill) in &raised.edges {
                    if *fill != Fill::Stair {
                        continue;
                    }
                    let beside = house.plan.stairs.iter().any(|stair| {
                        stair.from == edge.storey && perimeter(*stair, edge.storey).contains(edge)
                    });
                    assert!(beside, "{edge:?}");
                }
            }
        }
    }

    /// A terrace's party wall is one wall: solid to both houses, drawn by
    /// the one south or west of it and by no other, with nothing opened in
    /// it, and no wall or corner anywhere drawn twice over.
    #[test]
    fn a_party_wall_is_one_wall_drawn_once() {
        let street = Street::world();
        let key =
            |at: Vec2, up: f32| ((at * 100.0).round().as_ivec2(), (up * 100.0).round() as i32);
        let mut drawn: HashMap<(&str, IVec2, i32), u16> = HashMap::new();
        let mut walls: HashMap<(IVec2, i32), (u16, &str)> = HashMap::new();
        for (house, raised) in street.each() {
            for (placed, layer) in &raised.pieces {
                let piece = placed.piece;
                let fabric = stands_for_an_edge(piece) || piece.contains("_corner");
                if !fabric {
                    continue;
                }
                let at = house.origin() / TILE + placed.at;
                let (spot, up) = key(at, placed.up);
                if let Some(other) = drawn.insert((piece, spot, up), house.id) {
                    panic!("{piece} at {at} drawn by both {other} and {}", house.id);
                }
                if layer.part != Part::Stub && !piece.contains("_corner") {
                    walls.insert((spot, up), (house.id, piece));
                }
            }
        }
        let mut shared = 0;
        for (house, raised) in street.each() {
            for (edge, _) in raised.edges.iter().filter(|(_, fill)| *fill == Fill::Party) {
                let at = house.origin() / TILE + edge.middle();
                let up = f32::from(edge.storey) * STOREY;
                let (by, piece) = walls
                    .get(&key(at, up))
                    .unwrap_or_else(|| panic!("{}: party wall at {at} undrawn", house.id));
                assert_ne!(*by, house.id);
                assert!(
                    piece.contains("_wall_"),
                    "{}: {piece} in a party wall",
                    house.id
                );
                shared += 1;
            }
        }
        assert!(shared > 150, "only {shared} party walls");
    }

    #[test]
    fn every_wall_is_drawn_and_lifted_with_its_stub() {
        for street in Street::both() {
            for (house, raised) in street.each() {
                let pieces = &raised.pieces;
                for storey in 0..house.plan.storeys() {
                    let count = |part: Part, has: &str| {
                        pieces
                            .iter()
                            .filter(|(p, l)| {
                                l.storey == storey && l.part == part && p.piece.contains(has)
                            })
                            .count()
                    };
                    // The front walls but the doorway each have a stub to
                    // stand in for them.
                    for axis in ["_x", "_y"] {
                        let front = ["_wall", "_window", "_shop", "_lancet", "_slit"]
                            .into_iter()
                            .map(|kind| count(Part::Front, &format!("{kind}{axis}")))
                            .sum::<usize>();
                        assert_eq!(
                            count(Part::Stub, &format!("_stub{axis}")),
                            front,
                            "{storey}{axis}"
                        );
                    }
                }
                // The roof is all lifted, and what stands on it.
                for (placed, layer) in pieces.iter().filter(|(p, _)| {
                    ["clay_", "slate_", "thatch_", "bellcote"]
                        .iter()
                        .any(|roof| p.piece.starts_with(roof))
                        || p.piece.contains("gable")
                }) {
                    assert_eq!(layer.part, Part::Roof, "{}: {placed:?}", house.id);
                }
            }
        }
    }

    #[test]
    fn nobody_walks_through_a_wall_from_any_side() {
        for street in Street::both() {
            for (house, raised) in street.each() {
                walls_keep(&street, house, raised);
            }
        }
    }

    fn walls_keep(street: &Street, house: &House, raised: &Raised) {
        let size = house.plan.size();
        let (w, d) = (size.x as f32, size.y as f32);
        // By its rooms rather than the square round them: a cathedral's tower
        // stands out past its aisles' ends.
        let indoors = |at: Vec2| house.plan.in_room(0, house.tile_of(at));
        // From just outside and just inside each wall, at every way into it.
        let ways = [
            Vec2::X,
            Vec2::NEG_X,
            Vec2::Y,
            Vec2::NEG_Y,
            Vec2::ONE,
            Vec2::NEG_ONE,
            Vec2::new(1.0, -1.0),
            Vec2::new(-1.0, 1.0),
        ];
        let starts = [
            (0.5, -0.6),
            (w - 0.5, -0.6),
            (0.5, 0.6),
            (1.5, d - 0.6),
            (1.5, d + 0.6),
            (-0.6, 1.5),
            (0.6, 1.5),
            (w + 0.6, 1.5),
            (-0.6, -0.6),
            (w + 0.6, d + 0.6),
            (0.6, 0.6),
            (0.6, d - 0.6),
        ];
        let ways_in = ways_in(house);
        for (x, y) in starts {
            let from = at(house, x, y);
            // Nobody stands in a chest to start from, nor in the moat.
            let laid = street.world && super::super::clear_of_structures(from, FEET, None) != from;
            if raised.furnished.contains(&(0, house.tile_of(from))) || laid {
                continue;
            }
            for way in ways {
                let to = from + way.normalize() * 2.0 * TILE;
                // A way that passes a doorway or an open side is let in.
                let (a, b) = (Vec2::new(x, y), Vec2::new(x, y) + way.normalize() * 2.0);
                if ways_in.iter().any(|gap| near_segment(*gap, a, b) < 1.0) {
                    continue;
                }
                let ended = street.walked(from, to);
                assert_eq!(
                    indoors(from),
                    indoors(ended),
                    "{}: from ({x}, {y}) toward {way} to {}",
                    street.named(house),
                    house.tile_of(ended)
                );
            }
        }
    }

    /// Where a body walks out of a house, in tiles from its corner: each
    /// doorway's middle, and the whole length of an open side, which has no
    /// jamb to stop a body sliding along the wall into it.
    fn ways_in(house: &House) -> Vec<Vec2> {
        house
            .plan
            .openings
            .iter()
            .filter(|o| {
                o.storey == 0 && o.gap.walked() && !house.plan.in_room(0, o.tile + o.side.out())
            })
            .flat_map(|o| {
                let edge = Edge::of(0, o.tile, o.side);
                let [a, b] = edge.ends().map(|end| end.as_vec2());
                match o.gap {
                    Gap::Open | Gap::Arch | Gap::GreatArch => {
                        (0..=10).map(|k| a.lerp(b, k as f32 / 10.0)).collect()
                    }
                    _ => vec![edge.middle()],
                }
            })
            .collect()
    }

    fn near_segment(point: Vec2, a: Vec2, b: Vec2) -> f32 {
        let along = ((point - a).dot(b - a) / (b - a).length_squared()).clamp(0.0, 1.0);
        point.distance(a.lerp(b, along))
    }

    /// A house's way in, in tiles from its corner: the middle of the tile
    /// out from its entrance, and a little inside it. No further out: in a
    /// city a door may open onto an alley a tile wide.
    fn doorstep(house: &House) -> (Vec2, Vec2) {
        let door = house.plan.entrance().expect("a house with no way in");
        let middle = door.tile.as_vec2() + Vec2::splat(0.5);
        let out = door.side.out().as_vec2();
        (middle + out, middle - out * 0.3)
    }

    #[test]
    fn the_door_lets_a_body_in_and_out() {
        for street in Street::both() {
            for (house, _) in street.each() {
                let (step, within) = doorstep(house);
                let out_front = at(house, step.x, step.y);
                let in_room = at(house, within.x, within.y);
                let entered = street.walked(out_front, in_room);
                let name = street.named(house);
                let local = |at: Vec2| (at - house.origin()) / TILE;
                assert!(
                    entered.distance(in_room) < 0.5,
                    "{name}: in to {}",
                    local(entered)
                );
                assert_eq!(street.houses.inside(entered), Some(house.id));
                let left = street.walked(in_room, out_front);
                assert!(
                    left.distance(out_front) < 0.5,
                    "{name}: out to {}",
                    local(left)
                );
                assert_eq!(street.houses.inside(left), None);
                // A little off the doorway's middle still finds its way
                // through, sliding along the jamb.
                let door = house.plan.entrance().unwrap();
                let aside = door.side.out().perp().as_vec2() * 0.3;
                let (step, within) = (step + aside, within + aside);
                let aslant =
                    street.walked(at(house, step.x, step.y), at(house, within.x, within.y));
                assert_eq!(street.houses.inside(aslant), Some(house.id), "{}", house.id);
            }
        }
    }

    #[test]
    fn no_wall_is_stepped_over_at_a_slow_frame() {
        for street in Street::both() {
            for (house, _, written, facing) in street.built_as("cottage") {
                let outside = at_turned(house, written, facing, 0.5, -0.4);
                // A tenth of a second at a run, in one go.
                let run = turn_vec(Vec2::Y, facing) * 9.0;
                let (ended, _) = street.through(outside, outside + run, Storey::GROUND);
                assert!(!house.room().holds(ended), "{ended}");
            }
        }
    }

    #[test]
    fn a_beast_is_kept_off_the_whole_house() {
        for street in Street::both() {
            for (house, _, written, facing) in street.built_as("cottage") {
                let door = written.door().x as f32 + 0.5;
                let doorway = at_turned(house, written, facing, door, 0.3);
                assert!(!house.room().holds(street.houses.keep_out(doorway, 5.0)));
                let field = at_turned(house, written, facing, -3.0, -3.0);
                if !street.packed {
                    assert_eq!(street.houses.keep_out(field, 5.0), field);
                }
            }
        }
    }

    #[test]
    fn nothing_grows_in_or_against_a_house() {
        for house in houses() {
            let size = house.plan.size();
            for y in -1..=size.y {
                for x in -1..=size.x {
                    let tile = house.corner + IVec2::new(x, y);
                    assert!(covers(tile), "{tile}");
                    assert!(crate::props::stone_at(tile).is_none(), "{tile}");
                }
            }
        }
        let house = built_as("cottage");
        let size = house.plan.size();
        assert!(!covers(house.corner + IVec2::new(-2, 0)));
        assert!(!covers(house.corner + size + IVec2::ONE));
    }

    #[test]
    fn every_house_stands_on_open_level_dry_ground() {
        for house in houses().filter(|house| !a_dock_tower(house)) {
            let level = crate::height::height(house.corner);
            let size = house.plan.size();
            // Its footprint and the door's step, and a tile round.
            for y in -2..=size.y + 1 {
                for x in -2..=size.x + 1 {
                    let tile = house.corner + IVec2::new(x, y);
                    let middle = tile.as_vec2() + Vec2::splat(0.5);
                    assert!(crate::height::walkable(tile), "{tile}");
                    assert!(!crate::height::is_face(tile), "{tile}");
                    assert!(!crate::height::is_lip(tile), "{tile}");
                    assert_eq!(crate::height::height(tile), level, "{tile}");
                    for corner in [IVec2::ZERO, IVec2::X, IVec2::Y, IVec2::ONE] {
                        assert!(!crate::is_water(tile + corner), "{tile}");
                        assert!(!crate::terrain::is_damp(tile + corner), "{tile}");
                    }
                    assert_eq!(crate::settle::road_at(middle), 0.0, "{tile}");
                    assert!(!crate::settle::under_gate(middle), "{tile}");
                }
            }
            // Clear of every tower and its worn ground.
            let middle = house.room().low.lerp(house.room().high, 0.5);
            for dock in crate::transport::airship::docks() {
                assert!(middle.distance(dock.stands) > 12.0 * TILE);
            }
        }
    }

    #[test]
    /// Two houses stand a walkable tile apart at the least, or wall to wall
    /// in one terrace, and never in each other.
    fn no_two_houses_crowd_each_other() {
        let all: Vec<(House, Option<&String>)> = houses()
            .zip(crate::settlement::standing())
            .map(|(house, standing)| (house, standing.lot.terrace.as_ref()))
            .collect();
        for (i, (a, a_row)) in all.iter().enumerate() {
            for (b, b_row) in &all[i + 1..] {
                let (a_high, b_high) = (a.corner + a.plan.size(), b.corner + b.plan.size());
                let touching = a_high.cmple(b.corner).any() || b_high.cmple(a.corner).any();
                let apart = a_high.cmplt(b.corner).any() || b_high.cmplt(a.corner).any();
                let terraced = a_row.is_some() && a_row == b_row;
                assert!(apart || (terraced && touching), "{} and {}", a.id, b.id);
            }
        }
    }

    #[test]
    fn the_ground_in_and_round_a_house_is_bare() {
        let house = built_as("cottage");
        let middle = house.corner + house.plan.size() / 2;
        assert!(crate::is_dirt(middle));
        assert!(crate::is_dirt(house.corner + IVec2::new(1, -1)));
        let west = house.corner - IVec2::new(8, 0);
        assert_eq!(super::super::worn(west), 0.0);
    }

    /// Whether `tile` is under a stair of any house on `street`, where the
    /// ground's router walks a dead end the walk rule turns into a climb: a
    /// terrace's next house's too.
    fn under_a_stair(street: &Street, tile: IVec2) -> bool {
        street.each().any(|(house, _)| {
            house
                .plan
                .stairs
                .iter()
                .any(|stair| stair.from == 0 && stair.holds(tile - house.corner))
        })
    }

    /// Every bound filed under each square it meets answers as a read
    /// through all of them did: bounds overlapping across a square's edge,
    /// one tile wide, on a corner, and below nought.
    #[test]
    fn filed_bounds_answer_as_read_through() {
        let mut near = Near::default();
        for bounds in [
            (IVec2::new(28, 28), IVec2::new(36, 36)),
            (IVec2::new(30, -5), IVec2::new(31, 40)),
            (IVec2::new(-40, -3), IVec2::new(-1, 2)),
            (IVec2::new(32, 32), IVec2::new(32, 32)),
            (IVec2::new(-33, -33), IVec2::new(-32, -32)),
            (IVec2::new(28, 28), IVec2::new(36, 36)),
        ] {
            near.push(bounds);
        }
        for y in -70..70 {
            for x in -70..70 {
                let tile = IVec2::new(x, y);
                assert_eq!(near.holds(tile), near.holds_read_through(tile), "{tile}");
            }
        }
    }

    /// What a router asks of everything built answers as it did with every
    /// bound read through: round baked towns, a port and a generated place,
    /// as the rows stand and after a swap, and walked by folk and by beasts.
    #[test]
    fn the_built_answers_as_read_through() {
        use crate::estate::{LotRef, Stand, Swap, Town};
        fn alike(built: &Built, low: IVec2, high: IVec2) {
            let ask = |tile: IVec2| {
                let mut asked = vec![
                    u8::from(built.near(tile)),
                    built.at(tile),
                    u8::from(built.beside(tile)),
                ];
                for walker in [Walker::Folk, Walker::Beast] {
                    asked.push(u8::from(built.open(tile, walker)));
                    for way in [
                        IVec2::X,
                        IVec2::Y,
                        IVec2::NEG_X,
                        IVec2::NEG_Y,
                        IVec2::ONE,
                        IVec2::NEG_ONE,
                        IVec2::new(1, -1),
                        IVec2::new(-1, 1),
                    ] {
                        let lets = built.lets(tile, way, walker);
                        assert_eq!(lets, built.lets_as_was(tile, way, walker), "{tile} {way}");
                        asked.push(u8::from(lets));
                    }
                }
                asked
            };
            for y in low.y..=high.y {
                for x in low.x..=high.x {
                    let tile = IVec2::new(x, y);
                    let filed = ask(tile);
                    let was = READ_THROUGH.replace(true);
                    let read = ask(tile);
                    READ_THROUGH.set(was);
                    assert_eq!(filed, read, "{tile}");
                }
            }
        }
        let bounds = |slug: &str| {
            let row = crate::settlement::settlements()
                .iter()
                .find(|row| row.slug == slug)
                .unwrap_or_else(|| panic!("{slug}"));
            (row.origin - IVec2::splat(6), row.origin + row.extent + 6)
        };
        estate::scoped(Estate::rows(), || {
            House::built(|built| {
                for slug in ["rareford", "rare-port", "long-field-village"] {
                    let (low, high) = bounds(slug);
                    alike(built, low, high);
                }
            });
        });
        let region = (0..8)
            .flat_map(|y| (0..8).map(move |x| IVec2::new(x, y)))
            .find_map(crate::generated::place)
            .expect("a generated place");
        let (low, high) = (
            region.row.origin - 6,
            region.row.origin + region.row.extent + 6,
        );
        alike(&generated_of(&region).built, low, high);
        House::built(|built| alike(built, low, high));
        let field = crate::settlement::settlements()
            .iter()
            .find(|settlement| settlement.slug == "long-field-village")
            .unwrap();
        let lot = LotRef {
            town: Town::Row(field.id),
            lot: 2,
        };
        let inn = Estate::rows().stand(lot).unwrap();
        estate::scoped(Estate::rows(), || {
            estate::change(Swap::Lot {
                lot,
                to: Some(Stand {
                    building: crate::settlement::RowId::of("bakery"),
                    ..inn
                }),
            });
            let (low, high) = bounds("long-field-village");
            House::built(|built| alike(built, low, high));
            let whole = Built::surveyed(None);
            alike(&whole, low, high);
            House::built(|built| {
                for y in low.y..=high.y {
                    for x in low.x..=high.x {
                        let tile = IVec2::new(x, y);
                        assert_eq!(built.near(tile), whole.near(tile), "{tile}");
                    }
                }
            });
        });
    }

    /// A swap raises the house it changed, and its terrace, again, and
    /// keeps every other house as the rows raised it; the router's survey is
    /// surveyed again where it touched and agrees with one of the whole.
    #[test]
    fn a_swap_raises_again_only_what_it_changed() {
        use crate::estate::{LotRef, Stand, Swap, Town};
        let field = crate::settlement::settlements()
            .iter()
            .find(|settlement| settlement.slug == "long-field-village")
            .unwrap();
        let lot = LotRef {
            town: Town::Row(field.id),
            lot: 2,
        };
        let inn = Estate::rows().stand(lot).unwrap();
        let rows: HashMap<u16, Arc<Raised>> = estate::scoped(Estate::rows(), || {
            raised(|all| {
                all.0
                    .iter()
                    .map(|(house, raised)| (house.id, raised.clone()))
                    .collect()
            })
        });
        estate::scoped(Estate::rows(), || {
            estate::change(Swap::Lot {
                lot,
                to: Some(Stand {
                    building: crate::settlement::RowId::of("bakery"),
                    ..inn
                }),
            });
            raised(|now| {
                for (house, raised) in &now.0 {
                    let was = &rows[&house.id];
                    assert_eq!(Arc::ptr_eq(raised, was), house.id != 2, "{}", house.id);
                }
            });
            let whole = Built::surveyed(None);
            House::built(|built| {
                let (low, high) = (
                    field.origin - IVec2::splat(4),
                    field.origin + field.extent + 4,
                );
                for y in low.y..=high.y {
                    for x in low.x..=high.x {
                        let tile = IVec2::new(x, y);
                        assert_eq!(built.at(tile), whole.at(tile), "{tile}");
                        assert_eq!(built.near(tile), whole.near(tile), "{tile}");
                    }
                }
            });
        });
    }

    #[test]
    fn the_router_reads_the_walls_the_walk_rule_walks_by() {
        for street in Street::both() {
            let built = street.built();
            for (house, _) in street.each() {
                routes_as_walked(&street, &built, house);
            }
        }
    }

    /// A step between `here` and `there` walked while the car whose shaft
    /// either is in waits at the bottom, its mouth open: a route has no
    /// clock, and opens a shaft as if its car were always down.
    fn walked(street: &Street, here: IVec2, there: IVec2) -> Vec2 {
        let middle = |tile: IVec2| (tile.as_vec2() + Vec2::splat(0.5)) * TILE;
        let car = super::super::all().find_map(|tower| {
            (0..super::super::CARS).find(|car| {
                tower.shaft(*car).holds(middle(here)) || tower.shaft(*car).holds(middle(there))
            })
        });
        let now = crate::WorldTime {
            elapsed: car.map_or(0.0, |car| {
                car as f64 * (super::super::CAR_WAITS + super::super::CAR_RIDES) + 1.0
            }),
        };
        street
            .walked_at(middle(here), Storey::GROUND, middle(there), now)
            .0
    }

    /// Whether `house` is a dock tower's own: the tower, not a house the
    /// tower must stand clear of.
    fn a_dock_tower(house: &House) -> bool {
        let middle = house.room().low.lerp(house.room().high, 0.5);
        super::super::all().any(|tower| tower.core().holds(middle))
    }

    fn routes_as_walked(street: &Street, built: &Built, house: &House) {
        let middle = |tile: IVec2| (tile.as_vec2() + Vec2::splat(0.5)) * TILE;
        let size = house.plan.size();
        let mut walled = 0;
        for y in -2..=size.y + 1 {
            for x in -2..=size.x + 1 {
                let here = house.corner + IVec2::new(x, y);
                if !built.open(here, Walker::Folk) || under_a_stair(street, here) {
                    continue;
                }
                for way in [IVec2::X, IVec2::NEG_X, IVec2::Y, IVec2::NEG_Y] {
                    let reached =
                        walked(street, here, here + way).distance(middle(here + way)) < 0.5;
                    let lets = built.lets(here, way, Walker::Folk);
                    assert_eq!(lets, reached, "{}: {here} toward {way}", house.id);
                    walled += usize::from(!lets);
                }
                for way in [
                    IVec2::ONE,
                    IVec2::NEG_ONE,
                    IVec2::new(1, -1),
                    IVec2::new(-1, 1),
                ] {
                    if built.lets(here, way, Walker::Folk) && !under_a_stair(street, here + way) {
                        let ended = walked(street, here, here + way);
                        assert!(
                            ended.distance(middle(here + way)) < 0.5,
                            "{}: {here} toward {way}",
                            house.id
                        );
                    }
                }
            }
        }
        assert!(walled > 20, "only {walled} steps were walled");
    }

    /// Round a settlement's fences, wells and stalls the router and the walk
    /// rule agree as they do round a house's walls.
    #[test]
    fn the_router_reads_the_fences_the_walk_rule_walks_by() {
        let street = Street::world();
        let built = Built::survey();
        let middle = |tile: IVec2| (tile.as_vec2() + Vec2::splat(0.5)) * TILE;
        let mut near: Vec<IVec2> = super::super::laid(|laid| {
            laid.areas
                .iter()
                .flatten()
                .flat_map(|area| {
                    let (low, high) = (world_to_tile(area.low), world_to_tile(area.high));
                    (low.y - 1..=high.y + 1)
                        .flat_map(move |y| (low.x - 1..=high.x + 1).map(move |x| IVec2::new(x, y)))
                })
                .collect()
        });
        near.sort_by_key(|tile| (tile.y, tile.x));
        near.dedup();
        assert!(
            near.len() > 100,
            "only {} tiles by anything laid",
            near.len()
        );
        let mut walled = 0;
        for here in near {
            if !built.open(here, Walker::Folk) || inside(middle(here)).is_some() {
                continue;
            }
            for way in [IVec2::X, IVec2::NEG_X, IVec2::Y, IVec2::NEG_Y] {
                if inside(middle(here + way)).is_some() {
                    continue;
                }
                let reached = walked(&street, here, here + way).distance(middle(here + way)) < 0.5;
                let lets = built.lets(here, way, Walker::Folk);
                assert_eq!(lets, reached, "{here} toward {way}");
                walled += usize::from(!lets);
            }
        }
        assert!(walled > 40, "only {walled} steps were fenced");
    }

    #[test]
    fn a_beast_is_routed_off_the_whole_house() {
        for street in Street::both() {
            let built = street.built();
            for (house, ..) in street.built_as("cottage") {
                let size = house.plan.size();
                for y in 0..size.y {
                    for x in 0..size.x {
                        let tile = house.corner + IVec2::new(x, y);
                        assert!(!built.open(tile, Walker::Beast), "{tile}");
                    }
                }
                let door = house.plan.entrance().unwrap();
                let doorstep = house.corner + door.tile + door.side.out();
                let way_in = -door.side.out();
                assert!(built.open(doorstep, Walker::Beast));
                assert!(!built.lets(doorstep, way_in, Walker::Beast));
                assert!(built.lets(doorstep, way_in, Walker::Folk));
            }
        }
    }

    #[test]
    fn a_towers_house_and_its_shafts_are_shut_to_beasts() {
        let built = Built::survey();
        let tower = super::super::all().next().unwrap();
        let core = world_to_tile(tower.stands);
        // Its inside is a house's, walked by folk and kept from beasts.
        assert!(built.open(core, Walker::Folk));
        assert!(!built.open(core, Walker::Beast));
        for car in 0..super::super::CARS {
            let shaft = world_to_tile(tower.car_of(car));
            assert!(built.open(shaft, Walker::Folk));
            assert!(!built.open(shaft, Walker::Beast));
        }
        let west = world_to_tile(tower.core_rect().0) - IVec2::X * 2;
        assert!(built.open(IVec2::new(west.x, core.y), Walker::Beast));
    }

    #[test]
    fn inside_is_the_room_and_only_it() {
        for street in Street::both() {
            for (house, _, written, facing) in street.built_as("cottage") {
                let at = |x: f32, y: f32| at_turned(house, written, facing, x, y);
                assert_eq!(street.houses.inside(at(1.5, 1.5)), Some(house.id));
                assert_eq!(street.houses.inside(at(1.5, -0.5)), None);
                let east = written.size().x as f32 + 0.5;
                assert_eq!(street.houses.inside(at(east, 1.5)), None);
            }
        }
    }

    /// The plan as written: rooms that do not overlap, every stair coming
    /// out onto floor with a way onto its foot, windows in outer walls and
    /// doors out only on the ground.
    #[test]
    fn every_plan_is_built_as_it_could_stand() {
        for street in Street::both() {
            for (house, _) in street.each() {
                could_stand(house.plan);
            }
        }
    }

    fn could_stand(plan: &Plan) {
        for stair in plan.stairs {
            for head in stair.landings() {
                assert!(
                    plan.floored(stair.from + 1, head),
                    "{stair:?} heads onto nothing"
                );
            }
            assert!(!mouths(plan, *stair).is_empty(), "{stair:?} has no foot");
            for tile in stair.tiles() {
                assert!(plan.in_room(stair.from, tile), "{stair:?}");
            }
        }
        for opening in plan.openings {
            let beyond = opening.tile + opening.side.out();
            assert!(plan.in_room(opening.storey, opening.tile), "{opening:?}");
            match plan.in_room(opening.storey, beyond) {
                true => {
                    assert!(
                        plan.parted(opening.storey, opening.tile, opening.side),
                        "{opening:?} is in the middle of a room"
                    );
                    assert!(opening.gap.walked(), "{opening:?} looks into a room");
                    assert!(!opening.onto_walk, "{opening:?} is onto no walk");
                }
                false => assert!(
                    !opening.gap.walked()
                        || opening.storey == 0
                        || opening.onto_walk
                        || opening.onto_dock,
                    "{opening:?} is a door onto air"
                ),
            }
            // An arcade stands in runs of three.
            if opening.gap == Gap::Arch {
                let along = opening.side.out().perp().abs();
                let run = |way: IVec2| {
                    (1..)
                        .take_while(|k| {
                            plan.opening(opening.storey, opening.tile + way * *k, opening.side)
                                == Some(Gap::Arch)
                        })
                        .count()
                };
                let (before, after) = (run(-along), run(along));
                assert_eq!((before + 1 + after) % 3, 0, "{opening:?}");
            }
            if opening.onto_walk {
                assert_eq!(opening.gap, Gap::Door, "{opening:?}");
                assert!(opening.storey > 0, "{opening:?} is on the ground");
            }
            if opening.onto_dock {
                assert_eq!(opening.gap, Gap::Open, "{opening:?}");
                assert_eq!(
                    opening.storey + 1,
                    plan.storeys(),
                    "{opening:?} is below the top"
                );
            }
            // A leaf of a double door has its partner beside it.
            if opening.gap == Gap::DoubleDoor {
                let along = opening.side.out().perp();
                let partners = [opening.tile + along, opening.tile - along]
                    .into_iter()
                    .filter(|tile| {
                        plan.opening(opening.storey, *tile, opening.side) == Some(Gap::DoubleDoor)
                    })
                    .count();
                assert_eq!(partners, 1, "{opening:?}");
            }
        }
        for (i, room) in plan.rooms.iter().enumerate() {
            for tile in room.tiles() {
                assert!(plan.in_room(0, tile), "{room:?} overhangs the ground");
                for storey in room.storey..room.storey + room.height {
                    assert_eq!(
                        plan.room_of(storey, tile),
                        Some(i),
                        "{room:?} overlaps another at {tile} on {storey}"
                    );
                }
            }
            // A walk is open to the sky, so no roof but a spire stands on it.
            if room.purpose == Purpose::Walk {
                assert_eq!(room.storey + room.height, plan.storeys(), "{room:?}");
                assert_ne!(plan.cover, Cover::Gable, "{room:?} is under a roof");
            }
        }
        for stair in plan.stairs {
            for (top, head) in stair.tops().zip(stair.landings()) {
                assert!(
                    !plan.parted(stair.from + 1, top, stair.climbs),
                    "{stair:?} heads into a wall"
                );
                assert!(plan.in_room(stair.from + 1, head));
            }
        }
    }

    #[test]
    fn the_townhouse_is_floored_all_but_its_stairwell_and_railed_round_it() {
        for street in Street::both() {
            for (house, raised, ..) in street.built_as("townhouse") {
                let size = house.plan.size();
                let well = house.plan.stairs[0].tiles().count();
                let upstairs = (size.x * size.y) as usize - well;
                assert_eq!(raised.floored[1].len(), upstairs);
                let lofts = raised
                    .pieces
                    .iter()
                    .filter(|(p, l)| p.piece == "floor_up" && l.storey == 1)
                    .count();
                assert_eq!(lofts, upstairs);
                let rails: Vec<Edge> = raised
                    .edges
                    .iter()
                    .filter(|(_, fill)| *fill == Fill::Rail)
                    .map(|(edge, _)| *edge)
                    .collect();
                // Across its foot end only: the well fills the hall between
                // the two bedrooms' walls.
                let stair = house.plan.stairs[0];
                let across: Vec<Edge> = stair
                    .feet()
                    .map(|foot| Edge::of(1, foot, stair.climbs.opposite()))
                    .collect();
                assert_eq!(rails.len(), across.len(), "{rails:?}");
                assert!(across.iter().all(|edge| rails.contains(edge)), "{rails:?}");
                let treads = raised
                    .pieces
                    .iter()
                    .filter(|(p, _)| p.piece.starts_with("stair_"))
                    .count();
                assert_eq!(treads, stair.tiles().count());
                let heads: Vec<Vec2> = raised
                    .pieces
                    .iter()
                    .filter(|(p, l)| l.part == Part::Stub && l.storey == 0 && p.piece == "floor_up")
                    .map(|(p, _)| {
                        assert_eq!(p.up, STOREY, "{p:?}");
                        p.at
                    })
                    .collect();
                let landings: Vec<Vec2> = stair
                    .landings()
                    .map(|tile| tile.as_vec2() + Vec2::splat(0.5))
                    .collect();
                assert_eq!(heads, landings);
            }
        }
    }

    /// The tiles a body on `storey` walks from `from` to `to` by, the first
    /// left out: the fewest steps over free floor and through no wall, as
    /// the ground's router would lay them.
    fn route(house: &House, raised: &Raised, storey: u8, from: IVec2, to: IVec2) -> Vec<IVec2> {
        let mut came: HashMap<IVec2, IVec2> = HashMap::from([(from, from)]);
        let mut edge = std::collections::VecDeque::from([from]);
        while let Some(tile) = edge.pop_front() {
            if tile == to {
                break;
            }
            for side in Side::ALL {
                let next = tile + side.out();
                if !came.contains_key(&next)
                    && (next == to || free(house, storey, next))
                    && raised.passes(storey, tile, next)
                {
                    came.insert(next, tile);
                    edge.push_back(next);
                }
            }
        }
        let mut way = vec![to];
        while let Some(&back) = came.get(way.last().unwrap()) {
            if back == from {
                break;
            }
            way.push(back);
        }
        assert!(
            came.contains_key(&to),
            "{}: no way from {from} to {to}",
            house.id
        );
        way.reverse();
        way
    }

    /// A house's way up: in at the door, round to the tile before the
    /// stair's foot, up it and out onto the upper floor; the marks to walk
    /// at, straight, one after another.
    fn way_up(house: &House, raised: &Raised) -> (Vec2, Vec<Vec2>, [Vec2; 2]) {
        let (step, within) = doorstep(house);
        let stair = house.plan.stairs[0];
        let middle = |tile: IVec2| house.middle_of(tile);
        let before = stair.foot - stair.climbs.out();
        let inside = house.plan.entrance().unwrap().tile;
        let mut ground = vec![at(house, within.x, within.y)];
        ground.extend(
            route(house, raised, 0, inside, before)
                .into_iter()
                .map(middle),
        );
        let head = stair.landings().next().unwrap();
        (
            at(house, step.x, step.y),
            ground,
            [middle(stair.foot), middle(head)],
        )
    }

    #[test]
    fn a_door_and_a_stair_mouth_say_which_way_is_in() {
        let street = Street::turned();
        let (mut doors, mut stairs) = (0, 0);
        for (house, raised) in street.each() {
            let named = street.named(house);
            let entrance = house.plan.entrance().filter(|way| way.gap.door());
            if let Some(way) = entrance {
                let inward = -way.side.out().as_vec2();
                for tile in [way.tile, way.tile + way.side.out()] {
                    let at = house.middle_of(tile);
                    assert_eq!(street.houses.inward_at(at), Some(inward), "{named}");
                }
                doors += 1;
            }
            let Some(ramp) = raised.ramps.iter().find(|ramp| ramp.from == 0) else {
                continue;
            };
            let by_a_door = house.plan.ways_out().any(|way| {
                let tile = house.tile_of(ramp.mouth);
                way.gap.door() && (tile == way.tile || tile == way.tile + way.side.out())
            });
            if by_a_door || ramp.feet.holds(ramp.mouth) {
                continue;
            }
            let inward = street.houses.inward_at(ramp.mouth).expect(&named);
            assert!(
                ramp.feet.holds(ramp.mouth + inward * TILE_SIZE as f32),
                "{named}: {inward} from the mouth is not onto the stair"
            );
            stairs += 1;
        }
        assert!(doors > 0 && stairs > 0, "{doors} doors, {stairs} stairs");
        assert_eq!(street.houses.inward_at(Vec2::ZERO), None);
    }

    #[test]
    fn a_body_climbs_the_stair_and_comes_down_it() {
        for street in Street::both() {
            for (house, raised) in street.each() {
                if !house.plan.stairs.is_empty() {
                    climbs_and_comes_down(&street, house, raised);
                }
            }
        }
    }

    fn climbs_and_comes_down(street: &Street, house: &House, raised: &Raised) {
        let (door, ground, [foot, head]) = way_up(house, raised);
        let (mut here, mut storey) = (door, Storey::GROUND);
        let on_a_stair = |at: Vec2, storey: Storey| street.houses.on_a_stair(at, storey);
        let mut was = street.elevation(here, storey);
        let mut climbed = false;
        for goal in ground.iter().copied().chain([foot, head]) {
            for _ in 0..200 {
                let by = (goal - here).clamp_length_max(2.0);
                let (next, on) = street.through(here, here + by, storey);
                let height = street.elevation(next, on);
                // Onto the first tread from its side is a step; every other is
                // a slope, and the top is the floor above to the hair.
                let rise = (height - was).abs();
                assert!(rise < 0.6, "{}: jumped {rise} at {next}", house.id);
                if climbed {
                    assert!(rise < 0.2, "{}: jumped {rise} at {next}", house.id);
                }
                climbed |= on_a_stair(next, on);
                if on != storey {
                    assert!(
                        !on_a_stair(next, on),
                        "changed storey on the stair at {next}"
                    );
                }
                (here, storey, was) = (next, on, height);
            }
        }
        assert!(
            here.distance(head) < 0.5,
            "{}: stood at {here}",
            street.named(house)
        );
        assert_eq!(storey, Storey(1));
        assert_eq!(street.elevation(here, storey), STOREY);
        // And down: the storey is the ground's only once off the bottom.
        for goal in [foot]
            .into_iter()
            .chain(ground.iter().rev().copied())
            .chain([door])
        {
            (here, storey) = street.walked_on(here, storey, goal);
            if goal == foot {
                assert_eq!(storey, Storey(1), "left the stair at the top");
                assert!(on_a_stair(here, storey));
            }
        }
        assert!(
            here.distance(door) < 0.5,
            "{}: stood at {}",
            street.named(house),
            (here - house.origin()) / TILE
        );
        assert_eq!(storey, Storey::GROUND);
    }

    #[test]
    fn nobody_upstairs_steps_off_the_floor() {
        for street in Street::both() {
            for (house, raised) in street.each() {
                if house.plan.storeys() > 1 {
                    stays_on_the_floor(&street, house, raised);
                }
            }
        }
    }

    fn stays_on_the_floor(street: &Street, house: &House, raised: &Raised) {
        let ways = [
            Vec2::X,
            Vec2::NEG_X,
            Vec2::Y,
            Vec2::NEG_Y,
            Vec2::ONE,
            Vec2::NEG_ONE,
            Vec2::new(1.0, -1.0),
            Vec2::new(-1.0, 1.0),
        ];
        let furnished: Vec<IVec2> = house
            .plan
            .furnish
            .iter()
            .filter(|f| f.storey == 1 && footprint(f.piece).is_some())
            .map(|f| f.tile)
            .collect();
        let solid = &raised.solid[1];
        for tile in raised.floored[1]
            .iter()
            .filter(|tile| !furnished.contains(tile))
        {
            if solid
                .iter()
                .any(|area| area.grown(FEET).holds(house.middle_of(*tile)))
            {
                continue;
            }
            let from = house.middle_of(*tile);
            if street.houses.on_a_stair(from, Storey(1)) {
                continue;
            }
            for way in ways {
                let (ended, storey) = street.walked_on(from, Storey(1), from + way * 3.0 * TILE);
                let still = raised.floored(1, house.tile_of(ended));
                let on_stair = street.houses.on_a_stair(ended, storey);
                assert!(still || on_stair, "{tile} toward {way} ended at {ended}");
                assert!(
                    house.room().holds(ended),
                    "{tile} toward {way} left the house"
                );
                if on_stair {
                    assert_eq!(
                        storey,
                        Storey(1),
                        "{}: {tile} toward {way}",
                        street.named(house)
                    );
                }
            }
        }
    }

    #[test]
    fn on_the_ground_nobody_walks_under_the_stair_or_up_its_side() {
        for street in Street::both() {
            for (house, _, written, facing) in street.built_as("townhouse") {
                let at = |x: f32, y: f32| at_turned(house, written, facing, x, y);
                for from in [at(4.5, 2.5), at(4.5, 3.5), at(5.5, 4.5)] {
                    for to in [at(5.5, 2.5), at(5.5, 3.5)] {
                        let (ended, storey) = street.walked_on(from, Storey::GROUND, to);
                        assert!(
                            !street.houses.on_a_stair(ended, storey),
                            "{from} reached {ended}"
                        );
                        assert_eq!(storey, Storey::GROUND);
                    }
                }
            }
        }
    }

    #[test]
    fn a_body_stranded_upstairs_comes_down() {
        for street in Street::both() {
            for (house, _, written, facing) in street.built_as("townhouse") {
                let at = |x: f32, y: f32| at_turned(house, written, facing, x, y);
                let standing = |at: Vec2, storey: Storey| street.houses.standing(at, storey);
                // Over the stairwell two storeys up, nothing holds it but the
                // ground.
                let well = at(5.5, 1.5);
                assert_eq!(standing(well, Storey(2)), Some(Storey::GROUND));
                assert_eq!(standing(well, Storey(1)), Some(Storey(1)), "on the stair");
                let floor = at(1.5, 1.5);
                assert_eq!(standing(floor, Storey(1)), Some(Storey(1)));
                assert_eq!(standing(floor, Storey(3)), Some(Storey(1)));
                // Out of the house, nothing is upstairs.
                let outside = at(-2.0, 1.5);
                if street.houses.inside(outside).is_some() {
                    continue;
                }
                assert_eq!(standing(outside, Storey(1)), None);
                if street.world {
                    assert_eq!(super::super::stands_on(outside, Storey(1)), Storey::GROUND);
                }
            }
        }
    }

    #[test]
    fn a_floor_is_between_two_storeys_and_a_stair_is_not() {
        let (house, written, facing) = facing("townhouse");
        let at = |house: &House, x: f32, y: f32| at_turned(house, written, facing, x, y);
        let now = crate::WorldTime::default();
        let below = at(&house, 1.5, 1.5);
        let above = at(&house, 1.5, 1.6);
        assert_eq!(
            super::super::apart_on(below, Storey::GROUND, above, Storey(1), now),
            f32::INFINITY
        );
        let tread = at(&house, 5.5, 1.5);
        let beside = at(&house, 4.5, 1.5);
        let gap = super::super::apart_on(tread, Storey::GROUND, beside, Storey(1), now);
        assert!(gap.is_finite() && gap > beside.distance(tread), "{gap}");
        assert_eq!(
            super::super::apart_on(below, Storey(1), above, Storey(1), now),
            below.distance(above)
        );
    }

    #[test]
    fn a_follower_is_shown_up_the_stair_and_down_it() {
        for street in Street::both() {
            for (house, raised, written, facing) in street.built_as("townhouse") {
                shown_up_and_down(&street, house, raised, written, facing);
            }
        }
    }

    fn shown_up_and_down(
        street: &Street,
        house: &House,
        raised: &Raised,
        written: &Plan,
        facing: Side,
    ) {
        let at = |x: f32, y: f32| at_turned(house, written, facing, x, y);
        let way = |from, storey, goal, leader, leads_on| {
            street.houses.way(from, storey, goal, leader, leads_on)
        };
        let ramp = &raised.ramps[0];
        let upstairs = at(1.5, 2.5);
        let downstairs = at(1.5, 1.5);
        // Below, to the stair's foot; on it, to its head; above, to the leader.
        assert_eq!(
            way(downstairs, Storey::GROUND, upstairs, upstairs, Storey(1)),
            Some(ramp.foot)
        );
        assert_eq!(
            way(ramp.foot, Storey::GROUND, upstairs, upstairs, Storey(1)),
            Some(ramp.head)
        );
        // A corner of the bedroom's first tile, which way it was turned.
        let place = at(1.0, 2.0);
        let beside = at(2.5, 1.5);
        assert_eq!(
            way(beside, Storey(1), place, upstairs, Storey(1)),
            Some(place)
        );
        // From the stair's head, out of the landing by the bedroom's door
        // rather than through its wall.
        let round = way(ramp.head, Storey(1), place, upstairs, Storey(1)).unwrap();
        let landing = house.plan.room_of(1, house.tile_of(ramp.head));
        assert!(raised.floored(1, house.tile_of(round)), "{round}");
        assert_eq!(
            house.plan.room_of(1, house.tile_of(round)),
            landing,
            "{round}"
        );
        // A place over the stairwell is no place: drawn back toward the
        // leader until it is on their floor.
        let well = at(5.5, 0.5);
        let over = at(5.5, 1.5);
        let drawn = way(well, Storey(1), over, well, Storey(1)).unwrap();
        assert!(raised.floored(1, house.tile_of(drawn)), "{drawn}");
        assert!(drawn.distance(well) < over.distance(well), "{drawn}");
        // Down: out of the bedroom by its door, to the head, onto the top
        // tread, down to the foot and out.
        let out = way(upstairs, Storey(1), downstairs, downstairs, Storey::GROUND).unwrap();
        let step = house.tile_of(out) - house.tile_of(upstairs);
        assert_eq!(step.abs().element_sum(), 1, "{out}");
        let landing = at(5.5, 5.5);
        assert_eq!(
            way(landing, Storey(1), downstairs, downstairs, Storey::GROUND),
            Some(ramp.head)
        );
        assert_eq!(
            way(ramp.head, Storey(1), downstairs, downstairs, Storey::GROUND),
            Some(ramp.top)
        );
        assert_eq!(
            way(ramp.top, Storey(1), downstairs, downstairs, Storey::GROUND),
            Some(ramp.foot)
        );
        assert_eq!(
            way(ramp.foot, Storey(1), downstairs, downstairs, Storey::GROUND),
            Some(ramp.mouth)
        );
        // Outside, the leader up: to the stair, by the door.
        let field = at(written.size().x as f32 + 1.5, 1.5);
        if street.houses.inside(field).is_some() {
            // A terrace's next house, not a field.
            return;
        }
        assert_eq!(
            way(field, Storey::GROUND, upstairs, upstairs, Storey(1)),
            Some(ramp.foot)
        );
        // Nothing between them, nothing to say.
        assert_eq!(
            way(downstairs, Storey::GROUND, field, field, Storey::GROUND),
            None
        );
    }

    /// A follower walked by the way it is shown, straight at each mark as a
    /// body upstairs is, gets from inside the door to its leader's side in
    /// every room upstairs, and back down.
    #[test]
    fn a_follower_gets_upstairs_by_the_marks() {
        for street in Street::both() {
            for (house, raised) in street.each() {
                if house.plan.storeys() > 1 {
                    follows_by_the_marks(&street, house, raised);
                }
            }
        }
    }

    fn follows_by_the_marks(street: &Street, house: &House, raised: &Raised) {
        let within = doorstep(house).1;
        let inside = at(house, within.x, within.y);
        let on_a_stair = |at: Vec2, storey: Storey| street.houses.on_a_stair(at, storey);
        // On the ground the router lays the way; here, the fewest steps to
        // wherever the marks point.
        let routed = |here: Vec2, storey: Storey, goal: Vec2| {
            if storey != Storey::GROUND
                || on_a_stair(here, storey)
                || !house.room().holds(goal)
                || house.tile_of(here) == house.tile_of(goal)
            {
                return goal;
            }
            let next = route(house, raised, 0, house.tile_of(here), house.tile_of(goal))[0];
            match next == house.tile_of(goal) {
                true => goal,
                false => house.middle_of(next),
            }
        };
        for room in house.plan.rooms.iter().filter(|room| room.storey == 1) {
            let tile = room
                .tiles()
                .find(|tile| free(house, 1, *tile))
                .expect("a room with no floor");
            let leader = house.middle_of(tile);
            let (mut here, mut storey) = (inside, Storey::GROUND);
            for _ in 0..1200 {
                let goal = street
                    .houses
                    .way(here, storey, leader, leader, Storey(1))
                    .unwrap_or(leader);
                let goal = routed(here, storey, goal);
                let by = (goal - here).clamp_length_max(2.0);
                (here, storey) = street.through(here, here + by, storey);
            }
            assert_eq!(storey, Storey(1), "{}: {room:?}", house.id);
            assert!(
                here.distance(leader) < 2.0,
                "{}: {room:?}: stood at {here}",
                street.named(house)
            );
            for _ in 0..1200 {
                let goal = street
                    .houses
                    .way(here, storey, inside, inside, Storey::GROUND)
                    .unwrap_or(inside);
                let goal = routed(here, storey, goal);
                let by = (goal - here).clamp_length_max(2.0);
                (here, storey) = street.through(here, here + by, storey);
            }
            assert_eq!(storey, Storey::GROUND, "{}: {room:?}", house.id);
            assert!(
                raised.floored(0, house.tile_of(here)),
                "{}: {room:?}: came down to {here}",
                house.id
            );
        }
    }

    /// A follower starting from any free floor tile of either storey, its
    /// leader on the other, gets to them by the marks: not only from just
    /// inside the door, which is the one start the stair was ever walked from.
    #[test]
    fn a_follower_gets_up_or_down_from_anywhere() {
        for street in Street::both() {
            let tall: Vec<_> = street
                .each()
                .filter(|(house, _)| house.plan.storeys() > 1)
                .collect();
            // Shared out one house at a time: some take far longer than others.
            let next = std::sync::atomic::AtomicUsize::new(0);
            let hands = std::thread::available_parallelism().map_or(1, usize::from);
            std::thread::scope(|scope| {
                for _ in 0..hands.min(tall.len()) {
                    scope.spawn(|| {
                        while let Some((house, raised)) =
                            tall.get(next.fetch_add(1, std::sync::atomic::Ordering::Relaxed))
                        {
                            follows_from_anywhere(&street, house, raised);
                        }
                    });
                }
            });
        }
    }

    fn follows_from_anywhere(street: &Street, house: &House, raised: &Raised) {
        let within = doorstep(house).1;
        let downstairs = at(house, within.x, within.y);
        let Some(upstairs) = house
            .plan
            .rooms
            .iter()
            .filter(|room| room.storey == 1)
            .find_map(|room| room.tiles().find(|tile| free(house, 1, *tile)))
            .map(|tile| house.middle_of(tile))
        else {
            return;
        };
        let on_a_stair = |at: Vec2, storey: Storey| street.houses.on_a_stair(at, storey);
        let routed = |here: Vec2, storey: Storey, goal: Vec2| {
            if storey != Storey::GROUND
                || on_a_stair(here, storey)
                || !house.room().holds(goal)
                || house.tile_of(here) == house.tile_of(goal)
            {
                return goal;
            }
            let next = route(house, raised, 0, house.tile_of(here), house.tile_of(goal))[0];
            match next == house.tile_of(goal) {
                true => goal,
                false => house.middle_of(next),
            }
        };
        for (from_storey, leader, leads_on) in [
            (0_u8, upstairs, Storey(1)),
            (1_u8, downstairs, Storey::GROUND),
        ] {
            let starts: Vec<IVec2> = house
                .plan
                .rooms
                .iter()
                .filter(|room| room.storey == from_storey)
                .flat_map(|room| room.tiles())
                .filter(|tile| free(house, from_storey, *tile))
                .collect();
            for start in starts {
                let (mut here, mut storey) = (house.middle_of(start), Storey(from_storey));
                for _ in 0..1200 {
                    if storey == leads_on && here.distance(leader) < 2.0 {
                        break;
                    }
                    let goal = street
                        .houses
                        .way(here, storey, leader, leader, leads_on)
                        .unwrap_or(leader);
                    let goal = routed(here, storey, goal);
                    let by = (goal - here).clamp_length_max(2.0);
                    (here, storey) = street.through(here, here + by, storey);
                }
                assert_eq!(
                    storey,
                    leads_on,
                    "{}: from {start} on {from_storey}, stood at {here}",
                    street.named(house)
                );
                // Up, to the leader's side. Down, onto the floor: what is
                // left is the ground router's, and this test's stand-in for
                // it cannot start from a furnished tile, where a body comes
                // off a west-facing inn's stair beside the bench.
                assert!(
                    match leads_on == Storey::GROUND {
                        true => raised.floored(0, house.tile_of(here)),
                        false => here.distance(leader) < 2.0,
                    },
                    "{}: from {start} on {from_storey}, stood at {here}",
                    street.named(house)
                );
            }
        }
    }

    /// Whether `tile` of `storey` is floor nothing stands on: no furniture,
    /// no chimney breast, no stair.
    fn free(house: &House, storey: u8, tile: IVec2) -> bool {
        let plan = house.plan;
        let furnished = plan.furnish.iter().any(|f| {
            f.tile == tile && (f.storey == storey || (fire(f.piece) && f.storey < storey))
        });
        let stair = plan
            .stairs
            .iter()
            .any(|stair| stair.from == storey && stair.holds(tile));
        plan.floored(storey, tile) && !furnished && !stair
    }

    /// Whole tiles of floor a clearance takes: a tile is a metre.
    fn tiles(clear: f32) -> i32 {
        clear.ceil() as i32
    }

    #[test]
    fn every_room_has_the_floor_its_use_needs() {
        for street in Street::both() {
            for (house, _) in street.each() {
                for room in house.plan.rooms {
                    // Drawn wall middle to wall middle: half a wall each side
                    // is the walls'.
                    let clear = room.size.as_vec2() - Vec2::splat(WALL);
                    let (short, long) = room.purpose.least();
                    assert!(
                        clear.min_element() >= short && clear.max_element() >= long,
                        "{} {room:?} is {clear} clear, short of {short} by {long}",
                        house.id
                    );
                }
            }
        }
    }

    /// A flight takes its floor from the room it stands in and its well from
    /// the room above: what is left of each is still a room for its use,
    /// unless the row says why not.
    #[test]
    fn a_flight_leaves_its_rooms_the_floor_their_use_needs() {
        let mut short_of = Vec::new();
        for street in Street::both() {
            for (house, _) in street.each() {
                let plan = house.plan;
                for room in plan.rooms.iter().filter(|room| !room.cramped) {
                    let taken: Vec<IVec2> = plan
                        .stairs
                        .iter()
                        .filter(|stair| room.on(stair.from) || room.on(stair.from + 1))
                        .flat_map(|stair| stair.tiles())
                        .filter(|tile| room.holds(*tile))
                        .collect();
                    if taken.is_empty() {
                        continue;
                    }
                    let (short, long) = room.purpose.least();
                    let (short, long) = (tiles(short), tiles(long));
                    let clear = |low: IVec2, size: IVec2| {
                        (0..size.y).all(|y| {
                            (0..size.x).all(|x| {
                                let tile = low + IVec2::new(x, y);
                                room.holds(tile) && !taken.contains(&tile)
                            })
                        })
                    };
                    let fits = [IVec2::new(short, long), IVec2::new(long, short)]
                        .into_iter()
                        .any(|size| {
                            (0..room.size.y).any(|y| {
                                (0..room.size.x).any(|x| clear(room.low + IVec2::new(x, y), size))
                            })
                        });
                    if !fits {
                        short_of.push(format!(
                            "{} {room:?} keeps no {short}x{long}",
                            street.named(house)
                        ));
                    }
                }
            }
        }
        short_of.sort();
        short_of.dedup();
        assert!(
            short_of.is_empty(),
            "clear of a flight:\n{}",
            short_of.join("\n")
        );
    }

    #[test]
    fn every_door_has_clear_floor_either_side() {
        use crate::sizing::DOOR_CLEAR;
        for street in Street::both() {
            for (house, _) in street.each() {
                for door in house.plan.openings.iter().filter(|o| o.gap.walked()) {
                    for k in 0..tiles(DOOR_CLEAR) {
                        let within = door.tile - door.side.out() * k;
                        assert!(free(house, door.storey, within), "{door:?} at {within}");
                        let beyond = door.tile + door.side.out() * (k + 1);
                        let outside = !house.plan.in_room(door.storey, beyond);
                        assert!(
                            outside || free(house, door.storey, beyond),
                            "{door:?} at {beyond}"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn every_stair_has_a_clear_landing_at_its_foot_and_head() {
        use crate::sizing::LANDING;
        for street in Street::both() {
            for (house, _) in street.each() {
                for stair in house.plan.stairs {
                    for k in 1..=tiles(LANDING) {
                        for foot in stair.feet() {
                            let before = foot - stair.climbs.out() * k;
                            assert!(
                                free(house, stair.from, before),
                                "{} {stair:?} at {before}",
                                street.named(house)
                            );
                            assert!(!house.plan.parted(stair.from, before, stair.climbs));
                        }
                        for top in stair.tops() {
                            let after = top + stair.climbs.out() * k;
                            assert!(free(house, stair.from + 1, after), "{stair:?} at {after}");
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn furniture_leaves_a_walkway_and_room_to_use_it() {
        use crate::sizing::WALKWAY;
        assert_eq!(tiles(WALKWAY), 1, "a walkway is wider than a tile");
        for street in Street::both() {
            for (house, raised) in street.each() {
                room_to_use(&street.named(house), house, raised);
            }
        }
    }

    fn room_to_use(named: &str, house: &House, raised: &Raised) {
        use crate::sizing::{HEARTH_CLEAR, USE_CLEAR};
        let plan = house.plan;
        for storey in 0..plan.storeys() {
            // Every bit of free floor is walked to from the way in, round
            // the furniture and through the doors.
            let start = match storey {
                0 => plan.door(),
                _ => {
                    let stair = plan.stairs.iter().find(|s| s.from + 1 == storey).unwrap();
                    stair.landings().next().unwrap()
                }
            };
            let mut reached = vec![start];
            let mut edge = vec![start];
            while let Some(tile) = edge.pop() {
                for side in Side::ALL {
                    let next = tile + side.out();
                    if free(house, storey, next)
                        && raised.passes(storey, tile, next)
                        && !reached.contains(&next)
                    {
                        reached.push(next);
                        edge.push(next);
                    }
                }
            }
            for room in plan.rooms.iter().filter(|room| room.storey == storey) {
                for tile in room.tiles().filter(|tile| free(house, storey, *tile)) {
                    assert!(
                        reached.contains(&tile),
                        "{named}: {tile} on {storey} is shut in"
                    );
                }
            }
            // Each piece has a walkway's floor in front of it to use it
            // from, a bed beside it and a fire before it.
            let walked = |tile: IVec2| reached.contains(&tile);
            for piece in plan.furnish.iter().filter(|f| f.storey == storey) {
                let tile = piece.tile;
                let ok = match piece.piece {
                    "stool" => true,
                    p if fire(p) => {
                        let before = backs_onto(p).unwrap().opposite().out();
                        (1..=tiles(HEARTH_CLEAR)).all(|k| walked(tile + before * k))
                    }
                    p if p.starts_with("bed_") => {
                        let across = backs_onto(p).unwrap().out().perp();
                        (1..=tiles(USE_CLEAR))
                            .all(|k| walked(tile + across * k) || walked(tile - across * k))
                    }
                    _ => Side::ALL.into_iter().any(|side| {
                        (1..=tiles(USE_CLEAR)).all(|k| walked(tile + side.out() * k))
                            && raised.passes(storey, tile, tile + side.out())
                    }),
                };
                assert!(ok, "{}: {piece:?} has no room to be used", house.id);
            }
        }
    }

    #[test]
    fn a_bed_is_whole_and_against_a_wall_at_its_head() {
        for street in Street::both() {
            for (house, _) in street.each() {
                against_their_walls(house.plan, house.id);
            }
        }
    }

    fn against_their_walls(plan: &Plan, id: u16) {
        let against = |piece: &Furnish, wall: Side| {
            let beyond = piece.tile + wall.out();
            !plan.in_room(piece.storey, beyond) || plan.parted(piece.storey, piece.tile, wall)
        };
        for head in plan
            .furnish
            .iter()
            .filter(|f| f.piece.starts_with("bed_head_"))
        {
            let wall = backs_onto(head.piece).expect("a bed's head with no wall");
            let foot = head.tile + wall.opposite().out();
            let (_, feet) = backed("bed_foot_y").unwrap();
            assert!(
                plan.furnish.iter().any(|f| f.storey == head.storey
                    && f.tile == foot
                    && f.piece == feet[wall.slot()]),
                "{id}: {head:?} has no foot"
            );
            assert!(against(head, wall), "{id}: {head:?} is not against a wall");
        }
        // A fire stands against the wall its piece backs onto, and so does
        // every rack and altar.
        for piece in plan.furnish.iter() {
            let Some(wall) = backs_onto(piece.piece) else {
                continue;
            };
            if piece.piece.starts_with("pew_") || piece.piece.contains("_foot_") {
                continue;
            }
            assert!(against(piece, wall), "{id}: {piece:?} stands off its wall");
        }
    }

    /// What the village's rows say is what is raised: an open-fronted forge
    /// on posts over flags, a chapel's lancets and bellcote, a gable-fronted
    /// shop under a north-south ridge, roofs of their own stuff.
    #[test]
    fn the_village_is_raised_as_its_rows_say() {
        let has = |(_, raised): &(House, Raised), piece: &str, part: Option<Part>| {
            raised
                .pieces
                .iter()
                .any(|(p, l)| p.piece == piece && part.is_none_or(|part| l.part == part))
        };
        let smithy = written("smithy");
        assert!(has(&smithy, "open_post", Some(Part::Front)));
        assert!(has(&smithy, "open_x", Some(Part::Front)));
        assert!(has(&smithy, "floor_flag", None) && !has(&smithy, "floor_in", None));
        assert!(has(&smithy, "forge", None) && has(&smithy, "chimney", Some(Part::Roof)));
        assert_eq!(smithy.0.plan.entrance().map(|o| o.gap), Some(Gap::Open));
        let chapel = written("chapel");
        assert!(has(&chapel, "st_lancet_x", Some(Part::Front)));
        assert!(has(&chapel, "bellcote", Some(Part::Roof)));
        assert!(has(&chapel, "slate_cap_x", Some(Part::Roof)));
        let store = written("general-store");
        assert!(has(&store, "st_shop_x", Some(Part::Front)));
        assert!(has(&store, "clay_eave_w", Some(Part::Roof)));
        assert!(has(&store, "tf_gable_x_peak", Some(Part::Roof)));
        assert!(has(&store, "sign_store_x", Some(Part::Front)));
        let bakery = written("bakery");
        assert!(has(&bakery, "thatch_ridge_e", Some(Part::Roof)));
        assert!(has(&bakery, "oven", None) && has(&bakery, "chimney", Some(Part::Roof)));
        // A post is solid, as a wall's corner is.
        let post = smithy.0.origin() + Vec2::new(6.0, 0.0) * TILE;
        assert!(smithy.1.solid[0].iter().any(|area| area.holds(post)));
    }

    /// A generated house is drawn and walled from its own place's raise,
    /// found by its number.
    #[test]
    fn a_generated_house_is_raised_by_its_number() {
        let street = Street::generated();
        for (house, raised) in street.each() {
            assert!(house.id >= crate::generated::FIRST_HOUSE);
            assert_eq!(house.pieces(), raised.pieces, "{}", street.named(house));
            assert_eq!(house.edges(), raised.edges, "{}", street.named(house));
        }
    }

    /// An arcade a cutaway lifts leaves its end piers, and its middle bay
    /// the open way.
    #[test]
    fn a_lifted_arcade_leaves_its_piers() {
        for street in Street::both() {
            for (_, raised, ..) in street.built_as("cathedral") {
                let at = |piece: &str, part: Part| {
                    let mut spots: Vec<(IVec2, u8)> = raised
                        .pieces
                        .iter()
                        .filter(|(p, l)| p.piece.starts_with(piece) && l.part == part)
                        .map(|(p, l)| ((p.at * 100.0).round().as_ivec2(), l.storey))
                        .collect();
                    spots.sort_by_key(|(at, storey)| (at.x, at.y, *storey));
                    spots
                };
                let ends: Vec<_> = ["gate_l_", "gate_r_"]
                    .into_iter()
                    .flat_map(|end| at(end, Part::Front))
                    .collect();
                let mut ends = ends;
                ends.sort_by_key(|(at, storey)| (at.x, at.y, *storey));
                assert!(!ends.is_empty());
                assert_eq!(at("gate_stub_", Part::Stub), ends);
            }
        }
    }

    /// A gate's inner arches are cut away as a front wall is and leave their
    /// piers, however the gate is turned; only the one a portcullis hangs
    /// behind keeps to its side.
    #[test]
    fn a_gates_inner_arches_are_lifted_whichever_way_it_faces() {
        let mut facings = HashSet::new();
        for house in houses() {
            let pieces = house.pieces();
            let inner: Vec<_> = pieces
                .iter()
                .filter(|(p, _)| p.piece.starts_with("garch") && !p.piece.contains("h4_"))
                .collect();
            if inner.is_empty() {
                continue;
            }
            facings.insert(house.plan.facing);
            for (placed, layer) in &inner {
                assert_eq!(layer.part, Part::Front, "{} {}", house.id, placed.piece);
            }
            let piers = |part| {
                pieces
                    .iter()
                    .filter(|(p, l)| p.piece.starts_with("gate_stub_") && l.part == part)
                    .count()
            };
            assert!(
                piers(Part::Stub) >= 4,
                "{} has {}",
                house.id,
                piers(Part::Stub)
            );
            for (placed, layer) in &pieces {
                if placed.piece.contains("h4_") {
                    let side = house.plan.portcullises()[0].side;
                    let part = match side.faces_the_camera() {
                        true => Part::Front,
                        false => Part::Body,
                    };
                    assert_eq!(layer.part, part, "{} {}", house.id, placed.piece);
                }
            }
        }
        assert!(facings.len() == 4, "{facings:?}");
    }

    #[test]
    fn the_inn_has_a_common_room_a_kitchen_and_guest_rooms_off_a_corridor() {
        for street in Street::both() {
            for (house, ..) in street.built_as("inn") {
                inn_as_written(house.plan);
            }
        }
    }

    fn inn_as_written(plan: &Plan) {
        let of = |storey: u8, purpose: Purpose| {
            plan.rooms
                .iter()
                .filter(move |room| room.storey == storey && room.purpose == purpose)
        };
        assert_eq!(of(0, Purpose::Living).count(), 1);
        assert_eq!(of(0, Purpose::Kitchen).count(), 1);
        let has = |room: &Room, piece: &str| {
            plan.furnish.iter().any(|f| {
                f.storey == room.storey && f.piece.starts_with(piece) && room.holds(f.tile)
            })
        };
        let common = of(0, Purpose::Living).next().unwrap();
        for piece in ["bar_", "cask_", "ltable_", "bench_", "hearth"] {
            assert!(has(common, piece), "no {piece} in the common room");
        }
        let guests: Vec<&Room> = of(1, Purpose::Bedroom).collect();
        assert!(guests.len() >= 3);
        for room in &guests {
            assert!(has(room, "bed_head_") && has(room, "chest"), "{room:?}");
        }
        assert_eq!(of(1, Purpose::Passage).count(), 1);
    }

    /// An edge of `written`'s, turned to `facing`.
    fn turned_edge(written: &Plan, facing: Side, edge: Edge) -> Edge {
        let middle = turned_at(written, facing, edge.middle());
        let along_x = edge.along_x == matches!(facing, Side::North | Side::South);
        let tile = match along_x {
            true => middle - Vec2::new(0.5, 0.0),
            false => middle - Vec2::new(0.0, 0.5),
        };
        Edge {
            storey: edge.storey,
            tile: tile.round().as_ivec2(),
            along_x,
        }
    }

    /// A turned plan raises to what the plan as written raises to, turned:
    /// the same walls, rails and floors, furniture on the same tiles, the
    /// same stair, and a piece wherever one was.
    #[test]
    fn a_turned_plan_raises_to_its_raise_turned() {
        for row in crate::settlement::buildings() {
            let Ok(written) = row.plan() else { continue };
            let raise = |plan: &'static Plan| {
                let house = House {
                    id: 0,
                    corner: IVec2::ZERO,
                    plan,
                };
                (house, Raised::of(&house))
            };
            let (_, before) = raise(written);
            for facing in Side::ALL {
                let turned = row.facing(facing).unwrap();
                let (house, after) = raise(turned);
                let slug = &row.slug;
                assert_eq!(
                    turned.size(),
                    crate::settle_gen::turned_size(written.size(), facing),
                    "{slug} {facing:?}"
                );
                let mut edges: Vec<(Edge, Fill)> = before
                    .edges
                    .iter()
                    .map(|(edge, fill)| (turned_edge(written, facing, *edge), *fill))
                    .collect();
                let mut raised = after.edges.clone();
                let key = |(edge, _): &(Edge, Fill)| {
                    (edge.storey, edge.tile.x, edge.tile.y, edge.along_x)
                };
                edges.sort_by_key(key);
                raised.sort_by_key(key);
                assert_eq!(edges, raised, "{slug} {facing:?}");
                let tile = |at: IVec2| turned_tile(at, written.size(), facing);
                for (storey, floor) in before.floored.iter().enumerate() {
                    let mut turned: Vec<IVec2> = floor.iter().map(|at| tile(*at)).collect();
                    let mut raised = after.floored[storey].clone();
                    turned.sort_by_key(|at| (at.x, at.y));
                    raised.sort_by_key(|at| (at.x, at.y));
                    assert_eq!(turned, raised, "{slug} {facing:?} storey {storey}");
                }
                let furnished: HashSet<(u8, IVec2)> = before
                    .furnished
                    .iter()
                    .map(|(storey, at)| (*storey, tile(*at)))
                    .collect();
                assert_eq!(furnished, after.furnished, "{slug} {facing:?}");
                for (was, now) in before.ramps.iter().zip(&after.ramps) {
                    for (was, now) in [
                        (was.foot, now.foot),
                        (was.top, now.top),
                        (was.head, now.head),
                    ] {
                        let was = turned_at(written, facing, was / TILE);
                        assert!(was.distance(now / TILE) < 1e-3, "{slug} {facing:?}");
                    }
                }
                // Which walls stand between the camera and the room turns
                // with the house, and their stubs with them; an even span's
                // cap is set on the row north or east of its ridge, as the
                // kit draws it, whichever way the house faces.
                let spots = |pieces: &[(Placed, Layer)], turn: bool| {
                    let mut spots: Vec<(i32, i32, i32, u8)> = pieces
                        .iter()
                        .filter(|(placed, layer)| {
                            layer.part != Part::Stub && !placed.piece.contains("_cap_")
                        })
                        .map(|(placed, layer)| {
                            let at = match turn {
                                true => turned_at(written, facing, placed.at),
                                false => placed.at,
                            };
                            let at = (at * 100.0).round().as_ivec2();
                            (at.x, at.y, (placed.up * 100.0).round() as i32, layer.storey)
                        })
                        .collect();
                    spots.sort();
                    spots
                };
                let (was, now) = (spots(&before.pieces, true), spots(&after.pieces, false));
                let lost: Vec<_> = was.iter().filter(|spot| !now.contains(spot)).collect();
                let found: Vec<_> = now.iter().filter(|spot| !was.contains(spot)).collect();
                assert_eq!(
                    was, now,
                    "{slug} {facing:?}: lost {lost:?}, found {found:?}"
                );
                assert_eq!(house.plan.storeys(), written.storeys());
            }
        }
    }

    /// Turned, a piece against a wall is the one drawn against the wall it
    /// ends up by; four quarter turns bring every name back.
    #[test]
    fn a_turned_piece_is_the_one_for_its_wall() {
        for names in backed_all() {
            for (wall, piece) in Side::ALL.into_iter().zip(names) {
                for facing in Side::ALL {
                    let turned = turned_piece(piece, facing);
                    assert_eq!(backs_onto(turned), Some(turned_side(wall, facing)));
                    assert!(footprint(turned).is_some(), "{turned} has no footprint");
                }
            }
        }
        for piece in [
            "hearth",
            "shelf_y",
            "bed_head_x",
            "ltable_x",
            "bench_y",
            "sign_store_x",
            "sign_inn_y",
            "bellcote",
            "table",
            "chest",
        ] {
            let mut turned = piece;
            for _ in 0..4 {
                turned = turned_piece(turned, Side::East);
            }
            assert_eq!(turned, piece);
        }
        assert_eq!(turned_piece("sign_store_x", Side::East), "sign_store_y");
        assert_eq!(turned_piece("sign_store_x", Side::North), "sign_store_n");
        assert_eq!(turned_piece("sign_store_x", Side::West), "sign_store_w");
        // A quarter turn anticlockwise puts a north wall on the west.
        assert_eq!(turned_piece("hearth", Side::East), "hearth_w");
        assert_eq!(turned_piece("shelf_y", Side::East), "shelf_s");
        assert_eq!(turned_piece("ltable_x", Side::West), "ltable_y");
        assert_eq!(turned_piece("chest", Side::West), "chest");
        // The footprints the kit first drew stand as they were.
        assert_eq!(
            footprint("shelf_y"),
            Some((Vec2::new(-0.46, -0.46), Vec2::new(0.05, 0.46)))
        );
        assert_eq!(
            footprint("hearth_s"),
            Some((Vec2::new(-0.48, -0.5), Vec2::new(0.48, 0.3)))
        );
    }

    /// The street the rules above are held to on turned houses has every
    /// building of Long Field on it, at every facing.
    #[test]
    fn every_long_field_building_is_raised_at_every_facing() {
        let street = Street::turned();
        let field = crate::settlement::settlements()
            .iter()
            .find(|settlement| settlement.slug == "long-field-village")
            .expect("no Long Field");
        for lot in &field.lots {
            let row = crate::settlement::building(lot.building);
            let facings: Vec<Side> = street
                .built_as(&row.slug)
                .into_iter()
                .map(|(.., facing)| facing)
                .collect();
            assert_eq!(facings, Side::ALL, "{}", row.slug);
        }
    }

    /// A sign turned onto a back wall stays with that wall when the front
    /// ones are cut away.
    #[test]
    fn a_turned_sign_goes_with_its_wall() {
        let street = Street::turned();
        for (_, raised, _, facing) in street.built_as("general-store") {
            let wall = turned_side(Side::South, facing);
            let (placed, layer) = raised
                .pieces
                .iter()
                .find(|(p, _)| p.piece.starts_with("sign_store"))
                .expect("no sign");
            assert_eq!(sign_wall(placed.piece), Some(wall), "{facing:?}");
            let part = match wall.faces_the_camera() {
                true => Part::Front,
                false => Part::Body,
            };
            assert_eq!(layer.part, part, "{facing:?}");
        }
    }

    /// A fire's breast goes up against the wall the fire stands against.
    #[test]
    fn a_turned_fire_carries_its_breast_up_its_own_wall() {
        let street = Street::turned();
        for (house, raised, _, facing) in street.built_as("townhouse") {
            let wall = turned_side(Side::North, facing);
            let stack = chimney_stack(wall);
            assert!(
                raised
                    .pieces
                    .iter()
                    .any(|(p, l)| p.piece == stack && l.storey == 1),
                "{} {facing:?}",
                house.id
            );
        }
    }

    #[test]
    fn every_sign_hung_is_found_by_its_board_and_named() {
        let tile = TILE_SIZE as f32;
        let mut hung = 0;
        for house in houses() {
            for (placed, _) in house.pieces() {
                if !placed.piece.starts_with("sign_") {
                    continue;
                }
                hung += 1;
                let wall = house.origin() + placed.at * tile;
                let found = signs_near(wall);
                assert!(
                    found
                        .iter()
                        .any(|sign| sign.at.distance(wall) < tile
                            && sign.top > crate::sizing::BODY_WORN),
                    "{} at {wall} is not found over a head: {found:?}",
                    placed.piece
                );
            }
        }
        assert!(hung > 0, "no row hangs a sign");
    }

    /// Barrels set down one after another wherever the rule lets them, until
    /// it lets none, leave each floor of a house for sale in as few walkable
    /// parts as it was, and never stand on its front door's step in.
    #[test]
    fn what_is_set_down_never_shuts_a_way_in_off() {
        let parts = |raised: &Raised, house: &House, storey: u8, taken: &[IVec2]| {
            let floor: HashSet<IVec2> = raised.floored[usize::from(storey)]
                .iter()
                .copied()
                .filter(|at| {
                    !house.plan.stairs.iter().any(|stair| {
                        (stair.from == storey || stair.from + 1 == storey) && stair.holds(*at)
                    })
                })
                .filter(|at| !raised.furnished.contains(&(storey, *at)) && !taken.contains(at))
                .collect();
            let mut seen = HashSet::new();
            let mut parts = 0;
            for start in &floor {
                if !seen.insert(*start) {
                    continue;
                }
                parts += 1;
                let mut next = vec![*start];
                while let Some(at) = next.pop() {
                    for side in Side::ALL {
                        let to = at + side.out();
                        if floor.contains(&to) && raised.passes(storey, at, to) && seen.insert(to) {
                            next.push(to);
                        }
                    }
                }
            }
            parts
        };
        let sale: Vec<House> = crate::homes::for_sale().collect();
        assert!(!sale.is_empty());
        for house in sale {
            let inside = house.origin() + Vec2::splat(TILE_SIZE as f32 / 2.0);
            let raised = raised(|all| all.holding(inside).map(|(_, raised)| raised.clone()))
                .expect("its raise");
            let door = house.plan.entrance().expect("a way in").tile;
            assert!(
                !raised.leaves_ways_clear(&house, 0, door, &[]),
                "on the doorstep"
            );
            for storey in 0..raised.floored.len() as u8 {
                let before = parts(&raised, &house, storey, &[]);
                let mut taken: Vec<IVec2> = Vec::new();
                for tile in raised.floored[usize::from(storey)].clone() {
                    if raised.leaves_ways_clear(&house, storey, tile, &taken) {
                        taken.push(tile);
                    }
                }
                assert!(
                    storey > 0 || !taken.is_empty(),
                    "house {} takes none",
                    house.id
                );
                assert!(
                    parts(&raised, &house, storey, &taken) <= before,
                    "house {} storey {storey} cut in two",
                    house.id
                );
            }
        }
    }
}
