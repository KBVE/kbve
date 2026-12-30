//! A settlement's curtain wall: rock from the ground up through its storeys,
//! and with a walk, a floor on top railed by its parapets, which a tower's or
//! a gatehouse's door on that storey opens onto.
//!
//! The rock is the settlement's to say, among what is solid on its open
//! ground, so the ground storey walks round it and the router reads it as it
//! does a fence. The walk is a storey of its own, kept here: a body on it is
//! on the storey the wall stands to, at that storey's height, and kept on it
//! by its parapets everywhere but where it meets a building, whose walls on
//! that storey keep it in turn but for their doors.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};

use bevy_math::{IVec2, Vec2};

use super::house::{Edge, STOREY, Side, walled};
use super::{Area, Held, Kept, Layer, Part, Placed, Storey};
use crate::chunk::{TILE_SIZE, world_to_tile};
use crate::settlement::{SettlementRow, Wall, settlements};

/// One run of a settlement's curtain wall, for drawing.
#[derive(Clone, Copy)]
pub struct Run {
    /// Which run: numbered from nought over every settlement's runs in turn,
    /// the same on both ends.
    pub id: u16,
    /// The settlement it walls.
    pub settlement: &'static SettlementRow,
    /// The run.
    pub wall: &'static Wall,
}

/// Every run of curtain wall in the world.
pub fn runs() -> impl Iterator<Item = Run> {
    settlements()
        .iter()
        .flat_map(|settlement| settlement.walls.iter().map(move |wall| (settlement, wall)))
        .enumerate()
        .map(|(id, (settlement, wall))| Run {
            id: id as u16,
            settlement,
            wall,
        })
}

impl Run {
    /// The pieces it is drawn with, in world tiles, and what a cutaway does
    /// with each: a battered base on the ground storey and its stub, a wall
    /// a storey on each above, slit on its top one, and on a walk its flags
    /// with a crenel on each outer edge, a parapet on each inner one and a
    /// corner where two runs of them meet.
    pub fn pieces(&self) -> Vec<(Placed, Layer)> {
        let wall = self.wall;
        let mut pieces = Vec::new();
        let mut put = |piece: &'static str, at: Vec2, up: f32, storey: u8, part: Part| {
            pieces.push((Placed { piece, at, up }, Layer { storey, part }));
        };
        let along_x = wall.along_x;
        let axis = if along_x { "x" } else { "y" };
        let [start, _] = wall.line();
        let long = wall.size.x.max(wall.size.y);
        for k in 0..long {
            let at = match along_x {
                true => start.as_vec2() + Vec2::new(k as f32 + 0.5, 0.0),
                false => start.as_vec2() + Vec2::new(0.0, k as f32 + 0.5),
            };
            // Front, so the ring cut to its stubs leaves no base standing.
            put(name("cw_base", axis), at, 0.0, 0, Part::Front);
            put(name("cw_stub", axis), at, 0.0, 0, Part::Stub);
            for storey in 1..wall.storeys {
                let slit = storey + 1 == wall.storeys && k % 4 == 2;
                let piece = if slit { "cw_slit" } else { "cw_wall" };
                let up = f32::from(storey) * STOREY;
                put(name(piece, axis), at, up, storey, Part::Front);
            }
        }
        if !wall.walk {
            return pieces;
        }
        let storey = wall.storeys;
        let up = f32::from(storey) * STOREY;
        for y in 0..wall.size.y {
            for x in 0..wall.size.x {
                let tile = wall.low + IVec2::new(x, y);
                let middle = tile.as_vec2() + Vec2::splat(0.5);
                put("roof_flag", middle, up, storey, Part::Roof);
            }
        }
        walks(|walks| {
            let mine: Vec<(Edge, Side)> = walks
                .rails
                .iter()
                .filter(|(edge, side)| wall.holds(edge_tile(*edge, *side)))
                .copied()
                .collect();
            let mut ends: HashMap<IVec2, (bool, bool)> = HashMap::new();
            for (edge, side) in &mine {
                let piece = match *side == wall.outward {
                    true => "crenel",
                    false => "parapet",
                };
                let axis = if edge.along_x { "x" } else { "y" };
                put(name(piece, axis), edge.middle(), up, storey, Part::Roof);
                for end in edge.ends() {
                    let seen = ends.entry(end).or_default();
                    match edge.along_x {
                        true => seen.0 = true,
                        false => seen.1 = true,
                    }
                }
            }
            let mut corners: Vec<IVec2> = ends
                .into_iter()
                .filter(|(_, (x, y))| *x && *y)
                .map(|(point, _)| point)
                .collect();
            corners.sort_by_key(|point| (point.y, point.x));
            for point in corners {
                put("crenel_corner", point.as_vec2(), up, storey, Part::Roof);
            }
        });
        pieces
    }
}

