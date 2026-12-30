//! The realm's sea: its ground sunk under the coast [`crate::coast`] shapes,
//! the rivers' mouths opening into it, and the places along it a harbour
//! would stand.

use std::collections::VecDeque;

use bevy_math::{IVec2, Vec2};

use super::{AROUND, CELL, Drainage, Water};
use crate::noise::smoothstep;

/// Ground below this, in the model's levels, and open to the sea, is sea.
pub(super) const SEA_LEVEL: f32 = 0.3;
/// Levels the country is let down by toward the coast, from how many tiles
/// inland: a coastal plain rather than the hills running on into the sea.
const PLAIN: f32 = 0.6;
const COASTAL: f32 = 260.0;
/// Levels the sea floor sinks by, over tiles either side of the coast: past
/// what a range lifts, but for its crests, which stand out as capes and
/// isles.
const DEEP: f32 = 3.2;
const SHELF_IN: f32 = 60.0;
const SHELF_OUT: f32 = 140.0;
/// Tiles offshore past which a cell below sea level is the sea's for sure:
/// what the sea is flooded out from, so a hollow inland stays a lake.
const OPEN: f32 = 200.0;
/// Tiles from the shore the sea is measured out to either way.
pub const SEA_FAR: f32 = 96.0;

/// Cells up a river from the sea its mouth widens over, and how many times
/// its width it opens to where it meets the sea.
const ESTUARY: usize = 8;
const MOUTH: f32 = 2.0;

/// Cells round a harbour's shore its water is looked for in, and how many
/// cells out from land that water has to be: deep enough for a ship's keel.
const MOORING: i32 = 3;
const KEEL: f32 = 2.5 * CELL as f32;
/// Cells inland its ground is looked over, how much of that has to be level,
/// and the most it stands over the water or a range raises it.
const BEHIND: i32 = 3;
const LEVEL_SHARE: f32 = 0.7;
const LEVEL_RISE: f32 = 0.35;
const LEVEL_RELIEF: f32 = 0.3;
/// Ways out to sea looked along, and cells out along each a shore across the
/// water still shelters it.
const RAYS: usize = 24;
const SHELTER_REACH: i32 = 40;
/// The share of the ways out to sea land shelters before a shore is a bay.
const BAY: f32 = 0.35;
/// Tiles between two harbours, and a hand-placed settlement and any, at the
/// least; and how many the realm keeps.
const APART: f32 = 220.0;
const HARBOURS: usize = 16;

/// A place a harbour could stand: a sheltered bay or a river's mouth, with
/// water a ship can lie in close to the shore and level ground behind it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Harbour {
    /// The shore, in tiles: the middle of the last cell of land.
    pub at: Vec2,
    /// The deep water nearest it, in tiles.
    pub water: Vec2,
    /// A unit from the shore out to sea.
    pub facing: Vec2,
    /// The share of the ways out to sea land closes, nought on an open coast.
    pub shelter: f32,
    /// Whether a river reaches the sea there.
    pub river: bool,
}

/// Levels under the sea a port's basin is sunk to at the least, so its
/// berths are deep whatever shelf the coast had there.
pub(super) const BERTH_DEEP: f32 = 1.0;

/// Whether a cell's middle at `at` lies wholly in a port's water: out in the
/// basin held open before a quay, or in what is laid to it, which the
/// port's hold neither raises nor dries.
pub(super) fn before_the_quay(port: &crate::coast::Port, at: Vec2) -> bool {
    port.open_at(at, CELL as f32 / 2.0)
}

/// Tiles out past a port's basin over which the ground let down into it
/// comes back up to the country's own.
const BASIN_FADE: f32 = 40.0;

/// How much of the way down to a basin's floor the ground at `at` is let:
/// all of it in the basin, and none [`BASIN_FADE`] out past it or back of
/// the quays. Cut off at the basin's edge, a range running across the
/// harbour mouth stood on as a ruled strip of land out in the sea.
pub(super) fn toward_the_basin(port: &crate::coast::Port, at: Vec2) -> f32 {
    port.quays
        .iter()
        .filter(|(out, _)| port.past_quay(*out, at) > 0.0)
        .map(|(out, _)| {
            let (low, high) = port.basin(*out);
            let off = (low - at).max(at - high).max(Vec2::ZERO).length();
            1.0 - smoothstep(0.0, BASIN_FADE, off)
        })
        .fold(0.0, f32::max)
}

/// Levels the ground at `at` is sunk by under the coast.
pub(super) fn sunk(at: Vec2) -> f32 {
    let reach = crate::coast::reach(at);
    PLAIN * smoothstep(-COASTAL, 0.0, reach) + DEEP * smoothstep(-SHELF_IN, SHELF_OUT, reach)
}

/// Fewer cells than this standing alone in the sea are a speck, not an isle.
const SPECK: usize = 3;
/// How many times its breadth a body of land no cell of which lies two cells
/// in from its shore may run before it is a bar rather than an isle.
const BAR: f32 = 2.0;

