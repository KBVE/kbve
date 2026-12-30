//! A* over a [`BlockGrid`], for an agent going somewhere of its own.
//!
//! The [`crate::flow_field`] answers one question -- which way to *this* goal --
//! and answers it for every agent at once, in one sweep of the grid. That is
//! exactly right for a crowd converging on a player and exactly wrong for
//! anything else: a guard returning to its post, a wanderer crossing a field, a
//! vendor walking to a shop. Each of those has a destination of its own, and a
//! field per destination costs a whole grid sweep each.
//!
//! So both, and the choice is about how many agents share a goal rather than
//! about which algorithm is better. One goal and many agents: a field. Many
//! goals: a search per agent, which is this.
//!
//! Eight-connected with an octile heuristic. Octile rather than Euclidean
//! because it is the exact cost of an unobstructed 8-connected walk, so it
//! never underestimates by much and never overestimates at all -- the first
//! keeps the search small and the second is what makes the answer shortest.

use std::cmp::Ordering;
use std::collections::{BinaryHeap, HashMap};

use crate::grid::{BlockGrid, OFFSETS};

/// Cost of a diagonal step relative to an orthogonal one.
const DIAGONAL: f32 = core::f32::consts::SQRT_2;

/// Most cells a single search may expand before giving up.
///
/// A search only reaches this when the goal is unreachable, and then it has to
/// exhaust everything it can reach before it knows. On an open grid that is the
/// whole grid, once per asking agent, which is how a handful of NPCs standing
/// somewhere daft turns into a frame budget. Returning `None` early is the same
/// answer a little sooner.
pub const DEFAULT_BUDGET: usize = 8_192;

/// A node on the open list, ordered by `f` with `g` breaking ties.
///
/// `Ord` is reversed so [`BinaryHeap`], which is a max-heap, yields the
/// cheapest. Ties go to the larger `g`: two routes of equal estimated total
/// cost are equally good, and the one already further along is closer to being
/// an answer, so preferring it ends the search sooner.
struct Open {
    estimate: f32,
    travelled: f32,
    cell: (i32, i32),
}

impl PartialEq for Open {
    fn eq(&self, other: &Self) -> bool {
        self.cmp(other) == Ordering::Equal
    }
}
impl Eq for Open {}

