//! Walking distance in world units, the same units every leash is written in,
//! for both ends. Water is swimmable, so dear rather than walled off; rock is
//! not.

use bevy_math::{IVec2, Vec2};

use crate::chunk::{TILE_SIZE, world_to_tile};
use crate::estate::Stamp;
use crate::gates::covers;
use crate::height::{height, walkable};
use crate::memo::TileMap;
use crate::structures::{Built, House};
use crate::terrain::water_depth;

/// One tile, so a leash means the same measured either way.
pub const STEP: u32 = TILE_SIZE;

/// Extra for the deepest water, scaled by depth in [`crossing`]. A pond is a
/// dozen tiles across, so crossing it must cost more than walking round.
pub const WADE: u32 = STEP * 6;

/// How much further than the straight line a walker may be asked to look when
/// something is in the way.
const DETOUR: u32 = 5;

/// The most a route may ever cost.
pub const ROUTE_CAP: u32 = STEP * 40;

/// What a caller already knows about the ground, so a route need not ask the
/// noise for it. `None` falls through to [`crate::height`], which is the same
/// answer for more work.
pub trait Known {
    /// Whether a tile can be stood on, where already worked out.
    fn walkable(&self, tile: IVec2) -> Option<bool>;
    /// A tile's elevation, where already worked out.
    fn height(&self, tile: IVec2) -> Option<i32>;
}

/// Who a route is for, which decides what of anything built it goes round.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Walker {
    /// Goes indoors: round a house's walls and in by its door.
    #[default]
    Folk,
    /// Does not: round a house's whole footprint, and round a lift's shaft.
    Beast,
}

/// Knows only the ground the process has laid (see [`crate::laid`]), which
/// [`walkable`] reads for itself; every other answer is the noise's own, and
/// the same.
pub struct Unknown;

impl Known for Unknown {
    fn walkable(&self, _: IVec2) -> Option<bool> {
        None
    }

    fn height(&self, tile: IVec2) -> Option<i32> {
        crate::laid::height(tile)
    }
}

/// Whether a step from `here` in this direction can be taken at all. A
/// diagonal has to clear both tiles it passes between: two walls at a corner
/// leave a gap nothing can walk through.
pub fn passable(here: IVec2, way: IVec2, walker: Walker) -> bool {
    let walkable = |tile: IVec2| walkable(tile) && !covers(tile);
    if !walkable(here + way) {
        return false;
    }
    if way.x != 0
        && way.y != 0
        && !(walkable(here + IVec2::new(way.x, 0)) && walkable(here + IVec2::new(0, way.y)))
    {
        return false;
    }
    crate::bridge::lets(here, way) && House::built(|built| built.lets(here, way, walker))
}

/// What to spend looking for a way from `here` to `goal`. A cliff's ramp may
/// be twenty tiles along the wall, so levels are asked first.
pub fn budget(here: Vec2, goal: Vec2, known: &impl Known) -> u32 {
    allowed(straight(here, goal), blocked(here, goal, known))
}

fn allowed(straight: u32, blocked: bool) -> u32 {
    if blocked {
        straight.saturating_mul(DETOUR).min(ROUTE_CAP)
    } else {
        straight.min(ROUTE_CAP)
    }
}

fn straight(here: Vec2, goal: Vec2) -> u32 {
    here.distance(goal) as u32 + STEP * 4
}

/// Tiles down a field [`Field::ahead`] looks for a straight line to.
const LOOKS_AHEAD: u32 = 16;

/// Whether a body `feet` wide walks from `here` to `goal` in a straight line: the line down its
/// middle and the two down its sides.
pub fn clear_for(here: Vec2, goal: Vec2, feet: f32) -> bool {
    let side = (goal - here).perp().normalize_or_zero() * feet;
    [Vec2::ZERO, side, -side]
        .into_iter()
        .all(|off| !blocked(here + off, goal + off, &Unknown))
}

/// Whether the straight line from `here` cannot be walked to `goal`: a change of level, or rock
/// somewhere along it. A walker for whom this is false has no use for a route.
pub fn blocked(here: Vec2, goal: Vec2, known: &impl Known) -> bool {
    let level = |at: Vec2| {
        let tile = world_to_tile(at);
        known.height(tile).unwrap_or_else(|| height(tile))
    };
    level(here) != level(goal)
        || crosses_rock(here, goal, known)
        || crosses_built(here, goal)
        || crosses_tower(here, goal)
}

/// Whether the straight line between two points passes through a dock
/// tower's core or shafts on its way between two points outside both: a
/// door lets it into the stair hall, but no door on the far side lets it out
/// to the foot of the lift.
pub fn crosses_tower(here: Vec2, goal: Vec2) -> bool {
    crate::built_index::current(|index| {
        if index.tower_at(here).is_some() || index.tower_at(goal).is_some() {
            return false;
        }
        let steps = (here.distance(goal) / TILE_SIZE as f32).ceil() as i32;
        (1..steps).any(|step| {
            index
                .tower_at(here.lerp(goal, step as f32 / steps as f32))
                .is_some()
        })
    })
}

/// Whether the straight line between two points goes through a wall or into
/// anything built, a tile at a time. Not for a walker already standing on
/// something solid, which is up on it -- a tower's deck -- and walks it flat.
pub fn crosses_built(here: Vec2, goal: Vec2) -> bool {
    House::built(|built| {
        let mut was = world_to_tile(here);
        if !built.open(was, Walker::Folk) {
            return false;
        }
        let steps = (here.distance(goal) / TILE_SIZE as f32).ceil() as i32;
        (1..=steps).any(|step| {
            let along = world_to_tile(here.lerp(goal, step as f32 / steps as f32));
            let way = along - was;
            was = along;
            way != IVec2::ZERO
                && !(crate::bridge::lets(along - way, way)
                    && built.lets(along - way, way, Walker::Folk))
        })
    })
}

/// Whether a blow from `here` to `goal` on the ground would have to cross
/// ground nobody stands on. Not the walking rule: a change of level alone, or
/// a building's footprint, stops a walker but not a blade.
pub fn steel_stopped(here: Vec2, goal: Vec2) -> bool {
    let steps = (here.distance(goal) / (TILE_SIZE as f32 / 2.0))
        .ceil()
        .max(1.0) as i32;
    (1..steps).any(|step| {
        let along = world_to_tile(here.lerp(goal, step as f32 / steps as f32));
        !crate::laid::walkable(along).unwrap_or_else(|| walkable(along))
    })
}