/// The tile inside an edge from its `side`: the one whose edge on `side` it
/// is.
fn edge_tile(edge: Edge, side: Side) -> IVec2 {
    match side {
        Side::South | Side::West => edge.tile,
        Side::North => edge.tile - IVec2::Y,
        Side::East => edge.tile - IVec2::X,
    }
}

/// `{stem}_{axis}`, kept for the life of the program.
fn name(stem: &str, axis: &str) -> &'static str {
    match (stem, axis) {
        ("cw_base", "x") => "cw_base_x",
        ("cw_base", _) => "cw_base_y",
        ("cw_stub", "x") => "cw_stub_x",
        ("cw_stub", _) => "cw_stub_y",
        ("cw_wall", "x") => "cw_wall_x",
        ("cw_wall", _) => "cw_wall_y",
        ("cw_slit", "x") => "cw_slit_x",
        ("cw_slit", _) => "cw_slit_y",
        ("crenel", "x") => "crenel_x",
        ("crenel", _) => "crenel_y",
        ("parapet", "x") => "parapet_x",
        _ => "parapet_y",
    }
}

/// How far round a walk's tiles a body is looked at closely, in tiles.
const REACH: i32 = 2;

/// Pushes enough to clear a corner, as a house's walls are cleared.
const PUSHES: usize = 4;

/// Every walk in the world, as the walk rule reads it.
struct Walks {
    /// The storey each walked tile is walked on.
    floor: HashMap<IVec2, u8>,
    /// The tiles in and round a walk, where a body is looked at closely.
    near: HashSet<IVec2>,
    /// Each parapet's edge, on the storey of its walk, and which side of the
    /// walk's tile it is on.
    rails: Vec<(Edge, Side)>,
    /// What keeps a body on a walk, in the world, filed by each tile it
    /// reaches into.
    solid: HashMap<(u8, IVec2), Vec<Area>>,
    /// Every door out of a building onto a walk.
    doors: Vec<Door>,
}

/// A door out of a building onto a wall walk.
#[derive(Clone, Copy, Debug)]
struct Door {
    /// The storey it is on, the walk's.
    storey: u8,
    /// The middle of the tile inside it, in the world.
    inside: Vec2,
    /// The middle of the walk's tile outside it.
    outside: Vec2,
}

thread_local! {
    static WALKS_HELD: RefCell<Held<Walks>> = const { RefCell::new((None, None)) };
}

static WALKS: Kept<Walks> = Kept::new(&WALKS_HELD);

/// `ask` put to the walks as the estate stands them, as a tower on a wall
/// may be one.
fn walks<T>(ask: impl FnOnce(&Walks) -> T) -> T {
    let walks = WALKS.get(
        || Walks::raise(settlements()),
        |_, _| Walks::raise(settlements()),
    );
    ask(&walks)
}

