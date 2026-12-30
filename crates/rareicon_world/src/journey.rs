//! A walk from one place to another: out of its door, along the country's
//! roads and in at the other's.
//!
//! The streets know one place and the tile router forty tiles of ground, so
//! a walk between places was a straight line into the first wall in the way.
//! This is the layer over both: for each place walked to, how far every point
//! of the roads round it is from its doors, spread out from them once and
//! kept -- a flow field over the road graph. A walker on a road goes downhill
//! along it; one in a place goes first to whichever of its doors is nearest
//! the far one by road. The streets and the tile router walk each stretch, and
//! nothing of a walker is kept.

use std::cell::RefCell;
use std::cmp::Reverse;
use std::collections::{BinaryHeap, HashMap};
use std::sync::Arc;

use bevy_math::{IVec2, Vec2};

use crate::chunk::{TILE_SIZE, world_to_tile};
use crate::settle::{Stop, province_of, roads_in, with_stop_where};

/// Tiles a walker may be from a road and still be on it.
const ON_ROAD: f32 = 4.0;

/// Tiles ahead along the road a walker on it is pointed at, so it walks the
/// road rather than from point to point.
const AHEAD: f32 = 6.0;

/// Tiles a road's end may be from another road and still meet it.
const MEETS: f32 = 3.0;

/// Tiles a door may be from the road that leaves it.
const DOORSTEP: f32 = 8.0;

/// Provinces round a place's own whose roads lead to it.
const ROUND: i32 = 1;

/// Fields kept, one a place walked to.
const KEPT: usize = 32;

/// Tiles round a place's site that are still its: the foot of a dock's lift
/// stands just past its lot.
const ABOUT: f32 = 4.0;

/// The roads round one place, and how far each of their points is from its
/// doors by road.
struct Field {
    points: Vec<Vec2>,
    edges: Vec<Vec<usize>>,
    away: Vec<f32>,
    /// The place's doors, and the point of the road each leaves by.
    doors: Vec<(Vec2, usize)>,
}

type Kept = crate::memo::TileMap<IVec2, Option<Arc<Field>>>;

thread_local! {
    static FIELDS: RefCell<Kept> = RefCell::new(crate::memo::TileMap::default());
}

/// Every field any thread has spread, which is milliseconds a place.
static SPREAD: crate::memo::Shared<IVec2, Option<Arc<Field>>> = crate::memo::Shared::new(KEPT);

/// The place whose site, or the ground [`ABOUT`] it, holds `tile`.
fn place_at(tile: IVec2) -> Option<Stop> {
    place_with(tile, Stop::clone)
}

/// [`place_at`], read where it stands rather than copied out: asked for
/// every walker every tick.
fn place_with<T>(tile: IVec2, then: impl FnOnce(&Stop) -> T) -> Option<T> {
    let province = province_of(tile);
    let at = tile.as_vec2() + Vec2::splat(0.5);
    let inside = |low: IVec2, high: IVec2| {
        at.cmpge(low.as_vec2() - Vec2::splat(ABOUT)).all()
            && at.cmplt(high.as_vec2() + Vec2::splat(ABOUT)).all()
    };
    // Taken by the one province that holds it.
    let mut then = Some(then);
    let mut near = |pick: &dyn Fn(&Stop) -> bool| {
        (-1..=1)
            .flat_map(|y| (-1..=1).map(move |x| province + IVec2::new(x, y)))
            .find_map(|province| {
                with_stop_where(
                    province,
                    |stop| !stop.doors.is_empty() && pick(stop),
                    |stop| then.take().map(|then| then(stop)),
                )
                .flatten()
            })
    };
    // A town's dock stands beside it rather than in it, and is reached
    // through the town.
    if let Some(found) = near(&|stop| inside(stop.low, stop.high)) {
        return Some(found);
    }
    let dock = crate::transport::stations::placed().iter().find(|dock| {
        let (low, high) = crate::transport::stations::rect(dock);
        inside(low, high)
    })?;
    near(&|stop| stop.region == dock.town)
}

