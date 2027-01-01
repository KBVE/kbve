//! The ways about the valley for those who are not moved by the physics: how
//! far a place is from what cannot be walked through, and a way round it.

use std::cmp::Reverse;
use std::collections::{BinaryHeap, HashMap};
use std::sync::atomic::{AtomicU32, Ordering};

use bevy_ecs::prelude::*;

use crate::ground::Valley;

/// How far off a solid is still told from none, and how wide a bucket is.
const FAR: f32 = 4.0;
const BUCKET: f32 = 8.0;
/// How near a body's middle may come to a solid, metres.
const CLEAR: f32 = 0.35;
/// How far apart the places looked at on a straight way are, metres.
const LOOKS: f32 = 0.5;
/// The grid a way round is found on, and the most cells it may have.
const CELL: f32 = 1.5;
const MARGIN: f32 = 20.0;
const CELLS: usize = 64 * 64;
/// How many cells are gone on from before a look at whether as few hang
/// together about where the way leads.
const POCKET: usize = 100;
/// How much room is still a way, and how short a step along one, metres.
const NARROW: f32 = 0.1;
/// How many ways may be looked for in a tick; the rest wait for the next.
const SEARCHES: u32 = 2;

pub type Spot = [f32; 2];

pub fn apart([ax, az]: Spot, [bx, bz]: Spot) -> f32 {
    (ax - bx).hypot(az - bz)
}

/// A solid from above: a box about its middle, or a round of radius `r`.
#[derive(Clone, Copy, Debug)]
pub struct Solid {
    pub x: f32,
    pub z: f32,
    pub yaw: f32,
    pub w: f32,
    pub d: f32,
    pub r: f32,
    /// The heights of feet it stops, if it is a wall and nothing to stand on.
    pub wall: Option<[f32; 2]>,
}

impl Solid {
    /// How far a place is from it, less than none inside.
    fn apart(&self, [x, z]: Spot) -> f32 {
        let (dx, dz) = (x - self.x, z - self.z);
        let (s, c) = self.yaw.sin_cos();
        let u = (dx * c - dz * s).abs() - self.w / 2.0;
        let v = (dx * s + dz * c).abs() - self.d / 2.0;
        let out = u.max(0.0).hypot(v.max(0.0));
        out + u.max(v).min(0.0) - self.r
    }

    /// Whether it is a wall between feet at `a` and at `b`.
    fn walls(&self, a: [f32; 3], b: [f32; 3]) -> bool {
        let Some([low, high]) = self.wall else {
            return false;
        };
        let (s, c) = self.yaw.sin_cos();
        let own = |[x, y, z]: [f32; 3]| {
            let (dx, dz) = (x - self.x, z - self.z);
            [dx * c - dz * s, y - (low + high) / 2.0, dx * s + dz * c]
        };
        let (p, q) = (own(a), own(b));
        let half = [self.w / 2.0, (high - low) / 2.0, self.d / 2.0];
        let (mut enter, mut leave) = (0.0f32, 1.0f32);
        for i in 0..3 {
            let way = q[i] - p[i];
            let way = if way == 0.0 { 1e-9 } else { way };
            enter = enter.max((-way.signum() * half[i] - p[i]) / way);
            leave = leave.min((way.signum() * half[i] - p[i]) / way);
        }
        enter <= leave
    }
}

#[derive(Resource, Default)]
pub struct Woods {
    solids: Vec<Solid>,
    buckets: HashMap<(i32, i32), Vec<u32>>,
    /// How many ways were looked for in this tick.
    sought: AtomicU32,
}

fn bucket(v: f32) -> i32 {
    (v / BUCKET).floor() as i32
}

impl Woods {
    pub fn of(valley: &Valley) -> Self {
        Self::new(valley.solids())
    }

    pub fn new(solids: Vec<Solid>) -> Self {
        let mut buckets: HashMap<_, Vec<u32>> = HashMap::new();
        for (i, s) in solids.iter().enumerate() {
            let wide = s.w.hypot(s.d) / 2.0 + s.r + FAR;
            for bx in bucket(s.x - wide)..=bucket(s.x + wide) {
                for bz in bucket(s.z - wide)..=bucket(s.z + wide) {
                    buckets.entry((bx, bz)).or_default().push(i as u32);
                }
            }
        }
        Self {
            solids,
            buckets,
            sought: AtomicU32::new(0),
        }
    }

    /// How far a place is from anything solid, metres, at most `FAR`.
    pub fn room(&self, at: Spot) -> f32 {
        self.buckets
            .get(&(bucket(at[0]), bucket(at[1])))
            .into_iter()
            .flatten()
            .map(|&i| self.solids[i as usize].apart(at))
            .fold(FAR, f32::min)
    }

