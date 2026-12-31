//! What lies under the roads: water, parks, grounds and buildings, cut into
//! square cells so that only those on screen are ever decoded.

use std::{collections::HashMap, ops::Range};

use earcut::Earcut;

use crate::{
    map::{Cell, Ribbon, View},
    pack::{Reader, put, simplify},
};

pub type Point = [f32; 2];
pub type Rings = Vec<Vec<Point>>;

const MAGIC: &[u8; 8] = b"GEOLAND1";
const STEP_M: f32 = 0.5;
/// Land cells are told from road cells by their class.
pub const LAND: u8 = 100;
/// A building is kept whole in the cell of its middle, and may reach this far out.
const REACH_M: f32 = 250.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Kind {
    Water,
    Green,
    Grounds,
    /// Water and green too small to show from far out.
    Pond,
    Grove,
    Building,
}

impl Kind {
    pub const ALL: [Kind; 6] = [
        Kind::Water,
        Kind::Green,
        Kind::Grounds,
        Kind::Pond,
        Kind::Grove,
        Kind::Building,
    ];

    fn cell_m(self) -> f32 {
        match self {
            Kind::Water | Kind::Green => 16_000.0,
            Kind::Grounds => 8_000.0,
            Kind::Pond | Kind::Grove => 4_000.0,
            Kind::Building => 1_000.0,
        }
    }
}

/// The outer ring first, then the holes; none repeats its first point.
pub struct Area {
    pub kind: Kind,
    pub rings: Rings,
}

pub struct Shape {
    pub points: Vec<Point>,
    pub triangles: Vec<i32>,
    pub edge: Ribbon,
}

pub struct Land {
    bytes: Vec<u8>,
    cells: HashMap<Cell, Range<usize>>,
}

pub fn encode(areas: &[Area]) -> Vec<u8> {
    let mut cells: HashMap<(u8, i32, i32), Vec<Rings>> = HashMap::new();
    for a in areas {
        for (x, y, rings) in cut(a) {
            let cell = cells.entry((a.kind as u8, x, y)).or_default();
            cell.push(rings);
        }
    }
    let mut keys: Vec<_> = cells.keys().copied().collect();
    keys.sort_unstable();
    let mut out = MAGIC.to_vec();
    put(&mut out, keys.len() as u64);
    let mut blob = Vec::new();
    for key in keys {
        let from = blob.len();
        for rings in &cells[&key] {
            put(&mut blob, rings.len() as u64);
            for ring in rings {
                put(&mut blob, ring.len() as u64);
                let mut at = [0i64; 2];
                for p in ring {
                    for axis in 0..2 {
                        let v = (p[axis] / STEP_M).round() as i64;
                        put(&mut blob, zigzag(v - at[axis]));
                        at[axis] = v;
                    }
                }
            }
        }
        out.push(key.0);
        put(&mut out, zigzag(key.1.into()));
        put(&mut out, zigzag(key.2.into()));
        put(&mut out, (blob.len() - from) as u64);
    }
    out.extend(blob);
    out
}

impl Land {
    /// `None` when the bytes are not a whole land file.
    pub fn decode(bytes: Vec<u8>) -> Option<Self> {
        let mut r = Reader(&bytes);
        if r.take(MAGIC.len())? != MAGIC {
            return None;
        }
        let mut found = Vec::new();
        for _ in 0..r.count()? {
            let kind = r.take(1)?[0];
            Kind::ALL.get(usize::from(kind))?;
            let x = i32::try_from(r.signed()?).ok()?;
            let y = i32::try_from(r.signed()?).ok()?;
            let len = usize::try_from(r.varint()?).ok()?;
            let class = LAND + kind;
            found.push((Cell { class, x, y }, len));
        }
        let mut at = bytes.len() - r.0.len();
        let mut cells = HashMap::with_capacity(found.len());
        for (cell, len) in found {
            let end = at.checked_add(len)?;
            cells.insert(cell, at..end);
            at = end;
        }
        (at == bytes.len()).then_some(Self { bytes, cells })
    }

