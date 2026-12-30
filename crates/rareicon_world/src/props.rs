//! What stands on the ground: where a plant grows, a stone sits and a tree
//! roots, for both ends; how it is drawn is the game crate's.
//!
//! One module, since a stone yields to a plant and a tree to both.

use bevy_math::{IVec2, Vec2};

use crate::chunk::{TILE_SIZE, world_to_tile};
use crate::height::{height, is_face};
use crate::noise::{field, hash, lerp, unit};
use crate::settle::beside_road;
use crate::terrain::{is_dirt, is_water};

/// Tiles per cell of the meadow field, and the fraction below which nothing
/// grows. About a screen wide so meadows are walked into and out of.
const MEADOW_SCALE: f32 = 26.0;
const MEADOW_SPLIT: f32 = 0.60;

const FLOWER_DENSITY: f32 = 0.85;

/// Tiles per cell of the bunching field, and its density swing. Centred on
/// one, so it redistributes plants without adding or removing any.
const CLUMP_SCALE: f32 = 4.0;
const CLUMP_DEPTH: f32 = 0.75;

const MEADOW_OFFSET: Vec2 = Vec2::new(-533.1, 271.8);
const CLUMP_OFFSET: Vec2 = Vec2::new(419.7, 62.3);

const FLOWER_SALT: IVec2 = IVec2::new(7919, -4093);

/// The four corners of a tile, in corner coordinates.
const CORNERS: [IVec2; 4] = [
    IVec2::new(0, 0),
    IVec2::new(1, 0),
    IVec2::new(0, 1),
    IVec2::new(1, 1),
];

/// Whether a tile is on a plateau's edge or beside one: a wall, the rim below a drop, or the ground
/// either side of it, which the edge's stones are drawn out over. Nothing grows or lies there; a
/// tree rooted in the stones read as growing out of the wall.
fn by_an_edge(tile: IVec2) -> bool {
    let here = height(tile);
    (-1..=1).any(|y| {
        (-1..=1).any(|x| {
            let t = tile + IVec2::new(x, y);
            is_face(t) || height(t) != here
        })
    })
}

/// Whether a plant grows on a tile.
///
/// The tile is a plot rather than a position: which species and where in the
/// plot it sits are the game's to decide, and neither changes the answer here.
pub fn has_plant(tile: IVec2) -> bool {
    // Cheapest first: the ground and the edge questions read the levels of the
    // chunks round about, and the roll turns most tiles away before them.
    let meadow = field(tile.as_vec2() / MEADOW_SCALE + MEADOW_OFFSET);
    if meadow <= MEADOW_SPLIT {
        return false;
    }

    // Density falls to zero at the meadow's edge so there is no hard border.
    let density = (meadow - MEADOW_SPLIT) / (1.0 - MEADOW_SPLIT) * FLOWER_DENSITY;
    let clump = field(tile.as_vec2() / CLUMP_SCALE + CLUMP_OFFSET);
    let density = density * lerp(1.0 - CLUMP_DEPTH, 1.0 + CLUMP_DEPTH, clump);
    if unit(hash(tile + FLOWER_SALT)) > density {
        return false;
    }

    // Any earth corner keeps a plant off: a rim plant would root in nothing.
    if CORNERS.iter().any(|offset| is_dirt(tile + *offset)) {
        return false;
    }
    // Nothing roots in a wall or the stones round it.
    !by_an_edge(tile)
}

/// Tiles either side of a road a stone keeps clear of, so none lies in a rut.
const STONE_VERGE: f32 = 0.5;

/// And a tree, whose crown reaches well past its roots: far enough that a
/// road is walked down rather than under.
const TREE_VERGE: f32 = 2.5;

/// Tiles a tree's crown spreads past its 2x2 roots: a tree whose crown would
/// reach a house or a curtain wall does not grow, rather than poke through
/// it.
const TREE_CROWN: i32 = 2;

/// One tile in this many carries a stone, before the ground is consulted.
const STONE_SHARE: u32 = 34;

/// One tile in this many on a range's heights, past [`SCREE_FROM`] of the
/// way in: the range sheds its stone over its own slopes.
const SCREE_SHARE: u32 = 9;
const SCREE_FROM: f32 = 0.55;

/// Share of the trees a range's heart goes without.
const HIGH_THIN: f32 = 0.75;
const HIGH_SALT: IVec2 = IVec2::new(-3319, 5021);

const STONE_SALT: IVec2 = IVec2::new(5507, 1193);

/// The roll that shapes the stone on a tile, or `None` where none stands.
///
/// Never where a plant grows, in water, on a cliff face or in a road: the placement hash knows of
/// none of them, so they are asked afterwards.
pub fn stone_at(tile: IVec2) -> Option<u32> {
    let roll = hash(tile + STONE_SALT);
    let scree = || {
        roll.is_multiple_of(SCREE_SHARE)
            && crate::height::massif(tile.as_vec2() + Vec2::splat(0.5)) > SCREE_FROM
    };
    if !(roll.is_multiple_of(STONE_SHARE) || scree())
        || has_plant(tile)
        || is_water(tile)
        || by_an_edge(tile)
        || crate::structures::covers(tile)
        || beside_road(tile.as_vec2() + Vec2::splat(0.5), STONE_VERGE)
    {
        return None;
    }
    Some(roll / STONE_SHARE)
}

/// How far from its tile's middle a stone may sit, in pixels, to break the lattice.
const STONE_JITTER: f32 = 5.0;

const STONE_STAND_SALT: IVec2 = IVec2::new(2287, 9041);

/// Share of a stone's reach its footprint takes up. The drawing leans back over
/// its base, so a full-size footprint stops a walker short of a visible gap;
/// erring small reads as standing against it.
const STONE_FOOTPRINT: f32 = 0.62;

/// Vertical squash: a round footprint seen from above and in front is an ellipse.
///
/// The client draws the stone to the same squash, so it is one number rather
/// than a drawing that agrees with its own footprint by coincidence.
pub const STONE_SQUASH: f32 = 0.72;

/// One size of stone: how big it is, how many drawings it has and whether a
/// walker can pass through it. The count is here because it weights the
/// choice; see [`stone_drawing`].
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct StoneKind {
    /// Outline radius from the middle, in pixels.
    pub reach: f32,
    /// How many drawings this size has.
    pub drawings: u32,
    /// Relative frequency against the other sizes.
    pub weight: u32,
    /// Whether a walker is stopped by it.
    pub blocks: bool,
}

/// Every size of stone, smallest first.
pub const STONE_KINDS: [StoneKind; 3] = [
    StoneKind {
        reach: 6.2,
        drawings: 6,
        weight: 6,
        blocks: false,
    },
    StoneKind {
        reach: 9.4,
        drawings: 4,
        weight: 3,
        blocks: true,
    },
    // Rare on purpose: a boulder is a landmark.
    StoneKind {
        reach: 13.0,
        drawings: 3,
        weight: 1,
        blocks: true,
    },
];

/// Which drawing a stone's roll asks for.
///
/// Weighted by size first, so a size's frequency does not change with how many
/// drawings it has.
pub fn stone_drawing(roll: u32) -> usize {
    let total: u32 = STONE_KINDS.iter().map(|kind| kind.weight).sum();
    let mut want = roll % total;
    let mut first = 0;
    for kind in STONE_KINDS {
        if want < kind.weight {
            return (first + (roll / total) % kind.drawings) as usize;
        }
        want -= kind.weight;
        first += kind.drawings;
    }
    0
}

/// The size a drawing belongs to.
pub fn stone_kind(drawing: usize) -> StoneKind {
    let mut left = drawing as u32;
    for kind in STONE_KINDS {
        if left < kind.drawings {
            return kind;
        }
        left -= kind.drawings;
    }
    STONE_KINDS[STONE_KINDS.len() - 1]
}

/// Where the stone on a tile stands, in world pixels.
pub fn stone_stands_at(tile: IVec2) -> Vec2 {
    let middle = tile.as_vec2() * TILE_SIZE as f32 + Vec2::splat(TILE_SIZE as f32 / 2.0);
    let roll = hash(tile + STONE_STAND_SALT);
    let off = Vec2::new(
        (roll % 1000) as f32 / 1000.0 - 0.5,
        ((roll / 1000) % 1000) as f32 / 1000.0 - 0.5,
    );
    middle + off * 2.0 * STONE_JITTER
}

/// An ellipse at a stone's foot, or `None` where nothing stands on the tile
/// or it can be walked over. Whether it has since been mined is the caller's
/// to know.
pub fn stone_foot(tile: IVec2) -> Option<(Vec2, Vec2)> {
    let half = stone_half(stone_kind(stone_drawing(stone_at(tile)?)))?;
    Some((stone_stands_at(tile), half))
}

/// The dice for what breaking the stone on `tile` pays, in `0.0..1.0`.
///
/// Off the tile rather than a generator, so the same stone pays the same at
/// both ends and breaking it again cannot reroll it.
pub fn stone_roll(tile: IVec2) -> impl FnMut() -> f32 {
    let mut nth = 0;
    move || {
        nth += 1;
        hash(tile + IVec2::new(7919 * nth, 2711)) as f32 / u32::MAX as f32
    }
}

