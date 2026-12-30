//! The bridge from mmorpg's height field to `bevy_pathfinder`'s grid.
//!
//! `BlockGrid` was written for a voxel world, where a cell's walkability is a
//! property of the block sitting in it. Here there are no blocks: the ground is
//! a continuous function, so walkability has to be derived. A cell is solid
//! when the ground there is neither too steep to climb nor under water, and the
//! two are separate tests because they fail in different places -- a riverbed
//! is flat and still impassable.
//!
//! One metre per cell. The character is about that wide, so a finer grid would
//! promise gaps it cannot fit through and a coarser one would refuse gaps it
//! can.
//!
//! Shared by both ends, for the reason the brain above it is: the client routes
//! a dummy around a pillar as a prediction and the dedicated server routes the
//! same dummy as the answer, and a grid built by two pieces of code is two
//! grids. What stays with each end is the ECS glue -- the marker component for
//! an obstacle, and the resource the built grid is kept in.

use bevy_pathfinder::astar::{astar, smooth};
use bevy_pathfinder::flow_field::FlowField;
use bevy_pathfinder::grid::{BlockGrid, CellNav, SurfaceKind};
use glam::{Quat, Vec2, Vec3};

use crate::steering::planar;
use crate::tuning::{ROUTES_PER_FRAME, WAYPOINT_REACH};
use mmorpg_world::height_at;
use mmorpg_world::river::river_at;

/// Metres per navigation cell.
pub const CELL_SIZE: f32 = 1.0;

/// Steepest ground still considered walkable, as metres of rise between
/// neighbouring cells. Measured across the cell rather than from the analytic
/// normal: a cell is crossed in one step, so what matters is the climb the step
/// asks for, not the gradient at its centre.
const MAX_WALK_RISE: f32 = 0.95;

/// Ground this close under the surface is waded, not swum, and stays walkable
/// so a shoreline is not a wall.
const WADE_DEPTH: f32 = 0.6;

/// How far an obstacle's footprint is widened before it is stamped in.
///
/// A route is a sequence of cell centres, and a character is not a point: it
/// has a radius, and a cell whose centre clears a corner by a hair is one the
/// body still catches on. Half a cell is enough to keep the corner clear
/// without closing a real gap, since nothing in the world is narrower than the
/// two metres that would take.
const OBSTACLE_CLEARANCE: f32 = 0.5;

/// Marks every cell an obstacle covers as unwalkable.
///
/// The footprint is taken as the axis-aligned bounds of the rotated rectangle,
/// which over-blocks a diagonal obstacle by its corners. That is the safe
/// direction to be wrong in: a route that goes slightly wide costs a step, and
/// one that clips a corner costs the character its path.
pub fn block_out(grid: &mut BlockGrid, position: Vec3, rotation: Quat, half_extents: Vec2) {
    let corners = [
        Vec2::new(half_extents.x, half_extents.y),
        Vec2::new(-half_extents.x, half_extents.y),
        Vec2::new(half_extents.x, -half_extents.y),
        Vec2::new(-half_extents.x, -half_extents.y),
    ];

    let mut min = Vec2::splat(f32::MAX);
    let mut max = Vec2::splat(f32::MIN);
    for corner in corners {
        let turned = rotation * Vec3::new(corner.x, 0.0, corner.y);
        let world = Vec2::new(position.x + turned.x, position.z + turned.z);
        min = min.min(world);
        max = max.max(world);
    }
    min -= Vec2::splat(OBSTACLE_CLEARANCE);
    max += Vec2::splat(OBSTACLE_CLEARANCE);

    let (low_x, low_z) = world_to_cell(Vec3::new(min.x, 0.0, min.y));
    let (high_x, high_z) = world_to_cell(Vec3::new(max.x, 0.0, max.y));

    for z in low_z..=high_z {
        for x in low_x..=high_x {
            if !grid.in_bounds(x, z) {
                continue;
            }
            let mut cell = grid.get(x, z);
            cell.surface = SurfaceKind::Blocked;
            cell.cost = SurfaceKind::Blocked.base_cost();
            grid.set(x, z, cell);
        }
    }
}