    pub fn cells_in(&self, kind: Kind, view: &View) -> Vec<Cell> {
        let reach = if kind == Kind::Building { REACH_M } else { 0.0 };
        let side = kind.cell_m();
        let at = |v: f32| (v / side).floor() as i32;
        let (from, to) = (
            view.min.map(|v| at(v - reach)),
            view.max.map(|v| at(v + reach)),
        );
        (from[1]..=to[1])
            .flat_map(|y| (from[0]..=to[0]).map(move |x| (x, y)))
            .map(|(x, y)| Cell {
                class: LAND + kind as u8,
                x,
                y,
            })
            .filter(|c| self.cells.contains_key(c))
            .collect()
    }

    pub fn shape(&self, cell: Cell) -> Option<Shape> {
        let bytes = self.bytes.get(self.cells.get(&cell)?.clone())?;
        let mut r = Reader(bytes);
        let mut out = Shape {
            points: Vec::new(),
            triangles: Vec::new(),
            edge: Ribbon::default(),
        };
        let mut cutter = Earcut::new();
        let (mut holes, mut triangles) = (Vec::new(), Vec::<u32>::new());
        while !r.0.is_empty() {
            let first = out.points.len();
            holes.clear();
            for ring in 0..r.count()? {
                let from = out.points.len();
                if ring > 0 {
                    holes.push((from - first) as u32);
                }
                let mut at = [0i64; 2];
                for _ in 0..r.count()? {
                    for v in &mut at {
                        *v = v.checked_add(r.signed()?)?;
                    }
                    out.points.push(at.map(|v| v as f32 * STEP_M));
                }
                let ring = &out.points[from..];
                for (i, a) in ring.iter().enumerate() {
                    out.edge.add(*a, ring[(i + 1) % ring.len()]);
                }
            }
            let points = out.points[first..].iter().copied();
            cutter.earcut(points, &holes, &mut triangles);
            out.triangles
                .extend(triangles.iter().map(|i| first as i32 + *i as i32));
        }
        Some(out)
    }
}

fn zigzag(v: i64) -> u64 {
    ((v << 1) ^ (v >> 63)) as u64
}

/// The area's part in each cell it touches.
fn cut(area: &Area) -> Vec<(i32, i32, Rings)> {
    let side = area.kind.cell_m();
    let within = if area.kind == Kind::Building {
        0.4
    } else {
        2.0
    };
    let Some(outer) = area.rings.first().filter(|r| r.len() > 2) else {
        return Vec::new();
    };
    let (mut min, mut max) = ([f32::MAX; 2], [f32::MIN; 2]);
    for p in outer {
        for i in 0..2 {
            min[i] = min[i].min(p[i]);
            max[i] = max[i].max(p[i]);
        }
    }
    let rings: Rings = area.rings.iter().map(|r| slim(r, within)).collect();
    let at = |v: f32| (v / side).floor() as i32;
    if area.kind == Kind::Building {
        let middle = [0, 1].map(|i| at((min[i] + max[i]) / 2.0));
        let rings = tidy(rings);
        return rings
            .map(|r| (middle[0], middle[1], r))
            .into_iter()
            .collect();
    }
    let mut out = Vec::new();
    for y in at(min[1])..=at(max[1]) {
        for x in at(min[0])..=at(max[0]) {
            let from = [x as f32 * side, y as f32 * side];
            let inside = rings
                .iter()
                .map(|r| clipped(r, from, from.map(|v| v + side)))
                .collect();
            out.extend(tidy(inside).map(|r| (x, y, r)));
        }
    }
    out
}

/// A ring with fewer points, by its two halves so that it stays closed.
fn slim(ring: &[Point], within: f32) -> Vec<Point> {
    if ring.len() < 3 {
        return Vec::new();
    }
    let half = ring.len() / 2;
    let mut out = simplify(&ring[..=half], within);
    let rest: Vec<Point> = ring[half..].iter().chain(&ring[..1]).copied().collect();
    let rest = simplify(&rest, within);
    out.extend(&rest[1..rest.len() - 1]);
    out
}

