//! A planet as a hex grid.
//!
//! The cells are the faces of a Goldberg polyhedron: the points of an
//! icosahedron whose twenty faces are each cut into `frequency²` triangles.
//! That gives `10·frequency² + 2` cells, and whatever the frequency, exactly
//! twelve are pentagons: the icosahedron's own corners. Nothing is stored. A
//! cell is an id, and its centre, outline and neighbours are worked out from it.
//!
//! Directions are unit vectors from the planet's centre with +Y through the
//! north pole. Every hexagon covers the same ground and a pentagon five sixths
//! of it, though no two are quite one shape: size a zone by [`Planet::reach`].

use std::f64::consts::PI;
use std::ops::Deref;
use std::sync::OnceLock;

pub type Way = [f64; 3];

fn dot(a: Way, b: Way) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn cross(a: Way, b: Way) -> Way {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn unit(a: Way) -> Way {
    let long = dot(a, a).sqrt();
    [a[0] / long, a[1] / long, a[2] / long]
}

fn mixed(corners: [Way; 3], weights: [f64; 3]) -> Way {
    let mut out = [0.0; 3];
    for (corner, weight) in corners.iter().zip(weights) {
        for axis in 0..3 {
            out[axis] += corner[axis] * weight;
        }
    }
    out
}

/// The direction at a latitude and longitude, both in radians.
pub fn towards(lat: f64, long: f64) -> Way {
    [lat.cos() * long.sin(), lat.sin(), lat.cos() * long.cos()]
}

/// The latitude and longitude of a direction, in radians.
pub fn lat_long(way: Way) -> (f64, f64) {
    let way = unit(way);
    (way[1].clamp(-1.0, 1.0).asin(), way[0].atan2(way[2]))
}

struct Solid {
    corners: [Way; 12],
    faces: [[usize; 3]; 20],
    edges: Vec<[usize; 2]>,
    edge_of: [[usize; 12]; 12],
    around: [Vec<usize>; 12],
    beside: Vec<[usize; 2]>,
    middles: [Way; 20],
    inverse: [[Way; 3]; 20],
}

fn solid() -> &'static Solid {
    static SOLID: OnceLock<Solid> = OnceLock::new();
    SOLID.get_or_init(|| {
        let mut corners = [[0.0; 3]; 12];
        corners[0] = [0.0, 1.0, 0.0];
        corners[11] = [0.0, -1.0, 0.0];
        let (high, wide) = (1.0 / 5f64.sqrt(), 2.0 / 5f64.sqrt());
        for n in 0..5 {
            let turn = n as f64 * 2.0 * PI / 5.0;
            corners[1 + n] = [wide * turn.sin(), high, wide * turn.cos()];
            let turn = turn + PI / 5.0;
            corners[6 + n] = [wide * turn.sin(), -high, wide * turn.cos()];
        }

        let mut faces = [[0; 3]; 20];
        for n in 0..5 {
            let next = (n + 1) % 5;
            faces[n] = [0, 1 + n, 1 + next];
            faces[5 + n] = [1 + n, 6 + n, 1 + next];
            faces[10 + n] = [1 + next, 6 + n, 6 + next];
            faces[15 + n] = [11, 6 + n, 6 + next];
        }

        let mut edges = Vec::with_capacity(30);
        let mut beside: Vec<[usize; 2]> = Vec::with_capacity(30);
        let mut edge_of = [[usize::MAX; 12]; 12];
        let mut around: [Vec<usize>; 12] = Default::default();
        for (face, held) in faces.iter().enumerate() {
            for n in 0..3 {
                around[held[n]].push(face);
                let (a, b) = (held[n], held[(n + 1) % 3]);
                let (low, high) = (a.min(b), a.max(b));
                if edge_of[low][high] == usize::MAX {
                    edge_of[low][high] = edges.len();
                    edge_of[high][low] = edges.len();
                    edges.push([low, high]);
                    beside.push([face, face]);
                } else {
                    beside[edge_of[low][high]][1] = face;
                }
            }
        }

        let mut middles = [[0.0; 3]; 20];
        let mut inverse = [[[0.0; 3]; 3]; 20];
        for (face, held) in faces.iter().enumerate() {
            let [a, b, c] = held.map(|corner| corners[corner]);
            middles[face] = unit(mixed([a, b, c], [1.0; 3]));
            let volume = dot(a, cross(b, c));
            inverse[face] =
                [cross(b, c), cross(c, a), cross(a, b)].map(|row| row.map(|part| part / volume));
        }

        Solid {
            corners,
            faces,
            edges,
            edge_of,
            around,
            beside,
            middles,
            inverse,
        }
    })
}

