//! The ways about the valley for those who are not moved by the physics: how
//! far a place is from what cannot be walked through, and a way round it.

use std::cmp::Reverse;
use std::collections::{BinaryHeap, HashMap};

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
}

#[derive(Resource, Default)]
pub struct Woods {
    solids: Vec<Solid>,
    buckets: HashMap<(i32, i32), Vec<u32>>,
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
        Self { solids, buckets }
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

    /// Whether nothing solid is between `a` and `b`, however narrow the gap.
    pub fn open(&self, a: Spot, b: Spot) -> bool {
        let steps = (apart(a, b) / LOOKS * 2.0).ceil().max(1.0) as u32;
        (1..=steps).all(|i| {
            let k = i as f32 / steps as f32;
            self.room([a[0] + (b[0] - a[0]) * k, a[1] + (b[1] - a[1]) * k]) > 0.0
        })
    }

    /// A way from `from` to `to` round what stands between: A* on a grid about
    /// them both.
    pub fn path(&self, from: Spot, to: Spot) -> Option<Vec<Spot>> {
        let low = [0, 1].map(|k| from[k].min(to[k]) - MARGIN);
        let [w, d] =
            [0, 1].map(|k| ((from[k].max(to[k]) + MARGIN - low[k]) / CELL).ceil() as usize);
        if w * d > CELLS {
            return None;
        }
        let cell = |p: Spot| {
            let [i, j] = [0, 1].map(|k| ((p[k] - low[k]) / CELL) as usize);
            j * w + i
        };
        let mid = |i: usize| -> Spot {
            [
                low[0] + ((i % w) as f32 + 0.5) * CELL,
                low[1] + ((i / w) as f32 + 0.5) * CELL,
            ]
        };
        let (start, goal) = (cell(from), cell(to));
        // Begun too near something, it may go anywhere with as much room.
        let need = CLEAR.min(self.room(from) - 0.01);
        let mut known: Vec<Option<bool>> = vec![None; w * d];
        let mut open = |i: usize| {
            *known[i].get_or_insert_with(|| i == start || i == goal || self.room(mid(i)) >= need)
        };
        let mut cost = vec![f32::INFINITY; w * d];
        let mut back = vec![usize::MAX; w * d];
        let key = |v: f32| (v * 1000.0) as u64;
        let mut heap = BinaryHeap::from([Reverse((key(apart(from, to)), start))]);
        cost[start] = 0.0;
        while let Some(Reverse((_, i))) = heap.pop() {
            if i == goal {
                let mut way = vec![to];
                let mut k = back[i];
                while k != usize::MAX && k != start {
                    way.push(mid(k));
                    k = back[k];
                }
                way.reverse();
                return Some(way);
            }
            let (x, z) = ((i % w) as isize, (i / w) as isize);
            for (dx, dz) in (-1..=1).flat_map(|dz| (-1..=1).map(move |dx| (dx, dz))) {
                let (nx, nz) = (x + dx, z + dz);
                if (dx, dz) == (0, 0) || nx < 0 || nz < 0 || nx >= w as isize || nz >= d as isize {
                    continue;
                }
                let at = |x: isize, z: isize| z as usize * w + x as usize;
                let n = at(nx, nz);
                let c = cost[i] + (dx as f32).hypot(dz as f32) * CELL;
                // Not through the corner between two that are shut.
                let through = dx == 0 || dz == 0 || (open(at(nx, z)) && open(at(x, nz)));
                if c >= cost[n] || !open(n) || !through {
                    continue;
                }
                cost[n] = c;
                back[n] = i;
                heap.push(Reverse((key(c + apart(mid(n), to)), n)));
            }
        }
        None
    }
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
    fn a_place_is_as_far_from_a_box_as_its_side_or_corner() {
        let woods = wall();
        assert!((woods.room([0.0, 3.5]) - 1.0).abs() < 1e-4);
        assert!((woods.room([8.0, 9.5]) - FAR).abs() < 1e-4);
        assert!(woods.room([0.0, 5.0]) < 0.0);
        assert!((woods.room([6.0, 6.5]) - 2f32.sqrt()).abs() < 1e-4);
    }
}