/// What a stone can be, by mapdb ref, and how many in a hundred are each:
/// rarer the higher the mining level asked, so a new player is never short.
pub const STONE_NODES: [(&str, u32); 6] = [
    ("boulder", 42),
    ("tin-vein", 8),
    ("mossy-rock", 25),
    ("copper-vein", 15),
    ("iron-vein", 7),
    ("ore-crystal", 3),
];

const STONE_NODE_SALT: IVec2 = IVec2::new(6151, 3329);

/// The resource node the stone on `tile` is, by its mapdb ref, off the tile
/// alone so both ends name it alike.
pub fn stone_node(tile: IVec2) -> Option<&'static str> {
    stone_at(tile)?;
    let total: u32 = STONE_NODES.iter().map(|(_, share)| share).sum();
    let mut roll = hash(tile + STONE_NODE_SALT) % total;
    STONE_NODES.iter().find_map(|(node, share)| {
        if roll < *share {
            return Some(*node);
        }
        roll -= share;
        None
    })
}

/// The half-extents of the ellipse a size of stone stands on, or `None` for one
/// that can be walked over.
pub fn stone_half(kind: StoneKind) -> Option<Vec2> {
    kind.blocks.then(|| {
        Vec2::new(
            kind.reach * STONE_FOOTPRINT,
            kind.reach * STONE_SQUASH * STONE_FOOTPRINT,
        )
    })
}

/// Whether an ellipse at a stone's foot covers a walker standing `off` from
/// it, grown by the walker's feet. The exact middle counts as covered.
pub fn inside_foot(half: Vec2, off: Vec2, feet: f32) -> bool {
    (off / (half + Vec2::splat(feet))).length() < 1.0
}

/// Every stone foot near enough to `at` to matter, as (tile, where it stands,
/// half-extents). The tile, because only the caller knows which have been
/// mined.
///
/// `reach` is how far from `at` the caller intends to ask about; the widest
/// stone and its jitter are allowed for on top.
pub fn stone_feet_near(at: Vec2, reach: f32, out: &mut Vec<(IVec2, Vec2, Vec2)>) {
    stone_feet_round(world_to_tile(at), stone_span(reach), out);
}

fn stone_span(reach: f32) -> i32 {
    ((reach + widest_stone()) / TILE_SIZE as f32).ceil() as i32
}

fn stone_feet_round(middle: IVec2, span: i32, out: &mut Vec<(IVec2, Vec2, Vec2)>) {
    out.clear();
    for y in -span..=span {
        for x in -span..=span {
            let tile = middle + IVec2::new(x, y);
            if let Some((stands, half)) = stone_foot(tile) {
                out.push((tile, stands, half));
            }
        }
    }
}

/// The furthest from its tile's middle any stone's outline can reach.
fn widest_stone() -> f32 {
    STONE_KINDS
        .iter()
        .map(|kind| kind.reach)
        .fold(0.0f32, f32::max)
        + STONE_JITTER
}

/// Squares a footing keeps the stones of before it starts again: one or two a
/// body walking.
const STONES_KEPT: usize = 1024;

#[cfg(test)]
thread_local! {
    /// Every [`Stones`] on this thread asks the world again: what it answered
    /// before it kept anything, for a test to hold the keeping to.
    static ASKS_EVERY_STRIDE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// A footing's last answers of [`stone_feet_near`], by the square asked over.
/// Not a world memo, the generated places it reads being partial at times:
/// let go once the estate changes or more of the world is made. Kept by a
/// footing, so it takes no lock.
#[derive(Default)]
pub struct Stones {
    under: Option<(crate::estate::Stamp, u64)>,
    kept: crate::memo::TileMap<Square, Vec<(IVec2, Vec2, Vec2)>>,
}

/// The middle tile asked round, and tiles out from it.
type Square = (IVec2, i32);

impl Stones {
    /// [`stone_feet_near`], from what this footing kept where it can be.
    pub fn near(&mut self, at: Vec2, reach: f32, out: &mut Vec<(IVec2, Vec2, Vec2)>) {
        #[cfg(test)]
        if ASKS_EVERY_STRIDE.get() {
            return stone_feet_near(at, reach, out);
        }
        // Read before the list is made: more made meanwhile leaves it stale
        // at once.
        let under = (crate::estate::stamp(), crate::memo::made());
        if self.under != Some(under) || self.kept.len() >= STONES_KEPT {
            self.kept.clear();
            self.under = Some(under);
        }
        let square = (world_to_tile(at), stone_span(reach));
        let kept = self.kept.entry(square).or_insert_with(|| {
            let mut made = Vec::new();
            stone_feet_round(square.0, square.1, &mut made);
            made
        });
        out.clear();
        out.extend_from_slice(kept);
    }
}

/// How many times [`clear_of_props`] feeds its answer back in. Bounded rather
/// than looped to clear, for `gates::clear_of_mounds`' reason: both ends run
/// this, and a rule that runs until it is happy can disagree about how long
/// that took.
const PUSHES: usize = 4;

/// In tiles. One tree per cell rather than per tile, so two trunks can never
/// grow out of each other.
pub const GROVE: i32 = 5;

/// Tiles from its work a gatherer goes out to.
pub const GATHER_REACH: i32 = 32;

const TREE_SHARE: u32 = 5;

/// In pixels; short of half a cell, so neighbours stay about two and a half
/// tiles apart.
const TREE_JITTER: f32 = 18.0;

const TREE_SALT: IVec2 = IVec2::new(1721, 8837);
const ROOT_SALT: IVec2 = IVec2::new(4409, 6151);

/// Where the trunk in a lattice cell stands, in world pixels: answered for
/// every cell, [`tree_at`] reading it before it knows whether there is one.
pub fn roots_at(cell: IVec2) -> Vec2 {
    let span = (GROVE * TILE_SIZE as i32) as f32;
    let middle = cell.as_vec2() * span + Vec2::splat(span / 2.0);
    let roll = hash(cell + ROOT_SALT);
    let off = Vec2::new(
        (roll % 1000) as f32 / 1000.0 - 0.5,
        ((roll / 1000) % 1000) as f32 / 1000.0 - 0.5,
    );
    middle + off * 2.0 * TREE_JITTER
}

/// The lattice cell a world position falls in.
pub fn grove_at(at: Vec2) -> IVec2 {
    world_to_tile(at).div_euclid(IVec2::splat(GROVE))
}

/// The roll that shapes the tree in a lattice cell, or `None` where none grows.
///
/// Never on a stone, in water, against a cliff or across a road. On a battle
/// field, in every cell of its woods and nowhere else: see [`crate::field`].
pub fn tree_at(cell: IVec2) -> Option<u32> {
    let roll = hash(cell + TREE_SALT);
    let painted = crate::field::grows(world_to_tile(roots_at(cell)));
    match painted {
        Some(false) => return None,
        Some(true) => {}
        None if !roll.is_multiple_of(TREE_SHARE) => return None,
        None => {
            let high = crate::height::massif(roots_at(cell) / TILE_SIZE as f32);
            if unit(hash(cell + HIGH_SALT)) < high * HIGH_THIN {
                return None;
            }
        }
    }
    let standing = world_to_tile(roots_at(cell));
    for y in 0..=1 {
        for x in 0..=1 {
            let under = standing + IVec2::new(x, y);
            if is_water(under) || by_an_edge(under) || crate::structures::covers(under) {
                return None;
            }
        }
    }
    for y in -1..=1 {
        for x in -1..=1 {
            if stone_at(standing + IVec2::new(x, y)).is_some() {
                return None;
            }
        }
    }
    let crown = |index: &crate::built_index::BuiltIndex| {
        (-TREE_CROWN..2 + TREE_CROWN).any(|y| {
            (-TREE_CROWN..2 + TREE_CROWN).any(|x| index.raised(standing + IVec2::new(x, y)))
        })
    };
    if crate::built_index::current(crown)
        || crate::generated::find(standing, |place| crown(place.index()).then_some(())).is_some()
    {
        return None;
    }
    // Last, being the dearest question and the rarest answer.
    if beside_road(roots_at(cell) / TILE_SIZE as f32, TREE_VERGE) {
        return None;
    }
    Some(roll / TREE_SHARE)
}

/// How many shapes a tree may be drawn as. The shape never changes; age is
/// [`Stage`], multiplied in by [`drawing_of`].
pub const SHAPES: u32 = 64;

/// How many drawn steps there are between a seedling and a full tree.
pub const STAGES: u32 = 5;

/// How many drawings a tree may be: every shape at every stage. Each costs a
/// column of the client's atlas, and the server prices a felling off it.
pub const DRAWINGS: u32 = SHAPES * STAGES;

/// How far along a tree is, as the drawing end has to step it.
///
/// Five drawn steps rather than a continuous size, because each one is a column
/// of the atlas. [`age_of`] is the continuous figure they are cut from.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum Stage {
    /// A stem and little else, the year it took.
    Seedling,
    /// One leader, a twig or two, no fork and no flare.
    Sapling,
    /// Taller than a player and still whippy.
    Whip,
    /// A crown, and the first real boughs.
    Young,
    /// Full height, full girth, and what the shape was drawn for.
    Mature,
}