/// A face is three slices that meet at its middle. Each is laid on the sphere
/// so ground is kept: a point's share of the slice's width is a share of its
/// area, and its share of the way out from the middle is squared into area as
/// it would be on the flat. Plain projection instead shrinks the cells round a
/// pentagon to half the ground of those mid-face.
struct Slice {
    middle: Way,
    from: Way,
    to: Way,
    /// Square to `from`, in its plane with `to`.
    across: Way,
    turn: f64,
    at: [usize; 3],
}

impl Slice {
    fn of(face: usize, weights: [f64; 3]) -> Self {
        let solid = solid();
        let least = (0..3)
            .min_by(|&a, &b| weights[a].total_cmp(&weights[b]))
            .expect("three weights");
        let at = [least, (least + 1) % 3, (least + 2) % 3];
        let middle = solid.middles[face];
        let from = solid.corners[solid.faces[face][at[1]]];
        let to = solid.corners[solid.faces[face][at[2]]];
        let lean = dot(from, to);
        let across = unit([0, 1, 2].map(|n| to[n] - from[n] * lean));
        Self {
            middle,
            from,
            to,
            across,
            turn: dot(middle, cross(from, across)),
            at,
        }
    }

    /// A sixtieth of the sphere.
    const GROUND: f64 = 4.0 * PI / 60.0;

    fn spread(&self, weights: [f64; 3]) -> Way {
        let out = 1.0 - 3.0 * weights[self.at[0]];
        if out < 1e-15 {
            return self.middle;
        }
        let share = ((weights[self.at[2]] - weights[self.at[0]]) / out).clamp(0.0, 1.0);
        let swept = self.turn.signum() * (share * Self::GROUND / 2.0).tan();
        let along = 2.0
            * (swept * (1.0 + dot(self.middle, self.from)))
                .atan2(self.turn - swept * dot(self.middle, self.across));
        let rim = mixed(
            [self.from, self.across, [0.0; 3]],
            [along.cos(), along.sin(), 0.0],
        );
        let lean = dot(self.middle, rim);
        let far = ((1.0 - lean) / 2.0).max(0.0).sqrt();
        let reach = 2.0 * (out * far).clamp(-1.0, 1.0).asin();
        let aside = unit([0, 1, 2].map(|n| rim[n] - self.middle[n] * lean));
        mixed(
            [self.middle, aside, [0.0; 3]],
            [reach.cos(), reach.sin(), 0.0],
        )
    }

    fn pressed(&self, way: Way) -> [f64; 3] {
        let gap = |a: Way, b: Way| {
            let apart = [0, 1, 2].map(|n| a[n] - b[n]);
            dot(apart, apart).sqrt()
        };
        let mut weights = [1.0 / 3.0; 3];
        if gap(way, self.middle) < 1e-15 {
            return weights;
        }
        let rim = unit(cross(cross(self.middle, way), cross(self.from, self.to)));
        let rim = if dot(rim, self.middle) < 0.0 {
            rim.map(|part| -part)
        } else {
            rim
        };
        let swept = 2.0
            * dot(self.middle, cross(self.from, rim)).abs().atan2(
                1.0 + dot(self.middle, self.from) + dot(self.from, rim) + dot(rim, self.middle),
            );
        let share = (swept / Self::GROUND).clamp(0.0, 1.0);
        let out = (gap(way, self.middle) / gap(rim, self.middle)).min(1.0);
        weights[self.at[0]] = (1.0 - out) / 3.0;
        weights[self.at[1]] = (1.0 - out) / 3.0 + out * (1.0 - share);
        weights[self.at[2]] = (1.0 - out) / 3.0 + out * share;
        weights
    }
}

