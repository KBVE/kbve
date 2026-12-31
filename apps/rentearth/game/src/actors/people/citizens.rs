//! The city's own people: a crowd that lives on its streets, as the island's
//! does on its grass.
//!
//! Once the player has been set down in the city, its street level about
//! them is surveyed: a grid of places, each asked what floor is under it,
//! then each pair of neighbours whether anything stands between them, and
//! last which of them can be walked to from where the player stands. Those
//! are the spots: a floor shut inside a building is none. A citizen goes
//! from one to another along a straight line every step of which is from a
//! spot to an open neighbour, so it stays on the decks and out of the walls
//! with nothing asked of the physics as it goes.
//!
//! `RENTEARTH_CITIZENS=<n>` is how many there are.

use std::collections::{HashMap, HashSet};

use bevy::prelude::*;

use crate::world::anchor::{Carried, Rebased};

use super::{Player, Wander, gather};
use crate::places::city::Arrival;
use crate::places::solid::Solids;

/// How many citizens there are, unless said.
const CITIZENS: u32 = 200;
/// Of them, the share stood in groups, and the share sat.
const STOOD: f32 = 0.42;
const SAT: f32 = 0.16;
/// Metres between spots, how far about the player they are looked for, and
/// how many are looked at a frame.
const STEP: f32 = 4.0;
const REACH: f32 = 160.0;
const A_FRAME: usize = 400;
/// How many spots are enough for the crowd to go about on.
const ENOUGH: usize = 300;
/// How far over the street a floor is looked for from, and how far under
/// that it may lie: a floor with that much room over it, on the street's
/// level or a step off it.
const OVER: f32 = 2.4;
const UNDER: f32 = 3.6;
/// How much two spots a step apart may differ in height and be walked
/// between, and how near and far a citizen's next goal is.
const RISE: f32 = 0.7;
/// How high over its floor a way between two spots is looked along for
/// what stands in it, chest and knee, and how far to either side at the knee:
/// a planter under the chest, between the spots, held the citizens walking it.
const CHEST: f32 = 1.0;
const KNEE: f32 = crate::places::solid::STEP + 0.1;
const ASIDE: f32 = 1.0;
const GOES: (f32, f32) = (8.0, 44.0);

/// A place of the survey's grid, and a step between two of them side by side.
type Cell = (i32, i32);
type Way = (Cell, Cell);

/// Where the city's street level can be stood on, by cell, and its height.
#[derive(Resource, Default)]
pub struct Spots {
    floor: HashMap<Cell, f32>,
    cells: Vec<Cell>,
    /// The pairs of neighbours, the lesser first, with something between.
    shut: HashSet<Way>,
}

/// A cell where it lies after the world moved: by whole cells on the same
/// plane, else by where its middle went.
fn carried(cell: Cell, by: &Rebased) -> Cell {
    match by.cells(STEP) {
        Some(d) => (cell.0 + d.x, cell.1 + d.y),
        None => self::cell(by.ground(place(cell))),
    }
}

impl Carried for Spots {
    fn carry(&mut self, by: &Rebased) {
        self.floor = self
            .floor
            .drain()
            .map(|(c, y)| (carried(c, by), y))
            .collect();
        for c in &mut self.cells {
            *c = carried(*c, by);
        }
        self.shut = self
            .shut
            .drain()
            .map(|(a, b)| {
                let (a, b) = (carried(a, by), carried(b, by));
                (a.min(b), a.max(b))
            })
            .collect();
    }
}

impl Carried for Taken {
    fn carry(&mut self, by: &Rebased) {
        for (c, _, _) in &mut self.0 {
            *c = carried(*c, by);
        }
    }
}

impl Carried for Survey {
    fn carry(&mut self, by: &Rebased) {
        self.from = carried(self.from, by);
        for c in &mut self.floors {
            *c = carried(*c, by);
        }
        if let Some(ways) = &mut self.ways {
            for (a, b) in ways {
                (*a, *b) = (carried(*a, by), carried(*b, by));
            }
        }
    }
}

fn cell(at: Vec2) -> Cell {
    ((at.x / STEP).round() as i32, (at.y / STEP).round() as i32)
}