impl Drainage {
    /// Each body of land, as cell indices, that stands alone in the sea: off
    /// the grid's edge and out of every settlement.
    pub(super) fn isles(&self, ocean: &[bool]) -> Vec<Vec<usize>> {
        let mut seen = ocean.to_vec();
        let mut isles = Vec::new();
        for first in 0..ocean.len() {
            if seen[first] {
                continue;
            }
            seen[first] = true;
            let mut body = vec![first];
            let mut queue = VecDeque::from([first]);
            let mut alone = true;
            while let Some(at) = queue.pop_front() {
                let cell = self.cell(at);
                alone &= !self.on_edge(cell) && !self.held[at];
                for step in AROUND {
                    if let Some(next) = self.index(cell + step)
                        && !seen[next]
                    {
                        seen[next] = true;
                        body.push(next);
                        queue.push_back(next);
                    }
                }
            }
            if alone {
                isles.push(body);
            }
        }
        isles
    }

    /// Whether a body of land alone in the sea is too thin to be an isle:
    /// no cell of it two in from its shore, and a speck or a bar. A range's
    /// crest standing just over the sea left these as ruled strips of land.
    pub(super) fn sliver(&self, body: &[usize], ocean: &[bool]) -> bool {
        let inner = body.iter().any(|at| {
            let cell = self.cell(*at);
            AROUND
                .iter()
                .all(|step| self.index(cell + *step).is_some_and(|next| !ocean[next]))
        });
        if inner {
            return false;
        }
        if body.len() < SPECK {
            return true;
        }
        let n = body.len() as f32;
        let cells: Vec<Vec2> = body.iter().map(|at| self.cell(*at).as_vec2()).collect();
        let mean = cells.iter().copied().sum::<Vec2>() / n;
        let (mut xx, mut yy, mut xy) = (0.0, 0.0, 0.0);
        for cell in &cells {
            let d = *cell - mean;
            xx += d.x * d.x / n;
            yy += d.y * d.y / n;
            xy += d.x * d.y / n;
        }
        let mid = (xx + yy) / 2.0;
        let spread = ((xx - yy) * (xx - yy) / 4.0 + xy * xy).sqrt();
        let run = |variance: f32| (12.0 * variance + 1.0).sqrt();
        run(mid + spread) >= BAR * run(mid - spread)
    }

    /// Lets every sliver of land down under the sea to the floor round it.
    pub(super) fn sink_slivers(&mut self) {
        for body in self.isles(&self.ocean) {
            if !self.sliver(&body, &self.ocean) {
                continue;
            }
            let (sum, n) = body
                .iter()
                .flat_map(|at| AROUND.map(|step| self.index(self.cell(*at) + step)))
                .flatten()
                .filter(|next| self.ocean[*next])
                .fold((0.0, 0.0), |(sum, n), next| {
                    (sum + self.elevation[next], n + 1.0)
                });
            let floor = sum / f32::max(n, 1.0);
            for at in body {
                self.elevation[at] = self.elevation[at].min(floor);
                self.ocean[at] = true;
            }
        }
    }

    /// Cells below `sea` reached from the open sea or the grid's edge
    /// without rising past it.
    pub(super) fn ocean(&self, sea: f32, basins: &[bool]) -> Vec<bool> {
        let mut ocean = vec![false; self.elevation.len()];
        let mut queue: VecDeque<usize> = (0..self.elevation.len())
            .filter(|at| {
                basins[*at]
                    || self.elevation[*at] < sea
                        && (self.on_edge(self.cell(*at))
                            || crate::coast::reach(self.middle(self.cell(*at))) > OPEN)
            })
            .collect();
        for at in &queue {
            ocean[*at] = true;
        }
        while let Some(at) = queue.pop_front() {
            let cell = self.cell(at);
            for step in AROUND {
                if let Some(next) = self.index(cell + step)
                    && !ocean[next]
                    && self.elevation[next] < sea
                {
                    ocean[next] = true;
                    queue.push_back(next);
                }
            }
        }
        ocean
    }

    /// Every cell not under the sea reached from the spawn without crossing
    /// it: the mainland, and no isle.
    pub(super) fn mainland(&self) -> Vec<bool> {
        let dry = |at: usize| self.water[at] != Water::Sea;
        let mut reached = vec![false; self.elevation.len()];
        let mut queue: VecDeque<usize> = self
            .cell_at(IVec2::ZERO)
            .map(|cell| self.at(cell))
            .filter(|at| dry(*at))
            .into_iter()
            .collect();
        for at in &queue {
            reached[*at] = true;
        }
        while let Some(at) = queue.pop_front() {
            let cell = self.cell(at);
            for step in AROUND {
                if let Some(next) = self.index(cell + step)
                    && !reached[next]
                    && dry(next)
                {
                    reached[next] = true;
                    queue.push_back(next);
                }
            }
        }
        reached
    }