impl Walks {
    fn raise(settlements: &[SettlementRow]) -> Walks {
        let mut floor = HashMap::new();
        for settlement in settlements {
            for wall in settlement.walls.iter().filter(|wall| wall.walk) {
                for y in 0..wall.size.y {
                    for x in 0..wall.size.x {
                        floor.insert(wall.low + IVec2::new(x, y), wall.storeys);
                    }
                }
            }
        }
        // A walk runs on into whatever building stands where it meets one,
        // whose own walls and doors have the say there.
        let built: Vec<(IVec2, IVec2)> = crate::settlement::standing()
            .map(|house| (house.lot.corner, house.lot.corner + house.plan.size()))
            .collect();
        let in_building = |tile: IVec2| {
            built
                .iter()
                .any(|(low, high)| tile.cmpge(*low).all() && tile.cmplt(*high).all())
        };
        let mut rails = Vec::new();
        let mut tiles: Vec<(&IVec2, &u8)> = floor.iter().collect();
        tiles.sort_by_key(|(tile, _)| (tile.y, tile.x));
        for (&tile, &storey) in tiles {
            for side in [Side::North, Side::East, Side::South, Side::West] {
                let beyond = tile + side.out();
                if floor.get(&beyond) == Some(&storey) || in_building(beyond) {
                    continue;
                }
                rails.push((Edge::of(storey, tile, side), side));
            }
        }
        let mut solid: HashMap<(u8, IVec2), Vec<Area>> = HashMap::new();
        let mut storeys: Vec<u8> = floor.values().copied().collect();
        storeys.sort_unstable();
        storeys.dedup();
        let tile = TILE_SIZE as f32;
        for storey in storeys {
            let edges: Vec<Edge> = rails
                .iter()
                .filter(|(edge, _)| edge.storey == storey)
                .map(|(edge, _)| *edge)
                .collect();
            for area in walled(&edges) {
                let area = Area {
                    low: area.low * tile,
                    high: area.high * tile,
                };
                let (low, high) = (world_to_tile(area.low), world_to_tile(area.high));
                for y in low.y - 1..=high.y + 1 {
                    for x in low.x - 1..=high.x + 1 {
                        solid
                            .entry((storey, IVec2::new(x, y)))
                            .or_default()
                            .push(area);
                    }
                }
            }
        }
        let doors = crate::settlement::standing()
            .flat_map(|house| {
                let corner = house.lot.corner;
                house
                    .plan
                    .openings
                    .iter()
                    .filter(|o| o.onto_walk)
                    .map(move |o| {
                        let inside = corner + o.tile;
                        (o.storey, inside, inside + o.side.out())
                    })
            })
            .filter(|(storey, _, outside)| floor.get(outside) == Some(storey))
            .map(|(storey, inside, outside)| Door {
                storey,
                inside: (inside.as_vec2() + Vec2::splat(0.5)) * tile,
                outside: (outside.as_vec2() + Vec2::splat(0.5)) * tile,
            })
            .collect();
        let near = floor
            .keys()
            .flat_map(|tile| {
                (-REACH..=REACH)
                    .flat_map(move |y| (-REACH..=REACH).map(move |x| *tile + IVec2::new(x, y)))
            })
            .collect();
        Walks {
            floor,
            near,
            rails,
            solid,
            doors,
        }
    }

    fn standing(&self, at: Vec2, storey: Storey) -> Option<Storey> {
        let walk = *self.floor.get(&world_to_tile(at))?;
        (storey.0 >= walk).then_some(Storey(walk))
    }

    fn clear(&self, at: Vec2, storey: Storey, feet: f32) -> Vec2 {
        let Some(walls) = self.solid.get(&(storey.0, world_to_tile(at))) else {
            return at;
        };
        let mut out = at;
        for _ in 0..PUSHES {
            let deepest = walls
                .iter()
                .map(|wall| wall.grown(feet))
                .filter_map(|wall| depth(wall, out).map(|depth| (wall, depth)))
                .max_by(|a, b| a.1.total_cmp(&b.1));
            let Some((wall, _)) = deepest else { break };
            out = wall.push_out(out);
        }
        out
    }
}