fn place(cell: Cell) -> Vec2 {
    Vec2::new(cell.0 as f32, cell.1 as f32) * STEP
}

/// A number in [0, 1) from a seed and a salt, the same each run.
fn mix(seed: u32, salt: u32) -> f32 {
    let mut z = seed.wrapping_mul(0x27d4_eb2d) ^ salt.wrapping_mul(0x1656_67b1);
    z ^= z >> 15;
    z = z.wrapping_mul(0x85eb_ca6b);
    (z ^ (z >> 13)) as f32 / (u32::MAX as f32 + 1.0)
}

/// Spots taken out from under something set down over them, to give back.
#[derive(Debug, Default)]
pub struct Taken(Vec<(Cell, f32, bool)>);

impl Spots {
    /// Whether the survey has found any.
    pub fn made(&self) -> bool {
        !self.cells.is_empty()
    }

    /// The spots within `area` (x and z) taken out, so no way goes through
    /// it: the starship was set down after the street was surveyed, and its
    /// citizens walked into it and stuck.
    pub fn take(&mut self, area: Rect) -> Taken {
        let within = |c: &Cell| area.contains(place(*c));
        let walked: HashSet<Cell> = self.cells.iter().copied().filter(within).collect();
        let taken: Vec<(Cell, f32, bool)> = self
            .floor
            .iter()
            .filter(|(c, _)| within(c))
            .map(|(c, y)| (*c, *y, walked.contains(c)))
            .collect();
        for (c, ..) in &taken {
            self.floor.remove(c);
        }
        self.cells.retain(|c| !within(c));
        Taken(taken)
    }

    /// Spots taken out given back.
    pub fn give_back(&mut self, taken: Taken) {
        for (c, y, walked) in taken.0 {
            self.floor.insert(c, y);
            if walked {
                self.cells.push(c);
            }
        }
    }

    /// The floor's height under a place, where it is a spot.
    pub fn floor(&self, at: Vec2) -> Option<f32> {
        self.floor.get(&cell(at)).copied()
    }

    /// Whether a spot lies within `reach` of a place.
    pub fn near(&self, at: Vec2, reach: f32) -> bool {
        let (middle, r) = (cell(at), (reach / STEP) as i32);
        (-r..=r)
            .flat_map(|x| (-r..=r).map(move |z| (middle.0 + x, middle.1 + z)))
            .any(|c| self.floor.contains_key(&c))
    }

    /// Whether a step between two cells side by side is on floor at both
    /// ends, a step's rise at most, with nothing between.
    fn steps(&self, a: Cell, b: Cell) -> bool {
        let (Some(from), Some(to)) = (self.floor.get(&a), self.floor.get(&b)) else {
            return false;
        };
        (from - to).abs() <= RISE && !self.shut.contains(&(a.min(b), a.max(b)))
    }

    /// The cells walked between about `from`: those nearest it, that are
    /// [`ENOUGH`] for a crowd, or the most there are. It may itself be shut in.
    fn reached(&self, from: Cell) -> HashSet<Cell> {
        let mut starts: Vec<Cell> = self.floor.keys().copied().collect();
        starts.sort_unstable_by_key(|c| ((c.0 - from.0).pow(2) + (c.1 - from.1).pow(2), *c));
        let mut known: HashSet<Cell> = HashSet::new();
        let mut most: HashSet<Cell> = HashSet::new();
        for start in starts {
            let mut reached: HashSet<Cell> = HashSet::new();
            let mut edge = vec![start];
            while let Some(at) = edge.pop() {
                if !known.insert(at) {
                    continue;
                }
                reached.insert(at);
                for next in [
                    (at.0 + 1, at.1),
                    (at.0 - 1, at.1),
                    (at.0, at.1 + 1),
                    (at.0, at.1 - 1),
                ] {
                    if !known.contains(&next) && self.steps(at, next) {
                        edge.push(next);
                    }
                }
            }
            if reached.len() > most.len() {
                most = reached;
            }
            if most.len() >= ENOUGH {
                break;
            }
        }
        most
    }

