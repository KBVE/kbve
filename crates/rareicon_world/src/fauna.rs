//! Where the world puts living things.
//!
//! Placement only, in the same spirit as [`props`](crate::props): whether a
//! tile is somewhere a bird stands or a worm burrows, and the roll that decides
//! which kind. What the creature then does -- flight, hopping, burrowing, the
//! whole of `actor::fauna` -- stays in the game crate, because it is thousands
//! of lines of behaviour and animation and none of it changes the answer here.
//!
//! # What the server gets out of this
//!
//! That a creature somebody killed and carried off was ever there. A carcass
//! is a claim about a tile the same way a felled tree is, and until this
//! existed the server had to take the claim on trust. Roaming is still each
//! client's own -- see `bird`, which has said so since it was written -- so
//! two clients still disagree about where a bird is standing. They now agree
//! about which birds there are.

use std::collections::HashMap;

use bevy_math::{IVec2, Rect, Vec2};
use once_cell::race::OnceBox;

use crate::chunk::{TILE_SIZE, world_to_tile};
use crate::height::{is_face, walkable};
use crate::noise::hash;
use crate::sheet::{BIRDS, NpcId, SLIMES, Trait};
use crate::terrain::{is_dirt, is_water};

/// One tile in this many stands a bird, before the ground is consulted.
const BIRD_SHARE: u32 = 600;
/// And a slime.
const SLIME_SHARE: u32 = 1400;
/// And a turtle.
const TURTLE_SHARE: u32 = 900;
/// One *dirt* tile in this many has a worm; grass tiles never do, which is why
/// the share is so much denser than the others.
const WORM_SHARE: u32 = 90;
/// And a wolf den, out in the wild: a pack in a few chunks' walk.
const DEN_SHARE: u32 = 9000;

const BIRD_SALT: IVec2 = IVec2::new(7411, 3607);
const SLIME_SALT: IVec2 = IVec2::new(5209, 9931);
const TURTLE_SALT: IVec2 = IVec2::new(7307, 3671);
const WORM_SALT: IVec2 = IVec2::new(3253, 6217);
const DEN_SALT: IVec2 = IVec2::new(6763, 2411);

/// The fewest wolves a den runs.
pub const PACK_FEWEST: u32 = 3;
/// And the most.
pub const PACK_MOST: u32 = 4;

/// Whether a creature can be put on a tile at all: not in the water, and not inside a cliff, where
/// it would have to be shoved out before it had taken a step.
fn stands(tile: IVec2) -> bool {
    !is_water(tile) && walkable(tile) && !crate::structures::covers(tile)
}

/// Whether `at` is ground nothing is built on: no house, tower, square, lane
/// or garden. A creature is grown, surfaced and wandered only here; a slime
/// on the village square or a worm up through a cottage floor was the ground
/// rule forgetting the village.
pub fn wild(at: Vec2) -> bool {
    !crate::structures::covers(world_to_tile(at)) && crate::structures::inside(at).is_none()
}

/// Whether a creature's step from `from` to `to` carries it onto built ground.
///
/// Only the step on: one already there -- chased in, or put down before the
/// village was -- may still walk off. Asked a tile at a time, since the rule
/// under it walks every building.
pub fn strays(from: Vec2, to: Vec2) -> bool {
    world_to_tile(from) != world_to_tile(to) && wild(from) && !wild(to)
}

/// Tiles out from the bank a creature afoot goes into a pond. The bed shelves
/// as a wader's does (`wade` in the game), and past this a slime is under.
pub const WADES_OUT: f32 = 2.0;

/// Whether `at` is further out into a pond than a creature afoot goes.
pub fn out_of_its_depth(at: Vec2) -> bool {
    crate::terrain::from_the_bank(world_to_tile(at), WADES_OUT.ceil() as i32)
        .is_none_or(|out| out > WADES_OUT)
}

/// Whether a creature's step from `from` to `to` takes it out of its depth.
///
/// Only the step out, as [`strays`] is only the step on: one already out there
/// may still come in. Asked a tile at a time.
pub fn founders(from: Vec2, to: Vec2) -> bool {
    world_to_tile(from) != world_to_tile(to) && !out_of_its_depth(from) && out_of_its_depth(to)
}

/// The roll that picks a bird's species, or `None` where none stands.
pub fn bird_at(tile: IVec2) -> Option<u32> {
    let roll = hash(tile + BIRD_SALT);
    (roll.is_multiple_of(BIRD_SHARE) && stands(tile)).then_some(roll / BIRD_SHARE)
}

/// The roll that picks a slime's kind, or `None` where none sits.
pub fn slime_at(tile: IVec2) -> Option<u32> {
    let roll = hash(tile + SLIME_SALT);
    (roll.is_multiple_of(SLIME_SHARE) && stands(tile)).then_some(roll / SLIME_SHARE)
}

/// Whether a turtle sits on a tile.
pub fn turtle_at(tile: IVec2) -> bool {
    hash(tile + TURTLE_SALT).is_multiple_of(TURTLE_SHARE) && stands(tile)
}

/// The roll that sizes a wolf pack laired on a tile, or `None` where none
/// is. Only out in the wild, never inside a settlement's bounds.
pub fn den_at(tile: IVec2) -> Option<u32> {
    let roll = hash(tile + DEN_SALT);
    let centre = (tile.as_vec2() + Vec2::splat(0.5)) * TILE_SIZE as f32;
    (roll.is_multiple_of(DEN_SHARE) && lairs(centre)).then_some(roll / DEN_SHARE)
}

/// Whether `at` is ground a den, or a wolf of its pack, is put on.
pub fn lairs(at: Vec2) -> bool {
    stands(world_to_tile(at)) && wild(at)
}

/// How many wolves the den a `roll` came off runs.
pub fn pack_of(roll: u32) -> u32 {
    PACK_FEWEST + roll % (PACK_MOST - PACK_FEWEST + 1)
}

/// Whether a dragon roosts on a tile. Every dragon is the realm's, posted to
/// guard a settlement by its row (see [`posts`]); none roost in the wild.
pub fn dragon_at(tile: IVec2) -> bool {
    posts()
        .get(&tile)
        .is_some_and(|npc| kind_of(*npc) == Some(Creature::Dragon))
}

/// Where each row that keeps a post stands: its ground's walkable tile
/// nearest the ground's middle. Open ground by what a settlement row is, so
/// a paved bailey is a post where [`stands`] would refuse it as built on.
pub fn posts() -> &'static HashMap<IVec2, NpcId> {
    static POSTS: OnceBox<HashMap<IVec2, NpcId>> = OnceBox::new();
    POSTS.get_or_init(|| {
        Box::new(
            crate::sheet::posted()
                .filter_map(|(npc, post)| Some((post_at(post)?.0, npc)))
                .collect(),
        )
    })
}