/// Where one NPC is walking, when the destination is its own.
///
/// The flow field cannot answer this. It is one sweep of the grid toward one
/// goal, shared by everyone heading there, which is exactly right for a crowd
/// closing on the player and no use at all to a dummy walking back to its post
/// -- that has a destination nobody else shares, and a field per destination is
/// a grid sweep per NPC.
///
/// So a search per NPC for those, and the field for the shared chase. The
/// choice is about how many agents want the same goal, not about which
/// algorithm is better.
///
/// Plain data, with no derive either end would have to agree about: the client
/// hangs it on a component and the server hangs it on its own.
#[derive(Default, Debug, Clone)]
pub struct Route {
    /// Cell the route was built toward, so it can be noticed going stale.
    goal: Option<(i32, i32)>,
    legs: Vec<Vec3>,
    next: usize,
}

impl Route {
    /// The waypoint to steer at, dropping any already reached.
    pub fn steer_from(&mut self, here: Vec3) -> Option<Vec3> {
        while let Some(leg) = self.legs.get(self.next) {
            if planar(*leg - here).length() > WAYPOINT_REACH {
                return Some(*leg);
            }
            self.next += 1;
        }
        None
    }

    /// The legs still to walk, nearest first.
    ///
    /// Read-only and borrowed: this exists so a client can draw the way it is
    /// about to go, and a drawing that could edit the route would be a second
    /// writer to it.
    pub fn remaining(&self) -> &[Vec3] {
        self.legs.get(self.next..).unwrap_or(&[])
    }

    /// Forgets the route, so the next step searches again.
    pub fn clear(&mut self) {
        self.goal = None;
        self.legs.clear();
        self.next = 0;
    }

    /// The next waypoint on this NPC's own route, searching for one if needed.
    ///
    /// Returns `None` when no route exists or the budget for this frame is
    /// spent, and the caller then steers straight at the destination -- which
    /// is what it did for every NPC before there was a search at all. A frame
    /// of that is not visible; it is the thirty seconds of grinding against a
    /// pillar that was.
    ///
    /// `searched` is the caller's count for this frame, so a crowd that all
    /// went stale at once does not pay for a full search each.
    pub fn follow(
        &mut self,
        grid: &BlockGrid,
        here: Vec3,
        target: Vec3,
        searched: &mut usize,
    ) -> Option<Vec3> {
        let goal = world_to_cell(target);

        // Stale when the destination has moved cells, or when the legs have all
        // been walked and the NPC is still not there -- which means it was
        // pushed off its route rather than that it arrived.
        let stale = self.goal != Some(goal) || self.next >= self.legs.len();
        if stale {
            if *searched >= ROUTES_PER_FRAME {
                return self
                    .legs
                    .get(self.next.min(self.legs.len().saturating_sub(1)))
                    .copied();
            }
            *searched += 1;
            self.clear();
            self.goal = Some(goal);

            let start = world_to_cell(here);
            if let Some(path) = astar(grid, start, goal) {
                self.legs = smooth(grid, &path)
                    .into_iter()
                    // The first cell is the one the NPC is standing in, and
                    // steering at your own feet gives a direction that spins.
                    .skip(1)
                    .map(|(x, z)| cell_to_world(x, z))
                    .collect();
            }
        }

        self.steer_from(here)
    }
}

/// The next step along a shared flow field, when the field leads where this
/// NPC is going.
///
/// The field only leads to one goal, so an NPC walking somewhere else is
/// answered `None` and routes for itself; a step taken from a field built for
/// somewhere else would send it confidently the wrong way.
pub fn field_step(field: &FlowField, goal: (i32, i32), from: Vec3, target: Vec3) -> Option<Vec3> {
    if world_to_cell(target) != goal {
        return None;
    }
    let (x, z) = world_to_cell(from);
    let (nx, nz) = field.direction(x, z)?;
    Some(cell_to_world(x + nx, z + nz))
}

/// Cell coordinates containing a world position.
pub fn world_to_cell(position: Vec3) -> (i32, i32) {
    (
        (position.x / CELL_SIZE).floor() as i32,
        (position.z / CELL_SIZE).floor() as i32,
    )
}

/// Centre of a cell, on the ground.
pub fn cell_to_world(x: i32, z: i32) -> Vec3 {
    let wx = (x as f32 + 0.5) * CELL_SIZE;
    let wz = (z as f32 + 0.5) * CELL_SIZE;
    Vec3::new(wx, height_at(wx, wz), wz)
}

/// How deep the water is over ground already sampled at `ground`.
fn water_depth(x: f32, z: f32, ground: f32) -> f32 {
    river_at(x, z)
        .map(|sample| (sample.water_level - ground).max(0.0))
        .unwrap_or(0.0)
}

