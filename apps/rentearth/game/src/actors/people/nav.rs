//! Routes over the ground about the player: A* for one, a flow field for
//! the many after the player (`bevy_pathfinder`).

use bevy::prelude::*;

use crate::world::anchor::{Carried, Rebased};
use bevy_pathfinder::astar::{astar, smooth, walkable_line};
use bevy_pathfinder::flow_field::FlowField;
use bevy_pathfinder::grid::{BlockGrid, CellNav, SurfaceKind};

use crate::actors::people::Player;
use crate::places::solid::{CLIMB, STEP, Solids};
use crate::world::terrain::{height, wading};

/// Metres along a cell's side, cells along the window's, and how many are
/// surveyed a frame.
const CELL: f32 = 0.5;
const SIDE: i32 = 128;
const A_FRAME: usize = 400;
/// Metres the player goes from the window's middle before another is made
/// about them.
const MOVED: f32 = 14.0;
/// Metres of height to one step of a cell's.
const STOREY: f32 = 0.6;
/// Seconds at least between sweeps for the way to the player.
const SWEPT: f32 = 0.2;

pub struct NavPlugin;

impl Plugin for NavPlugin {
    fn build(&self, app: &mut App) {
        use crate::world::anchor::CarryApp;
        app.init_resource::<Nav>()
            .carry_resource::<Nav>()
            .add_systems(Update, survey);
    }
}

/// A surveyed window.
struct Window {
    grid: BlockGrid,
    middle: (i32, i32),
}

/// What is known of the ground.
#[derive(Resource, Default)]
pub struct Nav {
    known: Option<Window>,
    making: Option<(Window, f32, usize)>,
    /// The way to the player from every cell, the cell it was swept for, and
    /// seconds since.
    field: Option<(FlowField, (i32, i32))>,
    swept: f32,
}

/// Surveyed about the old origin: surveyed again.
impl Carried for Nav {
    fn carry(&mut self, _: &Rebased) {
        self.known = None;
        self.making = None;
        self.field = None;
    }
}

fn cell(at: Vec2) -> (i32, i32) {
    ((at.x / CELL).round() as i32, (at.y / CELL).round() as i32)
}

fn place(cell: (i32, i32)) -> Vec2 {
    Vec2::new(cell.0 as f32, cell.1 as f32) * CELL
}

impl Nav {
    /// The way from `from` to `to` round what stands between.
    pub fn route(&self, from: Vec2, to: Vec2) -> Option<Vec<Vec2>> {
        let window = self.known.as_ref()?;
        let (start, goal) = (self.near(window, cell(from))?, self.near(window, cell(to))?);
        // A goal in what stands in the way is gone to beside it instead.
        let end = match goal == cell(to) {
            true => to,
            false => place(goal),
        };
        if walkable_line(&window.grid, start, goal) {
            return Some(vec![end]);
        }
        let cells = smooth(&window.grid, &astar(&window.grid, start, goal)?);
        let mut way: Vec<Vec2> = cells.into_iter().skip(1).map(place).collect();
        match way.last_mut() {
            Some(last) => *last = end,
            None => way.push(end),
        }
        Some(way)
    }

    /// The way to go from `from` to come to the player round what stands
    /// between, for the many that are after them.
    pub fn toward_player(&self, from: Vec2) -> Option<Vec2> {
        let window = self.known.as_ref()?;
        let (field, _) = self.field.as_ref()?;
        let at = self.near(window, cell(from))?;
        let (x, z) = field.direction(at.0, at.1)?;
        Vec2::new(x as f32, z as f32).try_normalize()
    }

    /// Whether a figure can stand at `at`, as far as is known.
    pub fn open(&self, at: Vec2) -> bool {
        self.known.as_ref().is_none_or(|window| {
            let at = cell(at);
            !window.grid.in_bounds(at.0, at.1) || window.grid.get(at.0, at.1).walkable()
        })
    }

    /// The walkable cell at `at` or next to it.
    fn near(&self, window: &Window, at: (i32, i32)) -> Option<(i32, i32)> {
        (0..=2)
            .flat_map(|ring: i32| {
                (-ring..=ring).flat_map(move |i| (-ring..=ring).map(move |j| (i, j, ring)))
            })
            .filter(|(i, j, ring)| i.abs().max(j.abs()) == *ring)
            .map(|(i, j, _)| (at.0 + i, at.1 + j))
            .find(|c| window.grid.is_walkable(c.0, c.1))
    }
}

/// Metres a figure steps down at most and still has its footing.
const DROP: f32 = 1.0;

/// Whether a figure about `level` has footing at `at`: something to stand
/// on, out of the water, not a drop off an edge.
pub fn footing(at: Vec2, level: f32, solids: &Solids) -> bool {
    let ground = height(at.x, at.y);
    let floor = solids
        .top(at, level + 1.2)
        .map_or(ground, |top| top.max(ground));
    floor > wading() && (floor - level).abs() <= DROP
}

/// Whether a figure can be at `at`, and the height of what it stands on
/// there, by the props about a figure at `level`.
fn surveyed(at: Vec2, level: f32, solids: &Solids) -> CellNav {
    let ground = height(at.x, at.y);
    let floor = solids
        .top(at, level + 1.2)
        .map_or(ground, |top| top.max(ground));
    // Too high to step onto is in the way, unless the player is up on it.
    let stood_on = (floor - level).abs() < STEP;
    let in_the_way = floor > ground + STEP && floor < ground + CLIMB && !stood_on;
    let open = floor > wading() && !in_the_way && solids.room(Vec3::new(at.x, floor, at.y));
    CellNav {
        height: (floor / STOREY).round() as i32,
        surface: match open {
            true => SurfaceKind::Solid,
            false => SurfaceKind::Blocked,
        },
        cost: match open {
            true => 1.0,
            false => f32::MAX,
        },
    }
}