/// How far a dragon's body reaches past its feet, in tiles: nose or tail, a
/// little over half of the eleven it is long.
pub const DRAGON_REACH: f32 = 6.0;

/// Where a creature posted at `home` (world pixels) wanders, in world pixels:
/// its post's ground, drawn in by [`DRAGON_REACH`] so the body never stands
/// with its tail through the ground's wall. `None` for one roaming the wild.
pub fn kept_to(home: Vec2) -> Option<Rect> {
    static PENS: OnceBox<HashMap<IVec2, Rect>> = OnceBox::new();
    PENS.get_or_init(|| {
        Box::new(
            crate::sheet::posted()
                .filter_map(|(_, post)| post_at(post))
                .collect(),
        )
    })
    .get(&world_to_tile(home))
    .copied()
}

/// How long a creature posted at `home` rests at `at` between legs, least
/// and most, in seconds: a long watch in its pit and a while on a tower.
/// `None` for one roaming the wild, which rests as every creature does.
pub fn rests(home: Vec2, at: Vec2) -> Option<(f32, f32)> {
    match perch_at(at) {
        Some(_) => Some(PERCHED_RESTS),
        None => kept_to(home).map(|_| KEPT_RESTS),
    }
}

const KEPT_RESTS: (f32, f32) = (20.0, 45.0);
const PERCHED_RESTS: (f32, f32) = (8.0, 16.0);

/// Somewhere in `pen`, `across` and `up` each in `0.0..1.0`.
pub fn somewhere_in(pen: Rect, across: f32, up: f32) -> Vec2 {
    pen.min + pen.size() * Vec2::new(across, up)
}

/// The tile `settlement/ground` names, if that settlement has that ground,
/// and the pen about it a creature posted there keeps to.
fn post_at(post: &str) -> Option<(IVec2, Rect)> {
    let (town, ground) = post.split_once('/')?;
    let ground = crate::settlement::settlements()
        .iter()
        .find(|row| row.slug == town)?
        .grounds
        .iter()
        .find(|laid| laid.name.as_deref() == Some(ground))?;
    let middle = ground.low.as_vec2() + ground.size.as_vec2() / 2.0;
    let tile = ground
        .tiles()
        .filter(|tile| walkable(*tile) && !is_water(*tile))
        .min_by(|a, b| {
            let away = |tile: &IVec2| tile.as_vec2().distance_squared(middle);
            away(a).total_cmp(&away(b))
        })?;
    let reach = Vec2::splat(DRAGON_REACH).min(ground.size.as_vec2() / 2.0);
    let pen = Rect::from_corners(
        (ground.low.as_vec2() + reach) * TILE_SIZE as f32,
        ((ground.low + ground.size).as_vec2() - reach) * TILE_SIZE as f32,
    );
    Some((tile, pen))
}

/// Whether a worm burrows in a tile.
///
/// Bare earth only, and all four corners of it, so a hole never sits half in
/// the grass.
pub fn worm_at(tile: IVec2) -> bool {
    // The roll first: asking after a cliff works out the levels of every chunk
    // round this one, and only one tile in [`WORM_SHARE`] needs to know.
    if !hash(tile + WORM_SALT).is_multiple_of(WORM_SHARE) {
        return false;
    }
    if is_face(tile) {
        return false;
    }
    // A lane is bare earth too, and a worm surfacing in one comes up through
    // the village.
    (0..=1).all(|y| {
        (0..=1).all(|x| {
            let corner = tile + IVec2::new(x, y);
            is_dirt(corner) && !is_water(corner)
        })
    }) && !crate::structures::covers(tile)
}

/// Whether generation puts any creature at all on a tile.
///
/// What a claim about a carcass is checked against: the server does not need
/// to know which kind was taken, only that something was there to take.
pub fn creature_at(tile: IVec2) -> bool {
    bird_at(tile).is_some()
        || slime_at(tile).is_some()
        || turtle_at(tile)
        || dragon_at(tile)
        || worm_at(tile)
}

/// How many times over a slime comes: the one the tile grew, the pair it
/// comes apart into, and the pair each of those does. Each step doubles.
///
/// Here rather than in either end because both have to answer it: alone the
/// client splits its own slimes, and online the server does and the client
/// draws what it is sent. Two tables was a slime that split offline and died
/// whole online.
pub const SLIME_GENERATIONS: u8 = 3;

/// How many one slime comes apart into.
pub const SLIME_SPLIT_INTO: u8 = 2;
/// And how far either side of where it died they land, in world pixels.
pub const SLIME_SPLIT_APART: f32 = 9.0;

/// Per generation, applied to drawn size, health and damage alike, so a
/// split's pair is about as much fight as the whole.
pub const SLIME_SHRINK: f32 = 0.68;

/// Half a full-grown slime's width, in world pixels, off the art: what the
/// client points at and the server keeps fighters' feet out of, scaled by
/// [`slime_size`].
pub const SLIME_GIRTH: f32 = 11.0;

/// Seconds from a slime's death to its pair coming out of it: the death drawn
/// through, and its last frame held while it fades.
pub const SLIME_COMES_APART: f32 = 1.85;

/// How fast a wandering creature ambles, in world pixels a second: what the
/// server walks every beast at, and what the client walks one at alone.
pub const AMBLE: f32 = 22.0;

/// How far from where it was generated a wandering creature will stray, in
/// world pixels.
pub const ROAMS: f32 = 64.0;

/// How fast a soaring creature runs a middling leg.
pub const RUN: f32 = 66.0;

/// And flies its longest, in world pixels a second.
pub const SOAR: f32 = 120.0;

/// How far a soaring creature strays from where it was generated: a body
/// twenty tiles long that kept to [`ROAMS`] would never seem to move.
pub const SOARS_ROAMS: f32 = 480.0;

/// Legs longer than this a soaring creature runs, and longer than
/// [`TAKES_WING`] it flies.
const BREAKS_INTO_RUN: f32 = 160.0;
const TAKES_WING: f32 = 320.0;

/// Below this a body is standing still.
const STIRRING: f32 = 1.0;

/// How fast a run or a flight gathers speed from an amble, and how fast it
/// gives it up coming in, in world pixels a second a second. Coming in is
/// timed to the landing: from the speed a flight is read as one down to
/// standing takes about as long as a landing is drawn.
const GATHERS: f32 = 50.0;
const EASES_OFF: f32 = 60.0;