impl PartialOrd for Open {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for Open {
    fn cmp(&self, other: &Self) -> Ordering {
        other
            .estimate
            .total_cmp(&self.estimate)
            .then_with(|| self.travelled.total_cmp(&other.travelled))
    }
}

/// The exact cost of walking between two cells with nothing in the way.
///
/// Diagonals as far as they go, then straight: that is what an 8-connected
/// walk actually costs, and using it rather than a straight-line distance is
/// the difference between expanding a disc of cells and expanding a corridor.
fn octile(from: (i32, i32), to: (i32, i32)) -> f32 {
    let dx = (to.0 - from.0).abs() as f32;
    let dz = (to.1 - from.1).abs() as f32;
    let (long, short) = if dx > dz { (dx, dz) } else { (dz, dx) };
    (long - short) + DIAGONAL * short
}

/// The cheapest route from `start` to `goal`, or `None`.
///
/// The path includes both ends. `None` means no route exists within
/// [`DEFAULT_BUDGET`] -- which is the same answer as "none exists" to a caller
/// that has to decide what to do this frame either way.
pub fn astar(grid: &BlockGrid, start: (i32, i32), goal: (i32, i32)) -> Option<Vec<(i32, i32)>> {
    astar_within(grid, start, goal, DEFAULT_BUDGET)
}

/// [`astar`] with an explicit ceiling on cells expanded.
pub fn astar_within(
    grid: &BlockGrid,
    start: (i32, i32),
    goal: (i32, i32),
    budget: usize,
) -> Option<Vec<(i32, i32)>> {
    if !grid.is_walkable(start.0, start.1) || !grid.is_walkable(goal.0, goal.1) {
        return None;
    }
    if start == goal {
        return Some(vec![start]);
    }

    let mut came_from: HashMap<(i32, i32), (i32, i32)> = HashMap::new();
    let mut travelled: HashMap<(i32, i32), f32> = HashMap::new();
    let mut open = BinaryHeap::new();

    travelled.insert(start, 0.0);
    open.push(Open {
        estimate: octile(start, goal),
        travelled: 0.0,
        cell: start,
    });

    let mut expanded = 0;
    while let Some(node) = open.pop() {
        if node.cell == goal {
            return Some(retrace(&came_from, goal));
        }

        // A stale copy left behind by a cheaper route to the same cell. The
        // heap has no decrease-key, so the cheaper push simply shadows this
        // one, and skipping it here is what stands in for removing it.
        if travelled
            .get(&node.cell)
            .is_some_and(|best| node.travelled > *best)
        {
            continue;
        }

        expanded += 1;
        if expanded > budget {
            return None;
        }

        for &(dx, dz) in &OFFSETS {
            let next = (node.cell.0 + dx, node.cell.1 + dz);
            if !grid.can_step(node.cell, next) {
                continue;
            }

            // The terrain cost belongs to the cell being entered, and the
            // diagonal multiplier to the distance covered getting there, so
            // wading diagonally costs both.
            let step = if dx != 0 && dz != 0 { DIAGONAL } else { 1.0 };
            let cost = node.travelled + step * grid.cost(next.0, next.1);

            if travelled.get(&next).is_some_and(|best| cost >= *best) {
                continue;
            }
            travelled.insert(next, cost);
            came_from.insert(next, node.cell);
            open.push(Open {
                estimate: cost + octile(next, goal),
                travelled: cost,
                cell: next,
            });
        }
    }

    None
}

fn retrace(came_from: &HashMap<(i32, i32), (i32, i32)>, goal: (i32, i32)) -> Vec<(i32, i32)> {
    let mut path = vec![goal];
    let mut cell = goal;
    while let Some(previous) = came_from.get(&cell) {
        cell = *previous;
        path.push(cell);
    }
    path.reverse();
    path
}

/// Drops waypoints a straight walk could have skipped.
///
/// A grid path is a staircase: it can only turn in eight directions, so
/// crossing open ground diagonally comes out as a zigzag an agent would follow
/// literally. Keeping only the corners where the route actually has to bend
/// turns that back into the straight line it was standing in for.
pub fn smooth(grid: &BlockGrid, path: &[(i32, i32)]) -> Vec<(i32, i32)> {
    if path.len() < 3 {
        return path.to_vec();
    }

    let mut out = vec![path[0]];
    let mut anchor = 0;
    for index in 1..path.len() {
        // Look one past the candidate: if the anchor can see it, the candidate
        // is redundant and the anchor stays put.
        if index + 1 < path.len() && walkable_line(grid, path[anchor], path[index + 1]) {
            continue;
        }
        out.push(path[index]);
        anchor = index;
    }
    out
}

/// Whether a straight walk between two cells stays on walkable ground.
///
/// Supercover rather than Bresenham: it visits every cell the line touches
/// rather than one per column, so a line clipping the corner of a pillar is
/// seen to clip it. Bresenham would report that corner as clear about half the
/// time, depending which side of the cell centre the line passed.
pub fn walkable_line(grid: &BlockGrid, from: (i32, i32), to: (i32, i32)) -> bool {
    let (mut x, mut z) = from;
    let (dx, dz) = ((to.0 - x).abs(), (to.1 - z).abs());
    let (sx, sz) = (if to.0 > x { 1 } else { -1 }, if to.1 > z { 1 } else { -1 });
    let mut error = dx - dz;

    loop {
        if !grid.is_walkable(x, z) {
            return false;
        }
        if (x, z) == to {
            return true;
        }

        let doubled = error * 2;
        // Both axes advance on the same iteration, which is the diagonal case;
        // check the two cells the line passes between, exactly as `can_step`
        // does, or the smoother reintroduces the corner cut the search avoided.
        if doubled > -dz
            && doubled < dx
            && !grid.is_walkable(x + sx, z)
            && !grid.is_walkable(x, z + sz)
        {
            return false;
        }
        if doubled > -dz {
            error -= dz;
            x += sx;
        }
        if doubled < dx {
            error += dx;
            z += sz;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::grid::{CellNav, SurfaceKind};

    /// An all-walkable grid. `BlockGrid::new` fills with `CellNav::default()`,
    /// which is `Blocked` -- a sensible default for a world streamed in from
    /// somewhere else, and not what "empty ground" means here.
    fn open(width: u32, depth: u32) -> BlockGrid {
        BlockGrid::from_cells(
            0,
            0,
            width,
            depth,
            vec![
                CellNav {
                    height: 0,
                    surface: SurfaceKind::Solid,
                    cost: SurfaceKind::Solid.base_cost(),
                };
                (width * depth) as usize
            ],
        )
        .expect("cell count is width * depth by construction")
    }

    fn block(grid: &mut BlockGrid, x: i32, z: i32) {
        grid.set(
            x,
            z,
            CellNav {
                height: 0,
                surface: SurfaceKind::Blocked,
                cost: SurfaceKind::Blocked.base_cost(),
            },
        );
    }

    fn length(path: &[(i32, i32)]) -> f32 {
        path.windows(2).map(|pair| octile(pair[0], pair[1])).sum()
    }

    #[test]
    fn a_clear_run_is_a_straight_diagonal() {
        let grid = open(8, 8);
        let path = astar(&grid, (0, 0), (5, 5)).expect("open ground has a route");
        assert_eq!(path.first(), Some(&(0, 0)));
        assert_eq!(path.last(), Some(&(5, 5)));
        assert_eq!(path.len(), 6, "a clear diagonal should take five steps");
    }

    #[test]
    fn standing_on_the_goal_is_a_path_of_one() {
        let grid = open(4, 4);
        assert_eq!(astar(&grid, (2, 2), (2, 2)), Some(vec![(2, 2)]));
    }

    #[test]
    fn there_is_no_route_into_a_blocked_goal() {
        let mut grid = open(8, 8);
        block(&mut grid, 5, 5);
        assert_eq!(astar(&grid, (0, 0), (5, 5)), None);
    }

    #[test]
    fn a_walled_off_goal_has_no_route() {
        // A goal sealed behind a full-height wall, so the search must exhaust
        // its side of the grid and say so rather than return something wrong.
        let mut grid = open(9, 9);
        for z in 0..9 {
            block(&mut grid, 4, z);
        }
        assert_eq!(astar(&grid, (0, 4), (8, 4)), None);
    }

    /// The reason `can_step` exists. Two blocked cells touching at a corner
    /// leave a gap of exactly zero width, and a naive 8-connected step walks
    /// straight through it.
    #[test]
    fn a_route_does_not_squeeze_between_two_corners() {
        let mut grid = open(6, 6);
        block(&mut grid, 2, 1);
        block(&mut grid, 1, 2);

        let path = astar(&grid, (1, 1), (2, 2)).expect("there is a way round");
        assert!(
            !path
                .windows(2)
                .any(|pair| pair[0] == (1, 1) && pair[1] == (2, 2)),
            "the route cut the corner: {path:?}"
        );
    }

    #[test]
    fn a_route_goes_around_an_obstacle_rather_than_through_it() {
        let mut grid = open(12, 12);
        for z in 2..10 {
            block(&mut grid, 6, z);
        }
        let path = astar(&grid, (2, 6), (10, 6)).expect("the wall has an end to go round");
        assert!(
            path.iter().all(|cell| grid.is_walkable(cell.0, cell.1)),
            "the route entered the wall"
        );
    }

    /// Octile never overestimates, which is what makes the first path A* finds
    /// the shortest one. Checked against an exhaustive flood rather than a
    /// remembered number.
    #[test]
    fn the_route_found_is_the_shortest_one() {
        let mut grid = open(10, 10);
        block(&mut grid, 4, 4);
        block(&mut grid, 4, 5);
        block(&mut grid, 5, 4);

        let path = astar(&grid, (0, 0), (9, 9)).expect("a route exists");
        let found = length(&path);

        // Dijkstra over the same step rule: no heuristic, so no way for it to
        // be wrong in the same direction.
        let mut best = std::collections::HashMap::new();
        let mut queue = std::collections::BinaryHeap::new();
        best.insert((0, 0), 0.0f32);
        queue.push(Open {
            estimate: 0.0,
            travelled: 0.0,
            cell: (0, 0),
        });
        while let Some(node) = queue.pop() {
            if best.get(&node.cell).is_some_and(|b| node.travelled > *b) {
                continue;
            }
            for &(dx, dz) in &OFFSETS {
                let next = (node.cell.0 + dx, node.cell.1 + dz);
                if !grid.can_step(node.cell, next) {
                    continue;
                }
                let step = if dx != 0 && dz != 0 { DIAGONAL } else { 1.0 };
                let cost = node.travelled + step * grid.cost(next.0, next.1);
                if best.get(&next).is_some_and(|b| cost >= *b) {
                    continue;
                }
                best.insert(next, cost);
                queue.push(Open {
                    estimate: cost,
                    travelled: cost,
                    cell: next,
                });
            }
        }

        let optimal = best[&(9, 9)];
        assert!(
            (found - optimal).abs() < 1e-3,
            "A* found {found}, the shortest is {optimal}"
        );
    }

    #[test]
    fn a_budget_of_nothing_gives_up_rather_than_searching() {
        let grid = open(20, 20);
        assert_eq!(astar_within(&grid, (0, 0), (19, 19), 1), None);
    }

    // ── smoothing ────────────────────────────────────────────────────

    #[test]
    fn smoothing_a_clear_run_leaves_the_two_ends() {
        let grid = open(8, 8);
        let path = astar(&grid, (0, 0), (7, 7)).unwrap();
        assert_eq!(smooth(&grid, &path), vec![(0, 0), (7, 7)]);
    }

    #[test]
    fn smoothing_keeps_the_corner_it_has_to_bend_around() {
        let mut grid = open(12, 12);
        for z in 0..8 {
            block(&mut grid, 6, z);
        }
        let path = astar(&grid, (2, 2), (10, 2)).expect("a route exists");
        let smoothed = smooth(&grid, &path);

        assert!(smoothed.len() >= 3, "it straightened through the wall");
        assert!(
            smoothed
                .windows(2)
                .all(|pair| walkable_line(&grid, pair[0], pair[1])),
            "a smoothed leg crosses blocked ground: {smoothed:?}"
        );
    }

    #[test]
    fn a_line_that_clips_a_corner_is_not_walkable() {
        let mut grid = open(6, 6);
        block(&mut grid, 2, 1);
        block(&mut grid, 1, 2);
        assert!(!walkable_line(&grid, (1, 1), (2, 2)));
    }

    #[test]
    fn a_line_across_open_ground_is_walkable() {
        let grid = open(6, 6);
        assert!(walkable_line(&grid, (0, 0), (5, 5)));
        assert!(walkable_line(&grid, (0, 3), (5, 3)));
    }

    #[test]
    fn a_zero_length_route_still_requires_a_walkable_start() {
        let mut grid = open(3, 3);
        let start = (1, 1);
        assert_eq!(astar_within(&grid, start, start, 0), Some(vec![start]));
        block(&mut grid, 1, 1);
        assert_eq!(astar(&grid, start, start), None);
        assert_eq!(astar(&grid, start, (2, 2)), None);
        assert_eq!(astar(&grid, (-1, 0), (-1, 0)), None);
    }
}