    /// How many times its width each river cell runs at, opening toward the
    /// sea: one, but over the last [`ESTUARY`] cells before it.
    pub(super) fn mouths(&self) -> Vec<f32> {
        (0..self.elevation.len())
            .map(|at| {
                let mut cell = self.cell(at);
                if !self.is_river(cell) {
                    return 1.0;
                }
                for steps in 1..=ESTUARY {
                    let Some(next) = self.downstream(cell) else {
                        break;
                    };
                    if self.water(next) == Water::Sea {
                        let near = 1.0 - (steps - 1) as f32 / ESTUARY as f32;
                        return 1.0 + MOUTH * near * near;
                    }
                    cell = next;
                }
                1.0
            })
            .collect()
    }

    /// The realm's harbour sites, best first, kept apart.
    pub(super) fn find_harbours(&self) -> Vec<Harbour> {
        let held = super::held_rows();
        let mut found: Vec<(f32, Harbour)> = Vec::new();
        for at in 0..self.elevation.len() {
            let cell = self.cell(at);
            // Short of the realm's edge, where its sea gives way to the shape's;
            // and off a settlement but where a port opens on the sea.
            let by_a_port = self
                .ports
                .iter()
                .any(|port| port.outside(self.middle(cell)) < APART);
            if self.water[at] != Water::Land
                || (self.held[at] && !by_a_port)
                || super::inside(self.middle(cell)) < 1.0
            {
                continue;
            }
            let seaward: Vec<IVec2> = AROUND
                .into_iter()
                .filter(|step| {
                    self.index(cell + *step)
                        .is_some_and(|next| self.water[next] == Water::Sea)
                })
                .collect();
            if seaward.is_empty() {
                continue;
            }
            let mut deep = None;
            for y in -MOORING..=MOORING {
                for x in -MOORING..=MOORING {
                    let Some(next) = self.index(cell + IVec2::new(x, y)) else {
                        continue;
                    };
                    let far = self.sea[next];
                    if self.water[next] == Water::Sea
                        && far >= KEEL
                        && deep.is_none_or(|(best, _)| x * x + y * y < best)
                    {
                        deep = Some((x * x + y * y, next));
                    }
                }
            }
            let Some((_, deep)) = deep else {
                continue;
            };
            let (mut level, mut land) = (0, 0);
            for y in -BEHIND..=BEHIND {
                for x in -BEHIND..=BEHIND {
                    let Some(next) = self.index(cell + IVec2::new(x, y)) else {
                        continue;
                    };
                    if self.water[next] != Water::Land {
                        continue;
                    }
                    land += 1;
                    if self.rise[next] <= LEVEL_RISE && self.relief[next] <= LEVEL_RELIEF {
                        level += 1;
                    }
                }
            }
            if (level as f32) < land as f32 * LEVEL_SHARE {
                continue;
            }
            let facing = (self.middle(self.cell(deep)) - self.middle(cell)).normalize_or(
                seaward
                    .iter()
                    .map(|step| step.as_vec2())
                    .sum::<Vec2>()
                    .normalize_or(Vec2::X),
            );
            let (mut open, mut closed) = (0, 0);
            for k in 0..RAYS {
                let way = Vec2::from_angle(k as f32 * std::f32::consts::TAU / RAYS as f32);
                if way.dot(facing) <= 0.0 {
                    continue;
                }
                open += 1;
                let mut left_land = false;
                for step in 1..=SHELTER_REACH {
                    let reached = (cell.as_vec2() + way * step as f32).round().as_ivec2();
                    let Some(next) = self.index(reached) else {
                        break;
                    };
                    match self.water[next] == Water::Sea {
                        true => left_land = true,
                        false if left_land => {
                            closed += 1;
                            break;
                        }
                        false => {}
                    }
                }
            }
            let shelter = closed as f32 / open.max(1) as f32;
            let river = (-2..=2).any(|y| {
                (-2..=2).any(|x| {
                    let near = cell + IVec2::new(x, y);
                    self.index(near).is_some()
                        && self.is_river(near)
                        && self
                            .downstream(near)
                            .is_some_and(|to| self.water(to) == Water::Sea)
                })
            });
            if shelter < BAY && !river {
                continue;
            }
            let middle = self.middle(cell);
            if !by_a_port && held.iter().any(|h| h.outside(middle) < APART) {
                continue;
            }
            let harbour = Harbour {
                at: middle,
                water: self.middle(self.cell(deep)),
                facing,
                shelter,
                river,
            };
            found.push((shelter + if river { 0.5 } else { 0.0 }, harbour));
        }
        found.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.at.x.total_cmp(&b.1.at.x)));
        let mut kept: Vec<Harbour> = Vec::new();
        for (_, harbour) in found {
            if kept.len() >= HARBOURS {
                break;
            }
            if kept
                .iter()
                .all(|other| other.at.distance(harbour.at) >= APART)
            {
                kept.push(harbour);
            }
        }
        kept
    }
}