/// Where a body at `at` moving `going` (world pixels a second) comes to a
/// stand easing off as [`Gait::pace`] does: read off its velocity alone, so a
/// client told only where a dragon is knows which roof it is coming down on.
pub fn stops_at(at: Vec2, going: Vec2) -> Vec2 {
    at + going * (going.length() / (2.0 * EASES_OFF))
}

/// How a wandering creature covers a leg.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Gait {
    #[allow(missing_docs, reason = "the gait")]
    Walk,
    #[allow(missing_docs, reason = "the gait")]
    Run,
    #[allow(missing_docs, reason = "the gait")]
    Fly,
}

impl Gait {
    /// World pixels a second.
    pub fn speed(self) -> f32 {
        match self {
            Gait::Walk => AMBLE,
            Gait::Run => RUN,
            Gait::Fly => SOAR,
        }
    }

    /// How fast a leg at this gait is being covered `gone` into it with
    /// `left` to go. A walk is one pace throughout; a run or a flight sets
    /// off from an amble and eases off into its goal, so a flight is a run-up,
    /// a take-off, a landing and a few steps, each read off its speed.
    pub fn pace(self, gone: f32, left: f32) -> f32 {
        if self == Gait::Walk {
            return AMBLE;
        }
        let up = (AMBLE * AMBLE + 2.0 * GATHERS * gone.max(0.0)).sqrt();
        let down = (2.0 * EASES_OFF * left.max(0.0)).sqrt().max(STIRRING);
        self.speed().min(up).min(down)
    }

    /// The gait a leg `far` long is covered at: a soaring creature runs a
    /// long one and flies the longest, and everything else walks.
    pub fn for_leg(soars: bool, far: f32) -> Gait {
        match (soars, far) {
            (false, _) => Gait::Walk,
            (true, far) if far > TAKES_WING => Gait::Fly,
            (true, far) if far > BREAKS_INTO_RUN => Gait::Run,
            _ => Gait::Walk,
        }
    }

    /// The gait a body moving at `speed` is in, or `None` standing still.
    /// The one place a speed becomes a gait, so a body is drawn the same
    /// whoever moved it: alone the client, online the server.
    pub fn of(speed: f32) -> Option<Gait> {
        match speed {
            s if s < STIRRING => None,
            s if s < (AMBLE + RUN) / 2.0 => Some(Gait::Walk),
            s if s < (RUN + SOAR) / 2.0 => Some(Gait::Run),
            _ => Some(Gait::Fly),
        }
    }
}

/// A roof a soaring creature can come down on: the top of a tower, a keep, a
/// gatehouse -- any building whose roof is flat, a walk behind a parapet.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Perch {
    /// Its south-west tile and its tiles across and deep, turned as it stands.
    pub low: IVec2,
    /// Its tiles across and deep.
    pub size: IVec2,
    /// How high its roof is above the ground, in tiles: the floor of its
    /// roof walk, where it has one.
    pub height: f32,
    /// Which of [`crate::settlement::settlements`] it stands in.
    pub town: usize,
    /// Where on it a creature comes down, in world pixels: clear of its flag
    /// staff, the head of its stair and what stands up there.
    pub spot: Vec2,
}

impl Perch {
    /// Its middle, in world pixels.
    pub fn middle(&self) -> Vec2 {
        (self.low.as_vec2() + self.size.as_vec2() / 2.0) * TILE_SIZE as f32
    }

    fn holds(&self, at: Vec2) -> bool {
        let tile = at / TILE_SIZE as f32;
        tile.cmpge(self.low.as_vec2()).all() && tile.cmplt((self.low + self.size).as_vec2()).all()
    }
}

/// Every flat roof in every settlement, as their rows stand them: a town's
/// together, in the order a round of its walls takes them, about its middle.
pub fn perches() -> &'static [Perch] {
    static PERCHES: OnceBox<Vec<Perch>> = OnceBox::new();
    PERCHES.get_or_init(|| {
        use kbve_proto::kbve::map::v1::RoofShape;
        let flat = |row: &crate::settlement::BuildingRow| {
            row.layout
                .roof
                .as_ref()
                .is_some_and(|roof| RoofShape::try_from(roof.shape) == Ok(RoofShape::Flat))
        };
        let mut perches: Vec<(f32, Perch)> = crate::settlement::settlements()
            .iter()
            .enumerate()
            .flat_map(|(town, row)| row.lots.iter().map(move |lot| (town, row, lot)))
            .filter_map(|(town, settlement, lot)| {
                let row = crate::settlement::find(lot.building)?;
                if !flat(row) {
                    return None;
                }
                let (low, size, height, spot) = roof_of(row.facing(lot.facing).ok()?)?;
                let perch = Perch {
                    low: lot.corner + low,
                    size,
                    height,
                    town,
                    spot: (lot.corner.as_vec2() + spot) * TILE_SIZE as f32,
                };
                let middle = (settlement.origin.as_vec2() + settlement.extent.as_vec2() / 2.0)
                    * TILE_SIZE as f32;
                Some(((perch.middle() - middle).to_angle(), perch))
            })
            .collect();
        perches.sort_by(|(a, one), (b, other)| one.town.cmp(&other.town).then(a.total_cmp(b)));
        Box::new(perches.into_iter().map(|(_, perch)| perch).collect())
    })
}

/// How far a perching creature's feet keep from anything standing on a roof,
/// and from its parapet, in tiles. Clear by this, the middle is as good as
/// anywhere.
const FOOTING: f32 = 1.5;
const PARAPET: f32 = 1.0;