fn spread(face: usize, weights: [f64; 3]) -> Way {
    let sum: f64 = weights.iter().sum();
    let weights = weights.map(|part| part / sum);
    Slice::of(face, weights).spread(weights)
}

/// The icosahedron the grid is cut from: its twelve corners, and which three
/// each of its twenty faces joins. For a shader that works cells out itself.
pub fn icosahedron() -> ([Way; 12], [[usize; 3]; 20]) {
    (solid().corners, solid().faces)
}

const STEPS: [[i64; 3]; 6] = [
    [1, -1, 0],
    [1, 0, -1],
    [0, 1, -1],
    [-1, 1, 0],
    [-1, 0, 1],
    [0, -1, 1],
];

/// One cell of the grid. Ids below twelve are the pentagons.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Cell(pub u64);

impl Cell {
    pub fn pentagon(self) -> bool {
        self.0 < 12
    }
}

/// Five or six things round a cell, counter-clockwise seen from outside.
#[derive(Clone, Copy, Debug)]
pub struct Ring<T> {
    held: [T; 6],
    count: usize,
}

impl<T: Copy + Default> Ring<T> {
    fn new() -> Self {
        Self {
            held: [T::default(); 6],
            count: 0,
        }
    }

    fn push(&mut self, item: T) {
        self.held[self.count] = item;
        self.count += 1;
    }
}

impl<T> Deref for Ring<T> {
    type Target = [T];

    fn deref(&self) -> &[T] {
        &self.held[..self.count]
    }
}

/// A tangent plane: the flat ground a zone is built on.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Frame {
    pub up: Way,
    pub east: Way,
    pub north: Way,
}

impl Frame {
    pub fn at(up: Way) -> Self {
        let up = unit(up);
        let east = cross([0.0, 1.0, 0.0], up);
        // At a pole every way is south or north, so east is picked for it.
        let east = if dot(east, east) < 1e-18 {
            [1.0, 0.0, 0.0]
        } else {
            unit(east)
        };
        Self {
            up,
            east,
            north: cross(up, east),
        }
    }

    /// Metres east and north of the frame's middle, or nothing for a
    /// direction on the far side of the planet.
    pub fn flat(&self, way: Way, radius: f64) -> Option<[f64; 2]> {
        let rise = dot(way, self.up);
        (rise > 1e-9).then(|| {
            [
                radius * dot(way, self.east) / rise,
                radius * dot(way, self.north) / rise,
            ]
        })
    }

    pub fn lift(&self, [east, north]: [f64; 2], radius: f64) -> Way {
        unit(mixed(
            [self.up, self.east, self.north],
            [1.0, east / radius, north / radius],
        ))
    }

    fn bearing(&self, way: Way) -> f64 {
        dot(way, self.north).atan2(dot(way, self.east))
    }
}

type Seat = (usize, [u64; 3]);

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Planet {
    /// Metres.
    pub radius: f64,
    pub frequency: u64,
}

impl Planet {
    pub fn new(radius: f64, frequency: u64) -> Self {
        Self {
            radius,
            frequency: frequency.max(1),
        }
    }

    /// A planet whose cells average `width` metres from side to side.
    pub fn sized(radius: f64, width: f64) -> Self {
        let cells = 4.0 * PI * radius * radius / (3f64.sqrt() / 2.0 * width * width);
        Self::new(
            radius,
            ((cells - 2.0).max(10.0) / 10.0).sqrt().round() as u64,
        )
    }

    pub fn cells(&self) -> u64 {
        10 * self.frequency * self.frequency + 2
    }

    /// Metres from side to side of the average cell.
    pub fn width(&self) -> f64 {
        let ground = 4.0 * PI * self.radius * self.radius / self.cells() as f64;
        (ground * 2.0 / 3f64.sqrt()).sqrt()
    }