/// Where a walker at `at` going to `goal`, both in world units, heads next
/// when the goal is in a place the walker is not: out of its own place's
/// best door, then downhill along the roads to the goal's place's door.
/// `None` within one place, for a goal in no place, and at the far door,
/// where the streets and the router take it on.
pub fn waypoint(at: Vec2, goal: Vec2) -> Option<Vec2> {
    let tile = TILE_SIZE as f32;
    let (to, from) = (world_to_tile(goal), world_to_tile(at));
    let arriving = place_with(to, |stop| stop.low)?;
    let leaving = place_with(from, |stop| stop.low);
    if leaving == Some(arriving) {
        return None;
    }
    let field = SPREAD.recall(&FIELDS, KEPT, arriving, || {
        place_at(to)
            .and_then(|arriving| Field::spread(&arriving))
            .map(Arc::new)
    })?;
    match leaving {
        None => field.next(at / tile, None),
        Some(_) => place_with(from, |leaving| field.next(at / tile, Some(leaving))).flatten(),
    }
    .map(|next| next * tile)
}

impl Field {
    /// The roads round `place` and how far along them each point is from
    /// its doors.
    fn spread(place: &Stop) -> Option<Field> {
        let home = province_of(place.centre().as_ivec2());
        let roads: Vec<Vec<Vec2>> = (-ROUND..=ROUND)
            .flat_map(|y| (-ROUND..=ROUND).map(move |x| home + IVec2::new(x, y)))
            .flat_map(|province| {
                roads_in(province)
                    .iter()
                    .map(|road| road.points.clone())
                    .collect::<Vec<_>>()
            })
            .filter(|points| points.len() >= 2)
            .collect();

        let mut points: Vec<Vec2> = Vec::new();
        let mut edges: Vec<Vec<usize>> = Vec::new();
        let mut index: HashMap<(i32, i32), usize> = HashMap::new();
        let mut lines: Vec<Vec<usize>> = Vec::new();
        for road in &roads {
            let line: Vec<usize> = road
                .iter()
                .map(|at| {
                    let key = ((at.x * 4.0).round() as i32, (at.y * 4.0).round() as i32);
                    *index.entry(key).or_insert_with(|| {
                        points.push(*at);
                        edges.push(Vec::new());
                        points.len() - 1
                    })
                })
                .collect();
            for pair in line.windows(2) {
                join(&mut edges, pair[0], pair[1]);
            }
            lines.push(line);
        }
        // A road ends on another part way along a stretch, not on a point.
        let ends: Vec<usize> = lines
            .iter()
            .flat_map(|line| [line[0], line[line.len() - 1]])
            .collect();
        for end in ends {
            for line in &lines {
                for pair in line.windows(2) {
                    let (a, b) = (points[pair[0]], points[pair[1]]);
                    if onto(a, b, points[end]).1 <= MEETS {
                        join(&mut edges, end, pair[0]);
                        join(&mut edges, end, pair[1]);
                    }
                }
            }
        }

        let doors: Vec<(Vec2, usize)> = place
            .doors
            .iter()
            .filter_map(|door| {
                let nearest = nearest_point(&points, door.at)?;
                (points[nearest].distance(door.at) <= DOORSTEP).then_some((door.at, nearest))
            })
            .collect();
        if doors.is_empty() {
            return None;
        }

        let mut away = vec![f32::INFINITY; points.len()];
        let mut open = BinaryHeap::new();
        let ranked = |cost: f32| Reverse((cost * 16.0) as u64);
        for (door, at) in &doors {
            let cost = door.distance(points[*at]);
            if cost < away[*at] {
                away[*at] = cost;
                open.push((ranked(cost), *at));
            }
        }
        while let Some((_, here)) = open.pop() {
            for next in &edges[here] {
                let through = away[here] + points[here].distance(points[*next]);
                if through < away[*next] {
                    away[*next] = through;
                    open.push((ranked(through), *next));
                }
            }
        }
        Some(Field {
            points,
            edges,
            away,
            doors,
        })
    }

    /// The nearest stretch of road to `at`, in tiles: its two points, the
    /// point of it nearest, and how far off it.
    fn stretch(&self, at: Vec2) -> Option<(usize, usize, Vec2, f32)> {
        let mut best: Option<(usize, usize, Vec2, f32)> = None;
        for (a, joined) in self.edges.iter().enumerate() {
            for b in joined.iter().copied().filter(|b| *b > a) {
                let (on, off) = onto(self.points[a], self.points[b], at);
                if best.is_none_or(|(.., most)| off < most) {
                    best = Some((a, b, on, off));
                }
            }
        }
        best
    }