/// Classifies one cell from its own height, its neighbours' heights, and the
/// water over it.
///
/// Taking the neighbours as an argument is what lets the grid builder sample
/// each height once and hand the same number to the four cells that need it.
fn classify(height: f32, neighbours: [f32; 4], water_depth: f32) -> CellNav {
    let rise = neighbours
        .iter()
        .map(|n| (n - height).abs())
        .fold(0.0f32, f32::max);

    let surface = if water_depth > WADE_DEPTH || rise > MAX_WALK_RISE {
        SurfaceKind::Blocked
    } else if water_depth > 0.0 {
        SurfaceKind::Slow
    } else {
        SurfaceKind::Solid
    };

    CellNav {
        height: height.round() as i32,
        surface,
        cost: surface.base_cost(),
    }
}

/// Classifies a single cell, sampling everything it needs.
///
/// The grid builder does not use this -- it shares samples between neighbours
/// instead -- but both apply the same rule, so they agree cell for cell, which
/// is what `a_cell_agrees_with_the_grid_that_holds_it` holds them to.
#[cfg(test)]
pub fn cell_at(x: i32, z: i32) -> CellNav {
    let centre = cell_to_world(x, z);
    let neighbours = [
        cell_to_world(x + 1, z).y,
        cell_to_world(x - 1, z).y,
        cell_to_world(x, z + 1).y,
        cell_to_world(x, z - 1).y,
    ];

    classify(
        centre.y,
        neighbours,
        water_depth(centre.x, centre.z, centre.y),
    )
}