    /// Whether one can go straight from `a` to `b`.
    pub fn clear(&self, a: Spot, b: Spot) -> bool {
        let steps = (apart(a, b) / LOOKS).ceil().max(1.0) as u32;
        (1..=steps).all(|i| {
            let k = i as f32 / steps as f32;
            self.room([a[0] + (b[0] - a[0]) * k, a[1] + (b[1] - a[1]) * k]) >= CLEAR
        })
    }

    /// Whether there is more than `need` all along from `a`, which has `room`,
    /// to `b`, looked at no oftener than the room on the way asks for.
    fn fits(&self, a: Spot, room: f32, b: Spot, need: f32) -> bool {
        let long = apart(a, b);
        let mut gone = (room - need).max(NARROW);
        while gone < long {
            let k = gone / long;
            let left = self.room([a[0] + (b[0] - a[0]) * k, a[1] + (b[1] - a[1]) * k]) - need;
            if left < 0.0 {
                return false;
            }
            gone += left.max(NARROW);
        }
        true
    }

    /// Whether nothing solid is between `a` and `b`, however narrow the gap.
    pub fn open(&self, a: Spot, b: Spot) -> bool {
        let steps = (apart(a, b) / LOOKS * 2.0).ceil().max(1.0) as u32;
        (1..=steps).all(|i| {
            let k = i as f32 / steps as f32;
            self.room([a[0] + (b[0] - a[0]) * k, a[1] + (b[1] - a[1]) * k]) > 0.0
        })
    }

    /// Whether a wall is between feet at `a` and at `b`, within reach of each
    /// other. What is round is no wall, nor is what one stands on.
    pub fn walls(&self, a: [f32; 3], b: [f32; 3]) -> bool {
        // From half way whatever is between them is no more than `FAR` off.
        let [x, z] = [0, 2].map(|k| (a[k] + b[k]) / 2.0);
        self.buckets
            .get(&(bucket(x), bucket(z)))
            .into_iter()
            .flatten()
            .any(|&i| self.solids[i as usize].walls(a, b))
    }

    /// The same for two at whatever height the wall stands.
    fn parts(&self, a: Spot, b: Spot) -> bool {
        self.buckets
            .get(&(bucket(a[0]), bucket(a[1])))
            .into_iter()
            .flatten()
            .map(|&i| &self.solids[i as usize])
            .any(|s| {
                s.wall.is_some_and(|[low, high]| {
                    let y = (low + high) / 2.0;
                    s.walls([a[0], y, a[1]], [b[0], y, b[1]])
                })
            })
    }

    /// Begins a tick, in which `turn` looks for some ways again.
    pub(crate) fn renew(&self) {
        self.sought.store(0, Ordering::Relaxed);
    }

    /// The same as `path`, no way being an empty one, or none if enough were
    /// looked for in this tick.
    pub(crate) fn turn(&self, from: Spot, to: Spot) -> Option<Vec<Spot>> {
        (self.sought.fetch_add(1, Ordering::Relaxed) < SEARCHES)
            .then(|| self.path(from, to).unwrap_or_default())
    }

    /// A way from `from` to `to` round what stands between. Who stands where
    /// few cells hang together is looked for a way on a finer grid.
    pub fn path(&self, from: Spot, to: Spot) -> Option<Vec<Spot>> {
        match self.way(from, to, 1) {
            // Not for one that goes to whom walls shut in: that is the dearest
            // search, asked again and again, and by the houses none needed it.
            Err(gone) if gone < POCKET => self.way(from, to, 2).ok(),
            way => way.ok(),
        }
    }