    /// Of the stretches of road a walker at `at` stands on, the one that
    /// leaves it least to walk, and the end of it to walk toward. Two roads
    /// can lie along one line where they meet, and judged by the nearer
    /// stretch alone a walker on both turned back each time it changed which
    /// was nearer, pacing between two points for ever.
    fn on_road(&self, at: Vec2) -> Option<(usize, Vec2)> {
        let mut best: Option<(usize, Vec2, f32)> = None;
        for (a, joined) in self.edges.iter().enumerate() {
            for b in joined.iter().copied().filter(|b| *b > a) {
                let (on, off) = onto(self.points[a], self.points[b], at);
                if off > ON_ROAD {
                    continue;
                }
                let (toward, left) = [a, b]
                    .map(|end| (end, self.away[end] + on.distance(self.points[end])))
                    .into_iter()
                    .min_by(|one, other| one.1.total_cmp(&other.1))?;
                if left.is_finite() && best.is_none_or(|(.., least)| left < least) {
                    best = Some((toward, on, left));
                }
            }
        }
        best.map(|(toward, on, _)| (toward, on))
    }

    /// Where a walker at `at`, in tiles, heads, `leaving` the place it is in
    /// if it is in one.
    fn next(&self, at: Vec2, leaving: Option<&Stop>) -> Option<Vec2> {
        if self
            .doors
            .iter()
            .any(|(door, _)| door.distance(at) <= ON_ROAD)
        {
            return None;
        }
        let (a, b, on, off) = self.stretch(at)?;
        if off > ON_ROAD {
            // In a place, out by whichever door is nearest the goal by road:
            // the nearest stretch of road may be the far side of its wall.
            if let Some(leaving) = leaving {
                return leaving
                    .doors
                    .iter()
                    .filter_map(|door| {
                        let point = nearest_point(&self.points, door.at)?;
                        let by_road = self.away[point] + door.at.distance(self.points[point]);
                        by_road.is_finite().then_some((door.at, by_road))
                    })
                    .min_by(|one, other| one.1.total_cmp(&other.1))
                    .map(|(door, _)| door);
            }
            return self.away[a].min(self.away[b]).is_finite().then_some(on);
        }
        // Downhill from the stretch, [`AHEAD`] along.
        let (mut here, mut from) = self.on_road(at)?;
        let mut left = AHEAD;
        loop {
            let leg = from.distance(self.points[here]);
            if leg >= left {
                return Some(from + (self.points[here] - from) * (left / leg));
            }
            left -= leg;
            from = self.points[here];
            let downhill = self.edges[here]
                .iter()
                .copied()
                .filter(|next| self.away[*next] < self.away[here])
                .min_by(|one, other| self.away[*one].total_cmp(&self.away[*other]));
            match downhill {
                Some(next) => here = next,
                // At the bottom: the door this point of road leaves.
                None => {
                    return Some(
                        self.doors
                            .iter()
                            .find(|(_, point)| *point == here)
                            .map_or(from, |(door, _)| *door),
                    );
                }
            }
        }
    }
}

fn join(edges: &mut [Vec<usize>], a: usize, b: usize) {
    if a != b && !edges[a].contains(&b) {
        edges[a].push(b);
        edges[b].push(a);
    }
}

/// The point of the stretch from `a` to `b` nearest `at`, and how far.
fn onto(a: Vec2, b: Vec2, at: Vec2) -> (Vec2, f32) {
    let ab = b - a;
    let t = ((at - a).dot(ab) / ab.length_squared().max(f32::EPSILON)).clamp(0.0, 1.0);
    let on = a + ab * t;
    (on, on.distance(at))
}