    fn on_edges(&self) -> u64 {
        self.frequency - 1
    }

    fn in_faces(&self) -> u64 {
        self.on_edges() * self.frequency.saturating_sub(2) / 2
    }

    fn rows_before(&self, row: u64) -> u64 {
        row * (2 * self.frequency - 3 - row) / 2
    }

    fn named(&self, (face, weights): Seat) -> Cell {
        let solid = solid();
        let held = solid.faces[face];
        if let Some(n) = weights.iter().position(|&w| w == self.frequency) {
            return Cell(held[n] as u64);
        }
        if let Some(n) = weights.iter().position(|&w| w == 0) {
            let (p, q) = ((n + 1) % 3, (n + 2) % 3);
            let edge = solid.edge_of[held[p]][held[q]];
            let along = if held[q] == solid.edges[edge][1] {
                weights[q]
            } else {
                weights[p]
            };
            return Cell(12 + edge as u64 * self.on_edges() + along - 1);
        }
        Cell(
            12 + 30 * self.on_edges()
                + face as u64 * self.in_faces()
                + self.rows_before(weights[0] - 1)
                + weights[1]
                - 1,
        )
    }

    /// Every face a cell sits on, with its weights there: five for a
    /// pentagon, two for a cell on an edge, one otherwise.
    fn seats(&self, cell: Cell) -> ([Seat; 5], usize) {
        let solid = solid();
        let full = self.frequency;
        let mut seats = [(0, [0; 3]); 5];
        let mut count = 0;
        let mut seat = |face: usize, parts: &[(usize, u64)]| {
            let mut weights = [0; 3];
            for &(corner, weight) in parts {
                let n = solid.faces[face]
                    .iter()
                    .position(|&held| held == corner)
                    .expect("the face holds the corner");
                weights[n] = weight;
            }
            seats[count] = (face, weights);
            count += 1;
        };

        let id = cell.0;
        if id < 12 {
            for &face in &solid.around[id as usize] {
                seat(face, &[(id as usize, full)]);
            }
        } else if id < 12 + 30 * self.on_edges() {
            let edge = ((id - 12) / self.on_edges()) as usize;
            let along = (id - 12) % self.on_edges() + 1;
            let [low, high] = solid.edges[edge];
            for face in solid.beside[edge] {
                seat(face, &[(low, full - along), (high, along)]);
            }
        } else {
            let rest = id - 12 - 30 * self.on_edges();
            let face = (rest / self.in_faces()) as usize;
            let rest = rest % self.in_faces();
            let wide = (2 * full - 3) as f64;
            let mut row =
                ((wide - (wide * wide - 8.0 * rest as f64).max(0.0).sqrt()) / 2.0).floor() as u64;
            while row > 0 && self.rows_before(row) > rest {
                row -= 1;
            }
            while self.rows_before(row + 1) <= rest {
                row += 1;
            }
            let (i, j) = (row + 1, rest - self.rows_before(row) + 1);
            seats[0] = (face, [i, j, full - i - j]);
            count = 1;
        }
        (seats, count)
    }

    fn stepped(weights: [u64; 3], step: [i64; 3]) -> Option<[i64; 3]> {
        let moved = [0, 1, 2].map(|n| weights[n] as i64 + step[n]);
        moved.iter().all(|&w| w >= 0).then_some(moved)
    }

    /// A cell as a face of the icosahedron and its whole-number weights on
    /// that face's corners, which sum to the frequency. A cell on an edge or
    /// a corner sits on more faces than one; this is the first.
    pub fn seat(&self, cell: Cell) -> (usize, [u64; 3]) {
        self.seats(cell).0[0]
    }

    pub fn centre(&self, cell: Cell) -> Way {
        let (seats, _) = self.seats(cell);
        let (face, weights) = seats[0];
        spread(face, weights.map(|w| w as f64))
    }

    pub fn frame(&self, cell: Cell) -> Frame {
        Frame::at(self.centre(cell))
    }