    /// Whether the straight way between two places is such steps all along:
    /// a step cornerwise by either of the two ways round it.
    fn clear(&self, from: Vec2, to: Vec2) -> bool {
        let count = (from.distance(to) / (STEP * 0.4)).ceil().max(1.0) as usize;
        let mut at = cell(from);
        if !self.floor.contains_key(&at) {
            return false;
        }
        (1..=count).all(|step| {
            let next = cell(from.lerp(to, step as f32 / count as f32));
            let (dx, dz) = (next.0 - at.0, next.1 - at.1);
            let walked = match (dx.abs(), dz.abs()) {
                (0, 0) => true,
                (1, 0) | (0, 1) => self.steps(at, next),
                (1, 1) => {
                    let (one, other) = ((next.0, at.1), (at.0, next.1));
                    (self.steps(at, one) && self.steps(one, next))
                        || (self.steps(at, other) && self.steps(other, next))
                }
                _ => false,
            };
            at = next;
            walked
        })
    }

    /// A citizen's next goal from where it stands: a spot some way off that
    /// it can walk straight to.
    pub fn onward(&self, from: Vec2, seed: u32) -> Option<Vec2> {
        if self.cells.is_empty() {
            return None;
        }
        (0..16)
            .map(|attempt| {
                let pick = (mix(seed, attempt) * self.cells.len() as f32) as usize;
                place(self.cells[pick.min(self.cells.len() - 1)])
            })
            .find(|to| {
                let off = from.distance(*to);
                off >= GOES.0 && off <= GOES.1 && self.clear(from, *to)
            })
    }
}

/// The survey under way: the street's height, where it began, and what is
/// yet to be asked: each cell's floor, then each pair of neighbours' way.
#[derive(Resource)]
pub(super) struct Survey {
    street: f32,
    from: Cell,
    floors: Vec<Cell>,
    ways: Option<Vec<Way>>,
}