/// A flat-roofed plan's roof walk: its south-west tile and extent, from the
/// plan's corner; how high its floor is, in tiles; and where on it a creature
/// comes down, from the plan's corner in tiles. Its top storey whole where it
/// has no walk.
fn roof_of(plan: &crate::structures::Plan) -> Option<(IVec2, IVec2, f32, Vec2)> {
    use crate::structures::{FLIGHT, Purpose};
    let walk = plan
        .rooms
        .iter()
        .filter(|room| room.purpose == Purpose::Walk)
        .map(|room| room.storey)
        .max();
    let storey = walk.unwrap_or_else(|| plan.storeys());
    let floor = f32::from(storey) * crate::sizing::STOREY;
    let on: Vec<_> = plan
        .rooms
        .iter()
        .filter(|room| match walk {
            Some(walk) => room.storey == walk && room.purpose == Purpose::Walk,
            None => room.storey == 0,
        })
        .collect();
    let low = on.iter().map(|room| room.low).reduce(IVec2::min)?;
    let high = on
        .iter()
        .map(|room| room.low + room.size)
        .reduce(IVec2::max)?;

    let mut standing: Vec<Vec2> = plan
        .outside
        .iter()
        .filter(|piece| piece.up.is_some_and(|up| up >= floor - 0.5))
        .map(|piece| piece.at)
        .collect();
    for stair in plan.stairs.iter().filter(|stair| stair.from + 1 == storey) {
        let up = stair.climbs.out();
        for k in 0..FLIGHT {
            standing.push((stair.foot + up * k).as_vec2() + Vec2::splat(0.5));
        }
    }
    standing.extend(
        plan.furnish
            .iter()
            .filter(|piece| piece.storey == storey)
            .map(|piece| piece.tile.as_vec2() + Vec2::splat(0.5)),
    );

    let middle = (low + high).as_vec2() / 2.0;
    let walked = |at: Vec2| {
        on.iter().any(|room| {
            (at - room.low.as_vec2()).min_element() >= 0.0
                && (room.low + room.size).as_vec2().cmpgt(at).all()
        })
    };
    let clear = |at: Vec2| {
        standing
            .iter()
            .map(|thing| thing.distance(at))
            .fold(FOOTING, f32::min)
    };
    let steps = (high - low) * 2;
    let spot = (0..=steps.y)
        .flat_map(|y| (0..=steps.x).map(move |x| low.as_vec2() + IVec2::new(x, y).as_vec2() / 2.0))
        .filter(|at| {
            let inset = (*at - low.as_vec2()).min(high.as_vec2() - *at);
            inset.min_element() >= PARAPET.min((high - low).min_element() as f32 / 2.0)
                && walked(*at)
        })
        .max_by(|a, b| {
            clear(*a)
                .total_cmp(&clear(*b))
                .then(b.distance(middle).total_cmp(&a.distance(middle)))
        })
        .unwrap_or(middle);
    Some((low, high - low, floor, spot))
}

/// Which settlement `at` (world pixels) is inside the reach of, if any.
pub fn town_at(at: Vec2) -> Option<usize> {
    let tile = world_to_tile(at);
    crate::settlement::settlements().iter().position(|row| {
        let reach = tile - row.origin;
        reach.cmpge(IVec2::ZERO).all() && reach.cmplt(row.extent).all()
    })
}

/// How high the roof a creature standing at `at` (world pixels) stands on
/// is, in tiles, if it is on one: what it is drawn lifted by, both ends
/// reading it off where it stands rather than being told.
pub fn perch_at(at: Vec2) -> Option<f32> {
    perches()
        .iter()
        .find(|perch| perch.holds(at))
        .map(|perch| perch.height)
}

/// The perch after the one `at` stands on in its town's round, if it stands
/// on one and its town has another.
fn next_perch(at: Vec2) -> Option<&'static Perch> {
    let all = perches();
    let on = all.iter().position(|perch| perch.holds(at))?;
    let town = all[on].town;
    all[on + 1..]
        .iter()
        .chain(&all[..on])
        .find(|perch| perch.town == town)
}

/// How fast a leg from `from` to `goal` is being covered at `at`:
/// [`Gait::pace`], but a flight set off from a roof launches straight off it
/// at flying speed, with no run-up to make across a tower's top.
pub fn leg_pace(gait: Gait, from: Vec2, at: Vec2, goal: Vec2) -> f32 {
    let gone = match gait == Gait::Fly && perch_at(from).is_some() {
        true => f32::INFINITY,
        false => at.distance(from),
    };
    gait.pace(gone, goal.distance(at))
}

/// One flight from home in how many is a patrol, and how near a point a
/// patrol passes before it turns for the next, in world pixels: wide, so it
/// sweeps round rather than stopping to turn.
const PATROLS_ONE_IN: u32 = 3;
const PASSES_WITHIN: f32 = 48.0;

/// A flight round a town just outside its walls without coming down, then
/// home: half the way round, from the point nearest where it set out, each
/// point out past the walls by its own distance.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Patrol {
    /// The point it is making for.
    pub next: u8,
    /// Points still to pass before it turns for home.
    pub left: u8,
    /// What sets how far out past the walls each point of this patrol is.
    pub seed: u32,
}

impl Patrol {
    /// One flight in [`PATROLS_ONE_IN`] from home, for a creature kept in a
    /// town: never from a roof, which is the round's to leave.
    pub fn from(home: Vec2, at: Vec2, roll: u32) -> Option<Patrol> {
        if perch_at(at).is_some() || roll % PATROLS_ONE_IN != 1 {
            return None;
        }
        kept_to(home)?;
        let around = outline_of(town_at(home)?);
        let next = (0..around.len()).min_by(|a, b| {
            let away = |i: usize| around[i].0.distance(at);
            away(*a).total_cmp(&away(*b))
        })?;
        Some(Patrol {
            next: next as u8,
            left: (around.len() / 2) as u8,
            seed: hash(IVec2::new(roll as i32, PATROL_SALT)),
        })
    }

    /// Where it is making for: the next point, or home once round.
    pub fn goal(self, home: Vec2) -> Vec2 {
        match self.left {
            0 => home,
            _ => patrol_point(home, self.next, self.seed).unwrap_or(home),
        }
    }

    /// Whether it comes down at [`Self::goal`] rather than flying on past.
    pub fn lands(self) -> bool {
        self.left == 0
    }

    /// On to the next point once near enough this one to turn for it; home
    /// after the last. Unchanged while still making for it, and on the way
    /// home, which is a landing.
    pub fn passing(self, home: Vec2, at: Vec2) -> Patrol {
        if self.lands() || self.goal(home).distance(at) > PASSES_WITHIN {
            return self;
        }
        let around = town_at(home).map_or(1, |town| outline_of(town).len().max(1));
        Patrol {
            next: ((usize::from(self.next) + 1) % around) as u8,
            left: self.left - 1,
            ..self
        }
    }

    /// How fast it flies at `at` having set out from `from`: on past each
    /// point without slowing, and easing off only coming in to land.
    pub fn pace(self, home: Vec2, from: Vec2, at: Vec2) -> f32 {
        match self.lands() {
            true => leg_pace(Gait::Fly, from, at, home),
            false => Gait::Fly.pace(at.distance(from), f32::INFINITY),
        }
    }
}

/// How far out past a town's towers a patrol flies, in tiles, either way of
/// which each of its points strays by its own roll, and the longest stretch
/// between two of them.
const PATROL_BEYOND: f32 = 10.0;
const PATROL_SWAY: f32 = 6.0;
const PATROL_STRETCH: f32 = 24.0;
const PATROL_SALT: i32 = 4513;