    pub fn cell_at(&self, way: Way) -> Cell {
        let solid = solid();
        let face = (0..20)
            .max_by(|&a, &b| dot(solid.middles[a], way).total_cmp(&dot(solid.middles[b], way)))
            .expect("twenty faces");
        let way = unit(way);
        let raw = solid.inverse[face].map(|row| dot(row, way).max(0.0));
        let exact = Slice::of(face, raw)
            .pressed(way)
            .map(|part| part * self.frequency as f64);
        let mut whole = exact.map(|part| part.round() as i64);
        let worst = (0..3)
            .max_by(|&a, &b| {
                (exact[a] - whole[a] as f64)
                    .abs()
                    .total_cmp(&(exact[b] - whole[b] as f64).abs())
            })
            .expect("three weights");
        whole[worst] = self.frequency as i64 - whole[(worst + 1) % 3] - whole[(worst + 2) % 3];
        if whole[worst] < 0 {
            let most = (0..3).max_by_key(|&n| whole[n]).expect("three weights");
            whole[most] += whole[worst];
            whole[worst] = 0;
        }
        self.named((face, whole.map(|w| w as u64)))
    }

    pub fn neighbours(&self, cell: Cell) -> Ring<Cell> {
        let (seats, count) = self.seats(cell);
        let frame = self.frame(cell);
        let mut found: Ring<(f64, Cell)> = Ring::new();
        for &(face, weights) in &seats[..count] {
            for step in STEPS {
                let Some(moved) = Self::stepped(weights, step) else {
                    continue;
                };
                let next = self.named((face, moved.map(|w| w as u64)));
                if found.iter().all(|&(_, seen)| seen != next) {
                    found.push((frame.bearing(self.centre(next)), next));
                }
            }
        }
        found.held[..found.count].sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut ring = Ring::new();
        for &(_, next) in found.iter() {
            ring.push(next);
        }
        ring
    }

    /// The cell's outline. Corner `n` lies between neighbours `n` and `n + 1`.
    pub fn corners(&self, cell: Cell) -> Ring<Way> {
        let (seats, count) = self.seats(cell);
        let frame = self.frame(cell);
        let mut found: Ring<(f64, Way)> = Ring::new();
        for &(face, weights) in &seats[..count] {
            for n in 0..6 {
                let (Some(a), Some(b)) = (
                    Self::stepped(weights, STEPS[n]),
                    Self::stepped(weights, STEPS[(n + 1) % 6]),
                ) else {
                    continue;
                };
                let corner = spread(
                    face,
                    [0, 1, 2].map(|m| (weights[m] as i64 + a[m] + b[m]) as f64),
                );
                found.push((frame.bearing(corner), corner));
            }
        }
        found.held[..found.count].sort_by(|a, b| a.0.total_cmp(&b.0));
        let first = self.neighbours(cell)[0];
        if found[0].0 < frame.bearing(self.centre(first)) {
            found.held[..found.count].rotate_left(1);
        }
        let mut ring = Ring::new();
        for &(_, corner) in found.iter() {
            ring.push(corner);
        }
        ring
    }