/// Whether the straight line between two points runs into rock, sampled a tile at a time.
fn crosses_rock(here: Vec2, goal: Vec2, known: &impl Known) -> bool {
    let steps = (here.distance(goal) / TILE_SIZE as f32).ceil() as i32;
    (1..=steps).any(|step| {
        let along = world_to_tile(here.lerp(goal, step as f32 / steps as f32));
        !known.walkable(along).unwrap_or_else(|| walkable(along)) || covers(along)
    })
}

/// What stepping onto a tile costs: a step, and more for deeper water but
/// on a bridge's deck.
pub fn crossing(tile: IVec2) -> u32 {
    let depth = water_depth(tile);
    if depth <= 0.0 || crate::bridge::deck(tile).is_some() {
        return STEP;
    }
    STEP + (depth * WADE as f32) as u32
}

/// Costs from one source, spread until the budget runs out. Stored by cost
/// so it answers both distance ([`Field::reach`]) and heading ([`Field::step`]).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Field {
    cost: TileMap<IVec2, u32>,
    walker: Walker,
    /// [`Field::downhill`]'s answers until [`Field::look_afresh`] or the world they were read in
    /// changes: a squad's bodies walk one way, and each looked down it tile by tile for itself.
    looked: TileMap<IVec2, Option<IVec2>>,
    looked_in: Option<Seen>,
    worked_out: u64,
}

/// What a step off a field reads beside its costs: the estate, how much of the world is made,
/// and the doors.
type Seen = (Stamp, u64, u64);

fn seen() -> Seen {
    // Doors are no part of a step today; kept in so one that becomes part is never answered from
    // before it swung.
    (
        crate::estate::stamp(),
        crate::memo::made(),
        crate::great_doors::swung(),
    )
}

/// Eight ways so paths don't staircase; diagonals cost their real length
/// (x1.41) or going round a square is cheaper than across it.
const WAYS: [(IVec2, u32); 8] = [
    (IVec2::new(1, 0), 100),
    (IVec2::new(-1, 0), 100),
    (IVec2::new(0, 1), 100),
    (IVec2::new(0, -1), 100),
    (IVec2::new(1, 1), 141),
    (IVec2::new(1, -1), 141),
    (IVec2::new(-1, 1), 141),
    (IVec2::new(-1, -1), 141),
];

#[cfg(test)]
thread_local! {
    /// Every spread on this thread asks the world each time and files its costs by hash, as it
    /// did before it kept what it asked: for a test to hold the keeping to.
    static READ_THROUGH: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Tiles to a side of the most a spread files in a row-major grid round its source; a budget
/// past it files what it reaches further out by hash.
const MOST_GRIDDED: u32 = 128;

/// What one spread has found of a tile.
#[derive(Clone, Copy, Default)]
struct Asked {
    /// The cheapest way to it yet.
    best: Option<u32>,
    walkable: Option<bool>,
    /// [`Built::lot`].
    lot: Option<u8>,
    crossing: Option<u32>,
}

/// Every tile a spread asks about: within the farthest its budget walks, and the ring past that
/// it looks into, by place in a grid; anywhere else, by hash.
struct Tiles {
    low: IVec2,
    side: i32,
    grid: Vec<Asked>,
    past: TileMap<IVec2, Asked>,
}

impl Tiles {
    fn round(from: IVec2, budget: u32) -> Self {
        // No step costs less than a straight one over dry ground, so nothing reached is further
        // than that many steps in either axis.
        let reach = (budget / STEP).saturating_add(1).min(MOST_GRIDDED) as i32;
        let side = 2 * reach + 1;
        #[cfg(test)]
        let side = match READ_THROUGH.get() {
            true => 0,
            false => side,
        };
        Tiles {
            low: from - IVec2::splat(reach),
            side,
            grid: vec![Asked::default(); (side * side) as usize],
            past: TileMap::default(),
        }
    }

    fn at(&mut self, tile: IVec2) -> &mut Asked {
        let at = tile - self.low;
        match at.cmpge(IVec2::ZERO).all() && at.cmplt(IVec2::splat(self.side)).all() {
            true => &mut self.grid[(at.y * self.side + at.x) as usize],
            false => self.past.entry(tile).or_default(),
        }
    }

    /// Everything asked of the world forgotten, and the costs found so far kept.
    fn forget_asked(&mut self) {
        for asked in self.grid.iter_mut().chain(self.past.values_mut()) {
            *asked = Asked {
                best: asked.best,
                ..Asked::default()
            };
        }
    }

    fn costs(self) -> TileMap<IVec2, u32> {
        let (low, side) = (self.low, self.side.max(1));
        let gridded = self.grid.into_iter().enumerate().filter_map(|(at, asked)| {
            let at = IVec2::new(at as i32 % side, at as i32 / side);
            Some((low + at, asked.best?))
        });
        let past = self
            .past
            .into_iter()
            .filter_map(|(tile, asked)| Some((tile, asked.best?)));
        gridded.chain(past).collect()
    }
}

/// What a spread has asked of each tile, remembered for the length of the
/// spread: Dijkstra wants the same answer up to nine times.
struct Standing<'a, K> {
    known: &'a K,
    tiles: Tiles,
    walker: Walker,
    /// The estate and how much of the world was made when what is kept was asked: a place laid
    /// out or a province's roads worked out meanwhile, by this spread or any other thread, may
    /// answer otherwise now.
    as_of: (Stamp, u64),
}

impl<'a, K: Known> Standing<'a, K> {
    fn new(known: &'a K, walker: Walker, tiles: Tiles) -> Self {
        Self {
            known,
            tiles,
            walker,
            as_of: (crate::estate::stamp(), crate::memo::made()),
        }
    }

    /// Everything asked forgotten if the world has changed since it was.
    fn as_it_stands(&mut self) {
        let now = (crate::estate::stamp(), crate::memo::made());
        if now != self.as_of {
            self.tiles.forget_asked();
            self.as_of = now;
        }
    }

    /// The caller's answer where it has one, and the world's where it has not: a route may leave
    /// the ground that has been paid for ahead of time, and it still has to arrive.
    fn walkable(&mut self, tile: IVec2) -> bool {
        if let Some(known) = self.known.walkable(tile) {
            return known && !covers(tile);
        }
        #[cfg(test)]
        if READ_THROUGH.get() {
            return walkable(tile) && !covers(tile);
        }
        *self
            .tiles
            .at(tile)
            .walkable
            .get_or_insert_with(|| walkable(tile) && !covers(tile))
    }