/// How far into `area` a point is, from its nearest side.
fn depth(area: Area, at: Vec2) -> Option<f32> {
    let inside = at.cmpgt(area.low).all() && at.cmplt(area.high).all();
    inside.then(|| (at - area.low).min(area.high - at).min_element())
}

/// The storey a body on `storey` at `at` stands on, if it is on a wall walk:
/// the walk's, from its own storey or any above it.
pub(super) fn standing(at: Vec2, storey: Storey) -> Option<Storey> {
    walks(|walks| walks.standing(at, storey))
}

/// How high a body on `storey` at `at` stands on a wall walk, in tiles.
pub(super) fn height(at: Vec2, storey: Storey) -> Option<f32> {
    standing(at, storey).map(|on| f32::from(on.0) * STOREY)
}

/// Whether a body on `storey` at `at` is on a wall walk.
pub(super) fn on_walk(at: Vec2, storey: Storey) -> bool {
    storey != Storey::GROUND && standing(at, storey) == Some(storey)
}

/// Whether a body on `storey` at `at` is near enough a walk that its
/// parapets have a say, and a step is taken in strides.
pub(super) fn near(at: Vec2, storey: Storey) -> bool {
    storey != Storey::GROUND && walks(|walks| walks.near.contains(&world_to_tile(at)))
}

/// `at` pushed off every parapet of the walks on `storey`.
pub(super) fn clear(at: Vec2, storey: Storey, feet: f32) -> Vec2 {
    if storey == Storey::GROUND {
        return at;
    }
    walks(|walks| walks.clear(at, storey, feet))
}

/// Where a follower on `storey` at `from` heads when a wall walk stands
/// between it and its `leader` on `leads_on`, its place in line `goal`: up to
/// the walk by the door nearest the leader, the building's stairs being the
/// house rule's to show, and out onto it; down off it by the door nearest
/// itself. On one walk with its leader, the goal is the way: a walk is a
/// railed strip, and its parapets slide a body along. `None` where no walk
/// has a say.
pub(super) fn way(
    from: Vec2,
    storey: Storey,
    goal: Vec2,
    leader: Vec2,
    leads_on: Storey,
) -> Option<Vec2> {
    let (mine, theirs) = (on_walk(from, storey), on_walk(leader, leads_on));
    let nearest = |to: Vec2, on: Storey| {
        walks(|walks| {
            walks
                .doors
                .iter()
                .filter(|door| door.storey == on.0)
                .min_by(|a, b| a.outside.distance(to).total_cmp(&b.outside.distance(to)))
                .copied()
        })
    };
    let same = |a: Vec2, b: Vec2| world_to_tile(a) == world_to_tile(b);
    match (mine, theirs) {
        (true, true) => Some(goal),
        (false, true) => {
            let door = nearest(leader, leads_on)?;
            if storey == leads_on && same(from, door.inside) {
                return Some(door.outside);
            }
            let up = super::house::way(from, storey, door.inside, door.inside, leads_on);
            Some(up.unwrap_or(door.inside))
        }
        (true, false) => {
            // Into the leader's own building where it is on the walk's
            // storey, else down by the nearest way off.
            let toward = if leads_on == storey { leader } else { from };
            let door = nearest(toward, storey)?;
            Some(match same(from, door.outside) {
                true => door.inside,
                false => door.outside,
            })
        }
        (false, false) => None,
    }
}