/// The `i`th point of a patrol `seed` of the town `home` is kept in, in world
/// pixels: out past the walls from its place on the town's outline by
/// [`PATROL_BEYOND`], give or take [`PATROL_SWAY`].
pub fn patrol_point(home: Vec2, i: u8, seed: u32) -> Option<Vec2> {
    kept_to(home)?;
    let around = outline_of(town_at(home)?);
    let (at, out) = *around.get(usize::from(i) % around.len().max(1))?;
    let sway = crate::noise::unit(hash(IVec2::new(seed as i32, i32::from(i)))) * 2.0 - 1.0;
    Some(at + out * (PATROL_BEYOND + PATROL_SWAY * sway) * TILE_SIZE as f32)
}

/// Round a town's towers, anticlockwise, in world pixels, with the way out
/// from it at each point: the hull its towers stand within, a point every
/// [`PATROL_STRETCH`] tiles or less along each side. The hull rather than the
/// walls themselves, so a ward standing proud of the old wall is flown round
/// rather than into, and the loop has no corner turned back on itself.
fn outline_of(town: usize) -> &'static [(Vec2, Vec2)] {
    static OUTLINES: OnceBox<Vec<Vec<(Vec2, Vec2)>>> = OnceBox::new();
    let all = OUTLINES.get_or_init(|| {
        Box::new(
            (0..crate::settlement::settlements().len())
                .map(|town| {
                    let towers: Vec<Vec2> = perches()
                        .iter()
                        .filter(|perch| perch.town == town)
                        .map(|perch| perch.spot)
                        .collect();
                    let hull = hull(towers);
                    let mut around = Vec::new();
                    for (k, a) in hull.iter().enumerate() {
                        let b = hull[(k + 1) % hull.len()];
                        let along = b - *a;
                        let out = Vec2::new(along.y, -along.x).normalize_or_zero();
                        let steps = (along.length() / (PATROL_STRETCH * TILE_SIZE as f32))
                            .ceil()
                            .max(1.0) as usize;
                        for step in 0..steps {
                            around.push((*a + along * (step as f32 / steps as f32), out));
                        }
                    }
                    around
                })
                .collect(),
        )
    });
    all.get(town).map_or(&[], Vec::as_slice)
}

/// The smallest loop with every point of `points` on or inside it,
/// anticlockwise.
fn hull(mut points: Vec<Vec2>) -> Vec<Vec2> {
    points.sort_by(|a, b| a.x.total_cmp(&b.x).then(a.y.total_cmp(&b.y)));
    points.dedup();
    if points.len() < 3 {
        return points;
    }
    let turn = |o: Vec2, a: Vec2, b: Vec2| (a - o).perp_dot(b - o);
    let mut lower: Vec<Vec2> = Vec::new();
    for p in &points {
        while lower.len() >= 2 && turn(lower[lower.len() - 2], lower[lower.len() - 1], *p) <= 0.0 {
            lower.pop();
        }
        lower.push(*p);
    }
    let mut upper: Vec<Vec2> = Vec::new();
    for p in points.iter().rev() {
        while upper.len() >= 2 && turn(upper[upper.len() - 2], upper[upper.len() - 1], *p) <= 0.0 {
            upper.pop();
        }
        upper.push(*p);
    }
    lower.pop();
    upper.pop();
    lower.extend(upper);
    lower
}

/// How far from its home a soaring creature out of any town will fly to a
/// perch, in world pixels.
pub const PERCHES_WITHIN: f32 = 640.0;

/// One flight in how many from home sets out on a round, and one stop in how
/// many on a round ends it with a flight home.
const ROUNDS_ONE_IN: u32 = 2;
const HOME_ONE_IN: u32 = 3;

/// Where a soaring creature flies next, if not somewhere about its home.
///
/// Kept in a town, a flight in [`ROUNDS_ONE_IN`] sets out on a round of its
/// roofs: down on one, on to the next round the walls, and home a stop in
/// [`HOME_ONE_IN`], so it never walks off a roof nor out of the town. `roll`
/// picks.
pub fn flight_goal(home: Vec2, at: Vec2, roll: u32) -> Option<Vec2> {
    if perch_at(at).is_some() {
        return Some(match next_perch(at) {
            Some(next) if !roll.is_multiple_of(HOME_ONE_IN) => next.spot,
            _ => home,
        });
    }
    if !roll.is_multiple_of(ROUNDS_ONE_IN) {
        return None;
    }
    let town = town_at(home);
    let round: Vec<&Perch> = perches()
        .iter()
        .filter(|perch| match town {
            Some(town) => perch.town == town,
            None => perch.middle().distance(home) <= PERCHES_WITHIN,
        })
        .collect();
    round
        .get((roll / ROUNDS_ONE_IN) as usize % round.len().max(1))
        .map(|perch| perch.spot)
}

/// How far a wandering creature strays from where it was generated.
pub fn roams(soars: bool) -> f32 {
    match soars {
        true => SOARS_ROAMS,
        false => ROAMS,
    }
}

/// The footprint a creature walks on, in world units: wider than a player's,
/// since a slime is a ball. Scaled by [`slime_size`], so a split's pair can
/// squeeze between trunks its parent could not.
pub const CREATURE_FEET: f32 = 5.0;

/// How big a slime of this generation is, against the one the tile grew.
pub fn slime_size(generation: u8) -> f32 {
    SLIME_SHRINK.powi(generation as i32)
}

/// Whether a slime of this generation comes apart when it dies, rather than
/// going for good.
pub fn slime_splits(generation: u8) -> bool {
    generation + 1 < SLIME_GENERATIONS
}

/// Which of a tile's slimes this is: nought for the one the tile grew, and
/// each split numbered after it, a pair to a parent.
///
/// A slime's pair are born on its tile and so share its name, and a blow
/// aimed by the tile alone landed on whichever of them the server found
/// first. Numbered the way a heap is, so every slime a tile ever grows has
/// its own and the number alone says how far down the line it is.
pub fn brood_of(parent: u16, nth: u8) -> u16 {
    parent * SLIME_SPLIT_INTO as u16 + 1 + nth as u16
}