fn nearest_point(points: &[Vec2], at: Vec2) -> Option<usize> {
    (0..points.len()).min_by(|one, other| {
        points[*one]
            .distance(at)
            .total_cmp(&points[*other].distance(at))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rareford_square() -> Vec2 {
        let city = crate::settlement::settlements()
            .iter()
            .find(|row| row.slug == "rareford")
            .expect("rareford stands");
        crate::villagers::middle(crate::villagers::square_of(city)[0])
    }

    fn tower_of(row: &str) -> Vec2 {
        let docks = crate::transport::airship::docks();
        docks[crate::transport::airship::dock(row)].stands
    }

    fn royal_tower() -> Vec2 {
        tower_of("rareford")
    }

    /// `place_at` as it was before it stopped copying every stop near it.
    fn place_at_copying(tile: IVec2) -> Option<Stop> {
        let province = province_of(tile);
        let at = tile.as_vec2() + Vec2::splat(0.5);
        let inside = |low: IVec2, high: IVec2| {
            at.cmpge(low.as_vec2() - Vec2::splat(ABOUT)).all()
                && at.cmplt(high.as_vec2() + Vec2::splat(ABOUT)).all()
        };
        let near = || {
            (-1..=1)
                .flat_map(|y| (-1..=1).map(move |x| province + IVec2::new(x, y)))
                .flat_map(crate::settle::stops)
                .filter(|stop| !stop.doors.is_empty())
        };
        near().find(|stop| inside(stop.low, stop.high)).or_else(|| {
            let dock = crate::transport::stations::placed().iter().find(|dock| {
                let (low, high) = crate::transport::stations::rect(dock);
                inside(low, high)
            })?;
            near().find(|stop| stop.region == dock.town)
        })
    }

    #[test]
    fn a_place_is_found_as_it_was_when_every_stop_was_copied() {
        let tile = TILE_SIZE as f32;
        let mut found = 0;
        for middle in [rareford_square(), tower_of("tower-dock-long-field")] {
            let middle = world_to_tile(middle);
            for y in (-120..=120).step_by(3) {
                for x in (-120..=120).step_by(3) {
                    let at = middle + IVec2::new(x, y);
                    let kept = place_at(at);
                    found += usize::from(kept.is_some());
                    assert_eq!(
                        kept.map(|stop| (stop.low, stop.high, stop.region)),
                        place_at_copying(at).map(|stop| (stop.low, stop.high, stop.region)),
                        "at {at} ({:?})",
                        at.as_vec2() * tile
                    );
                }
            }
        }
        assert!(found > 0, "the sweep met no place at all");
    }

    #[test]
    fn a_walk_within_one_place_is_left_to_its_streets() {
        let square = rareford_square();
        assert_eq!(waypoint(square, square + Vec2::new(160.0, 0.0)), None);
        assert_eq!(waypoint(square, royal_tower()), None);
    }

    #[test]
    fn a_walk_from_the_city_to_a_dock_outside_it_goes_out_of_a_door_and_down_the_road() {
        let tile = TILE_SIZE as f32;
        let (square, tower) = (rareford_square(), tower_of("tower-dock-long-field"));
        let first = waypoint(square, tower).expect("no way out of rareford");
        let city = place_at(world_to_tile(square)).unwrap();
        assert!(
            city.doors
                .iter()
                .any(|door| (door.at * tile).distance(first) < 1.0),
            "headed for {first}, which is no door of rareford's"
        );

        // Followed from the door on, it comes to the dock's own door, and
        // never stands still on the way.
        let mut at = first;
        let mut steps = 0;
        while let Some(next) = waypoint(at, tower) {
            assert!(steps < 200, "two hundred waypoints on it was at {at}");
            assert!(next.distance(at) > 0.5, "stood still at {at}");
            at = next;
            steps += 1;
        }
        let dock = place_at(world_to_tile(tower)).unwrap();
        assert!(
            dock.doors
                .iter()
                .any(|door| (door.at * tile).distance(at) <= ON_ROAD * tile),
            "the road left it at {at}, not at the dock's door"
        );
    }

    /// A dock the world placed in a town is in that town's place, so a walker
    /// bound for its tower is routed there like any other goal in the town.
    #[test]
    fn every_generated_dock_is_somewhere_a_walker_is_routed_to() {
        for (dock, placed) in crate::transport::airship::generated_docks()
            .iter()
            .zip(crate::transport::stations::placed())
        {
            let stop = place_at(world_to_tile(dock.stands));
            assert_eq!(
                stop.map(|stop| stop.region),
                Some(placed.town),
                "{} is in no place",
                dock.named
            );
        }
    }

    #[test]
    fn a_walker_turned_aside_off_the_road_finds_it_again() {
        let tile = TILE_SIZE as f32;
        let tower = royal_tower();
        // Out in the field beside the road to Rareford, in no place.
        let off = Vec2::new(135.0, 80.0) * tile;
        assert!(place_at(world_to_tile(off)).is_none());
        let back = waypoint(off, tower).expect("lost off the road");
        assert!(
            back.distance(off) < 12.0 * tile,
            "{back} is no road near {off}"
        );
    }
}