    /// A* on a grid about them both, its cells `fine` times as small, or how
    /// many cells were gone on from in vain.
    fn way(&self, from: Spot, to: Spot, fine: usize) -> Result<Vec<Spot>, usize> {
        let (size, pocket) = (CELL / fine as f32, POCKET * fine * fine);
        let mut low = [0, 1].map(|k| from[k].min(to[k]) - MARGIN);
        let within = |low: Spot, p: Spot| [0, 1].map(|k| ((p[k] - low[k]) / size) as usize);
        if within(low, from) == within(low, to) && self.parts(from, to) {
            // Two in one cell with a wall between get an edge of the grid there.
            let k = usize::from((from[1] - to[1]).abs() > (from[0] - to[0]).abs());
            low[k] = (from[k] + to[k]) / 2.0 - (MARGIN / size).ceil() * size;
        }
        let [w, d] =
            [0, 1].map(|k| ((from[k].max(to[k]) + MARGIN - low[k]) / size).ceil() as usize);
        if w * d > CELLS * fine * fine {
            return Err(usize::MAX);
        }
        let cell = |p: Spot| {
            let [i, j] = within(low, p);
            j * w + i
        };
        let mid = |i: usize| -> Spot {
            [
                low[0] + ((i % w) as f32 + 0.5) * size,
                low[1] + ((i / w) as f32 + 0.5) * size,
            ]
        };
        let (start, goal) = (cell(from), cell(to));
        let (first, last) = (self.room(from), self.room(to));
        // Begun too near something, it may go anywhere with as much room.
        let need = CLEAR.min(first - 0.01);
        let spot = |i: usize| match i {
            _ if i == start => from,
            _ if i == goal => to,
            _ => mid(i),
        };
        let mut known = vec![f32::NAN; w * d];
        (known[start], known[goal]) = (first, last);
        // Goes on to each cell that can be stepped to from `i`.
        let mut steps = |i: usize,
                         to: &mut dyn FnMut(usize, f32) -> bool,
                         on: &mut dyn FnMut(usize, f32)| {
            let mut room = |i: usize| {
                if known[i].is_nan() {
                    known[i] = self.room(mid(i));
                }
                known[i]
            };
            let own = room(i);
            let mut open = |i: usize| i == start || i == goal || room(i) >= need;
            let (x, z) = ((i % w) as isize, (i / w) as isize);
            for (dx, dz) in (-1..=1).flat_map(|dz| (-1..=1).map(move |dx| (dx, dz))) {
                let (nx, nz) = (x + dx, z + dz);
                if (dx, dz) == (0, 0) || nx < 0 || nz < 0 || nx >= w as isize || nz >= d as isize {
                    continue;
                }
                let at = |x: isize, z: isize| z as usize * w + x as usize;
                let n = at(nx, nz);
                let long = (dx as f32).hypot(dz as f32) * size;
                // Not through the corner between two that are shut.
                let through = dx == 0 || dz == 0 || (open(at(nx, z)) && open(at(x, nz)));
                if !to(n, long) || !open(n) || !through {
                    continue;
                }
                // A wall can be thinner than a cell. To and from the ends it
                // is enough not to go through one.
                let need = match [i, n] {
                    has if has.contains(&start) => need.min(first - 0.01).min(NARROW),
                    has if has.contains(&goal) => need.min(last - 0.01).min(NARROW),
                    _ => need,
                };
                // The room alone tells of a wall only where `NARROW` is asked for.
                if self.fits(spot(i), own, spot(n), need)
                    && !(need < NARROW && self.parts(spot(i), spot(n)))
                {
                    on(n, long);
                }
            }
        };
        let mut cost = vec![f32::INFINITY; w * d];
        let mut back = vec![usize::MAX; w * d];
        let key = |v: f32| (v * 1000.0) as u64;
        let mut heap = BinaryHeap::from([Reverse((key(apart(from, to)), start))]);
        cost[start] = 0.0;
        let mut gone = 0;
        while let Some(Reverse((_, i))) = heap.pop() {
            if i == goal {
                let mut way = vec![to];
                let mut k = back[i];
                while k != usize::MAX && k != start {
                    way.push(mid(k));
                    k = back[k];
                }
                way.reverse();
                return Ok(way);
            }
            // Whoever is within walls is told from what is about them alone.
            gone += 1;
            if gone == pocket && shut(&mut steps, goal, start, w * d, pocket) {
                return Err(gone);
            }
            let so_far = cost[i];
            let mut new = Vec::new();
            steps(i, &mut |n, long| so_far + long < cost[n], &mut |n, long| {
                new.push((n, so_far + long))
            });
            for (n, c) in new {
                cost[n] = c;
                back[n] = i;
                heap.push(Reverse((key(c + apart(mid(n), to)), n)));
            }
        }
        Err(gone)
    }
}