/// The street level about the player's arrival surveyed a few hundred
/// askings a frame, and the citizens put down on it when it is done.
#[allow(clippy::too_many_arguments)]
pub(super) fn survey(
    mut commands: Commands,
    arrival: Option<Res<Arrival>>,
    survey: Option<ResMut<Survey>>,
    mut spots: ResMut<Spots>,
    player: Query<&Transform, With<Player>>,
    solids: Solids,
    mut benches: ResMut<super::Benches>,
    mut done: Local<bool>,
) {
    if *done || !arrival.is_some_and(|arrival| *arrival == Arrival::Arrived) {
        return;
    }
    let Some(mut survey) = survey else {
        let Ok(player) = player.single() else {
            return;
        };
        let middle = cell(player.translation.xz());
        let reach = (REACH / STEP) as i32;
        let floors = (-reach..=reach)
            .flat_map(|x| (-reach..=reach).map(move |z| (middle.0 + x, middle.1 + z)))
            .collect();
        commands.insert_resource(Survey {
            street: player.translation.y,
            from: middle,
            floors,
            ways: None,
        });
        return;
    };
    for _ in 0..A_FRAME {
        let Some(asked) = survey.floors.pop() else {
            break;
        };
        let from = survey.street + OVER;
        if let Some(top) = solids
            .top(place(asked), from)
            .filter(|top| from - top <= UNDER)
        {
            spots.floor.insert(asked, top);
        }
    }
    if !survey.floors.is_empty() {
        return;
    }
    // Every floor known: each pair of neighbours a step apart, to be asked.
    if survey.ways.is_none() {
        let mut ways = Vec::new();
        for (&a, &floor) in &spots.floor {
            for b in [(a.0 + 1, a.1), (a.0, a.1 + 1)] {
                if spots
                    .floor
                    .get(&b)
                    .is_some_and(|other| (other - floor).abs() <= RISE)
                {
                    ways.push((a, b));
                }
            }
        }
        survey.ways = Some(ways);
        return;
    }
    let lifted = |spots: &Spots, at: Cell, high: f32, aside: Vec2| {
        let floor = spots.floor.get(&at).copied().unwrap_or(0.0);
        let on = place(at) + aside;
        Vec3::new(on.x, floor + high, on.y)
    };
    for _ in 0..A_FRAME {
        let Some((a, b)) = survey.ways.as_mut().and_then(Vec::pop) else {
            break;
        };
        let side = (place(b) - place(a)).normalize_or_zero().perp() * ASIDE;
        let shut = [
            (CHEST, Vec2::ZERO),
            (KNEE, Vec2::ZERO),
            (KNEE, side),
            (KNEE, -side),
        ]
        .into_iter()
        .any(|(high, aside)| {
            solids.between(
                lifted(&spots, a, high, aside),
                lifted(&spots, b, high, aside),
            )
        });
        // Level at the lower one's knee too: up onto a raised planter, the
        // rays above climbed over its rim.
        let floor = |at: Cell| spots.floor.get(&at).copied().unwrap_or(0.0);
        let low = floor(a).min(floor(b)) + KNEE;
        let level = |at: Cell| {
            let on = place(at);
            Vec3::new(on.x, low, on.y)
        };
        if shut || solids.between(level(a), level(b)) {
            spots.shut.insert((a, b));
        }
    }
    if survey.ways.as_ref().is_some_and(|ways| !ways.is_empty()) {
        return;
    }
    // Every way known: the spots are what can be walked to from the start.
    let reached = spots.reached(survey.from);
    let found = spots.floor.len();
    spots.floor.retain(|at, _| reached.contains(at));
    spots.cells = reached.into_iter().collect();
    spots.cells.sort_unstable();
    *done = true;
    commands.remove_resource::<Survey>();
    let citizens = crate::base::dev::get("RENTEARTH_CITIZENS")
        .and_then(|n| n.parse().ok())
        .unwrap_or(CITIZENS);
    if spots.cells.is_empty() {
        warn!("citizens: no street found to stand on");
        return;
    }
    let stopped = settle(&mut commands, &spots, &mut benches, citizens);
    for nth in stopped..citizens {
        // Past the island's own seeds, so no two are one another's twin.
        let seed = 1_000_003 + nth * 7;
        let pick = (mix(seed, 99) * spots.cells.len() as f32) as usize;
        let at = place(spots.cells[pick.min(spots.cells.len() - 1)]);
        let floor = spots.floor(at).unwrap_or(survey.street);
        commands.spawn((
            Wander {
                seed,
                goal: at,
                yaw: mix(seed, 5) * std::f32::consts::TAU,
                way: Vec::new(),
                resting: mix(seed, 7) * 4.0,
                stuck: 0.0,
                city: true,
            },
            Transform::from_xyz(at.x, floor, at.y),
            Visibility::default(),
        ));
    }
    info!(
        "citizens: {citizens} on {} spots of the street, of {found} floors found",
        spots.cells.len()
    );
}