/// How many splits down from the tile's own slime this one is.
pub fn generation_of(brood: u16) -> u8 {
    let mut generation = 0;
    let mut first = 0u32;
    let mut width = 1u32;
    while brood as u32 >= first + width {
        first += width;
        width *= SLIME_SPLIT_INTO as u32;
        generation += 1;
    }
    generation
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every slime a tile can ever grow has a number of its own, and the
    /// number says which generation it is.
    #[test]
    fn every_slime_of_a_tile_is_numbered_apart() {
        let mut seen = std::collections::HashSet::new();
        let mut line = vec![0u16];
        seen.insert(0);
        for generation in 0..SLIME_GENERATIONS {
            let mut next = Vec::new();
            for &brood in &line {
                assert_eq!(generation_of(brood), generation, "{brood}");
                if slime_splits(generation) {
                    for nth in 0..SLIME_SPLIT_INTO {
                        let child = brood_of(brood, nth);
                        assert!(seen.insert(child), "{child} named twice");
                        next.push(child);
                    }
                }
            }
            line = next;
        }
        assert!(line.is_empty(), "the last generation split");
        assert_eq!(seen.len(), 7, "one, a pair, and a pair each");
    }

    #[test]
    fn a_slime_shrinks_with_every_split() {
        assert_eq!(slime_size(0), 1.0);
        assert!(slime_size(1) < 1.0 && slime_size(2) < slime_size(1));
    }

    /// Nothing that walks is generated standing in a pond.
    #[test]
    fn nothing_is_generated_in_the_water() {
        for y in -300..300 {
            for x in -300..300 {
                let tile = IVec2::new(x, y);
                if is_water(tile) {
                    assert!(!creature_at(tile), "something is swimming at {tile}");
                }
            }
        }
    }

    /// A worm is drawn as a hole in dirt, so grass must never hold one.
    #[test]
    fn a_worm_only_burrows_in_bare_earth() {
        let mut found = 0;
        for y in -300..300 {
            for x in -300..300 {
                let tile = IVec2::new(x, y);
                if !worm_at(tile) {
                    continue;
                }
                found += 1;
                for corner in [IVec2::ZERO, IVec2::X, IVec2::Y, IVec2::ONE] {
                    assert!(is_dirt(tile + corner), "a worm in the grass at {tile}");
                }
            }
        }
        assert!(
            found > 0,
            "no worm in three hundred and sixty thousand tiles"
        );
    }

    /// Every tile a settlement builds on or lays out, and every tile round it.
    fn built_tiles() -> Vec<IVec2> {
        crate::settlement::settlements()
            .iter()
            .flat_map(|settlement| {
                let (low, high) = (settlement.origin, settlement.origin + settlement.extent);
                (low.y..high.y).flat_map(move |y| (low.x..high.x).map(move |x| IVec2::new(x, y)))
            })
            .filter(|tile| crate::structures::covers(*tile))
            .collect()
    }

    /// Nothing is grown in a house, on a square or in a lane: a worm came up
    /// through the inn's floor and slimes sat on Long Field's square. A
    /// guardian at its post is put there, not grown.
    #[test]
    fn nothing_is_grown_on_built_ground() {
        let built = built_tiles();
        assert!(built.len() > 100, "no village to stand in: {}", built.len());
        for tile in built {
            assert!(
                !creature_at(tile) || posts().contains_key(&tile),
                "a creature grown on built ground at {tile}"
            );
        }
    }

    /// The worm roll falls on built ground somewhere, so the test above has
    /// something to refuse.
    #[test]
    fn the_village_would_have_grown_worms() {
        let rolled = built_tiles()
            .into_iter()
            .filter(|tile| hash(*tile + WORM_SALT).is_multiple_of(WORM_SHARE))
            .count();
        assert!(rolled > 0, "no worm was ever rolled on built ground");
    }

    /// A step onto built ground strays; one off it, or along it, does not.
    #[test]
    fn a_creature_steps_off_built_ground_but_not_onto_it() {
        let size = crate::TILE_SIZE as f32;
        let middle = |tile: IVec2| (tile.as_vec2() + Vec2::splat(0.5)) * size;
        let (on, off) = built_tiles()
            .into_iter()
            .find_map(|tile| {
                [IVec2::X, IVec2::NEG_X, IVec2::Y, IVec2::NEG_Y]
                    .into_iter()
                    .map(|way| tile + way)
                    .find(|next| wild(middle(*next)))
                    .map(|next| (middle(tile), middle(next)))
            })
            .expect("built ground has an edge");
        assert!(!wild(on) && wild(off));
        assert!(strays(off, on), "walked onto the village");
        assert!(!strays(on, off), "kept from walking out of it");
        assert!(
            !strays(off, off + Vec2::splat(0.1)),
            "a step on open ground"
        );
    }

    /// A creature wades in off the bank, stops short of the deep, and walks
    /// back out of it.
    #[test]
    fn a_creature_keeps_to_the_shallows() {
        let size = crate::TILE_SIZE as f32;
        let middle = |tile: IVec2| (tile.as_vec2() + Vec2::splat(0.5)) * size;
        let deep = (-300..300)
            .flat_map(|y| (-300..300).map(move |x| IVec2::new(x, y)))
            .find(|tile| crate::terrain::from_the_bank(*tile, 5).is_some_and(|out| out >= 4.0))
            .expect("a pond with a middle");
        let (walk, shore) = [IVec2::X, IVec2::NEG_X, IVec2::Y, IVec2::NEG_Y]
            .into_iter()
            .find_map(|way| {
                let walk: Vec<IVec2> = (0..12).map(|k| deep + way * k).collect();
                let shore = walk.iter().position(|tile| !is_water(*tile))?;
                Some((walk, shore))
            })
            .expect("a bank in a straight line from it");
        let (dry, wet) = (middle(walk[shore]), middle(walk[shore - 1]));
        assert!(!founders(dry, wet), "kept from the shallows");
        assert!(!out_of_its_depth(wet));
        let step = (1..shore)
            .rev()
            .find(|k| founders(middle(walk[*k]), middle(walk[*k - 1])))
            .expect("never out of its depth");
        assert!(out_of_its_depth(middle(walk[step - 1])));
        assert!(
            !founders(middle(walk[step - 1]), middle(walk[step])),
            "kept out in the deep"
        );
    }

    /// Sparse enough that a field is not a zoo. The shares were chosen for
    /// these numbers and a change to either would be felt before it was seen.
    #[test]
    fn creatures_are_scattered_rather_than_crowded() {
        let mut creatures = 0;
        let mut tiles = 0;
        for y in -200..200 {
            for x in -200..200 {
                tiles += 1;
                creatures += usize::from(creature_at(IVec2::new(x, y)));
            }
        }
        let share = creatures as f32 / tiles as f32;
        assert!(
            (0.0005..0.05).contains(&share),
            "a creature on {share} of the world"
        );
    }
}

/// Which kind of living thing the world grows: the behaviour a row is given,
/// rather than the row itself.
#[cfg_attr(feature = "bevy", derive(bevy_reflect::Reflect))]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Creature {
    /// Stands, hops and flies.
    Bird,
    /// Gives chase, and is the only one that does.
    Slime,
    /// Sits, and tucks in when something comes near.
    Turtle,
    /// Burrows, and surfaces in bare earth.
    Worm,
    /// Walks the overworld, turned eight ways.
    Dragon,
    /// Runs in a pack off a den, and breaks with it.
    Wolf,
}