/// Builds a grid covering `width` by `depth` cells from a cell origin.
///
/// Heights are sampled once each over a one-cell margin and then shared, which
/// is the difference between one `height_at` per cell and five.
pub fn build_grid(origin_x: i32, origin_z: i32, width: u32, depth: u32) -> BlockGrid {
    let stride = width as usize + 2;
    let rows = depth as usize + 2;

    let heights: Vec<f32> = (0..rows)
        .flat_map(|row| {
            (0..stride).map(move |column| {
                let x = (origin_x + column as i32 - 1) as f32 + 0.5;
                let z = (origin_z + row as i32 - 1) as f32 + 0.5;
                height_at(x * CELL_SIZE, z * CELL_SIZE)
            })
        })
        .collect();

    let mut cells = Vec::with_capacity((width * depth) as usize);
    for dz in 0..depth as usize {
        for dx in 0..width as usize {
            let here = (dz + 1) * stride + dx + 1;
            let height = heights[here];
            let wx = (origin_x + dx as i32) as f32 + 0.5;
            let wz = (origin_z + dz as i32) as f32 + 0.5;

            cells.push(classify(
                height,
                [
                    heights[here + 1],
                    heights[here - 1],
                    heights[here + stride],
                    heights[here - stride],
                ],
                water_depth(wx * CELL_SIZE, wz * CELL_SIZE, height),
            ));
        }
    }

    BlockGrid::from_cells(origin_x, origin_z, width, depth, cells)
        .expect("cell count is width * depth by construction")
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy_pathfinder::flow_field::FlowField;

    #[test]
    fn crossing_zero_uses_the_negative_cell_even_at_altitude() {
        let offset = CELL_SIZE * 0.01;
        assert_eq!(world_to_cell(Vec3::new(-offset, 900.0, offset)), (-1, 0));
        assert_eq!(world_to_cell(Vec3::new(0.0, -900.0, -CELL_SIZE)), (0, -1));
    }

    #[test]
    fn a_cell_round_trips_through_world_space() {
        for (x, z) in [(0, 0), (7, -3), (-19, 44)] {
            assert_eq!(
                world_to_cell(cell_to_world(x, z)),
                (x, z),
                "cell ({x}, {z}) did not survive the trip through world space"
            );
        }
    }

    /// Drawing the route means drawing the part still to walk. A reader that
    /// returned the whole list would paint a line back through the legs the
    /// walker has already left behind.
    #[test]
    fn a_route_reports_only_the_legs_still_to_walk() {
        let mut route = Route {
            goal: Some((0, 0)),
            legs: vec![Vec3::X, Vec3::new(2.0, 0.0, 0.0), Vec3::new(3.0, 0.0, 0.0)],
            next: 0,
        };
        assert_eq!(route.remaining().len(), 3);

        // Standing on the first leg retires it.
        let _ = route.steer_from(Vec3::X);
        assert_eq!(route.remaining(), &route.legs[1..]);

        route.clear();
        assert!(
            route.remaining().is_empty(),
            "a cleared route still had legs"
        );
    }

    #[test]
    fn the_grid_reports_the_size_it_was_asked_for() {
        let grid = build_grid(-8, -8, 16, 16);
        assert_eq!(grid.len(), 16 * 16);
        assert!(grid.in_bounds(-8, -8));
        assert!(grid.in_bounds(7, 7));
        assert!(!grid.in_bounds(8, 8));
    }

    #[test]
    fn a_cell_agrees_with_the_grid_that_holds_it() {
        let grid = build_grid(0, 0, 12, 12);
        for z in 0..12 {
            for x in 0..12 {
                assert_eq!(
                    grid.get(x, z).surface,
                    cell_at(x, z).surface,
                    "grid and direct sample disagree at ({x}, {z})"
                );
            }
        }
    }

    /// A cell whose ground is under enough water to be impassable.
    fn a_blocked_cell() -> Option<(i32, i32)> {
        for z in -400..400 {
            for x in -400..400 {
                if !cell_at(x, z).walkable() {
                    return Some((x, z));
                }
            }
        }
        None
    }

    /// A window holding both walkable and blocked ground, centred on water.
    fn mixed_window() -> Option<(i32, i32)> {
        let (wx, wz) = a_blocked_cell()?;
        let (ox, oz) = (wx - 32, wz - 32);
        let grid = build_grid(ox, oz, 64, 64);
        let blocked = grid.iter().filter(|(_, _, c)| !c.walkable()).count();
        (blocked > 0 && blocked < grid.len()).then_some((ox, oz))
    }

    #[test]
    fn a_route_across_blocked_ground_never_steps_into_it() {
        let (ox, oz) = mixed_window().expect("no window with both walkable and blocked ground");
        let grid = build_grid(ox, oz, 64, 64);

        let goal = grid
            .iter()
            .find(|(_, _, c)| c.walkable())
            .map(|(x, z, _)| (x, z))
            .expect("window has walkable ground by construction");
        let field = FlowField::compute(&grid, &[goal]);

        let mut walked = 0;
        for (x, z, cell) in grid.iter() {
            if !cell.walkable() || field.distance(x, z).is_none() {
                continue;
            }

            let (mut cx, mut cz) = (x, z);
            for _ in 0..4096 {
                if field.at_goal(cx, cz) {
                    break;
                }
                let Some((dx, dz)) = field.direction(cx, cz) else {
                    break;
                };
                cx += dx;
                cz += dz;
                assert!(
                    grid.is_walkable(cx, cz),
                    "the route from ({x}, {z}) stepped into blocked ground at ({cx}, {cz})"
                );
            }
            walked += 1;
        }

        assert!(walked > 64, "only {walked} cells had a route to follow");
    }

    /// A pillar is solid to physics the moment it has a collider and invisible
    /// to the flow field until it is stamped into the grid. Before this, the
    /// field routed every dummy straight through the ring of them.
    #[test]
    fn an_obstacle_closes_the_cells_it_stands_on() {
        let mut grid = build_grid(-8, -8, 16, 16);
        let open = grid.iter().filter(|(_, _, c)| c.walkable()).count();

        block_out(&mut grid, Vec3::ZERO, Quat::IDENTITY, Vec2::splat(2.0));

        assert!(!grid.is_walkable(0, 0), "the cell under it is still open");
        assert!(
            grid.iter().filter(|(_, _, c)| c.walkable()).count() < open,
            "blocking an obstacle opened no cells"
        );
        assert!(
            grid.is_walkable(7, 7),
            "a 4m pillar at the origin closed a cell 7m away"
        );
    }

    /// The footprint follows the obstacle rather than its bounding square, so a
    /// rotated one blocks where it actually stands.
    #[test]
    fn a_turned_obstacle_blocks_where_it_turned_to() {
        let long = Vec2::new(6.0, 1.0);
        let mut flat = build_grid(-12, -12, 24, 24);
        let mut turned = build_grid(-12, -12, 24, 24);

        block_out(&mut flat, Vec3::ZERO, Quat::IDENTITY, long);
        block_out(
            &mut turned,
            Vec3::ZERO,
            Quat::from_rotation_y(core::f32::consts::FRAC_PI_2),
            long,
        );

        assert!(!flat.is_walkable(5, 0), "the long axis is not blocked");
        assert!(
            !turned.is_walkable(0, 5),
            "rotating it did not move the block"
        );
        assert!(
            flat.is_walkable(0, 5) || turned.is_walkable(5, 0),
            "the two orientations blocked the same cells"
        );
    }

    /// The whole point: a route that reaches the player must not pass through
    /// a landmark on the way.
    #[test]
    fn a_route_never_steps_through_an_obstacle() {
        let mut grid = build_grid(-20, -20, 40, 40);
        block_out(
            &mut grid,
            Vec3::new(0.0, 0.0, 0.0),
            Quat::IDENTITY,
            Vec2::splat(2.0),
        );

        let goal = (15, 15);
        if !grid.is_walkable(goal.0, goal.1) {
            return;
        }
        let field = FlowField::compute(&grid, &[goal]);

        let mut walked = 0;
        for (x, z, cell) in grid.iter() {
            if !cell.walkable() || field.distance(x, z).is_none() {
                continue;
            }
            let (mut cx, mut cz) = (x, z);
            for _ in 0..4096 {
                if field.at_goal(cx, cz) {
                    break;
                }
                let Some((dx, dz)) = field.direction(cx, cz) else {
                    break;
                };
                cx += dx;
                cz += dz;
                assert!(
                    grid.is_walkable(cx, cz),
                    "the route from ({x}, {z}) walked into the obstacle at ({cx}, {cz})"
                );
            }
            walked += 1;
        }
        assert!(walked > 64, "only {walked} cells had a route to follow");
    }

    /// The real scenario, with the world's own geometry: the ring of twelve
    /// pillars at radius 42, and a route that has to cross it.
    ///
    /// Worth spelling out rather than trusting the generic obstacle test,
    /// because this is the arrangement that was actually broken in play and the
    /// one a change to the ring would break again.
    #[test]
    fn a_route_across_the_pillar_ring_goes_between_them() {
        use bevy_pathfinder::astar::astar;

        let mut grid = build_grid(-48, -48, 96, 96);
        let mut centres = Vec::new();
        for index in 0..12 {
            let angle = index as f32 / 12.0 * core::f32::consts::TAU;
            let centre = Vec3::new(angle.cos() * 42.0, 0.0, angle.sin() * 42.0);
            block_out(&mut grid, centre, Quat::IDENTITY, Vec2::splat(2.0));
            centres.push(centre);
        }

        // From the middle of the ring to beyond it, straight through where a
        // pillar stands.
        let start = world_to_cell(Vec3::ZERO);
        let goal = world_to_cell(centres[0] * 1.12);
        if !grid.is_walkable(goal.0, goal.1) || !grid.is_walkable(start.0, start.1) {
            return;
        }

        let route = astar(&grid, start, goal).expect("the ring has twelve gaps in it");
        for cell in &route {
            assert!(
                grid.is_walkable(cell.0, cell.1),
                "the route entered a pillar at {cell:?}"
            );
        }
        assert!(
            route.len() > 40,
            "a route from the centre past the ring is longer than {} cells",
            route.len()
        );
    }

    #[test]
    fn deep_water_is_not_walkable() {
        let mut found = None;
        for z in -300..300 {
            for x in -300..300 {
                let centre = cell_to_world(x, z);
                if water_depth(centre.x, centre.z, centre.y) > WADE_DEPTH + 1.0 {
                    found = Some((x, z));
                    break;
                }
            }
            if found.is_some() {
                break;
            }
        }

        let (x, z) = found.expect("no deep water within 300 cells of the origin");
        assert!(
            !cell_at(x, z).walkable(),
            "cell ({x}, {z}) is under deep water and still walkable"
        );
    }

    #[test]
    fn the_ground_the_dummies_stand_on_is_walkable() {
        for index in 0..8 {
            let angle = index as f32 / 8.0 * core::f32::consts::TAU;
            let (wx, wz) = (angle.cos() * 9.0, angle.sin() * 9.0);
            let (x, z) = world_to_cell(Vec3::new(wx, 0.0, wz));
            assert!(
                cell_at(x, z).walkable(),
                "the dummy ring sits on unwalkable ground at ({x}, {z})"
            );
        }
    }
}

#[cfg(test)]
mod cost {
    use super::*;

    #[test]
    #[ignore = "diagnostic"]
    fn how_long_the_startup_grid_takes() {
        for radius in [32i32, 48, 96] {
            let span = (radius * 2) as u32;
            let start = std::time::Instant::now();
            let grid = build_grid(-radius, -radius, span, span);
            let elapsed = start.elapsed();
            let blocked = grid.iter().filter(|(_, _, c)| !c.walkable()).count();
            println!(
                "{span}x{span} grid in {elapsed:?}, {blocked}/{} blocked",
                grid.len()
            );
        }
    }
}