    fn lot(&mut self, tile: IVec2) -> u8 {
        *self
            .tiles
            .at(tile)
            .lot
            .get_or_insert_with(|| House::built(|built| built.lot(tile)))
    }

    fn crossing(&mut self, tile: IVec2) -> u32 {
        #[cfg(test)]
        if READ_THROUGH.get() {
            return crossing(tile);
        }
        *self
            .tiles
            .at(tile)
            .crossing
            .get_or_insert_with(|| crossing(tile))
    }

    fn passable(&mut self, here: IVec2, way: IVec2) -> bool {
        if !self.walkable(here + way) {
            return false;
        }
        if way.x != 0
            && way.y != 0
            && !(self.walkable(here + IVec2::new(way.x, 0))
                && self.walkable(here + IVec2::new(0, way.y)))
        {
            return false;
        }
        if !crate::bridge::lets(here, way) {
            return false;
        }
        #[cfg(test)]
        if READ_THROUGH.get() {
            return House::built(|built| built.lets(here, way, self.walker));
        }
        let walker = self.walker;
        Built::lets_by(here, way, walker, |tile| self.lot(tile))
    }

    /// Whether the spread reaches a tile of a gate's rock from `here`: square
    /// on, from ground a body stepping back out of it can stand on.
    fn out_of_rock(&self, here: IVec2, way: IVec2) -> bool {
        let there = here + way;
        (way.x == 0 || way.y == 0)
            && covers(there)
            && self
                .known
                .walkable(there)
                .unwrap_or_else(|| walkable(there))
    }
}

impl Field {
    /// Dijkstra, since tiles cost differently. The budget bounds the work,
    /// independent of world size.
    pub fn spread(from: IVec2, budget: u32, known: &impl Known) -> Field {
        Field::spread_for(from, budget, known, Walker::Folk)
    }

    /// [`Field::spread`] for `walker`, round whatever of anything built it
    /// does not go into.
    pub fn spread_for(from: IVec2, budget: u32, known: &impl Known, walker: Walker) -> Field {
        let mut standing = Standing::new(known, walker, Tiles::round(from, budget));
        // `BinaryHeap` is a max-heap, hence `Reverse`.
        let mut edge = std::collections::BinaryHeap::new();
        standing.tiles.at(from).best = Some(0);
        edge.push(std::cmp::Reverse((0u32, from.x, from.y)));

        while let Some(std::cmp::Reverse((so_far, x, y))) = edge.pop() {
            let here = IVec2::new(x, y);
            // Stale entry reached by a dearer route.
            if standing
                .tiles
                .at(here)
                .best
                .is_some_and(|best| so_far > best)
            {
                continue;
            }
            standing.as_it_stands();
            // A body held out of a gate's rock can still stand on a tile whose
            // middle is in it, so such a tile is given its way out, and no way
            // on through the rock.
            if here != from && covers(here) {
                continue;
            }
            for (way, share) in WAYS {
                let there = here + way;
                if !standing.passable(here, way) && !standing.out_of_rock(here, way) {
                    continue;
                }
                let step = standing.crossing(there) * share / 100;
                let total = so_far + step;
                if total > budget {
                    continue;
                }
                let best = &mut standing.tiles.at(there).best;
                if best.is_none_or(|best| total < best) {
                    *best = Some(total);
                    edge.push(std::cmp::Reverse((total, there.x, there.y)));
                }
            }
        }
        Field {
            cost: standing.tiles.costs(),
            walker,
            ..Field::default()
        }
    }

    /// `None` for both too far and unreachable: a leash fails either way.
    pub fn reach(&self, at: Vec2) -> Option<u32> {
        self.cost.get(&world_to_tile(at)).copied()
    }

    /// Heading toward the source via the cheapest neighbour; `None` outside
    /// the field, where callers fall back to the straight line, but from
    /// ground the field could never reach beside it; see [`Field::onto`].
    pub fn step(&self, at: Vec2) -> Option<Vec2> {
        let here = world_to_tile(at);
        let Some(&mine) = self.cost.get(&here) else {
            return self.onto(at, here);
        };
        let (best, _) = WAYS
            .iter()
            .filter_map(|(way, _)| {
                // Asked again here and not only in the spread: the field is read from wherever a
                // body is standing, which is not always a tile the spread ever reached.
                if !passable(here, *way, self.walker) {
                    return None;
                }

                let there = here + *way;
                Some((*way, *self.cost.get(&there)?))
            })
            // Only downhill, as `downhill` has it. A source in rock is spread
            // from but never stepped into, so the tiles beside it are each the
            // cheapest way left: sent uphill out of one, a slime came straight
            // back down and stood dithering across a tile's edge at full pace.
            .filter(|(_, cost)| *cost < mine)
            .min_by_key(|(way, cost)| (*cost, way.x, way.y))?;
        // At the source; a heading would walk past it.
        if mine == 0 {
            return None;
        }
        // By anything built, at the next tile's middle: along a tile's edge a
        // body is sent into a wall's end, or against the frame of a door one
        // tile wide.
        if crate::built_index::BuiltIndex::world().near(here)
            || House::built(|built| built.beside(here))
        {
            let next = (here + best).as_vec2() + Vec2::splat(0.5);
            return Some((next * TILE_SIZE as f32 - at).normalize_or_zero());
        }
        Some(best.as_vec2().normalize_or_zero())
    }

    /// From a tile no spread can reach, at the middle of the cheapest one beside it that one did.
    /// The high half of a cut corner is stood on: walked by the straight line from there, a body
    /// crawled along the cut until it counted itself stuck.
    fn onto(&self, at: Vec2, here: IVec2) -> Option<Vec2> {
        if walkable(here) {
            return None;
        }
        let (best, _) = WAYS
            .iter()
            .filter(|(way, _)| passable(here, *way, self.walker))
            .filter_map(|(way, _)| Some((*way, *self.cost.get(&(here + *way))?)))
            .min_by_key(|(way, cost)| (*cost, way.x, way.y))?;
        let next = (here + best).as_vec2() + Vec2::splat(0.5);
        Some((next * TILE_SIZE as f32 - at).normalize_or_zero())
    }