/// Every stage, youngest first.
pub const GROWING: [Stage; STAGES as usize] = [
    Stage::Seedling,
    Stage::Sapling,
    Stage::Whip,
    Stage::Young,
    Stage::Mature,
];

impl Stage {
    /// The age this stage is drawn at, nought to one. A tree gains its height
    /// early and its girth late.
    pub fn maturity(self) -> f32 {
        match self {
            Stage::Seedling => 0.06,
            Stage::Sapling => 0.20,
            Stage::Whip => 0.42,
            Stage::Young => 0.68,
            Stage::Mature => 1.00,
        }
    }

    /// The age at which a tree first reads as this stage.
    fn opens_at(self) -> f32 {
        match self {
            Stage::Seedling => 0.00,
            Stage::Sapling => 0.13,
            Stage::Whip => 0.31,
            Stage::Young => 0.55,
            Stage::Mature => 0.84,
        }
    }

    /// The stage an age reads as.
    pub fn at(age: f32) -> Self {
        GROWING
            .iter()
            .rev()
            .find(|stage| age >= stage.opens_at())
            .copied()
            .unwrap_or(Stage::Seedling)
    }

    /// Its place in [`GROWING`].
    pub fn step(self) -> u32 {
        GROWING
            .iter()
            .position(|stage| *stage == self)
            .unwrap_or_default() as u32
    }
}

/// Which drawing a shape at a stage is.
pub fn drawing_of(shape: u32, stage: Stage) -> u32 {
    (shape % SHAPES) * STAGES + stage.step()
}

/// The shape a drawing is of.
pub fn shape_of(drawing: u32) -> u32 {
    (drawing % DRAWINGS) / STAGES
}

/// The share of shapes that grow upright, as elms; the rest spread, as oaks.
const UPRIGHT_SHARE: f32 = 0.38;

/// Whether `shape` grows upright. Spread across the shapes rather than rolled
/// per shape: a roll can easily give them all one build, a world of nothing
/// but oaks.
pub fn upright(shape: u32) -> bool {
    (shape as f32 + 0.5) / (SHAPES as f32) < UPRIGHT_SHARE
}

/// The stage a drawing is at.
pub fn stage_of(drawing: u32) -> Stage {
    GROWING[((drawing % DRAWINGS) % STAGES) as usize]
}

/// Which shape the tree in a lattice cell is, if one grows there.
///
/// A function of the cell alone: what a tree looks like is fixed the day it
/// roots, and only how far along it is moves.
pub fn shape_at(cell: IVec2) -> Option<u32> {
    Some(tree_at(cell)? % SHAPES)
}

/// Days of growing weather from a seed to a full tree; the early stages are
/// far quicker, see [`Stage::opens_at`].
pub const LIFETIME: f32 = 3.0;

/// How grown a tree is after this much growing weather, nought to one.
/// Straight, the slowing being in [`Stage::opens_at`].
pub fn age_of(grown: f32) -> f32 {
    (grown / (LIFETIME * crate::clock::growth_days_in_year())).clamp(0.0, 1.0)
}

/// The growing weather a cell's tree had already had when the world began,
/// spread by its own hash. A tree that was felled and grew back has none.
pub fn head_start(cell: IVec2) -> f32 {
    unit(hash(cell + AGE_SALT)) * HEAD_START * LIFETIME * crate::clock::growth_days_in_year()
}

/// Lifetimes the head start is spread over. Over one, since a wood is mostly
/// trees grown before anybody arrived.
const HEAD_START: f32 = 1.8;

const AGE_SALT: IVec2 = IVec2::new(2309, -7717);

/// How grown the tree in a cell is, given the world's growing weather so far.
pub fn age_at(cell: IVec2, grown: f32) -> f32 {
    age_of(head_start(cell) + grown)
}

/// Which drawing the tree in a cell is today, if one grows there.
pub fn drawing_at(cell: IVec2, grown: f32) -> Option<u32> {
    Some(drawing_of(shape_at(cell)?, Stage::at(age_at(cell, grown))))
}

/// Days a stump sits before the cell is generation's again.
pub const STUMP_DAYS: u32 = 2;

/// The growing weather the tree in a cell has had, or `None` where nothing is
/// standing. One rule for the client's drawing and the server's price.
///
/// A cell nobody has touched carries its head start; a felled one counts from
/// nothing once the stump has sat its days out.
pub fn grown_at(
    cell: IVec2,
    now: crate::clock::WorldTime,
    felled_on: Option<u32>,
    fed: f32,
) -> Option<f32> {
    // To the last midnight: the two clocks slew towards one another and never
    // quite meet, and whole days agree exactly.
    let weather = now.grown_today();
    let Some(went) = felled_on else {
        return Some(head_start(cell) + weather + fed);
    };
    let sprouts = went + STUMP_DAYS;
    if now.day() < sprouts {
        return None;
    }
    Some(weather - crate::clock::growth_days(sprouts as f64) + fed)
}

/// Whether feeding the tree standing on `tile` any further would change
/// nothing, for [`crate::Overlay::sweep_fed`].
pub fn done_growing(
    tile: IVec2,
    now: crate::clock::WorldTime,
    fed: f32,
    felled_on: Option<u32>,
) -> bool {
    let cell = grove_at(tile.as_vec2() * TILE_SIZE as f32);
    grown_at(cell, now, felled_on, fed).is_some_and(|grown| age_of(grown) >= 1.0)
}

/// The cell of the tree whose trunk stands on `tile`, if one does.
pub fn trunk_cell(tile: IVec2) -> Option<IVec2> {
    let cell = grove_at(tile.as_vec2() * TILE_SIZE as f32);
    (tree_at(cell).is_some() && trunk_tile(cell) == tile).then_some(cell)
}

/// Whether what generation put on `tile` is there to be taken today.
///
/// A tree's record outlives its stump -- the seedling on it is counted from
/// the felling -- so for a trunk a record is not the same as nothing there.
pub fn standing(
    overlay: &crate::overlay::Overlay,
    tile: IVec2,
    now: crate::clock::WorldTime,
) -> bool {
    standing_over(overlay, tile, trunk_cell(tile), now)
}

/// [`standing`], `trunk` being [`trunk_cell`] of `tile`.
fn standing_over(
    overlay: &crate::overlay::Overlay,
    tile: IVec2,
    trunk: Option<IVec2>,
    now: crate::clock::WorldTime,
) -> bool {
    match trunk {
        Some(cell) => grown_at(cell, now, overlay.removed_on(tile), overlay.grown(tile)).is_some(),
        None => !overlay.removed(tile),
    }
}

/// Whether the removal on `tile` has stopped changing anything, so the
/// overlay can let go of it. Forgotten before what came up is grown, a
/// seedling would turn back into the veteran that was cut down.
pub fn grown_back(tile: IVec2, went: u32, fed: f32, now: crate::clock::WorldTime) -> bool {
    match trunk_cell(tile) {
        Some(_) => done_growing(tile, now, fed, Some(went)),
        None => now.day().saturating_sub(went) >= STUMP_DAYS,
    }
}

/// One tree in this many is an apple tree.
const FRUIT_SHARE: u32 = 6;

const FRUIT_SALT: IVec2 = IVec2::new(6427, -2833);

/// Days of the year an apple tree is in fruit: the autumn.
pub const FRUITING: std::ops::Range<u32> = 6..9;

/// Whether the tree in a lattice cell is an apple tree, harvested rather than
/// felled for its fruit.
pub fn fruits(cell: IVec2) -> bool {
    hash(cell + FRUIT_SALT).is_multiple_of(FRUIT_SHARE) && tree_at(cell).is_some()
}

/// Whether the apple tree in a cell has fruit on it today. Picking takes it
/// for the rest of the season; the next one brings it back.
pub fn ripe(cell: IVec2, now: crate::clock::WorldTime, picked_on: Option<u32>) -> bool {
    let into = now.day_of_year();
    if !FRUITING.contains(&into) || !fruits(cell) {
        return false;
    }
    let opened = now.day() - (into - FRUITING.start);
    picked_on.is_none_or(|day| day < opened)
}

/// The cell of the apple tree whose trunk stands on `tile`, if it has fruit
/// to pick today: standing, grown enough to bear, and not picked this season.
pub fn ripe_tree(
    overlay: &crate::overlay::Overlay,
    tile: IVec2,
    now: crate::clock::WorldTime,
) -> Option<IVec2> {
    let cell = trunk_cell(tile)?;
    if !ripe(cell, now, overlay.picked_on(tile)) {
        return None;
    }
    let drawing = standing_at(cell, now, overlay.removed_on(tile), overlay.grown(tile))?;
    matches!(stage_of(drawing), Stage::Young | Stage::Mature).then_some(cell)
}

/// Whether the picking of the tree on `tile` on `day` has stopped changing
/// anything, so the overlay can let go of it.
pub fn picked_over(tile: IVec2, day: u32, now: crate::clock::WorldTime) -> bool {
    trunk_cell(tile).is_none_or(|cell| ripe(cell, now, Some(day)) == ripe(cell, now, None))
}

/// The tile a cell's trunk stands on, which is how the overlay keys it.
pub fn trunk_tile(cell: IVec2) -> IVec2 {
    world_to_tile(roots_at(cell))
}