/// A part of the citizens stood in groups and sat on benches, and how many.
fn settle(
    commands: &mut Commands,
    spots: &Spots,
    benches: &mut super::Benches,
    citizens: u32,
) -> u32 {
    let one = |nth: u32, at: Vec2, yaw: f32| Wander {
        seed: 1_000_003 + nth * 7,
        goal: at,
        yaw,
        way: Vec::new(),
        resting: gather::FOR_GOOD,
        stuck: 0.0,
        city: true,
    };
    let places = (0..10_000).map(|n| {
        let pick = (mix(n, 71) * spots.cells.len() as f32) as usize;
        place(spots.cells[pick.min(spots.cells.len() - 1)])
    });
    let stood = gather::groups(spots, places, (citizens as f32 * STOOD) as usize, mix);
    let mut nth = 0;
    for stood in stood.into_iter().take(citizens as usize) {
        let floor = spots.floor(stood.at).unwrap_or_default();
        commands.spawn((
            one(nth, stood.at, stood.yaw),
            gather::Settled,
            Transform::from_xyz(stood.at.x, floor, stood.at.y),
            Visibility::default(),
        ));
        nth += 1;
    }
    let seats = gather::seats(spots);
    let share = (citizens as f32 * SAT / seats.len().max(1) as f32).min(0.6);
    let mut sat = 0;
    for (n, seat) in seats.into_iter().enumerate() {
        if nth >= citizens || mix(n as u32, 72) > share {
            continue;
        }
        let at = seat.at.xz() - seat.ahead() * super::SAT_BACK;
        commands.spawn((
            one(nth, at, seat.yaw),
            super::Seat {
                bench: Some(benches.0.len()),
                sat: gather::FOR_GOOD,
                rising: 0.0,
            },
            gather::Settled,
            Transform::from_xyz(at.x, seat.at.y, at.y),
            Visibility::default(),
        ));
        benches.0.push(seat);
        nth += 1;
        sat += 1;
    }
    info!("citizens: {} stood in groups, {sat} sat", nth - sat);
    nth
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A street ten cells long and one wide, with a wall's gap at the sixth.
    fn street() -> Spots {
        let mut spots = Spots::default();
        for x in (0..10).filter(|x| *x != 5) {
            spots.floor.insert((x, 0), 3.0);
            spots.cells.push((x, 0));
        }
        spots
    }

    #[test]
    fn a_citizen_walks_along_the_street_and_not_across_a_gap_in_it() {
        let spots = street();
        assert!(spots.clear(place((0, 0)), place((4, 0))));
        assert!(
            !spots.clear(place((0, 0)), place((8, 0))),
            "the gap is in the way"
        );
        assert!(
            !spots.clear(place((0, 0)), place((0, 3))),
            "nor off the street"
        );
    }

    /// Something set down over the street shuts the way through it until it
    /// goes.
    #[test]
    fn a_ship_set_down_on_the_street_is_walked_round_until_it_goes() {
        let mut spots = street();
        let mut whole = street();
        whole.floor.insert((5, 0), 3.0);
        whole.cells.push((5, 0));
        assert!(whole.clear(place((0, 0)), place((9, 0))));
        let taken = whole.take(Rect::from_corners(place((3, 0)) - 1.0, place((4, 0)) + 1.0));
        assert!(!whole.clear(place((0, 0)), place((9, 0))));
        assert!(!whole.cells.contains(&(3, 0)));
        whole.give_back(taken);
        assert!(whole.clear(place((0, 0)), place((9, 0))));
        let before = spots.cells.len();
        let none = spots.take(Rect::from_corners(Vec2::splat(500.0), Vec2::splat(501.0)));
        spots.give_back(none);
        assert_eq!(spots.cells.len(), before);
    }

    /// Set down beside a ship, where every way off is shut.
    #[test]
    fn a_start_that_is_shut_in_does_not_put_the_whole_crowd_on_it() {
        let mut spots = Spots::default();
        for x in 0..20 {
            for z in 0..20 {
                spots.floor.insert((x, z), 3.0);
            }
        }
        let from = (10, 10);
        for next in [(9, 10), (11, 10), (10, 9), (10, 11)] {
            spots.shut.insert((from.min(next), from.max(next)));
        }
        let reached = spots.reached(from);
        assert_eq!(reached.len(), 399);
        assert!(!reached.contains(&from));
    }

    #[test]
    fn a_step_too_high_is_not_walked() {
        let mut spots = street();
        spots.floor.insert((3, 0), 3.0 + RISE + 0.3);
        assert!(!spots.clear(place((0, 0)), place((4, 0))));
    }

    #[test]
    fn a_wall_between_two_spots_is_not_walked_through() {
        let mut spots = street();
        assert!(spots.clear(place((0, 0)), place((4, 0))));
        spots.shut.insert(((2, 0), (3, 0)));
        assert!(!spots.clear(place((0, 0)), place((4, 0))));
        assert!(spots.clear(place((0, 0)), place((2, 0))), "up to it, yes");
    }

    #[test]
    fn its_next_goal_is_a_spot_it_can_reach() {
        let mut spots = Spots::default();
        for x in 0..40 {
            for z in 0..40 {
                spots.floor.insert((x, z), 3.0);
                spots.cells.push((x, z));
            }
        }
        let from = place((20, 20));
        for seed in 0..50 {
            let to = spots
                .onward(from, seed)
                .expect("an open square has somewhere to go");
            assert!(spots.floor(to).is_some());
            assert!((GOES.0..=GOES.1).contains(&from.distance(to)));
        }
        assert!(Spots::default().onward(from, 1).is_none());
    }
}