/// Whether no more than `most` cells hang together about `goal`, without
/// `start` among them.
fn shut(
    steps: &mut impl FnMut(usize, &mut dyn FnMut(usize, f32) -> bool, &mut dyn FnMut(usize, f32)),
    goal: usize,
    start: usize,
    cells: usize,
    most: usize,
) -> bool {
    let mut pocket = vec![goal];
    let mut had = vec![false; cells];
    had[goal] = true;
    let mut k = 0;
    while k < pocket.len() {
        if pocket.len() > most || had[start] {
            return false;
        }
        let mut new = Vec::new();
        steps(pocket[k], &mut |n, _| !had[n], &mut |n, _| new.push(n));
        for n in new {
            had[n] = true;
            pocket.push(n);
        }
        k += 1;
    }
    !had[start]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wall() -> Woods {
        Woods::new(vec![Solid {
            x: 0.0,
            z: 5.0,
            yaw: 0.0,
            w: 10.0,
            d: 1.0,
            r: 0.0,
            wall: None,
        }])
    }

    #[test]
    fn a_wall_is_in_the_way_and_gone_round() {
        let woods = wall();
        let (a, b) = ([0.0, 0.0], [0.0, 10.0]);
        assert!(!woods.clear(a, b));
        let way = woods.path(a, b).unwrap();
        assert!(way.iter().any(|p| p[0].abs() > 5.0));
        assert!(way[..way.len() - 1].iter().all(|&p| woods.room(p) >= CLEAR));
        assert_eq!(*way.last().unwrap(), b);
    }

    #[test]
    fn nobody_waits_long_for_a_turn_among_seven_wolves_and_six_raiders() {
        let woods = wall();
        // Wolves look again after 18 ticks and raiders after 30, always asked in the same order.
        let mut due = [0u32; 13];
        for tick in 0..600 {
            woods.renew();
            for (n, due) in due.iter_mut().enumerate().filter(|(_, due)| **due <= tick) {
                if woods.turn([0.0, 0.0], [0.0, 10.0]).is_some() {
                    *due = tick + if n < 7 { 18 } else { 30 };
                }
            }
            assert!(due.iter().all(|due| tick < due + 6), "{tick}: {due:?}");
        }
    }

    #[test]
    fn a_way_does_not_lead_through_a_wall_thinner_than_a_cell() {
        let valley = Woods::of(&Valley::baked());
        let thin = |x: f32| {
            Woods::new(vec![Solid {
                x,
                z: 5.0,
                yaw: 0.3,
                w: 10.0,
                d: 0.2,
                r: 0.0,
                wall: None,
            }])
        };
        let goes = |woods: &Woods, a: Spot, b: Spot| {
            let mut at = a;
            let way = woods.path(a, b);
            for p in way.unwrap_or_else(|| panic!("none from {a:?} to {b:?}")) {
                assert!(woods.open(at, p), "{a:?} to {b:?}: {at:?} to {p:?}");
                at = p;
            }
        };
        for k in 0..15 {
            goes(&thin(k as f32 * 0.1), [0.0, 0.0], [0.0, 10.0]);
        }
        // By the inn, a peasant's house and the smithy.
        goes(&valley, [-3.0, 109.8], [-7.5, 102.3]);
        goes(&valley, [18.4, 90.3], [11.6, 97.5]);
        goes(&valley, [2.8, 98.0], [-4.7, 88.9]);
    }

    #[test]
    fn a_way_to_one_on_a_floor_does_not_end_with_a_wall_between() {
        let solid = |z: f32, w: f32, d: f32, wall| Solid {
            x: 0.0,
            z,
            yaw: 0.0,
            w,
            d,
            r: 0.0,
            wall,
        };
        let woods = Woods::new(vec![
            solid(5.5, 10.0, 0.2, Some([-99.0, 99.0])),
            solid(5.9, 1.0, 0.5, None),
        ]);
        let way = woods.path([0.0, 0.0], [0.0, 5.9]).unwrap();
        let ends = [[0.0, 0.0]].iter().chain(&way).copied();
        for ([ax, az], [bx, bz]) in ends.zip(way.iter().copied()) {
            assert!(!woods.walls([ax, 0.0, az], [bx, 0.0, bz]), "{way:?}");
        }
    }

    #[test]
    fn a_way_to_one_in_the_same_cell_does_not_lead_through_a_wall() {
        let solid = |[x, z]: Spot, yaw: f32, [w, d]: Spot, r: f32, wall| Solid {
            x,
            z,
            yaw,
            w,
            d,
            r,
            wall,
        };
        let stands = Some([-99.0, 99.0]);
        // Two that far apart about the middle of a wall, whichever way it runs.
        for (far, thick) in [(0.9, 0.1), (0.2, 0.04)] {
            for turn in 0..12 {
                let yaw = turn as f32 * std::f32::consts::PI / 6.0;
                let [x, z] = [yaw.sin() * far / 2.0, yaw.cos() * far / 2.0];
                let (a, b) = ([7.3 - x, -4.1 - z], [7.3 + x, -4.1 + z]);
                let one =
                    |w, d, r, wall| Woods::new(vec![solid([7.3, -4.1], yaw, [w, d], r, wall)]);
                let woods = one(4.0, thick, 0.0, stands);
                for fine in [1, 2] {
                    let way = woods.way(a, b, fine).unwrap();
                    assert_eq!(way.last(), Some(&b));
                    let mut at = a;
                    for p in way {
                        assert!(woods.open(at, p), "{far} {yaw} {fine}: {at:?} to {p:?}");
                        at = p;
                    }
                }
                // Neither a floor nor a trunk is a wall.
                assert_eq!(one(4.0, thick, 0.0, None).path(a, b), Some(vec![b]));
                assert_eq!(one(0.0, 0.0, thick, None).path(a, b), Some(vec![b]));
            }
        }
        // Whom walls shut in there is no way to, nor out from.
        let shut = Woods::new(
            [-0.7, 0.7]
                .into_iter()
                .flat_map(|v| {
                    [
                        solid([0.0, v], 0.0, [1.5, 0.1], 0.0, stands),
                        solid([v, 0.0], 0.0, [0.1, 1.5], 0.0, stands),
                    ]
                })
                .collect(),
        );
        assert_eq!(shut.path([0.0, 1.1], [0.0, 0.3]), None);
        assert_eq!(shut.path([0.0, 0.3], [0.0, 1.1]), None);
    }

    #[test]
    fn a_way_from_a_floor_or_right_by_a_wall_does_not_lead_through_one() {
        let floor = |deep: f32| ([0.0, 0.0], [1.0, deep], None::<[f32; 2]>);
        let stands = Some([-99.0, 99.0]);
        for (from, solids) in [
            (
                [0.0, 0.0],
                vec![floor(0.5), ([0.0, 0.6], [10.0, 0.2], stands)],
            ),
            (
                [0.0, 0.0],
                vec![floor(0.4), ([0.0, 0.3], [10.0, 0.2], stands)],
            ),
            (
                [0.0, 0.1],
                vec![floor(0.4), ([0.0, 0.3], [10.0, 0.2], stands)],
            ),
            ([0.0, 0.0], vec![([0.0, 0.05], [10.0, 0.04], stands)]),
        ] {
            for turn in 0..12 {
                let (s, c) = (turn as f32 * std::f32::consts::PI / 6.0).sin_cos();
                let put = |[u, v]: Spot| [7.3 + u * c + v * s, -4.1 - u * s + v * c];
                let solid = |&([u, v], [w, d], wall): &(Spot, Spot, _)| Solid {
                    x: put([u, v])[0],
                    z: put([u, v])[1],
                    yaw: s.atan2(c),
                    w,
                    d,
                    r: 0.0,
                    wall,
                };
                let woods = Woods::new(solids.iter().map(solid).collect());
                let (a, b) = (put(from), put([0.0, 6.0]));
                for fine in [1, 2] {
                    let way = woods.way(a, b, fine).unwrap_or_default();
                    // No way leads over more of a floor than it begins on.
                    assert!(way.last() == Some(&b) || way.is_empty() && from[1] > 0.0);
                    let mut at = a;
                    for p in way {
                        let [from, to] = [at, p].map(|[x, z]| [x, 0.0, z]);
                        assert!(!woods.walls(from, to), "{turn} {fine}: {at:?} to {p:?}");
                        at = p;
                    }
                }
            }
        }
    }

    #[test]
    fn a_wall_is_told_between_two_as_far_apart_as_a_leap_begins() {
        let post = |x: f32| {
            Woods::new(vec![Solid {
                x,
                z: 0.0,
                yaw: 0.0,
                w: 0.04,
                d: 0.04,
                r: 0.0,
                wall: Some([-1.0, 2.0]),
            }])
        };
        for from in (0..32).map(|k| k as f32 * 0.25 - 0.01) {
            for off in [0.1, 1.0, 2.2, 3.4, 4.05, 4.3] {
                let (a, b) = ([from, 0.0, 0.0], [from + 4.4, 0.0, 0.0]);
                let woods = post(from + off);
                assert!(woods.walls(a, b) && woods.walls(b, a), "{from} {off}");
            }
            assert!(!post(from + 4.5).walls([from, 0.0, 0.0], [from + 4.4, 0.0, 0.0]));
        }
    }

    #[test]
    fn a_place_is_as_far_from_a_box_as_its_side_or_corner() {
        let woods = wall();
        assert!((woods.room([0.0, 3.5]) - 1.0).abs() < 1e-4);
        assert!((woods.room([8.0, 9.5]) - FAR).abs() < 1e-4);
        assert!(woods.room([0.0, 5.0]) < 0.0);
        assert!((woods.room([6.0, 6.5]) - 2f32.sqrt()).abs() < 1e-4);
    }
}