/// Which drawing the tree in a cell is, taking a felling into account.
pub fn standing_at(
    cell: IVec2,
    now: crate::clock::WorldTime,
    felled_on: Option<u32>,
    fed: f32,
) -> Option<u32> {
    // A stump first: whether the cell grows a tree at all is the dear
    // question.
    grown_at(cell, now, felled_on, fed)?;
    standing_shaped(shape_at(cell)?, cell, now, felled_on, fed)
}

/// [`standing_at`] of a cell already known to grow `tree`, of [`tree_at`]:
/// what a walker asks of every cell it passes, which asked that already.
pub fn standing_grown(
    tree: u32,
    cell: IVec2,
    now: crate::clock::WorldTime,
    felled_on: Option<u32>,
    fed: f32,
) -> Option<u32> {
    grown_at(cell, now, felled_on, fed)?;
    standing_shaped(tree % SHAPES, cell, now, felled_on, fed)
}

/// [`standing_at`], `shape` being [`shape_at`] of `cell`.
fn standing_shaped(
    shape: u32,
    cell: IVec2,
    now: crate::clock::WorldTime,
    felled_on: Option<u32>,
    fed: f32,
) -> Option<u32> {
    let grown = grown_at(cell, now, felled_on, fed)?;
    Some(drawing_of(shape, Stage::at(age_of(grown))))
}

/// A trunk's radius at its foot, in world pixels, for a girth of one.
pub const TRUNK_FOOT: f32 = 9.5;

/// The slenderest a trunk is drawn, as a factor of [`TRUNK_FOOT`], before its wobble.
pub const GIRTH_LEAST: f32 = 0.42;
/// The stoutest a trunk is drawn, as a factor of [`TRUNK_FOOT`], before its wobble.
pub const GIRTH_MOST: f32 = 1.34;
const GIRTH_VARY: f32 = 0.10;

/// Over one to cover the collar, and under the collar's flare so the lip stays
/// walkable and a body can still get behind the trunk.
const TRUNK_FOOTPRINT: f32 = 1.10;

/// Vertical foreshortening of anything lying on the ground.
pub const GROUND_SQUASH: f32 = 0.46;

/// One factor for the whole tree, so collar and roots scale with the trunk.
/// McMahon: a stem's diameter goes as its height to the three halves, so a
/// young tree is whippy rather than a small fat one.
pub fn girth(drawing: u32) -> f32 {
    let seed = shape_of(drawing).wrapping_mul(43_691).wrapping_add(17);
    let wobble = hash(IVec2::new(0, seed as i32)) as f32 / u32::MAX as f32;
    let by_height = lerp(
        GIRTH_LEAST,
        GIRTH_MOST,
        stage_of(drawing).maturity().powf(1.5),
    );
    by_height * (1.0 + (wobble - 0.5) * 2.0 * GIRTH_VARY)
}

/// The half-extents of the ellipse a trunk stands on, flattened like everything
/// on the ground. Per drawing, or a sapling holds a walker off like an oak.
pub fn trunk_half(drawing: u32) -> Vec2 {
    let half = TRUNK_FOOT * girth(drawing) * TRUNK_FOOTPRINT;
    Vec2::new(half, half * GROUND_SQUASH)
}

/// What has been taken from generation, which this crate cannot know: the
/// server has its overlay, the client the copy it was sent.
pub trait Taken {
    /// Whether the stone generation put on `tile` has been mined.
    fn mined(&self, tile: IVec2) -> bool;
    /// The drawing of the tree standing in `cell` today, or `None` where there
    /// is only a stump; `tree` is the cell's [`tree_at`].
    fn trunk(&self, cell: IVec2, tree: u32) -> Option<u32>;
    /// [`stone_feet_near`], mined or not. A footing walked every stride
    /// answers from its [`Stones`], so both ends keep them by one rule.
    fn stone_feet(&self, at: Vec2, reach: f32, out: &mut Vec<(IVec2, Vec2, Vec2)>) {
        stone_feet_near(at, reach, out);
    }
}

/// Nothing taken: generation's own answer, with every tree at the age it
/// started at.
impl Taken for () {
    fn mined(&self, _: IVec2) -> bool {
        false
    }

    fn trunk(&self, cell: IVec2, tree: u32) -> Option<u32> {
        standing_grown(tree, cell, crate::clock::WorldTime::default(), None, 0.0)
    }
}

/// [`Taken`] off the overlay itself, which keys a trunk by the tile it stands
/// on.
pub struct Today<'a> {
    /// What the server holds, or what the client was sent of it.
    pub overlay: &'a crate::overlay::Overlay,
    /// For whether a felled cell has grown a tree back yet.
    pub now: crate::clock::WorldTime,
}

impl Taken for Today<'_> {
    fn mined(&self, tile: IVec2) -> bool {
        self.overlay.removed(tile)
    }

    fn trunk(&self, cell: IVec2, tree: u32) -> Option<u32> {
        let tile = trunk_tile(cell);
        standing_grown(
            tree,
            cell,
            self.now,
            self.overlay.removed_on(tile),
            self.overlay.grown(tile),
        )
    }
}

/// The furthest from its cell's root any trunk's foot can reach.
fn widest_trunk() -> f32 {
    TRUNK_FOOT * GIRTH_MOST * (1.0 + GIRTH_VARY) * TRUNK_FOOTPRINT
}

/// Every foot near enough to `at` to matter -- stone and trunk alike -- as
/// (where it stands, half-extents).
pub fn feet_near(at: Vec2, reach: f32, taken: &impl Taken, out: &mut Vec<(Vec2, Vec2)>) {
    let mut stones = Vec::new();
    taken.stone_feet(at, reach, &mut stones);
    out.clear();
    out.extend(
        stones
            .into_iter()
            .filter(|(tile, _, _)| !taken.mined(*tile))
            .map(|(_, stands, half)| (stands, half)),
    );

    // Asked by distance first: whether a cell grows a tree at all is the dear
    // question, and most cells in range are too far for it to matter.
    let span = reach + widest_trunk();
    let middle = grove_at(at);
    for y in -1..=1 {
        for x in -1..=1 {
            let cell = middle + IVec2::new(x, y);
            let roots = roots_at(cell);
            if roots.distance(at) > span {
                continue;
            }
            let Some(tree) = tree_at(cell) else {
                continue;
            };
            if let Some(drawing) = taken.trunk(cell, tree) {
                out.push((roots, trunk_half(drawing)));
            }
        }
    }
}

/// Where a walker with footprint `feet` standing at `at` is pushed to so it is
/// clear of every stone's and every trunk's foot: the one rule both ends walk by.
pub fn clear_of_props(at: Vec2, feet: f32, taken: &impl Taken) -> Vec2 {
    let mut nearby = Vec::new();
    feet_near(
        at,
        feet + widest_stone().max(widest_trunk()),
        taken,
        &mut nearby,
    );
    push_clear(at, feet, &nearby)
}

fn push_clear(at: Vec2, feet: f32, nearby: &[(Vec2, Vec2)]) -> Vec2 {
    let mut out = at;
    for _ in 0..PUSHES {
        let mut worst: Option<(Vec2, f32)> = None;
        for (stands, half) in nearby {
            let half = *half + Vec2::splat(feet);
            let off = out - *stands;
            let away = (off / half).length();
            if away >= 1.0 || away == 0.0 {
                continue;
            }
            if worst.is_none_or(|(_, worse)| away < worse) {
                // Scaled out to the edge rather than stepped along a normal, so
                // the direction cannot flip near the middle.
                worst = Some((*stands + off / half / away * half, away));
            }
        }
        let Some((next, _)) = worst else {
            break;
        };
        out = next;
    }
    out
}

/// What a helper knows about a tree before it decides to fell it.
/// Deliberately not `non_exhaustive`: a new fact is a compile error at all
/// three pickers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Felling {
    /// How far along it is.
    pub stage: Stage,
    /// Whether somebody put it there, as against the world growing it.
    pub planted: bool,
}

/// Whether a helper may fell this tree off its own judgement. An allowlist --
/// wild, and grown enough -- so the next kind of tree is safe by default. A
/// player's own axe is not this rule.
pub fn helpers_fell(tree: Felling) -> bool {
    // Every arm says no but the one that says yes.
    if tree.planted {
        return false;
    }
    tree.stage >= FELLED_BY_HELPERS
}

/// Whether a helper may gather on `tile` off its own judgement: never inside
/// a town, whose stones and trees are its people's. A player's own hands are
/// not this rule.
pub fn helpers_gather(tile: IVec2) -> bool {
    !in_town(tile)
}

/// Whether `tile` is inside a settlement, baked or generated, whatever stands
/// on it.
pub fn in_town(tile: IVec2) -> bool {
    crate::built_index::current(|index| index.town(tile))
        || crate::generated::find(tile, |place| place.index().town(tile).then_some(())).is_some()
}

/// Whether `tile` is water with dry ground beside it, cast into from there.
pub fn off_a_bank(tile: IVec2) -> bool {
    crate::bridge::wet(tile)
        && [IVec2::X, IVec2::NEG_X, IVec2::Y, IVec2::NEG_Y]
            .iter()
            .any(|step| !crate::bridge::wet(tile + *step))
}