/// Whether `tile` is walked at the top of a wall, and on which storey.
pub fn walk_at(tile: IVec2) -> Option<u8> {
    walks(|walks| walks.floor.get(&tile).copied())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::clock::WorldTime;
    use crate::route::Walker;
    use crate::structures::{House, elevation, stands_on, step_on};

    const FEET: f32 = 3.5;
    const TILE: f32 = TILE_SIZE as f32;

    fn city() -> &'static SettlementRow {
        settlements()
            .iter()
            .find(|settlement| settlement.slug == "rareford")
            .expect("no Rareford")
    }

    fn middle(tile: IVec2) -> Vec2 {
        (tile.as_vec2() + Vec2::splat(0.5)) * TILE
    }

    /// A tile of Rareford, by its site's own reckoning.
    fn at(x: i32, y: i32) -> IVec2 {
        city().origin + IVec2::new(x, y)
    }

    /// Walked by the whole walk rule, a run's stride a tick, toward each mark
    /// in turn.
    fn walked(from: Vec2, storey: Storey, marks: &[Vec2]) -> (Vec2, Storey, Vec<(Vec2, Storey)>) {
        let now = WorldTime::default();
        let (mut here, mut storey) = (from, storey);
        let mut way = Vec::new();
        for mark in marks {
            for _ in 0..400 {
                let by = (*mark - here).clamp_length_max(3.0);
                (here, storey) = step_on(here, here + by, storey, FEET, now);
                way.push((here, storey));
            }
        }
        (here, storey, way)
    }

    /// Out of a tower's door on the walk's storey, along the walk, and in at
    /// the gatehouse's: on the walk's storey and at its height all the way.
    #[test]
    fn the_walk_is_walked_from_a_tower_to_the_gatehouse() {
        let now = WorldTime::default();
        let walk = Storey(2);
        // In tower_s0 by its east door, out onto the south wall's walk, and
        // in by the south gate's west door.
        let inside = middle(at(54, 31));
        let marks = [middle(at(56, 31)), middle(at(79, 30)), middle(at(81, 30))];
        let (here, storey, way) = walked(inside, walk, &marks);
        assert_eq!(storey, walk, "came down at {here}");
        assert!(here.distance(marks[2]) < 0.5, "stood at {}", here / TILE);
        for (at, on) in way {
            assert_eq!(on, walk, "{}", at / TILE);
            assert_eq!(elevation(at, on, now), 2.0 * STOREY, "{}", at / TILE);
        }
        // And on the walk, the storey is the walk's; under it, the ground's.
        let deck = middle(at(61, 31));
        assert_eq!(stands_on(deck, walk), walk);
        assert_eq!(stands_on(deck, Storey::GROUND), Storey::GROUND);
        assert_eq!(walk_at(at(61, 31)), Some(2));
    }

    /// From every tile of every walk, every way: still on a walk, or through
    /// a door into a building on the walk's storey -- never off the edge.
    #[test]
    fn nobody_steps_off_a_wall_walk() {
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
        let tiles: Vec<(IVec2, u8)> = walks(|walks| {
            let mut tiles: Vec<(IVec2, u8)> =
                walks.floor.iter().map(|(tile, on)| (*tile, *on)).collect();
            tiles.sort_by_key(|(tile, _)| (tile.y, tile.x));
            tiles
        });
        assert!(tiles.len() > 500, "only {} tiles walked", tiles.len());
        let now = WorldTime::default();
        for (tile, on) in tiles.into_iter().step_by(3) {
            for way in ways {
                let from = middle(tile);
                let to = from + way * 3.0 * TILE;
                let (ended, storey, _) = walked(from, Storey(on), &[to]);
                let indoors = crate::structures::inside(ended).is_some();
                assert_eq!(
                    storey,
                    Storey(on),
                    "{tile} toward {way} fell at {}",
                    ended / TILE
                );
                assert!(
                    indoors || walk_at(world_to_tile(ended)) == Some(on),
                    "{tile} toward {way} ended at {}",
                    ended / TILE
                );
                if !indoors {
                    assert_eq!(elevation(ended, storey, now), f32::from(on) * STOREY);
                }
            }
        }
    }

    /// From the ground the wall is rock and the water deep: nobody walks into
    /// either, the router reads both as the walk rule does, and the bridge
    /// is crossed.
    #[test]
    fn the_wall_and_the_water_are_walked_round_and_the_bridge_over() {
        let built = |tile: IVec2| House::built(|built| built.open(tile, Walker::Folk));
        for (from, into) in [
            (at(24, 38), at(24, 30)),
            (at(24, 23), at(24, 30)),
            (at(24, 23), at(24, 20)),
            (at(34, 0), at(34, 15)),
        ] {
            let (ended, storey, _) = walked(middle(from), Storey::GROUND, &[middle(into)]);
            let solid = !built(world_to_tile(ended));
            assert!(!solid, "{from} walked into {}", ended / TILE);
            assert_eq!(storey, Storey::GROUND);
            assert!(!built(into), "the router walks into {into}");
        }
        // Over the river by the bridge, from the south bank to the quay.
        let (ended, ..) = walked(middle(at(92, 0)), Storey::GROUND, &[middle(at(92, 22))]);
        assert!(ended.distance(middle(at(92, 22))) < 0.5, "{}", ended / TILE);
        assert!(built(at(92, 16)));
    }

    /// A follower is shown up a tower's stairs and out onto the walk to its
    /// leader there, and back in and down to its leader on the ground.
    #[test]
    fn a_follower_is_shown_up_onto_the_walk_and_down_off_it() {
        let now = WorldTime::default();
        let walk = Storey(2);
        let downstairs = middle(at(52, 29));
        let leader = middle(at(61, 31));
        assert_eq!(crate::structures::storey_at(downstairs), Storey::GROUND);
        let follow = |from: Vec2, storey: Storey, leader: Vec2, leads_on: Storey| {
            let (mut here, mut storey) = (from, storey);
            for _ in 0..3000 {
                let goal =
                    crate::structures::way_to_on(here, storey, leader, leader, leads_on, now);
                let by = (goal - here).clamp_length_max(2.0);
                (here, storey) = step_on(here, here + by, storey, FEET, now);
            }
            (here, storey)
        };
        let (here, storey) = follow(downstairs, Storey::GROUND, leader, walk);
        assert_eq!(storey, walk, "stood at {}", here / TILE);
        assert!(here.distance(leader) < TILE, "stood at {}", here / TILE);
        let (here, storey) = follow(here, storey, downstairs, Storey::GROUND);
        assert_eq!(storey, Storey::GROUND, "stood at {}", here / TILE);
        assert!(here.distance(downstairs) < TILE, "stood at {}", here / TILE);
    }

    /// What draw is given: each run's base, wall and stub along its line, its
    /// walk's flags on top, and a crenel on its outer edge only.
    #[test]
    fn a_run_is_drawn_as_it_stands() {
        let runs: Vec<Run> = runs()
            .filter(|run| std::ptr::eq(run.settlement, city()))
            .collect();
        assert_eq!(runs.len(), 26);
        for run in runs {
            let wall = run.wall;
            let pieces = run.pieces();
            let long = wall.size.max_element() as usize;
            let count = |stem: &str| {
                pieces
                    .iter()
                    .filter(|(p, _)| p.piece.starts_with(stem))
                    .count()
            };
            assert_eq!(count("cw_base_"), long);
            assert_eq!(count("cw_stub_"), long);
            assert_eq!(count("cw_wall_") + count("cw_slit_"), long);
            assert_eq!(count("roof_flag"), (wall.size.x * wall.size.y) as usize);
            for (placed, layer) in &pieces {
                if placed.piece.starts_with("crenel_x") || placed.piece.starts_with("crenel_y") {
                    let edge = placed.at;
                    let out = wall.outward.out().as_vec2();
                    let lies = (edge - (wall.low.as_vec2() + wall.size.as_vec2() / 2.0)).dot(out);
                    assert!(lies > 0.0, "{placed:?} is on the inner side");
                    assert_eq!(layer.part, Part::Roof);
                    assert_eq!(placed.up, f32::from(wall.storeys) * STOREY);
                }
            }
        }
    }
}