fn survey(
    time: Res<Time>,
    mut nav: ResMut<Nav>,
    player: Query<&Transform, With<Player>>,
    solids: Solids,
) {
    let Ok(player) = player.single() else {
        return;
    };
    let here = cell(player.translation.xz());
    let far = nav
        .known
        .as_ref()
        .is_none_or(|window| place(window.middle).distance(player.translation.xz()) > MOVED);
    if far && nav.making.is_none() {
        nav.making = Some((
            Window {
                grid: BlockGrid::new(
                    here.0 - SIDE / 2,
                    here.1 - SIDE / 2,
                    SIDE as u32,
                    SIDE as u32,
                ),
                middle: here,
            },
            player.translation.y,
            0,
        ));
    }
    if let Some((window, level, done)) = nav.making.as_mut() {
        let (west, north) = (window.middle.0 - SIDE / 2, window.middle.1 - SIDE / 2);
        let all = (SIDE * SIDE) as usize;
        for n in *done..(*done + A_FRAME).min(all) {
            let at = (west + n as i32 % SIDE, north + n as i32 / SIDE);
            window
                .grid
                .set(at.0, at.1, surveyed(place(at), *level, &solids));
        }
        *done = (*done + A_FRAME).min(all);
        if *done == all {
            nav.known = nav.making.take().map(|(window, _, _)| window);
            nav.field = None;
        }
    }
    sweep(&mut nav, here, time.delta_secs());
}

/// The way to the player swept again once they are in another cell, and at
/// most each [`SWEPT`] seconds.
fn sweep(nav: &mut Nav, here: (i32, i32), dt: f32) {
    nav.swept += dt;
    let stale = nav
        .field
        .as_ref()
        .is_none_or(|(_, swept_for)| *swept_for != here);
    if stale && nav.swept >= SWEPT {
        nav.swept = 0.0;
        let swept = nav.known.as_ref().and_then(|window| {
            let goal = nav.near(window, here)?;
            Some(FlowField::compute(&window.grid, &[goal]))
        });
        nav.field = swept.map(|field| (field, here));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A window of open ground with a wall across it, a gap at one end.
    fn walled() -> Nav {
        let mut grid = BlockGrid::new(-16, -16, 32, 32);
        for z in -16..16 {
            for x in -16..16 {
                let open = z != 0 || x > 10;
                grid.set(
                    x,
                    z,
                    CellNav {
                        height: 0,
                        surface: if open {
                            SurfaceKind::Solid
                        } else {
                            SurfaceKind::Blocked
                        },
                        cost: if open { 1.0 } else { f32::MAX },
                    },
                );
            }
        }
        Nav {
            field: Some((FlowField::compute(&grid, &[(-8, 8)]), (-8, 8))),
            known: Some(Window {
                grid,
                middle: (0, 0),
            }),
            making: None,
            swept: 0.0,
        }
    }

    #[test]
    fn a_route_into_a_wall_ends_beside_it() {
        let nav = walled();
        let way = nav.route(Vec2::new(-4.0, 3.0), Vec2::new(-4.0, 0.0));
        let last = way.and_then(|way| way.last().copied());
        assert!(last.is_some_and(|last| nav.open(last)), "{last:?}");
    }

    #[test]
    fn the_way_to_the_player_follows_them_about_a_window() {
        let mut nav = walled();
        sweep(&mut nav, (8, 8), SWEPT);
        assert_eq!(nav.field.as_ref().map(|(_, at)| *at), Some((8, 8)));
    }

    #[test]
    fn a_route_goes_straight_where_nothing_is_between() {
        let way = walled().route(Vec2::new(-4.0, 3.0), Vec2::new(4.0, 5.0));
        assert_eq!(way, Some(vec![Vec2::new(4.0, 5.0)]));
    }

    #[test]
    fn a_route_goes_round_a_wall_by_its_gap_and_ends_where_it_was_going() {
        let to = Vec2::new(-4.0, 4.0);
        let way = walled().route(Vec2::new(-4.0, -4.0), to).expect("a way");
        assert!(way.len() > 1, "{way:?}");
        assert_eq!(way.last(), Some(&to));
        assert!(way.iter().any(|at| at.x > 5.0), "not by the gap: {way:?}");
    }

    #[test]
    fn the_many_are_led_round_the_wall_to_the_player_by_the_field() {
        let nav = walled();
        let behind = nav.toward_player(Vec2::new(-4.0, -4.0)).expect("a way");
        assert!(behind.x > 0.5, "not for the gap: {behind}");
        let beside = nav.toward_player(Vec2::new(0.0, 4.0)).expect("a way");
        assert!(beside.x < -0.5, "not toward them: {beside}");
        assert_eq!(nav.toward_player(Vec2::new(90.0, 0.0)), None);
    }

    #[test]
    fn there_is_no_route_off_the_window() {
        assert_eq!(
            walled().route(Vec2::ZERO + Vec2::Y, Vec2::new(90.0, 0.0)),
            None
        );
    }
}