/// Something a village gatherer could take, as generation lays it: whether
/// it is there today is [`Lying::there`]'s.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Lying {
    /// Its tile, which a claim on it and the overlay key it by.
    pub tile: IVec2,
    /// Where it is worked from, in world pixels.
    pub at: Vec2,
    /// What it is, and what of generation's its being there today reads.
    pub what: Lies,
}

/// What a [`Lying`] is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Lies {
    /// A stone.
    Stone {
        /// [`trunk_cell`] of its tile.
        trunk: Option<IVec2>,
    },
    /// Water off a bank, which never runs out.
    Water,
    /// A tree.
    Tree {
        /// Its lattice cell.
        cell: IVec2,
        /// [`shape_at`] of its cell.
        shape: u32,
    },
}

impl Lying {
    /// Whether it is there at `now`, as `overlay` has it, and a helper's to
    /// take: a stone not mined, a tree grown enough and nobody's planting.
    pub fn there(&self, overlay: &crate::overlay::Overlay, now: crate::clock::WorldTime) -> bool {
        match self.what {
            Lies::Stone { trunk } => standing_over(overlay, self.tile, trunk, now),
            Lies::Water => true,
            Lies::Tree { cell, shape } => standing_shaped(
                shape,
                cell,
                now,
                overlay.removed_on(self.tile),
                overlay.grown(self.tile),
            )
            .is_some_and(|drawing| {
                helpers_fell(Felling {
                    stage: stage_of(drawing),
                    planted: overlay.standing(self.tile).is_some(),
                })
            }),
        }
    }
}

/// Everything out of town that `gathers` takes within `range` tiles of
/// `from`, as generation lays it, nearest first and, as far apart, in the
/// order the square round `from` is read. The first of these [`Lying::there`]
/// and unclaimed is the nearest thing a gatherer there can be sent to.
pub fn lying_round(gathers: crate::villagers::Gathers, from: Vec2, range: i32) -> Vec<Lying> {
    use crate::villagers::Gathers;
    let middle = world_to_tile(from);
    let square = (-range..=range).flat_map(|y| (-range..=range).map(move |x| IVec2::new(x, y)));
    let in_middle = |tile: IVec2| (tile.as_vec2() + Vec2::splat(0.5)) * TILE_SIZE as f32;
    let mut found: Vec<Lying> = match gathers {
        Gathers::Mines => square
            .map(|off| middle + off)
            .filter(|tile| stone_at(*tile).is_some() && helpers_gather(*tile))
            .map(|tile| Lying {
                tile,
                at: in_middle(tile),
                what: Lies::Stone {
                    trunk: trunk_cell(tile),
                },
            })
            .collect(),
        Gathers::Fishes => square
            .map(|off| middle + off)
            .filter(|tile| off_a_bank(*tile))
            .map(|tile| Lying {
                tile,
                at: in_middle(tile),
                what: Lies::Water,
            })
            .collect(),
        Gathers::Fells => {
            let cells = range / GROVE + 1;
            let home = grove_at(from);
            (-cells..=cells)
                .flat_map(|y| (-cells..=cells).map(move |x| home + IVec2::new(x, y)))
                .filter_map(|cell| {
                    let shape = shape_at(cell)?;
                    let tile = trunk_tile(cell);
                    helpers_gather(tile).then(|| Lying {
                        tile,
                        at: roots_at(cell),
                        what: Lies::Tree { cell, shape },
                    })
                })
                .collect()
        }
    };
    found.retain(|lying| lying.at.distance(from) <= range as f32 * TILE_SIZE as f32);
    // Stable, so of two as far the one read first stays first.
    found.sort_by(|a, b| a.at.distance(from).total_cmp(&b.at.distance(from)));
    found
}

/// Places a [`Takings`] keeps the round of before it starts again: one a
/// village gatherer.
const TAKINGS_KEPT: usize = 512;

/// [`lying_round`] for each place a gatherer works from, kept: a mine's or a
/// fishery's is four thousand tiles read. Not a world memo, for [`Stones`]'
/// reason; a round made going without is kept only until more of the world is
/// made.
#[derive(Default)]
pub struct Takings {
    stamp: Option<crate::estate::Stamp>,
    kept: crate::memo::TileMap<Station, (Option<u64>, Vec<Lying>)>,
}

/// What gathers, from where to its bits, and how far.
type Station = (crate::villagers::Gathers, [u32; 2], i32);

fn station(gathers: crate::villagers::Gathers, from: Vec2, range: i32) -> Station {
    (gathers, [from.x.to_bits(), from.y.to_bits()], range)
}

impl Takings {
    /// Whether the round of `from` is kept as the world stands now.
    pub fn knows(&self, gathers: crate::villagers::Gathers, from: Vec2, range: i32) -> bool {
        let made = crate::memo::made();
        self.stamp == Some(crate::estate::stamp())
            && self
                .kept
                .get(&station(gathers, from, range))
                .is_some_and(|(partial, _)| partial.is_none_or(|when| when == made))
    }

    /// [`lying_round`], from what is kept where it can be.
    pub fn round(
        &mut self,
        gathers: crate::villagers::Gathers,
        from: Vec2,
        range: i32,
    ) -> &[Lying] {
        let stamp = crate::estate::stamp();
        if self.stamp != Some(stamp) {
            self.kept.clear();
            self.stamp = Some(stamp);
        }
        // Read before the round is made: more made meanwhile leaves it stale
        // at once.
        let made = crate::memo::made();
        let key = station(gathers, from, range);
        let kept = self.kept.get(&key).map(|(partial, _)| *partial);
        match kept {
            Some(None) => {}
            Some(Some(when)) if when == made => crate::memo::went_without(),
            _ => {
                if self.kept.len() >= TAKINGS_KEPT {
                    self.kept.clear();
                }
                let (round, missed) = crate::memo::noting(|| lying_round(gathers, from, range));
                self.kept.insert(key, (missed.then_some(made), round));
            }
        }
        &self.kept[&key].1
    }
}

/// Whether a helper should leave a tree of this stage standing.
pub fn left_to_grow(stage: Stage) -> bool {
    stage < FELLED_BY_HELPERS
}

/// The youngest stage a helper will fell.
pub const FELLED_BY_HELPERS: Stage = Stage::Young;

/// Blows to fell the youngest tree.
pub const BLOWS_LEAST: u32 = 1;
/// Blows to fell the oldest.
pub const BLOWS_MOST: u32 = 14;

/// How many blows fell a tree at this stage. Listed: a curve would put two
/// stages on one number.
pub fn blows_for(stage: Stage) -> u32 {
    match stage {
        Stage::Seedling => BLOWS_LEAST,
        Stage::Sapling => 3,
        Stage::Whip => 5,
        Stage::Young => 9,
        Stage::Mature => BLOWS_MOST,
    }
}

/// How many blows fell a tree of this drawing.
pub fn blows_to_fell(drawing: u32) -> u32 {
    blows_for(stage_of(drawing))
}

/// How many blows break a stone whose action says nothing of how long it takes.
pub const BLOWS_TO_BREAK: u32 = 3;

/// Milliseconds of an action's `duration_ms` one blow stands for.
const BLOW_MS: u32 = 700;

/// Points of a pick's bite that halve the blows a stone takes.
const BITE_HALVES: u32 = 4;