/// The row a creature the world grew is: which of twelve birds or three
/// slimes is the roll's to pick.
pub fn grown(kind: Creature, roll: u32) -> NpcId {
    NpcId::of(match kind {
        Creature::Bird => BIRDS[roll as usize % BIRDS.len()],
        Creature::Slime => SLIMES[roll as usize % SLIMES.len()],
        Creature::Turtle => "box-turtle",
        Creature::Worm => "garden-worm",
        Creature::Dragon => "dragon",
        Creature::Wolf => "wolf",
    })
}

/// Which kind a row is, by the behaviour its tags give it, or `None`
/// for a row the world does not grow.
pub fn kind_of(npc: NpcId) -> Option<Creature> {
    npc.traits()
        .iter()
        .map(|trait_| match trait_ {
            Trait::Flies => Creature::Bird,
            Trait::Splits => Creature::Slime,
            Trait::Burrows => Creature::Worm,
            Trait::Shell => Creature::Turtle,
            Trait::Soars => Creature::Dragon,
            Trait::Packs => Creature::Wolf,
        })
        .next()
}

#[cfg(test)]
mod grown_tests {
    use super::*;

    #[test]
    fn a_grown_row_is_the_kind_it_was_grown_as() {
        for kind in [
            Creature::Bird,
            Creature::Slime,
            Creature::Turtle,
            Creature::Worm,
            Creature::Dragon,
            Creature::Wolf,
        ] {
            for roll in 0..16 {
                assert_eq!(kind_of(grown(kind, roll)), Some(kind));
            }
        }
        assert_eq!(kind_of(NpcId::of("adventurer")), None);
    }

    #[test]
    fn a_den_is_rare_out_in_the_wild_and_runs_a_pack() {
        let dens: Vec<(IVec2, u32)> = (-300..300)
            .flat_map(|y| (-300..300).map(move |x| IVec2::new(x, y)))
            .filter_map(|tile| den_at(tile).map(|roll| (tile, roll)))
            .collect();
        assert!(!dens.is_empty(), "no wolves anywhere");
        assert!(dens.len() < 100, "{} dens", dens.len());
        for (tile, roll) in dens {
            assert!(wild((tile.as_vec2() + Vec2::splat(0.5)) * TILE_SIZE as f32));
            assert!((PACK_FEWEST..=PACK_MOST).contains(&pack_of(roll)));
        }
    }

    #[test]
    fn a_soaring_creature_walks_runs_and_flies_by_how_far_it_goes() {
        assert_eq!(Gait::for_leg(false, 10_000.0), Gait::Walk);
        assert_eq!(Gait::for_leg(true, 60.0), Gait::Walk);
        assert_eq!(Gait::for_leg(true, 200.0), Gait::Run);
        assert_eq!(Gait::for_leg(true, 400.0), Gait::Fly);
        const { assert!(SOARS_ROAMS > TAKES_WING, "it could never fly") };
    }

    #[test]
    fn a_flight_runs_up_takes_off_and_comes_in_to_land() {
        let far = TAKES_WING + 1.0;
        let read = |gone: f32| Gait::of(Gait::Fly.pace(gone, far - gone));
        assert_eq!(read(0.0), Some(Gait::Walk));
        assert_eq!(read(40.0), Some(Gait::Run));
        assert_eq!(read(far / 2.0), Some(Gait::Fly));
        assert_eq!(Gait::Fly.pace(far / 2.0, far / 2.0), SOAR);
        assert_eq!(read(far - 40.0), Some(Gait::Run));
        assert_eq!(read(far), Some(Gait::Walk), "the last few steps");
    }

    /// Coming in to land, where it will stand is read off how fast it goes.
    #[test]
    fn a_landing_is_seen_coming_from_its_speed() {
        for left in [8.0, 40.0, 72.0, 110.0] {
            let speed = Gait::Fly.pace(f32::INFINITY, left);
            assert!(speed < SOAR, "easing off by {left}");
            let stops = stops_at(Vec2::ZERO, Vec2::new(0.0, speed));
            assert!((stops.y - left).abs() < 0.01, "{left}: {stops}");
        }
        assert_eq!(stops_at(Vec2::ONE, Vec2::ZERO), Vec2::ONE);
    }

    #[test]
    fn a_walk_is_one_pace_throughout() {
        assert_eq!(Gait::Walk.pace(0.0, 0.0), AMBLE);
        assert_eq!(Gait::Walk.pace(1000.0, 1000.0), AMBLE);
    }

    #[test]
    fn every_gait_is_read_back_off_its_own_speed() {
        for gait in [Gait::Walk, Gait::Run, Gait::Fly] {
            assert_eq!(Gait::of(gait.speed()), Some(gait));
        }
        assert_eq!(Gait::of(0.0), None);
    }

    /// A patrol sets out from home, sweeps round its town just outside the
    /// walls at flying speed without coming down, a line of its own each time,
    /// and only then turns for home and lands there.
    #[test]
    fn a_patrol_flies_round_the_town_and_home() {
        let home = posts()
            .keys()
            .map(|tile| (tile.as_vec2() + Vec2::splat(0.5)) * TILE_SIZE as f32)
            .next()
            .expect("a dragon's post");
        let town = town_at(home).expect("posted in a town");
        let around = outline_of(town);
        assert!(around.len() > 8, "a patrol of {} points", around.len());
        let towers: Vec<Vec2> = perches()
            .iter()
            .filter(|p| p.town == town)
            .map(|p| p.spot)
            .collect();
        let tiles = TILE_SIZE as f32;
        for (i, (on, out)) in around.iter().enumerate() {
            assert!(
                towers.iter().all(|t| (*t - *on).dot(*out) <= 0.5),
                "point {i}: a tower stands outside the outline"
            );
            let point = patrol_point(home, i as u8, 7).expect("a point");
            let beyond = (point - *on).dot(*out) / tiles;
            assert!(
                (PATROL_BEYOND - PATROL_SWAY - 0.01..=PATROL_BEYOND + PATROL_SWAY + 0.01)
                    .contains(&beyond),
                "point {i} {beyond} tiles out"
            );
        }
        let line = |seed| (0..around.len() as u8).map(move |i| patrol_point(home, i, seed));
        assert!(line(7).ne(line(8)), "every patrol flies the same line");
        assert_eq!(Patrol::from(home, home, 0), None);
        assert_eq!(
            Patrol::from(Vec2::new(-1.0e6, 0.0), Vec2::new(-1.0e6, 0.0), 1),
            None
        );
        let roof = perches().iter().find(|p| p.town == town).unwrap().spot;
        assert_eq!(Patrol::from(home, roof, 1), None, "not from a roof");

        let mut patrol = Patrol::from(home, home, 1).expect("sets out");
        let (from, mut at) = (home, home);
        let mut passed = 0;
        for _ in 0..200_000 {
            let was = patrol;
            patrol = patrol.passing(home, at);
            passed += usize::from(patrol != was);
            if patrol.lands() && at.distance(home) < 1.0 {
                break;
            }
            let pace = patrol.pace(home, from, at);
            if !patrol.lands() && at.distance(from) > 2000.0 {
                assert_eq!(pace, SOAR, "slowed on a patrol");
            }
            let toward = patrol.goal(home) - at;
            at += toward.normalize_or_zero() * (pace / 60.0).min(toward.length());
        }
        assert_eq!(passed, around.len() / 2, "half the way round passed");
        assert!(patrol.lands() && at.distance(home) < 1.0, "home again");
    }