    /// [`Field::step`], smoothed: toward the furthest of [`LOOKS_AHEAD`]
    /// tiles a body `feet` wide can walk to straight, or open ground is
    /// walked as a staircase. Beside anything built, the field's own step.
    pub fn ahead(&mut self, at: Vec2, feet: f32) -> Option<Vec2> {
        let step = self.step(at)?;
        self.as_it_stands();
        let here = world_to_tile(at);
        if crate::built_index::BuiltIndex::world().near(here)
            || House::built(|built| built.beside(here))
        {
            return Some(step);
        }
        // At the furthest corner it can see, where the way turns: a corner stays put as the body
        // walks, so the heading does too until it is reached. Down one of the eight ways with no
        // turn ahead, the field's own step, which aiming at a tile's middle would only wobble.
        let mut tile = here;
        let mut was = None;
        let mut furthest = None;
        for _ in 0..LOOKS_AHEAD {
            let Some(next) = self.downhill(tile) else {
                // The goal, which stays put as well, once a turn has been seen before it.
                let end = (tile.as_vec2() + Vec2::splat(0.5)) * TILE_SIZE as f32;
                if furthest.is_some() && clear_for(at, end, feet) {
                    furthest = Some(end);
                }
                break;
            };
            let way = next - tile;
            let turns = was.is_some_and(|was| was != way);
            was = Some(way);
            if turns {
                let corner = (tile.as_vec2() + Vec2::splat(0.5)) * TILE_SIZE as f32;
                if !clear_for(at, corner, feet) {
                    break;
                }
                furthest = Some(corner);
            }
            tile = next;
        }
        Some(furthest.map_or(step, |there| (there - at).normalize_or_zero()))
    }

    /// Forgets what [`Field::ahead`] saw of the world: for whoever keeps a field, as often as what
    /// is built may have changed.
    pub fn look_afresh(&mut self) {
        self.looked.clear();
    }

    fn as_it_stands(&mut self) {
        let now = seen();
        if self.looked_in != Some(now) {
            self.looked.clear();
            self.looked_in = Some(now);
        }
    }

    /// Tiles [`Field::ahead`] has worked the way on from rather than remembered it.
    pub fn worked_out(&self) -> u64 {
        self.worked_out
    }

    /// The cheaper neighbour a step from `tile` goes to, or `None` at the source or off the field.
    fn downhill(&mut self, tile: IVec2) -> Option<IVec2> {
        if let Some(looked) = self.looked.get(&tile) {
            return *looked;
        }
        let next = self.cheaper(tile);
        self.worked_out += 1;
        self.looked.insert(tile, next);
        next
    }

    fn cheaper(&self, tile: IVec2) -> Option<IVec2> {
        let mine = *self.cost.get(&tile)?;
        if mine == 0 {
            return None;
        }
        WAYS.iter()
            .filter(|(way, _)| passable(tile, *way, self.walker))
            .filter_map(|(way, _)| Some((tile + *way, *self.cost.get(&(tile + *way))?)))
            .filter(|(_, cost)| *cost < mine)
            .min_by_key(|(there, cost)| (*cost, there.x, there.y))
            .map(|(there, _)| there)
    }

    /// The dearest tile reached, usually short of the budget the field was spread on.
    pub fn spent(&self) -> u32 {
        self.cost.values().copied().max().unwrap_or(0)
    }