/// How many blows break a stone for a pick of `bite`, from how long
/// ProfessionDB says working it takes: three for a boulder, eight for a
/// crystal, with a common pick.
pub fn blows_to_break(duration_ms: Option<u32>, bite: u32) -> u32 {
    let blows = duration_ms.map_or(BLOWS_TO_BREAK, |ms| ms.div_ceil(BLOW_MS).max(1));
    (blows * BITE_HALVES).div_ceil(BITE_HALVES + bite)
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_keener_pick_takes_fewer_blows_and_never_none() {
        use super::blows_to_break;
        assert_eq!(blows_to_break(Some(5000), 0), 8);
        assert_eq!(blows_to_break(Some(5000), 4), 4);
        assert_eq!(blows_to_break(Some(700), 4), 1);
        assert_eq!(blows_to_break(None, 0), super::BLOWS_TO_BREAK);
    }

    /// No tree's crown reaches over a curtain wall: one grows clear of it,
    /// inside a town and out, or not at all.
    #[test]
    fn no_tree_crown_reaches_a_curtain_wall() {
        use bevy_math::IVec2;
        let walled: Vec<IVec2> = crate::settlement::settlements()
            .iter()
            .flat_map(|settlement| &settlement.walls)
            .flat_map(|wall| {
                (0..wall.size.y)
                    .flat_map(move |y| (0..wall.size.x).map(move |x| wall.low + IVec2::new(x, y)))
            })
            .collect();
        let (low, high) = walled
            .iter()
            .fold((IVec2::MAX, IVec2::MIN), |(low, high), tile| {
                (low.min(*tile), high.max(*tile))
            });
        let (low, high) = (low / super::GROVE - 1, high / super::GROVE + 1);
        let mut near = 0;
        for y in low.y..=high.y {
            for x in low.x..=high.x {
                let cell = IVec2::new(x, y);
                let roots = crate::chunk::world_to_tile(super::roots_at(cell));
                let reach = |tile: &IVec2| {
                    let off = *tile - roots;
                    (-super::TREE_CROWN..2 + super::TREE_CROWN).contains(&off.x)
                        && (-super::TREE_CROWN..2 + super::TREE_CROWN).contains(&off.y)
                };
                if walled.iter().any(reach) {
                    near += 1;
                    assert!(
                        super::tree_at(cell).is_none(),
                        "a tree at {roots} over a wall"
                    );
                }
            }
        }
        assert!(near > 0, "no tree cell beside a wall to ask");
    }

    #[test]
    fn every_kind_of_stone_turns_up_and_boulders_most() {
        use bevy_math::IVec2;
        let mut seen = std::collections::HashMap::new();
        for y in -300..300 {
            for x in -300..300 {
                if let Some(node) = super::stone_node(IVec2::new(x, y)) {
                    *seen.entry(node).or_insert(0u32) += 1;
                }
            }
        }
        for (node, _) in super::STONE_NODES {
            assert!(seen.contains_key(node), "no {node} anywhere");
        }
        let most = seen.iter().max_by_key(|(_, n)| **n).map(|(node, _)| *node);
        assert_eq!(most, Some("boulder"));
        assert!(seen["ore-crystal"] < seen["iron-vein"]);
    }

    #[test]
    fn a_longer_action_is_more_blows() {
        assert_eq!(super::blows_to_break(Some(2000), 0), super::BLOWS_TO_BREAK);
        assert_eq!(super::blows_to_break(Some(5000), 0), 8);
        assert_eq!(super::blows_to_break(None, 0), super::BLOWS_TO_BREAK);
    }

    /// A stone in the next tile would dodge its own tile's placement rules.
    #[test]
    fn stones_stay_inside_the_tile_they_belong_to() {
        for y in -50..50 {
            for x in -50..50 {
                let tile = IVec2::new(x, y);
                if stone_at(tile).is_none() {
                    continue;
                }
                let middle =
                    tile.as_vec2() * TILE_SIZE as f32 + Vec2::splat(TILE_SIZE as f32 / 2.0);
                let off = stone_stands_at(tile) - middle;
                assert!(
                    off.x.abs() <= STONE_JITTER && off.y.abs() <= STONE_JITTER,
                    "a stone {off} from the middle of {tile}"
                );
            }
        }
    }

    /// The footprint the server steers a party by and the one the client indexes
    /// are the same ellipse, so only what a walker is stopped by has one.
    #[test]
    fn only_a_stone_that_blocks_has_a_foot() {
        for kind in STONE_KINDS {
            assert_eq!(stone_half(kind).is_some(), kind.blocks);
        }
        let drawings: u32 = STONE_KINDS.iter().map(|kind| kind.drawings).sum();
        for drawing in 0..drawings as usize {
            let kind = stone_kind(drawing);
            if let Some(half) = stone_half(kind) {
                assert!(
                    half.x < kind.reach && half.y < kind.reach * STONE_SQUASH,
                    "drawing {drawing} blocks more ground than it covers"
                );
            }
        }
    }

    use super::*;

    /// The three yield to each other in one direction. A tree standing on a
    /// stone would be two things claiming one tile, and a deed against either
    /// would be ruled on against the wrong one.
    #[test]
    fn nothing_stands_on_anything_else() {
        for cell_y in -60..60 {
            for cell_x in -60..60 {
                let cell = IVec2::new(cell_x, cell_y);
                if tree_at(cell).is_none() {
                    continue;
                }
                let standing = world_to_tile(roots_at(cell));
                for y in -1..=1 {
                    for x in -1..=1 {
                        let tile = standing + IVec2::new(x, y);
                        assert!(stone_at(tile).is_none(), "a tree on a stone at {tile}");
                    }
                }
            }
        }
    }

    #[test]
    fn nothing_stands_in_the_water() {
        for y in -400..400 {
            for x in -400..400 {
                let tile = IVec2::new(x, y);
                if is_water(tile) {
                    assert!(stone_at(tile).is_none(), "a stone under water at {tile}");
                }
            }
        }
    }

    /// A trunk stays in its own cell, or the lattice stops keeping trunks
    /// apart and [`grove_at`] stops finding the tree it is standing under.
    #[test]
    fn a_trunk_stays_in_the_cell_that_names_it() {
        for y in -50..50 {
            for x in -50..50 {
                let cell = IVec2::new(x, y);
                assert_eq!(grove_at(roots_at(cell)), cell);
            }
        }
    }

    /// A tree's shape is what it is; its stage is only how far along. Growing
    /// must therefore never change the first, or a grove would rearrange
    /// itself as it aged.
    #[test]
    fn growing_changes_the_stage_and_never_the_shape() {
        for y in -30..30 {
            for x in -30..30 {
                let cell = IVec2::new(x, y);
                let Some(shape) = shape_at(cell) else {
                    continue;
                };
                for step in 0..40 {
                    let grown = step as f32 * 0.5;
                    let drawing = drawing_at(cell, grown).expect("a tree that is there");
                    assert_eq!(shape_of(drawing), shape, "the shape moved at {cell}");
                }
            }
        }
    }

    /// The whole point: age only ever goes up, so a tree cannot shrink under
    /// somebody standing next to it -- nor get cheaper to fell.
    #[test]
    fn a_tree_only_ever_grows() {
        for y in -20..20 {
            for x in -20..20 {
                let cell = IVec2::new(x, y);
                if tree_at(cell).is_none() {
                    continue;
                }
                let mut age = 0.0;
                let mut blows = 0;
                for step in 0..120 {
                    let grown = step as f32 * 0.25;
                    let now = age_at(cell, grown);
                    assert!(now >= age, "{now} after {age} at {cell}");
                    age = now;
                    let needed = blows_for(Stage::at(now));
                    assert!(needed >= blows, "{needed} blows after {blows} at {cell}");
                    blows = needed;
                }
            }
        }
    }

    /// Feeding moves a tree along its own curve rather than bending it. The
    /// whole point of storing a number of days: a fed tree is exactly a tree
    /// that has stood that much longer, so both ends can still solve its life
    /// forward in one evaluation.
    #[test]
    fn feeding_a_tree_is_the_same_as_time_passing() {
        let cell = IVec2::new(4, -9);
        let now = crate::clock::WorldTime::from_days(20.0);
        let boost = 3.0;

        let fed = grown_at(cell, now, None, boost).expect("a tree");
        let waited = grown_at(cell, now, None, 0.0).expect("a tree") + boost;
        assert!((fed - waited).abs() < 1e-4, "{fed} against {waited}");
    }

    /// Nothing may run backwards, feeding included: a tree that a dose made
    /// younger would be a tree that got cheaper to fell.
    #[test]
    fn feeding_never_sets_a_tree_back() {
        let cell = IVec2::new(-6, 2);
        let now = crate::clock::WorldTime::from_days(8.0);
        let mut before = 0.0;
        for step in 0..20 {
            let fed = step as f32 * 0.5;
            let age = age_at_fed(cell, now, fed);
            assert!(age >= before, "{age} after {before}");
            before = age;
        }
    }

    fn age_at_fed(cell: IVec2, now: crate::clock::WorldTime, fed: f32) -> f32 {
        grown_at(cell, now, None, fed).map_or(0.0, age_of)
    }

    /// Felled, a stump, a seedling that can be felled again, and a record let
    /// go only once letting go changes nothing.
    #[test]
    fn a_felled_tree_comes_back_as_a_seedling_and_is_forgotten_full_grown() {
        let cell = (-40..40)
            .flat_map(|y| (-40..40).map(move |x| IVec2::new(x, y)))
            .find(|cell| tree_at(*cell).is_some())
            .expect("no tree in six thousand cells");
        let tile = trunk_tile(cell);
        assert_eq!(trunk_cell(tile), Some(cell));

        let went = 10;
        let mut overlay = crate::overlay::Overlay::default();
        overlay.remove(tile, went);
        let on = |day: u32| crate::clock::WorldTime::from_days(day as f64);

        assert!(
            !standing(&overlay, tile, on(went)),
            "the stump could be felled"
        );
        assert!(!grown_back(tile, went, 0.0, on(went)));

        let sprouted = on(went + STUMP_DAYS);
        assert!(standing(&overlay, tile, sprouted), "nothing came up");
        assert!(
            !grown_back(tile, went, 0.0, sprouted),
            "the seedling was forgotten into the tree that was cut down"
        );

        let grown = (went + STUMP_DAYS..)
            .find(|day| grown_back(tile, went, 0.0, on(*day)))
            .map(on)
            .expect("the seedling never finished growing");
        assert_eq!(
            standing_at(cell, grown, Some(went), 0.0),
            standing_at(cell, grown, None, 0.0),
            "letting go of the record changed the tree"
        );
    }

    /// Only a trunk keeps its record past the stump; everything else is let
    /// go after the same days it always was.
    #[test]
    fn what_is_not_a_tree_is_let_go_after_the_stump_days() {
        let tile = (-200..200)
            .flat_map(|y| (-200..200).map(move |x| IVec2::new(x, y)))
            .find(|tile| has_plant(*tile))
            .expect("no plant in a hundred and sixty thousand tiles");
        let on = |day: u32| crate::clock::WorldTime::from_days(day as f64);
        assert!(!grown_back(tile, 4, 0.0, on(4 + STUMP_DAYS - 1)));
        assert!(grown_back(tile, 4, 0.0, on(4 + STUMP_DAYS)));
    }

    #[test]
    fn an_apple_tree_is_ripe_in_its_season_and_picked_bare_until_the_next() {
        use crate::clock::{DAYS_IN_YEAR, Quarter, WorldTime};
        let cell = (-40..40)
            .flat_map(|y| (-40..40).map(move |x| IVec2::new(x, y)))
            .find(|cell| fruits(*cell))
            .expect("no apple tree in six thousand cells");
        let on = |day: u32| WorldTime::on_day(day, 0.5);
        let opens = DAYS_IN_YEAR + FRUITING.start;

        for day in DAYS_IN_YEAR..2 * DAYS_IN_YEAR {
            let quarter = Quarter::at(on(day).through_year());
            assert_eq!(
                ripe(cell, on(day), None),
                FRUITING.contains(&(day % DAYS_IN_YEAR))
            );
            if ripe(cell, on(day), None) {
                assert_eq!(quarter, Quarter::Autumn, "ripe on day {day}");
            }
        }

        assert!(!ripe(cell, on(opens), Some(opens)), "picked and still ripe");
        assert!(
            !ripe(cell, on(opens + 2), Some(opens)),
            "back the same season"
        );
        assert!(
            ripe(cell, on(opens + DAYS_IN_YEAR), Some(opens)),
            "not back by the next season"
        );
        assert!(
            ripe(cell, on(opens), Some(FRUITING.end - 1)),
            "last year's picking held over"
        );
    }

    #[test]
    fn a_grown_apple_tree_is_picked_not_felled() {
        use crate::clock::WorldTime;
        let now = WorldTime::on_day(FRUITING.start, 0.5);
        let blank = crate::overlay::Overlay::default();
        let trunk = (-60..60)
            .flat_map(|y| (-60..60).map(move |x| IVec2::new(x, y)))
            .filter(|cell| fruits(*cell))
            .map(trunk_tile)
            .find(|trunk| ripe_tree(&blank, *trunk, now).is_some())
            .expect("no grown apple tree near the origin");

        let mut picked = blank.clone();
        picked.pick(trunk, now.day());
        assert_eq!(
            ripe_tree(&picked, trunk, now),
            None,
            "picked and still ripe"
        );
        assert!(standing(&picked, trunk, now), "a picking felled the tree");
        assert!(
            !picked_over(trunk, now.day(), now),
            "forgot a picking in its season"
        );
        let after = WorldTime::on_day(FRUITING.end, 0.5);
        assert!(
            picked_over(trunk, now.day(), after),
            "kept a picking past its season"
        );

        let mut felled = blank.clone();
        felled.remove(trunk, now.day());
        assert_eq!(ripe_tree(&felled, trunk, now), None, "a stump bore apples");

        assert_eq!(
            ripe_tree(&blank, trunk, after),
            None,
            "apples out of season"
        );
    }

    #[test]
    fn only_some_trees_bear_apples() {
        let trees: Vec<IVec2> = (-60..60)
            .flat_map(|y| (-60..60).map(move |x| IVec2::new(x, y)))
            .filter(|cell| tree_at(*cell).is_some())
            .collect();
        let apples = trees.iter().filter(|cell| fruits(**cell)).count();
        assert!(apples > 0, "no apple tree among {}", trees.len());
        assert!(
            apples * 3 < trees.len(),
            "{apples} of {} trees",
            trees.len()
        );
        let bare = (-60..60)
            .flat_map(|y| (-60..60).map(move |x| IVec2::new(x, y)))
            .find(|cell| tree_at(*cell).is_none())
            .expect("a tree in every cell");
        assert!(!fruits(bare));
        assert!(!ripe(
            bare,
            crate::clock::WorldTime::on_day(FRUITING.start, 0.5),
            None
        ));
    }

    /// A feeding stops mattering once the tree is full grown, which is what
    /// lets the overlay let go of it.
    #[test]
    fn a_feeding_is_spent_once_the_tree_is_grown() {
        let cell = trunk_tile(IVec2::new(4, -9));
        // Named for what it is: the overlay's key, not the lattice cell.
        let lifetime = LIFETIME * crate::clock::growth_days_in_year();
        let young = crate::clock::WorldTime::from_days(0.0);

        // Enough to finish any tree from any head start.
        assert!(done_growing(cell, young, lifetime * 2.0, None));
        // And a dose that leaves it still growing is not spent.
        let head = head_start(cell);
        assert_eq!(
            done_growing(cell, young, 0.0, None),
            age_of(head + young.grown()) >= 1.0
        );
    }

    /// Everything the overlay holds about a tree is filed under the tile its
    /// trunk stands on, never its lattice cell: a bucket is
    /// `ChunkCoord::from_tile`, and a cell lands five times too near the
    /// origin.
    #[test]
    fn a_tree_is_filed_under_its_trunk_and_not_its_cell() {
        let mut found = 0;
        for y in -20..20 {
            for x in -20..20 {
                let cell = IVec2::new(x, y);
                if tree_at(cell).is_none() {
                    continue;
                }
                found += 1;
                let tile = trunk_tile(cell);
                assert_eq!(grove_at(tile.as_vec2() * TILE_SIZE as f32), cell);

                let mut overlay = crate::Overlay::default();
                overlay.feed(tile, 2.0);
                overlay.remove(tile, 3);
                let coord = crate::chunk::ChunkCoord::from_tile(tile);
                let bucket = overlay.chunk(coord).expect("the trunk's own chunk");
                assert!(
                    bucket.grown.contains_key(&tile) && bucket.removed.contains_key(&tile),
                    "the two facts about {cell} went to different places"
                );
            }
        }
        assert!(found > 0, "no trees to file");
    }

    /// Helpers have to leave enough standing for the wood to come back, and
    /// still take enough to be worth having.
    #[test]
    fn a_helper_leaves_the_young_ones_alone() {
        let wild = |stage| {
            helpers_fell(Felling {
                stage,
                planted: false,
            })
        };
        assert!(!wild(Stage::Seedling));
        assert!(!wild(Stage::Sapling));
        assert!(!wild(Stage::Whip));
        assert!(wild(Stage::Young));
        assert!(wild(Stage::Mature));

        assert!(left_to_grow(Stage::Seedling));
        assert!(left_to_grow(Stage::Sapling));
        assert!(left_to_grow(Stage::Whip));
        assert!(!left_to_grow(Stage::Young));
        assert!(!left_to_grow(Stage::Mature));

        // And what they do take is worth the walk.
        assert!(blows_for(FELLED_BY_HELPERS) > blows_for(Stage::Sapling));
    }

    /// Nobody's helper takes down what somebody put up, at any age. An orchard
    /// is somebody's work, and a party that cleared it would be the most
    /// expensive bug in the game.
    #[test]
    fn a_helper_never_fells_what_was_planted() {
        for stage in GROWING {
            assert!(
                !helpers_fell(Felling {
                    stage,
                    planted: true
                }),
                "a planted {stage:?} was felled on sight"
            );
        }
    }

    /// A new world is a wood, not a plantation: the head start has to spread
    /// the grove across the stages.
    #[test]
    fn a_fresh_world_has_trees_of_every_age() {
        let mut seen = [0usize; STAGES as usize];
        for y in -40..40 {
            for x in -40..40 {
                let cell = IVec2::new(x, y);
                if tree_at(cell).is_none() {
                    continue;
                }
                seen[Stage::at(age_at(cell, 0.0)).step() as usize] += 1;
            }
        }
        for (step, count) in seen.iter().enumerate() {
            assert!(*count > 0, "no tree at stage {step} in a fresh world");
        }
        let grown: usize = seen.iter().sum();
        let mature = seen[Stage::Mature.step() as usize];
        assert!(
            mature * 3 > grown,
            "only {mature} of {grown} trees in a fresh world had finished growing"
        );
    }

    /// A drawing is a shape and a stage multiplied together, so the two have
    /// to come back out of it.
    #[test]
    fn a_drawing_is_its_shape_and_its_stage() {
        for shape in 0..SHAPES {
            for stage in GROWING {
                let drawing = drawing_of(shape, stage);
                assert!(drawing < DRAWINGS, "{drawing} is off the atlas");
                assert_eq!(shape_of(drawing), shape);
                assert_eq!(stage_of(drawing), stage);
            }
        }
    }

    /// Every stage has to be reachable from the age it is cut from, or a
    /// column of the atlas is drawn and never shown.
    #[test]
    fn every_stage_is_the_stage_its_own_age_reads_as() {
        for stage in GROWING {
            assert_eq!(Stage::at(stage.maturity()), stage, "{stage:?}");
        }
    }

    /// A seed grows up within a session. The figure is the pacing decision the
    /// whole cycle rests on, so it is held to here rather than left to drift.
    #[test]
    fn a_tree_grows_up_in_about_three_years() {
        let lifetime = LIFETIME * crate::clock::growth_days_in_year();
        assert!(age_of(lifetime * 0.99) < 1.0);
        assert_eq!(age_of(lifetime), 1.0);
        assert_eq!(Stage::at(age_of(lifetime)), Stage::Mature);
        // A seed is out of the ground inside an evening, or nobody ever sees
        // one become anything.
        assert_eq!(Stage::at(age_of(lifetime * 0.2)), Stage::Sapling);
        assert_eq!(Stage::at(age_of(lifetime * 0.6)), Stage::Young);
    }

    /// A sapling is a few blows and an old tree is most of a minute. Both
    /// ends pace work off this, so the range has to stay a range.
    #[test]
    fn felling_is_worth_more_on_an_older_tree() {
        let youngest = blows_to_fell(0);
        let oldest = blows_to_fell(DRAWINGS - 1);
        assert!(youngest < oldest, "{youngest} then {oldest}");
        for drawing in 0..DRAWINGS {
            let blows = blows_to_fell(drawing);
            assert!(
                (BLOWS_LEAST..=BLOWS_MOST).contains(&blows),
                "drawing {drawing} takes {blows}"
            );
        }
    }

    /// Sparse enough to walk between and common enough to find: the numbers
    /// the shares were chosen for.
    #[test]
    fn the_world_is_neither_bare_nor_a_thicket() {
        let mut trees = 0;
        let mut cells = 0;
        for y in -80..80 {
            for x in -80..80 {
                cells += 1;
                trees += usize::from(tree_at(IVec2::new(x, y)).is_some());
            }
        }
        let share = trees as f32 / cells as f32;
        assert!(
            (0.05..0.25).contains(&share),
            "a tree in {share} of the lattice"
        );
    }

    /// Every tree felled and nothing mined.
    struct Cleared;

    impl super::Taken for Cleared {
        fn mined(&self, _: super::IVec2) -> bool {
            false
        }

        fn trunk(&self, _: super::IVec2, _: u32) -> Option<u32> {
            None
        }
    }

    /// A walker that has asked whether a cell grows a tree is told what stands
    /// there as if it had not.
    #[test]
    fn a_tree_already_asked_after_stands_as_one_asked_afresh() {
        use super::*;

        let now = crate::clock::WorldTime { elapsed: 900_000.0 };
        let mut seen = 0;
        for cell in (0..2000).map(|x| IVec2::new(x, -7)) {
            let Some(tree) = tree_at(cell) else {
                continue;
            };
            seen += 1;
            for (felled, fed) in [(None, 0.0), (Some(0), 0.0), (Some(3), 0.5)] {
                assert_eq!(
                    standing_grown(tree, cell, now, felled, fed),
                    standing_at(cell, now, felled, fed),
                );
            }
        }
        assert!(seen > 2, "only {seen} trees along the row");
    }

    #[test]
    fn a_walker_is_kept_off_a_standing_trunk_and_let_through_a_felled_one() {
        use super::*;

        let cell = (0..400)
            .map(|x| IVec2::new(x, 3))
            .find(|cell| tree_at(*cell).is_some())
            .expect("no tree along four hundred cells");
        let tree = tree_at(cell).expect("a tree grows there");
        let drawing = ().trunk(cell, tree).expect("an untouched tree stands");
        let roots = roots_at(cell);
        let half = trunk_half(drawing);
        let feet = 3.5;

        let inside = roots + Vec2::new(half.x * 0.3, 0.0);
        let out = clear_of_props(inside, feet, &());
        let off = (out - roots) / (half + Vec2::splat(feet));
        assert!(
            off.length() >= 0.999,
            "left {:.2} inside the trunk",
            off.length()
        );

        assert_eq!(clear_of_props(inside, feet, &Cleared), inside);
    }

    /// What a footing keeps of the stones answers as asking every stride did:
    /// walked round baked towns, a port and a generated place, cold, after
    /// more of the world is made and after a swap.
    #[test]
    fn a_footings_stones_answer_as_asked_every_stride() {
        use super::*;
        use crate::estate::{self, Estate, LotRef, Stand, Swap, Town};

        fn walk_round(stones: &mut Stones, low: IVec2, high: IVec2) {
            let tile = TILE_SIZE as f32;
            let (low, high) = (low.as_vec2() * tile, high.as_vec2() * tile);
            let corners = [
                low,
                Vec2::new(high.x, low.y),
                high,
                Vec2::new(low.x, high.y),
            ];
            let (mut kept, mut asked) = (Vec::new(), Vec::new());
            for (at, from) in corners.iter().enumerate() {
                let to = corners[(at + 1) % corners.len()];
                let strides = (from.distance(to) / 3.0).ceil() as usize;
                for stride in 0..=strides {
                    let at = from.lerp(to, stride as f32 / strides as f32);
                    for reach in [3.5 + widest_stone().max(widest_trunk()), 64.0] {
                        stones.near(at, reach, &mut kept);
                        let was = ASKS_EVERY_STRIDE.replace(true);
                        stones.near(at, reach, &mut asked);
                        ASKS_EVERY_STRIDE.set(was);
                        assert_eq!(kept, asked, "{at} {reach}");
                    }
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
        let mut stones = Stones::default();
        estate::scoped(Estate::rows(), || {
            for slug in ["rareford", "rare-port", "long-field-village"] {
                let (low, high) = bounds(slug);
                walk_round(&mut stones, low, high);
            }
        });

        let region = (0..8)
            .flat_map(|y| (0..8).map(move |x| IVec2::new(x, y)))
            .find_map(crate::generated::place)
            .expect("a generated place");
        crate::memo::made_more();
        assert!(
            stones
                .under
                .is_some_and(|(_, made)| made < crate::memo::made()),
            "kept across more of the world being made"
        );
        let (low, high) = (
            region.row.origin - 6,
            region.row.origin + region.row.extent + 6,
        );
        walk_round(&mut stones, low, high);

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
            let (low, high) = bounds("long-field-village");
            walk_round(&mut stones, low, high);
            let swapped = estate::change(Swap::Lot {
                lot,
                to: Some(Stand {
                    building: crate::settlement::RowId::of("bakery"),
                    ..inn
                }),
            });
            walk_round(&mut stones, low, high);
            assert!(
                stones.under.is_some_and(|(stamp, _)| stamp == swapped),
                "kept across a swap"
            );
        });
    }

    /// A party passing through a town leaves its stones, trees and flowers to
    /// its own people, in a baked town and a generated one alike, edge to edge;
    /// the country beside it is the party's to take.
    #[test]
    fn helpers_leave_a_town_to_its_own_people() {
        for row in crate::settlement::settlements() {
            let last = row.origin + row.extent - IVec2::ONE;
            for tile in [row.origin, row.origin + row.extent / 2, last] {
                assert!(!helpers_gather(tile), "{} gathered at {tile}", row.slug);
            }
        }
        let region = (-3..=3)
            .flat_map(|y| (-3..=3).map(move |x| IVec2::new(x, y)))
            .find(|region| crate::generated::kept_site(*region).is_some())
            .expect("nothing generated near the spawn");
        let place = crate::generated::place(region).expect("a kept site was not laid out");
        let (low, high) = place.bounds();
        let middle = (low + high) / 2;
        assert!(
            !helpers_gather(middle),
            "gathered in a generated town at {middle}"
        );

        // The tile beside a town's west edge is open country.
        let first = &crate::settlement::settlements()[0];
        let beside = first.origin - IVec2::X;
        assert!(
            helpers_gather(beside),
            "{beside}, west of {}, is kept",
            first.slug
        );
    }

    /// A kept round is what [`lying_round`] says. One made whole is kept as
    /// more of the world is made; one made going without is made again once
    /// more is.
    #[test]
    fn a_kept_round_honours_more_of_the_world_made() {
        use crate::villagers::Gathers;
        let from = crate::villagers::villagers()
            .iter()
            .find_map(|villager| {
                crate::villagers::gathers(villager.npc)?;
                Some(villager.station?.at)
            })
            .expect("a village gatherer");
        let range = 32;
        let mut takings = Takings::default();
        for gathers in [Gathers::Fells, Gathers::Mines, Gathers::Fishes] {
            assert!(!takings.knows(gathers, from, range));
            let made = lying_round(gathers, from, range);
            assert_eq!(
                takings.round(gathers, from, range),
                &made[..],
                "{gathers:?}"
            );
            assert!(takings.knows(gathers, from, range), "{gathers:?} not kept");
        }
        let gathers = Gathers::Mines;
        let key = station(gathers, from, range);
        assert!(
            takings.kept[&key].0.is_none(),
            "a round here went without, laid again as a test lays it"
        );
        crate::memo::made_more();
        assert!(
            takings.knows(gathers, from, range),
            "a whole round let go as more was made"
        );

        takings.kept.get_mut(&key).expect("kept").0 = Some(crate::memo::made());
        crate::memo::made_more();
        assert!(
            !takings.knows(gathers, from, range),
            "a round made going without kept as more was made"
        );
        assert_eq!(
            takings.round(gathers, from, range),
            &lying_round(gathers, from, range)[..]
        );
        assert!(takings.knows(gathers, from, range));
    }
}