    /// A corner tower's perch is the floor of its roof walk, not the top of
    /// the storey the walk counts as, and however it is turned a creature
    /// comes down on the walk clear of the flag flown from it.
    #[test]
    fn a_creature_comes_down_on_a_roof_walk_clear_of_its_flag() {
        let row = crate::settlement::buildings()
            .iter()
            .find(|row| row.slug == "corner-tower")
            .expect("a corner tower");
        use crate::structures::Side;
        for facing in [Side::North, Side::East, Side::South, Side::West] {
            let plan = row.facing(facing).expect("raised");
            let (low, size, height, spot) = roof_of(plan).expect("a roof walk");
            assert_eq!(height, 3.0 * crate::sizing::STOREY, "{facing:?}");
            let flag = plan
                .outside
                .iter()
                .find(|piece| piece.piece.starts_with("flag"))
                .expect("a flag on the walk")
                .at;
            assert!(
                spot.distance(flag) >= FOOTING,
                "{facing:?}: {spot} by {flag}"
            );
            let inset = (spot - low.as_vec2()).min((low + size).as_vec2() - spot);
            assert!(inset.min_element() >= PARAPET, "{facing:?}: on the parapet");
        }
        for perch in perches() {
            assert_eq!(perch_at(perch.spot), Some(perch.height), "{perch:?}");
        }
    }

    /// A tower's flat top is a perch, up its storeys. From home every other
    /// flight sets out on a round of the town's roofs, which goes on from
    /// one to the next all the way round and home now and then, and never
    /// to a roof outside the town.
    #[test]
    fn a_soaring_creature_makes_rounds_of_its_towns_roofs() {
        let tower = perches()
            .iter()
            .find(|perch| perch.height >= 3.0 * crate::sizing::STOREY)
            .expect("Rareford's towers are perches");
        assert_eq!(perch_at(tower.middle()), Some(tower.height));
        assert_eq!(perch_at(Vec2::new(-1.0e6, -1.0e6)), None);

        let home = posts()
            .keys()
            .map(|tile| (tile.as_vec2() + Vec2::splat(0.5)) * TILE_SIZE as f32)
            .next()
            .expect("a dragon's post");
        let town = town_at(home).expect("posted in a town");
        let round: Vec<&Perch> = perches().iter().filter(|p| p.town == town).collect();
        assert!(round.len() > 3, "a round of {} roofs", round.len());
        assert!(
            round
                .iter()
                .all(|perch| town_at(perch.middle()) == Some(town)),
            "a roof outside the town"
        );

        let goals: Vec<_> = (0..8)
            .filter_map(|roll| flight_goal(home, home, roll))
            .collect();
        assert!(!goals.is_empty(), "never sets out");
        assert!(goals.len() < 8, "never rests at home");
        assert!(goals.iter().all(|goal| town_at(*goal) == Some(town)));

        let mut at = round[0].spot;
        for _ in 0..round.len() {
            let went: Vec<_> = (0..6)
                .filter_map(|roll| flight_goal(home, at, roll))
                .collect();
            assert!(went.contains(&home), "never home from a roof");
            let next = *went.iter().find(|goal| **goal != home).expect("no round");
            assert_ne!(next, at);
            at = next;
        }
        assert_eq!(at, round[0].spot, "the round comes back where it began");

        assert_eq!(rests(home, home), Some(KEPT_RESTS), "on watch in its pit");
        assert_eq!(rests(home, round[0].spot), Some(PERCHED_RESTS));
        assert_eq!(rests(Vec2::new(-1.0e6, 0.0), Vec2::new(-1.0e6, 0.0)), None);
    }

    /// The realm's dragon keeps its post on the floor of Rareford's dragon
    /// pit, and none roost in the wild.
    #[test]
    fn the_realms_dragon_keeps_its_post_in_rareford_dragon_pit() {
        let pit = crate::settlement::settlements()
            .iter()
            .find(|row| row.slug == "rareford")
            .and_then(|row| {
                row.grounds
                    .iter()
                    .find(|laid| laid.name.as_deref() == Some("the dragon pit"))
            })
            .expect("Rareford has a dragon pit");
        let roosts: Vec<IVec2> = posts()
            .iter()
            .filter(|(_, npc)| kind_of(**npc) == Some(Creature::Dragon))
            .map(|(at, _)| *at)
            .collect();
        assert_eq!(roosts.len(), 1, "one dragon, Rareford's");
        assert!(pit.holds(roosts[0]));
        assert!(
            crate::settlement::dug(roosts[0].as_vec2() + Vec2::splat(0.5)) > 0.0,
            "down in it"
        );
        assert!(dragon_at(roosts[0]) && creature_at(roosts[0]));
        let home = (roosts[0].as_vec2() + Vec2::splat(0.5)) * TILE_SIZE as f32;
        let pen = kept_to(home).expect("kept to its pit");
        let reach = DRAGON_REACH * TILE_SIZE as f32;
        let walls = Rect::from_corners(
            pit.low.as_vec2() * TILE_SIZE as f32,
            (pit.low + pit.size).as_vec2() * TILE_SIZE as f32,
        );
        for corner in [pen.min, pen.max] {
            assert!((corner - walls.min).min_element() >= reach - 0.01);
            assert!((walls.max - corner).min_element() >= reach - 0.01);
        }
        assert!(
            pen.size().max_element() > TAKES_WING,
            "room to fly across, not only walk"
        );
        assert_eq!(kept_to(Vec2::new(-1.0e6, 0.0)), None);
        assert!(!dragon_at(IVec2::new(-36, -37)), "the wild roost is gone");
        assert!(NpcId::of("dragon").sides_with_players());
    }
}