/// Whole steps, no point twice in a row, and no ring without a surface.
fn tidy(rings: Rings) -> Option<Rings> {
    let mut rings = rings.into_iter().map(|r| {
        let mut r: Vec<Point> = r
            .iter()
            .map(|p| p.map(|v| (v / STEP_M).round() * STEP_M))
            .collect();
        r.dedup();
        while r.len() > 1 && r.first() == r.last() {
            r.pop();
        }
        r
    });
    let solid = |r: &Vec<Point>| r.len() > 2 && surface(r).abs() > 4.0;
    let outer = rings.next().filter(solid)?;
    Some(std::iter::once(outer).chain(rings.filter(solid)).collect())
}

pub fn surface(ring: &[Point]) -> f32 {
    let Some(o) = ring.first() else { return 0.0 };
    let next = ring.iter().cycle().skip(1);
    let twice = ring
        .iter()
        .zip(next)
        .map(|(a, b)| (a[0] - o[0]) * (b[1] - o[1]) - (b[0] - o[0]) * (a[1] - o[1]));
    twice.sum::<f32>() / 2.0
}

pub fn clipped(ring: &[Point], from: Point, to: Point) -> Vec<Point> {
    let mut ring = ring.to_vec();
    for axis in 0..2 {
        for (edge, keep) in [(from[axis], 1.0f32), (to[axis], -1.0)] {
            let inside = |p: &Point| (p[axis] - edge) * keep >= 0.0;
            let mut out = Vec::with_capacity(ring.len() + 4);
            for (i, b) in ring.iter().enumerate() {
                let a = &ring[(i + ring.len() - 1) % ring.len()];
                if inside(a) != inside(b) {
                    let t = (edge - a[axis]) / (b[axis] - a[axis]);
                    let mut p = [0, 1].map(|k| a[k] + (b[k] - a[k]) * t);
                    p[axis] = edge;
                    out.push(p);
                }
                if inside(b) {
                    out.push(*b);
                }
            }
            ring = out;
        }
    }
    ring
}

#[cfg(test)]
mod tests {
    use super::*;

    fn square(from: f32, to: f32) -> Vec<Point> {
        vec![[from, from], [to, from], [to, to], [from, to]]
    }

    fn drawn(land: &Land, kind: Kind) -> f32 {
        let all = View {
            min: [-50_000.0; 2],
            max: [50_000.0; 2],
            px_per_m: 1.0,
        };
        let mut sum = 0.0;
        for cell in land.cells_in(kind, &all) {
            let s = land.shape(cell).unwrap();
            for t in s.triangles.chunks(3) {
                sum += surface(&[0, 1, 2].map(|i| s.points[t[i] as usize])).abs();
            }
        }
        sum
    }

    #[test]
    fn a_lake_over_many_cells_keeps_its_size_and_its_island() {
        let lake = Area {
            kind: Kind::Water,
            rings: vec![
                square(-20_000.0, 20_000.0),
                Vec::new(),
                square(-1000.0, 3000.0),
            ],
        };
        let house = Area {
            kind: Kind::Building,
            rings: vec![square(990.0, 1010.0)],
        };
        let land = Land::decode(encode(&[lake, house])).unwrap();
        let km2 = drawn(&land, Kind::Water) / 1e6;
        assert!((km2 - (1600.0 - 16.0)).abs() < 0.5, "{km2}");
        assert_eq!(drawn(&land, Kind::Building), 400.0);
        assert_eq!(drawn(&land, Kind::Green), 0.0);
    }

    #[test]
    fn a_cut_or_foreign_file_is_refused() {
        let area = Area {
            kind: Kind::Pond,
            rings: vec![square(0.0, 50.0)],
        };
        let bytes = encode(&[area]);
        for cut in 0..bytes.len() {
            assert!(Land::decode(bytes[..cut].to_vec()).is_none(), "{cut}");
        }
    }
}