    /// Tiles reached.
    pub fn tiles(&self) -> usize {
        self.cost.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_body_on_a_cut_corner_is_headed_onto_the_field_beside_it() {
        let tile_size = TILE_SIZE as f32;
        let (tile, cut, goal) = (0..200)
            .flat_map(|ring: i32| {
                (-ring..=ring).flat_map(move |y| {
                    (-ring..=ring)
                        .filter(move |x| x.abs() == ring || y.abs() == ring)
                        .map(move |x| IVec2::new(x, y) * 2)
                })
            })
            .find_map(|tile| {
                let cut = crate::chamfer::cut(tile)?;
                let high = IVec2::new(1 - cut.low.x * 2, 1 - cut.low.y * 2);
                let goal = tile + high * 3;
                (crate::height::walkable_whole(tile)
                    && walkable(goal)
                    && height(goal) == height(tile))
                .then_some((tile, cut, goal))
            })
            .expect("no cut corner near the origin");
        let inside = Vec2::new(
            if cut.low.x == 1 { 0.15 } else { 0.85 },
            if cut.low.y == 1 { 0.15 } else { 0.85 },
        );
        let at = (tile.as_vec2() + inside) * tile_size;
        assert!(crate::chamfer::walkable_at(at / tile_size));
        let field = Field::spread(goal, 2000, &Unknown);
        assert!(field.reach(at).is_none(), "the spread reached a cut tile");
        let heading = field.step(at).expect("left to the straight line");
        let onto = world_to_tile(at + heading * tile_size);
        assert!(field.cost.contains_key(&onto), "headed off the field");
    }

    /// Round a cliff, so the way turns: one field asked from every tile in turn,
    /// what it looked at kept, heads each body as a field asked only once does.
    #[test]
    fn a_field_that_remembers_heads_a_body_as_one_that_does_not() {
        let wall = Vec2::new(-2776.0, 6392.0);
        let goal = world_to_tile(Vec2::new(wall.x, wall.y + TILE_SIZE as f32));
        let field = Field::spread(goal, 6000, &Unknown);
        let tiles: Vec<IVec2> = field.cost.keys().copied().collect();
        assert!(tiles.len() > 500, "only {} tiles", tiles.len());
        // Every tile is still asked, a band to a thread: one thread asking them all
        // alone ran from 13 minutes to past CI's hour.
        let bands = std::thread::available_parallelism().map_or(4, |n| n.get());
        let kept: Vec<Field> = std::thread::scope(|scope| {
            let asks: Vec<_> = tiles
                .chunks(tiles.len().div_ceil(bands))
                .map(|band| {
                    let mut kept = field.clone();
                    let mut fresh = field.clone();
                    scope.spawn(move || {
                        for &tile in band {
                            let at = (tile.as_vec2() + Vec2::new(0.3, 0.6)) * TILE_SIZE as f32;
                            fresh.look_afresh();
                            assert_eq!(kept.ahead(at, 3.5), fresh.ahead(at, 3.5), "{tile}");
                        }
                        kept
                    })
                })
                .collect();
            asks.into_iter().map(|ask| ask.join().unwrap()).collect()
        });
        for mut kept in kept {
            assert!(!kept.looked.is_empty());
            kept.look_afresh();
            assert!(kept.looked.is_empty());
        }
    }

    /// Down `field` from `from` by what it remembers, once [`Field::ahead`] has looked at the
    /// world as it stands.
    fn walked(field: &mut Field, from: IVec2) -> Vec<IVec2> {
        field.ahead(middle(from), 3.5);
        let mut path = vec![from];
        while let Some(next) = field.downhill(*path.last().unwrap()) {
            path.push(next);
            if path.len() > 200 {
                break;
            }
        }
        path
    }

    fn cliff_field() -> (Field, Vec2) {
        let wall = Vec2::new(-2776.0, 6392.0);
        let goal = world_to_tile(Vec2::new(wall.x, wall.y + TILE_SIZE as f32));
        let below = Vec2::new(wall.x, wall.y - 7.0 * TILE_SIZE as f32);
        (Field::spread(goal, 6000, &Unknown), below)
    }

    /// Asked again with nothing changed since it last looked, as often as it takes: another
    /// test's thread may lay a place out or swing a door meanwhile, which is a change.
    #[test]
    fn a_field_keeps_what_it_looked_at_while_nothing_changes() {
        let (mut field, below) = cliff_field();
        let heading = field.ahead(below, 3.5);
        assert!(field.worked_out() > 0);
        for _ in 0..20 {
            let (was, worked) = (field.looked_in, field.worked_out());
            let again = field.ahead(below, 3.5);
            if Some(seen()) == was {
                assert_eq!(again, heading);
                assert_eq!(field.worked_out(), worked, "worked out again");
                return;
            }
        }
        panic!("the world never stood still");
    }

    #[test]
    fn a_door_swinging_has_a_field_look_again() {
        let (mut field, below) = cliff_field();
        let heading = field.ahead(below, 3.5);
        let worked = field.worked_out();
        crate::great_doors::set_closed([]);
        assert_eq!(field.ahead(below, 3.5), heading);
        assert!(
            field.worked_out() > worked,
            "answered from before the door swung"
        );
    }

    /// Across a lot left bare, and the house built on it again under the same field: the way on
    /// is looked for again, and goes no way the walls do not let it.
    #[test]
    fn a_house_built_has_a_field_look_again() {
        use crate::estate::{Estate, LotRef, Swap, Town, change, scoped};
        let row = crate::settlement::settlements()
            .iter()
            .find(|row| row.slug == "long-field-village")
            .unwrap();
        let lot = LotRef {
            town: Town::Row(row.id),
            lot: 2,
        };
        let inn = Estate::rows().stand(lot).unwrap();
        let (low, high) = (row.origin - IVec2::splat(6), row.origin + row.extent + 6);
        let lots = || {
            House::built(|built| {
                (low.y..=high.y)
                    .flat_map(|y| (low.x..=high.x).map(move |x| IVec2::new(x, y)))
                    .map(|tile| (tile, built.lot(tile)))
                    .collect::<Vec<_>>()
            })
        };
        scoped(Estate::rows(), || {
            let standing = lots();
            change(Swap::Lot { lot, to: None });
            let footprint: Vec<IVec2> = standing
                .iter()
                .zip(lots())
                .filter(|(was, now)| was.1 != now.1)
                .map(|(was, _)| was.0)
                .collect();
            assert!(!footprint.is_empty(), "nothing went with the house");
            let (fl, fh) = footprint
                .iter()
                .fold((footprint[0], footprint[0]), |(l, h), t| {
                    (l.min(*t), h.max(*t))
                });
            let mid = (fl + fh) / 2;
            let half = (fh - fl) / 2 + IVec2::splat(3);
            let (mut field, from, bare) = [IVec2::X, IVec2::NEG_X, IVec2::Y, IVec2::NEG_Y]
                .into_iter()
                .find_map(|axis| {
                    let goal = mid - axis * half;
                    let from = mid + axis * half;
                    let mut field = Field::spread(goal, STEP * 40, &Unknown);
                    let path = walked(&mut field, from);
                    (path.last() == Some(&goal) && path.iter().any(|t| footprint.contains(t)))
                        .then_some((field, from, path))
                })
                .expect("no way across the bare lot");
            change(Swap::Lot { lot, to: Some(inn) });
            let worked = field.worked_out();
            let built = walked(&mut field, from);
            assert!(field.worked_out() > worked, "answered from the bare lot");
            assert_ne!(
                built, bare,
                "walked through the house as if it were not there"
            );
            let mut fresh = field.clone();
            fresh.look_afresh();
            assert_eq!(built, walked(&mut fresh, from));
            for pair in built.windows(2) {
                assert!(
                    passable(pair[0], pair[1] - pair[0], Walker::Folk),
                    "{built:?}"
                );
            }
        });
    }

    #[test]
    fn a_walker_below_a_cliff_is_given_a_way_up_it() {
        // Ground at the foot of the test wall, and the lip above it. The way between the two is a
        // ramp somewhere along the cliff, which is further than the straight line ever goes.
        let wall = Vec2::new(-2776.0, 6392.0);
        let lip = Vec2::new(wall.x, wall.y + TILE_SIZE as f32);
        let below = Vec2::new(wall.x, wall.y - 7.0 * TILE_SIZE as f32);
        assert!(walkable(world_to_tile(below)), "the ground below has moved");
        assert!(walkable(world_to_tile(lip)), "the lip has moved");
        assert_ne!(
            height(world_to_tile(below)),
            height(world_to_tile(lip)),
            "the two ends are at the same elevation, so nothing is being tested"
        );

        let spent = budget(below, lip, &Unknown);
        assert!(
            spent > straight(below, lip),
            "a climb was given a flat walk's budget"
        );

        let field = Field::spread(world_to_tile(lip), spent, &Unknown);
        assert!(
            field.step(below).is_some(),
            "no way up the cliff from the ground under it"
        );
    }

    #[test]
    fn a_walk_across_open_ground_is_not_paid_for_as_a_climb() {
        let here = Vec2::new(0.0, 0.0);
        let there = Vec2::new(0.0, 60.0);
        if !blocked(here, there, &Unknown) {
            assert_eq!(budget(here, there, &Unknown), straight(here, there));
        }
    }

    #[test]
    fn a_far_goal_on_open_ground_is_not_searched_past_the_cap() {
        let far = STEP * 200 + STEP * 4;
        assert_eq!(allowed(far, false), ROUTE_CAP);
        assert_eq!(allowed(far, true), ROUTE_CAP);
        assert_eq!(allowed(STEP, false), STEP);
    }

    #[test]
    fn a_route_does_not_squeeze_between_two_rocks_at_a_corner() {
        // Walking a diagonal out of a tile whose two orthogonal neighbours are both wall: the gap
        // is on the diagonal only, and nothing can walk through it.
        let mut checked = 0;
        for y in -300..300 {
            for x in -300..300 {
                let here = IVec2::new(x, y);
                if !walkable(here) {
                    continue;
                }
                for way in [
                    IVec2::new(1, 1),
                    IVec2::new(1, -1),
                    IVec2::new(-1, 1),
                    IVec2::new(-1, -1),
                ] {
                    let pinched = !walkable(here + IVec2::new(way.x, 0))
                        && !walkable(here + IVec2::new(0, way.y));
                    if pinched {
                        assert!(
                            !passable(here, way, Walker::Folk),
                            "a route through the corner at {here}"
                        );
                        checked += 1;
                    }
                }
            }
        }
        assert!(checked > 20, "only {checked} corners to pinch");
    }

    #[test]
    fn dry_ground_costs_a_tile_a_tile() {
        let dry = IVec2::new(0, 0);
        assert!(
            !crate::terrain::is_water(dry) || crossing(dry) > STEP,
            "dry ground is a step and water is dearer"
        );
    }

    #[test]
    fn water_is_dear_rather_than_closed() {
        let wet = deep_water();
        assert!(crossing(wet) > STEP * 2, "deep water is barely a detour");
        assert!(crossing(wet) < u32::MAX, "water became a wall");
    }

    /// Searched for, not hard-coded, so retuning the noise doesn't break it.
    fn deep_water() -> IVec2 {
        (0..200)
            .flat_map(|ring| {
                (-ring..=ring).flat_map(move |x| [IVec2::new(x, ring), IVec2::new(x, -ring)])
            })
            .find(|tile| water_depth(*tile) > 0.5)
            .expect("no deep water anywhere near the origin")
    }

    #[test]
    fn a_pond_is_further_across_than_it_looks() {
        let middle = deep_water();
        let field = Field::spread(middle, STEP * 4, &Unknown);
        let dry = Field::spread(IVec2::new(0, 0), STEP * 4, &Unknown);
        assert!(
            field.reach(middle.as_vec2() * STEP as f32).is_some(),
            "a field does not reach the tile it was spread from"
        );
        let across = (1..=4)
            .filter_map(|out| field.reach((middle + IVec2::new(out, 0)).as_vec2() * STEP as f32))
            .count();
        let along = (1..=4)
            .filter_map(|out| dry.reach(IVec2::new(out, 0).as_vec2() * STEP as f32))
            .count();
        assert!(
            across < along,
            "four tiles of pond ({across}) cost no more than four of grass ({along})"
        );
    }

    #[test]
    fn a_field_stops_at_its_budget() {
        let field = Field::spread(IVec2::ZERO, STEP * 4, &Unknown);
        let far = Vec2::splat(STEP as f32 * 40.0);
        assert!(field.reach(Vec2::ZERO).is_some());
        assert!(field.reach(far).is_none(), "the field left its budget");
        assert_eq!(field.reach(Vec2::ZERO), Some(0));
        assert!(field.spent() <= STEP * 4);
    }

    /// The tiles a body walking `field` from `from` passes through, until it
    /// is at the source or has gone `most` tiles.
    /// Up a cliff by its way round, smoothed: it gets there, in no more strides than walking
    /// the field a tile at a time, and with fewer turns.
    #[test]
    fn a_smoothed_walk_gets_there_no_slower_and_turns_less() {
        let wall = Vec2::new(-2776.0, 6392.0);
        let below = Vec2::new(wall.x, wall.y - 7.0 * TILE_SIZE as f32);
        let lip = Vec2::new(wall.x, wall.y + TILE_SIZE as f32);
        assert!(
            blocked(below, lip, &Unknown),
            "nothing in the way, so nothing to smooth"
        );
        let mut field = Field::spread(world_to_tile(lip), ROUTE_CAP, &Unknown);
        let mut walk = |smooth: bool| {
            let mut at = below;
            let mut was = Vec2::ZERO;
            let mut turns = 0;
            for stride in 0..4_000 {
                if world_to_tile(at) == world_to_tile(lip) {
                    return Some((stride, turns));
                }
                let heading = match smooth {
                    true => field.ahead(at, 3.5),
                    false => field.step(at),
                }?;
                if heading.angle_to(was).abs() > 0.05 {
                    turns += 1;
                }
                was = heading;
                at = crate::height::slide(at, heading * 2.0, 3.5);
            }
            None
        };
        let (stepped, stepped_turns) = walk(false).expect("the field alone never got there");
        let (smoothed, smoothed_turns) = walk(true).expect("the smoothed walk never got there");
        assert!(
            smoothed <= stepped,
            "smoothed {smoothed} strides against {stepped}"
        );
        assert!(
            smoothed_turns <= stepped_turns,
            "smoothed turned {smoothed_turns} times against {stepped_turns}"
        );
    }

    /// On open ground, toward a goal off every one of the eight ways: the field alone goes
    /// diagonally and then straight, and smoothed it goes the straight line, which is shorter.
    #[test]
    fn a_smoothed_walk_cuts_the_corner_the_eight_ways_make() {
        let open = |corner: IVec2| {
            (0..14).all(|x| {
                (0..6).all(|y| {
                    let tile = corner + IVec2::new(x, y);
                    crate::height::walkable(tile)
                        && crate::height::height(tile) == crate::height::height(corner)
                        && !crate::built_index::BuiltIndex::world().near(tile)
                })
            })
        };
        let corner = (0..400)
            .map(|at| IVec2::new(40 + at % 20 * 17, 40 + at / 20 * 9))
            .find(|corner| open(*corner))
            .expect("no open ground near the spawn");
        let from = (corner + IVec2::new(1, 1)).as_vec2() * TILE_SIZE as f32 + Vec2::splat(8.0);
        let goal = corner + IVec2::new(12, 4);
        let mut field = Field::spread(goal, ROUTE_CAP, &Unknown);
        let mut walk = |smooth: bool| {
            let mut at = from;
            for stride in 0..2_000 {
                if world_to_tile(at) == goal {
                    return Some(stride);
                }
                let heading = match smooth {
                    true => field.ahead(at, 3.5),
                    false => field.step(at),
                }?;
                at = crate::height::slide(at, heading * 2.0, 3.5);
            }
            None
        };
        let stepped = walk(false).expect("the field alone never got there");
        let smoothed = walk(true).expect("the smoothed walk never got there");
        assert!(
            smoothed < stepped,
            "smoothed {smoothed} strides against {stepped}"
        );
    }

    fn followed(field: &Field, from: IVec2, most: usize) -> Vec<IVec2> {
        let mut path = vec![from];
        let mut here = from;
        for _ in 0..most {
            let middle = (here.as_vec2() + Vec2::splat(0.5)) * STEP as f32;
            let Some(heading) = field.step(middle) else {
                break;
            };
            here += heading.round().as_ivec2();
            path.push(here);
        }
        path
    }

    fn middle(tile: IVec2) -> Vec2 {
        (tile.as_vec2() + Vec2::splat(0.5)) * STEP as f32
    }

    #[test]
    fn a_route_into_a_house_goes_in_by_its_door() {
        let house = crate::structures::houses().next().unwrap();
        let goal = house.corner + IVec2::new(1, 1);
        let door = (
            house.corner + IVec2::new(house.plan.door().x, -1),
            house.corner + IVec2::new(house.plan.door().x, 0),
        );
        let field = Field::spread(goal, STEP * 30, &Unknown);
        // From behind it, beside it and before it.
        let size = house.plan.size();
        for from in [
            house.corner + IVec2::new(1, size.y + 1),
            house.corner + IVec2::new(-2, 1),
            house.corner + IVec2::new(size.x + 1, 2),
            house.corner + IVec2::new(0, -2),
        ] {
            assert!(
                blocked(middle(from), middle(goal), &Unknown),
                "the line from {from} through the wall is walked straight"
            );
            let path = followed(&field, from, 40);
            assert_eq!(path.last(), Some(&goal), "{from} never got in: {path:?}");
            for pair in path.windows(2) {
                let indoors = |tile| crate::structures::inside(middle(tile)).is_some();
                if indoors(pair[0]) != indoors(pair[1]) {
                    assert_eq!((pair[0], pair[1]), door, "{from} crossed a wall: {path:?}");
                }
            }
        }
        // And out again the same way.
        let outside = house.corner + IVec2::new(1, size.y + 1);
        let out = Field::spread(outside, STEP * 30, &Unknown);
        let path = followed(&out, goal, 40);
        assert_eq!(path.last(), Some(&outside), "never got out: {path:?}");
        assert!(path.windows(2).any(|pair| (pair[1], pair[0]) == door));
    }

    #[test]
    fn a_beasts_route_never_enters_a_house() {
        let house = crate::structures::houses().next().unwrap();
        let size = house.plan.size();
        let behind = house.corner + IVec2::new(1, size.y + 1);
        let before = house.corner + IVec2::new(1, -2);
        let field = Field::spread_for(behind, STEP * 30, &Unknown, Walker::Beast);
        let path = followed(&field, before, 40);
        assert_eq!(path.last(), Some(&behind), "never got round: {path:?}");
        for tile in &path {
            assert!(
                crate::structures::inside(middle(*tile)).is_none(),
                "walked through the house at {tile}: {path:?}"
            );
        }
        let indoors = house.corner + IVec2::ONE;
        assert!(field.reach(middle(indoors)).is_none());
        let from_inside = Field::spread_for(indoors, STEP * 30, &Unknown, Walker::Beast);
        assert!(from_inside.reach(middle(behind)).is_none());
    }

    #[test]
    fn a_route_enters_a_tower_only_by_its_doors() {
        let tower = crate::structures::all().next().unwrap();
        let (low, high) = tower.core_rect();
        let (low, high) = (world_to_tile(low), world_to_tile(high - Vec2::splat(0.01)));
        let middle = world_to_tile(tower.stands);
        let west = IVec2::new(low.x - 2, middle.y);
        let field = Field::spread(west, STEP * 60, &Unknown);
        // From east of the shafts, the face with no door on the ground.
        let (_, reach) = tower.bounds();
        let path = followed(
            &field,
            IVec2::new(world_to_tile(reach).x + 1, middle.y),
            120,
        );
        assert_eq!(path.last(), Some(&west), "never got across: {path:?}");
        let inside = |tile: &IVec2| tile.cmpge(low).all() && tile.cmple(high).all();
        assert!(
            path.windows(2)
                .filter(|pair| !inside(&pair[0]) && inside(&pair[1]))
                .all(|pair| pair[0].x <= high.x),
            "came in through the east wall: {path:?}"
        );
    }

    /// From one car's mouth to the other's, a route goes round the shafts:
    /// into neither but across its mouth, never through the wall between
    /// them nor their east sides.
    #[test]
    fn a_route_enters_a_shaft_only_by_its_mouth() {
        let tower = crate::structures::all().next().unwrap();
        let shafts = tower.shaft_rects();
        let shaft_of = |tile: &IVec2| {
            shafts.iter().position(|(low, high)| {
                middle(*tile).cmpge(*low).all() && middle(*tile).cmplt(*high).all()
            })
        };
        for (from, to) in [(0, 1), (1, 0)] {
            let goal = world_to_tile(tower.boarding_of(to));
            let field = Field::spread(goal, STEP * 60, &Unknown);
            let path = followed(&field, world_to_tile(tower.boarding_of(from)), 120);
            assert_eq!(path.last(), Some(&goal), "never got round: {path:?}");
            for pair in path.windows(2) {
                let Some(which) = shaft_of(&pair[1]) else {
                    continue;
                };
                if shaft_of(&pair[0]) == Some(which) {
                    continue;
                }
                let mouth = crate::structures::sides(which).mouth.out();
                assert_eq!(
                    pair[0] - pair[1],
                    mouth,
                    "into shaft {which} other than by its mouth: {path:?}"
                );
            }
        }
    }

    /// A field spread keeping what it asks is the one spread asking the world every time: round
    /// baked towns, a port and a generated place, for folk and for beasts, asked cold as a frame
    /// asks, going without what is not made yet, and again once the place is laid out.
    #[test]
    fn a_spread_keeps_what_it_asks_as_reading_through_did() {
        let towns = ["rareford", "rare-port", "long-field-village"].map(|slug| {
            let row = crate::settlement::settlements()
                .iter()
                .find(|row| row.slug == slug)
                .unwrap_or_else(|| panic!("{slug}"));
            row.origin + row.extent / 2
        });
        // Far from the regions other tests lay out, so it is still to be laid here.
        let region = (40..56)
            .flat_map(|y| (40..56).map(move |x| IVec2::new(x, y)))
            .find(|region| {
                crate::generated::kept_site(*region).is_some()
                    && !crate::generated::is_laid(*region)
            })
            .expect("a generated place not laid out yet");
        let site = crate::generated::kept_site(region).expect("its site");
        let alike = || {
            let mut reached = 0;
            for from in towns.into_iter().chain([site.centre]) {
                for walker in [Walker::Folk, Walker::Beast] {
                    let kept = Field::spread_for(from, ROUTE_CAP, &Unknown, walker);
                    let was = READ_THROUGH.replace(true);
                    let read = Field::spread_for(from, ROUTE_CAP, &Unknown, walker);
                    READ_THROUGH.set(was);
                    assert!(
                        kept == read,
                        "{from} {walker:?}: {} tiles kept, {} read through",
                        kept.tiles(),
                        read.tiles()
                    );
                    reached += kept.tiles();
                }
            }
            assert!(reached > 1000, "only {reached} tiles reached");
        };
        crate::estate::scoped(crate::estate::Estate::rows(), || {
            crate::settle::network::as_a_frame(alike);
            assert!(crate::generated::place(region).is_some());
            alike();
        });
    }

    /// What a spread asked of the world before more of it was made is asked again, and the costs
    /// it found are kept, in its grid and past it.
    #[test]
    fn a_spread_asks_again_once_more_is_made() {
        let mut standing = Standing::new(&Unknown, Walker::Folk, Tiles::round(IVec2::ZERO, STEP));
        let far = IVec2::splat(40);
        for tile in [IVec2::ZERO, far] {
            standing.walkable(tile);
            standing.lot(tile);
            standing.crossing(tile);
            standing.tiles.at(tile).best = Some(7);
        }
        crate::memo::made_more();
        standing.as_it_stands();
        for tile in [IVec2::ZERO, far] {
            let asked = *standing.tiles.at(tile);
            assert_eq!(asked.best, Some(7), "{tile}");
            assert_eq!(
                (asked.walkable, asked.lot, asked.crossing),
                (None, None, None),
                "{tile}"
            );
        }
        assert_eq!(standing.tiles.costs().len(), 2);
    }

    #[test]
    fn the_way_home_is_downhill() {
        // Otherwise a body following the field walks in a circle.
        let field = Field::spread(IVec2::ZERO, STEP * 6, &Unknown);
        let out = Vec2::new(STEP as f32 * 2.5, STEP as f32 * 0.5);
        let heading = field.step(out).expect("a reached tile had no way home");
        let next = out + heading * STEP as f32;
        assert!(
            field.reach(next) < field.reach(out),
            "a step off {out} did not get nearer"
        );
        assert!(
            field.step(Vec2::splat(STEP as f32 * 40.0)).is_none(),
            "a tile outside the field was given a heading"
        );
    }

    /// A body's feet as the game slides them, `actor::solid::FEET`.
    const FEET: f32 = 3.5;
    const PACE: f32 = 2.0;

    fn walk_flight(from: Vec2, goal: Vec2) -> Result<usize, (Vec2, &'static str)> {
        let to = world_to_tile(goal);
        let field = Field::spread(to, budget(from, goal, &Unknown).max(STEP * 30), &Unknown);
        if field.reach(from).is_none() {
            return Err((from, "unreached"));
        }
        let (mut at, mut still) = (from, 0);
        for tick in 0..3000 {
            if world_to_tile(at) == to {
                return Ok(tick);
            }
            let straight = (goal - at).normalize_or_zero();
            let heading = if blocked(at, goal, &Unknown) {
                field.step(at).unwrap_or(straight)
            } else {
                straight
            };
            let next = crate::height::slide(at, heading * PACE, FEET);
            still = if next.distance(at) < 0.05 {
                still + 1
            } else {
                0
            };
            if still > 30 {
                return Err((at, "pinned"));
            }
            at = next;
        }
        Err((at, "timeout"))
    }

    /// Walks up, down and up from either side of the middle of the flight at
    /// `tile`, set or cut by a road: how many arrived, and a line for each that did not.
    fn flight_walks(tile: IVec2) -> (usize, Vec<String>) {
        use crate::height::flight_at;
        let (mut ok, mut bad) = (0, Vec::new());
        let Some(stair) = flight_at(tile) else {
            return (ok, bad);
        };
        if stair.down != 0 || stair.across != 1 {
            return (ok, bad);
        }
        let d = stair.descent.down();
        let side = IVec2::new(d.y.abs(), d.x.abs());
        let (top, bottom) = (tile - d * 2, tile + d * 3);
        let stands = |at: IVec2| {
            walkable(at) && !covers(at) && House::built(|built| built.open(at, Walker::Folk))
        };
        if !stands(top) || !stands(bottom) {
            bad.push(format!(
                "{tile} {:?} ends unwalkable top={} bottom={}",
                stair.descent,
                stands(top),
                stands(bottom)
            ));
            return (ok, bad);
        }
        for (name, from, to) in [
            ("up", bottom, top),
            ("down", top, bottom),
            ("up-off", bottom + side * 4 + d * 2, top - d * 2),
            ("up-off2", bottom - side * 5 + d, top - side * 2),
        ] {
            if !stands(from) || !stands(to) {
                continue;
            }
            match walk_flight(middle(from), middle(to)) {
                Ok(_) => ok += 1,
                Err((at, why)) => bad.push(format!(
                    "{tile} {:?} {name}: {why} at tile {} (h {} -> {}) flight_here={:?}",
                    stair.descent,
                    world_to_tile(at),
                    height(from),
                    height(to),
                    flight_at(world_to_tile(at))
                )),
            }
        }
        (ok, bad)
    }

    fn walk_flights_within(low: IVec2, high: IVec2) -> (usize, Vec<String>) {
        let (mut ok, mut bad) = (0, Vec::new());
        for y in low.y..high.y {
            for x in low.x..high.x {
                let (arrived, missed) = flight_walks(IVec2::new(x, y));
                ok += arrived;
                bad.extend(missed);
            }
        }
        (ok, bad)
    }

    const FLIGHTS_LOW: (i32, i32) = (-64, -64);
    const FLIGHTS_HIGH: (i32, i32) = (64, 64);
    const FLIGHTS_LEAST: usize = 80;

    #[test]
    fn every_flight_near_the_middle_is_walked_up_and_down() {
        let (ok, bad) = walk_flights_within(
            IVec2::new(FLIGHTS_LOW.0, FLIGHTS_LOW.1),
            IVec2::new(FLIGHTS_HIGH.0, FLIGHTS_HIGH.1),
        );
        assert!(
            bad.is_empty(),
            "{} of {} missed:\n{}",
            bad.len(),
            ok + bad.len(),
            bad.join("\n")
        );
        assert!(ok >= FLIGHTS_LEAST, "only {ok} walks");
    }

    #[test]
    #[ignore = "walks every flight within 400 tiles; run in release"]
    fn every_flight_is_walked_up_and_down() {
        let (ok, bad) = walk_flights_within(IVec2::splat(-400), IVec2::splat(400));
        println!("ok {ok} bad {}", bad.len());
        for line in bad.iter().take(60) {
            println!("{line}");
        }
    }
}