    /// The border with each neighbour, in [`Planet::neighbours`]' order and
    /// running counter-clockwise, cut into `steps` pieces per face it crosses.
    /// This is the border [`Planet::cell_at`] keeps, which bows where straight
    /// arcs between [`Planet::corners`] would not, and both cells either side
    /// of it are handed the very same points.
    pub fn sides(&self, cell: Cell, steps: usize) -> Vec<(Cell, Vec<Way>)> {
        let steps = steps.max(1) as i64;
        let (seats, count) = self.seats(cell);
        let centre = self.centre(cell);
        let mut halves: Vec<(Cell, usize, Vec<Way>)> = Vec::with_capacity(12);
        for &(face, weights) in &seats[..count] {
            for (n, step) in STEPS.into_iter().enumerate() {
                let Some(moved) = Self::stepped(weights, step) else {
                    continue;
                };
                // In sixths of a step: a third of the way to the two cells
                // that meet there, or half way along a seam where the face
                // gives out and the next one carries the side on.
                let end = |m: usize| {
                    let met = Self::stepped(weights, STEPS[m]).is_some();
                    [0, 1, 2].map(|k| {
                        6 * weights[k] as i64
                            + if met {
                                2 * (step[k] + STEPS[m][k])
                            } else {
                                3 * step[k]
                            }
                    })
                };
                let (a, b) = (end((n + 5) % 6), end((n + 1) % 6));
                let (a, b) = (a.min(b), a.max(b));
                let mut points: Vec<Way> = (0..=steps)
                    .map(|k| {
                        spread(
                            face,
                            [0, 1, 2].map(|m| (a[m] * (steps - k) + b[m] * k) as f64),
                        )
                    })
                    .collect();
                if dot(centre, cross(points[0], points[steps as usize])) < 0.0 {
                    points.reverse();
                }
                halves.push((self.named((face, moved.map(|w| w as u64))), face, points));
            }
        }

        self.neighbours(cell)
            .iter()
            .map(|&next| {
                let mut mine = halves.iter().filter(|half| half.0 == next);
                let first = mine.next().expect("a side per neighbour");
                let Some(second) = mine.next() else {
                    return (next, first.2.clone());
                };
                let (first, second) = if dot(centre, cross(first.2[0], second.2[0])) > 0.0 {
                    (first, second)
                } else {
                    (second, first)
                };
                // The two faces each work out where they meet; the lower
                // face's answer is kept so the neighbour keeps the same one.
                let mut points = first.2.clone();
                if second.1 < first.1 {
                    points.pop();
                    points.extend_from_slice(&second.2);
                } else {
                    points.extend_from_slice(&second.2[1..]);
                }
                (next, points)
            })
            .collect()
    }

    /// The cell's true outline as one closed loop: [`Planet::sides`] joined.
    pub fn outline(&self, cell: Cell, steps: usize) -> Vec<Way> {
        self.sides(cell, steps)
            .into_iter()
            .flat_map(|(_, mut points)| {
                points.pop();
                points
            })
            .collect()
    }

    /// Metres from the cell's centre to its nearest side, measured on the flat
    /// ground of [`Planet::frame`]: the largest circle a zone can build on.
    pub fn reach(&self, cell: Cell) -> f64 {
        let frame = self.frame(cell);
        let flat: Vec<[f64; 2]> = self
            .outline(cell, 8)
            .into_iter()
            .filter_map(|way| frame.flat(way, self.radius))
            .collect();
        (0..flat.len())
            .map(|n| {
                let (a, b) = (flat[n], flat[(n + 1) % flat.len()]);
                let side = [b[0] - a[0], b[1] - a[1]];
                let long = side[0] * side[0] + side[1] * side[1];
                let along = (-(a[0] * side[0] + a[1] * side[1]) / long).clamp(0.0, 1.0);
                (a[0] + side[0] * along).hypot(a[1] + side[1] * along)
            })
            .fold(f64::MAX, f64::min)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    const EARTH: f64 = 6_371_000.0;

    fn every(planet: &Planet) -> impl Iterator<Item = Cell> {
        (0..planet.cells()).map(Cell)
    }

    #[test]
    fn twelve_pentagons_and_the_rest_hexagons() {
        for frequency in [1, 2, 3, 4, 7, 12] {
            let planet = Planet::new(1.0, frequency);
            let fives = every(&planet)
                .filter(|&cell| planet.neighbours(cell).len() == 5)
                .count();
            assert_eq!(fives, 12);
            for cell in every(&planet) {
                let sides = if cell.pentagon() { 5 } else { 6 };
                assert_eq!(planet.neighbours(cell).len(), sides, "{cell:?}");
                assert_eq!(planet.corners(cell).len(), sides, "{cell:?}");
            }
        }
    }

    #[test]
    fn neighbours_are_mutual_and_never_the_cell_itself() {
        for frequency in [1, 2, 5, 9] {
            let planet = Planet::new(1.0, frequency);
            for cell in every(&planet) {
                for &next in planet.neighbours(cell).iter() {
                    assert_ne!(next, cell);
                    assert!(planet.neighbours(next).contains(&cell), "{cell:?} {next:?}");
                }
            }
        }
    }

    #[test]
    fn the_grid_closes_into_a_sphere() {
        for frequency in [1, 3, 8] {
            let planet = Planet::new(1.0, frequency);
            let faces = planet.cells() as i64;
            let edges: i64 = every(&planet)
                .map(|cell| planet.neighbours(cell).len() as i64)
                .sum::<i64>()
                / 2;
            let mut met: HashMap<[i64; 3], u32> = HashMap::new();
            for cell in every(&planet) {
                for corner in planet.corners(cell).iter() {
                    *met.entry(corner.map(|part| (part * 1e9).round() as i64))
                        .or_default() += 1;
                }
            }
            assert!(met.values().all(|&cells| cells == 3));
            assert_eq!(met.len() as i64 - edges + faces, 2);
        }
    }

    #[test]
    fn a_cell_is_found_again_from_anywhere_inside_it() {
        for frequency in [1, 2, 6, 11] {
            let planet = Planet::new(1.0, frequency);
            for cell in every(&planet) {
                let centre = planet.centre(cell);
                assert_eq!(planet.cell_at(centre), cell);
                for &corner in planet.corners(cell).iter() {
                    let inside = unit(mixed([centre, corner, corner], [0.2, 0.8, 0.0]));
                    assert_eq!(planet.cell_at(inside), cell);
                }
            }
        }
    }

    fn ground(planet: &Planet, cell: Cell) -> f64 {
        let centre = planet.centre(cell);
        let corners = planet.outline(cell, 8);
        (0..corners.len())
            .map(|n| {
                let (a, b) = (corners[n], corners[(n + 1) % corners.len()]);
                2.0 * dot(centre, cross(a, b))
                    .abs()
                    .atan2(1.0 + dot(centre, a) + dot(a, b) + dot(b, centre))
            })
            .sum()
    }

    #[test]
    fn every_hexagon_covers_the_same_ground() {
        for frequency in [8, 20, 60] {
            let planet = Planet::new(1.0, frequency);
            let fair = 4.0 * PI / (planet.cells() as f64 - 2.0);
            for cell in every(&planet) {
                let share = ground(&planet, cell) / fair;
                let due = if cell.pentagon() { 5.0 / 6.0 } else { 1.0 };
                assert!((share / due - 1.0).abs() < 0.005, "{cell:?} covers {share}");
            }
        }
    }

    #[test]
    fn a_side_parts_the_two_cells_it_lies_between() {
        for frequency in [1, 2, 3, 6, 9] {
            let planet = Planet::new(1.0, frequency);
            for cell in every(&planet) {
                let centre = planet.centre(cell);
                let sides = planet.sides(cell, 4);
                assert_eq!(sides.len(), planet.neighbours(cell).len());
                for (next, points) in &sides {
                    let beyond = planet.centre(*next);
                    for &point in &points[1..points.len() - 1] {
                        let inside = unit(mixed([point, centre, beyond], [0.97, 0.03, 0.0]));
                        let outside = unit(mixed([point, centre, beyond], [0.97, 0.0, 0.03]));
                        assert_eq!(planet.cell_at(inside), cell, "{cell:?} by {next:?}");
                        assert_eq!(planet.cell_at(outside), *next, "{cell:?} by {next:?}");
                    }
                }
            }
        }
    }

    #[test]
    fn neighbours_are_handed_the_very_same_side() {
        let planet = Planet::new(1.0, 6);
        for cell in every(&planet) {
            let outline = planet.outline(cell, 3);
            let sides = planet.sides(cell, 3);
            for (n, (next, points)) in sides.iter().enumerate() {
                assert_eq!(points.last(), sides[(n + 1) % sides.len()].1.first());
                let theirs = planet
                    .sides(*next, 3)
                    .into_iter()
                    .find(|side| side.0 == cell)
                    .expect("the neighbour borders the cell");
                let mut back = theirs.1;
                back.reverse();
                assert_eq!(&back, points, "{cell:?} by {next:?}");
            }
            assert_eq!(
                outline.len(),
                sides.iter().map(|side| side.1.len() - 1).sum()
            );
        }
    }

    #[test]
    fn a_patch_of_any_face_keeps_its_ground_on_the_sphere() {
        let mut seed = 7u64;
        let mut next = || {
            seed = seed
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            (seed >> 11) as f64 / (1u64 << 53) as f64
        };
        let step = 1e-5;
        for _ in 0..20_000 {
            let (a, b) = (next(), next());
            let (a, b) = if a + b > 1.0 {
                (1.0 - a, 1.0 - b)
            } else {
                (a, b)
            };
            let (a, b) = (a * 0.98 + 0.005, b * 0.98 + 0.005);
            let here = spread(3, [a, b, 1.0 - a - b]);
            let [one, other] = [[step, 0.0], [0.0, step]].map(|[da, db]| {
                let there = spread(3, [a + da, b + db, 1.0 - a - b - step]);
                [0, 1, 2].map(|n| there[n] - here[n])
            });
            let patch = cross(one, other);
            let kept = dot(patch, patch).sqrt() / (step * step) / (4.0 * PI / 10.0);
            assert!((kept - 1.0).abs() < 2e-3, "{kept} at {a} {b}");
        }
    }

    #[test]
    fn corners_sit_between_the_neighbours_either_side() {
        let planet = Planet::new(1.0, 6);
        for cell in every(&planet) {
            let frame = planet.frame(cell);
            let near = planet.neighbours(cell);
            let corners = planet.corners(cell);
            for n in 0..near.len() {
                let between = unit(mixed(
                    [
                        planet.centre(near[n]),
                        planet.centre(near[(n + 1) % near.len()]),
                        [0.0; 3],
                    ],
                    [1.0, 1.0, 0.0],
                ));
                let apart = frame.bearing(between) - frame.bearing(corners[n]);
                let apart = (apart + PI).rem_euclid(2.0 * PI) - PI;
                assert!(apart.abs() < 0.3, "{cell:?} corner {n} off by {apart}");
            }
        }
    }

    #[test]
    fn an_earth_of_kilometre_cells_holds_together() {
        let planet = Planet::sized(EARTH, 1_000.0);
        assert!((planet.width() - 1_000.0).abs() < 1.0);
        let last = planet.cells() - 1;
        for id in [0, 11, 12, 4_000, last / 3, last / 2, last - 1, last] {
            let cell = Cell(id);
            assert_eq!(planet.cell_at(planet.centre(cell)), cell);
            for &next in planet.neighbours(cell).iter() {
                assert!(planet.neighbours(next).contains(&cell));
            }
            let reach = planet.reach(cell);
            assert!((300.0..700.0).contains(&reach), "{cell:?} reaches {reach}");
        }
    }

    #[test]
    fn ground_lifts_back_to_where_it_was_flattened() {
        let planet = Planet::sized(EARTH, 1_000.0);
        let frame = planet.frame(planet.cell_at(towards(0.7, -2.1)));
        let spot = [431.5, -288.25];
        let back = frame
            .flat(frame.lift(spot, planet.radius), planet.radius)
            .unwrap();
        assert!((back[0] - spot[0]).abs() < 1e-3 && (back[1] - spot[1]).abs() < 1e-3);
        assert!(
            frame
                .flat(frame.up.map(|part| -part), planet.radius)
                .is_none()
        );
    }

    #[test]
    fn latitude_and_longitude_round_trip() {
        for (lat, long) in [(0.0, 0.0), (0.9, 2.5), (-1.2, -3.0)] {
            let (a, b) = lat_long(towards(lat, long));
            assert!((a - lat).abs() < 1e-12 && (b - long).abs() < 1e-12);
        }
        let frame = Frame::at(towards(0.3, 1.0));
        assert!(dot(frame.east, towards(0.3, 1.01)) > 0.0);
        assert!(dot(frame.north, towards(0.31, 1.0)) > 0.0);
    }
}
