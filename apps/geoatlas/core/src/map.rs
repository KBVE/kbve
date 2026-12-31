//! The road map in memory: meshes by cell, labels, and where two streets meet.

use std::{collections::HashMap, sync::OnceLock};

use crate::bridge::bridge;
use crate::lines::{self, Run};
use crate::{
    geo::Geo,
    pack::{Class, Pack, nearest_on},
};

/// Metres along a cell's side, by class: few big cells for what shows from
/// far out, small ones for what shows only up close.
const CELL_M: [f32; 6] = [200_000.0, 200_000.0, 16_000.0, 8_000.0, 2_500.0, 2_000.0];
/// Two centre lines this close meet: a divided road's halves are apart.
const MEETS_M: f32 = 40.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Cell {
    pub class: u8,
    pub x: i32,
    pub y: i32,
}

/// Each segment is four corners, two at each end of the line; `along` is the
/// whole segment, from which a shader makes a round-ended line of any width.
#[derive(Default)]
pub struct Ribbon {
    pub points: Vec<[f32; 2]>,
    pub along: Vec<[f32; 2]>,
    pub indices: Vec<i32>,
}

impl Ribbon {
    pub fn add(&mut self, a: [f32; 2], b: [f32; 2]) {
        if a == b {
            return;
        }
        let first = self.points.len() as i32;
        self.points.extend([a, a, b, b]);
        self.along.extend([[b[0] - a[0], b[1] - a[1]]; 4]);
        self.indices.extend([0, 1, 2, 2, 1, 3].map(|i| first + i));
    }
}

#[derive(Clone, Copy, Debug)]
pub struct View {
    pub min: [f32; 2],
    pub max: [f32; 2],
    pub px_per_m: f32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Label {
    pub text: String,
    pub at: [f32; 2],
    pub angle: f32,
    pub class: Class,
    /// Length of the straight stretch it is written along.
    pub metres: f32,
}

pub struct RoadMap {
    pack: Pack,
    /// (road, first point of the segment), by every cell the segment runs through.
    cells: HashMap<Cell, Vec<(u32, u32)>>,
    by_name: HashMap<String, Vec<u32>>,
    /// Straight stretches of the named roads, by class, for each zoom of `ZOOMS`.
    runs: OnceLock<Vec<[Vec<Run>; 6]>>,
}

impl RoadMap {
    pub fn new(mut pack: Pack) -> Self {
        bridge(&mut pack.roads);
        let mut cells: HashMap<Cell, Vec<(u32, u32)>> = HashMap::new();
        let mut by_name: HashMap<String, Vec<u32>> = HashMap::new();
        for (i, road) in pack.roads.iter().enumerate() {
            for (s, w) in road.points.windows(2).enumerate() {
                for cell in cells_under(road.class, w[0], w[1]) {
                    cells.entry(cell).or_default().push((i as u32, s as u32));
                }
            }
            if road.name != 0 {
                let key = street_key(&pack.names[road.name as usize]);
                by_name.entry(key).or_default().push(i as u32);
            }
        }
        Self {
            runs: OnceLock::new(),
            pack,
            cells,
            by_name,
        }
    }

    /// Slow, and needed only by `labels`, which gives nothing until it is done.
    pub fn find_names(&self) {
        self.runs.get_or_init(|| lines::runs(&self.pack));
    }

    pub fn pack(&self) -> &Pack {
        &self.pack
    }

    /// The cells that hold roads and touch the view.
    pub fn cells_in(&self, class: Class, view: &View) -> Vec<Cell> {
        let (a, b) = (cell_at(class, view.min), cell_at(class, view.max));
        (a.y..=b.y)
            .flat_map(|y| {
                (a.x..=b.x).map(move |x| Cell {
                    class: class as u8,
                    x,
                    y,
                })
            })
            .filter(|c| self.cells.contains_key(c))
            .collect()
    }

    pub fn ribbon(&self, cell: Cell) -> Ribbon {
        let mut out = Ribbon::default();
        for &(road, s) in self.cells.get(&cell).into_iter().flatten() {
            let pts = &self.pack.roads[road as usize].points;
            let (a, b) = (pts[s as usize], pts[s as usize + 1]);
            out.add(a, b);
        }
        out
    }

    /// Street names to write, none overlapping: those of `before` that still fit
    /// so that names stay put, then the busiest roads' on the view, and last
    /// those up to `margin` of its size past its edges.
    pub fn labels(
        &self,
        view: &View,
        margin: f32,
        classes: &[Class],
        most: usize,
        before: &[Label],
    ) -> Vec<Label> {
        const APART_PX: f32 = 420.0;
        let Some(runs) = self.runs.get() else {
            return Vec::new();
        };
        let mut around = *view;
        for i in 0..2 {
            let more = (view.max[i] - view.min[i]) * margin;
            around.min[i] -= more;
            around.max[i] += more;
        }
        let clear = |out: &[Label], text: &str, at: [f32; 2]| {
            out.iter().all(|l| {
                let px = (l.at[0] - at[0]).hypot(l.at[1] - at[1]) * view.px_per_m;
                px > if l.text == text {
                    APART_PX
                } else {
                    (lines::width_px(text) + lines::width_px(&l.text)) / 2.0
                }
            })
        };
        let mut out: Vec<Label> = Vec::new();
        for l in before {
            if lines::fits(&l.text, l.metres * view.px_per_m)
                && classes.contains(&l.class)
                && (0..2).all(|i| l.at[i] > around.min[i] && l.at[i] < around.max[i])
                && clear(&out, &l.text, l.at)
            {
                out.push(l.clone());
            }
        }
        for area in [view, &around] {
            for &class in classes {
                let mut found: Vec<(f32, u32, [f32; 2], [f32; 2])> = runs
                    [lines::level(view.px_per_m)][class as usize]
                    .iter()
                    .filter_map(|r| {
                        let (a, b) = lines::clip(r.a, r.b, area.min, area.max)?;
                        let metres = (b[0] - a[0]).hypot(b[1] - a[1]);
                        lines::fits(&self.pack.names[r.name as usize], metres * view.px_per_m)
                            .then_some((metres, r.name, a, b))
                    })
                    .collect();
                found.sort_by(|x, y| y.0.total_cmp(&x.0).then(x.1.cmp(&y.1)));
                for (metres, name, a, b) in found {
                    if out.len() >= most {
                        return out;
                    }
                    let text = &self.pack.names[name as usize];
                    let at = [(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0];
                    if !clear(&out, text, at) {
                        continue;
                    }
                    let mut angle = (b[1] - a[1]).atan2(b[0] - a[0]);
                    if angle.abs() > std::f32::consts::FRAC_PI_2 {
                        angle -= std::f32::consts::PI.copysign(angle);
                    }
                    out.push(Label {
                        text: text.clone(),
                        at,
                        angle,
                        class,
                        metres,
                    });
                }
            }
        }
        out
    }

    /// Where "Kirby Dr & Westheimer Rd" is. Names repeat across a metro area,
    /// so the crossing nearest `near` wins. `None` for anything else, a house
    /// number included: the map has no addresses, and a guess would mislead.
    pub fn crossing(&self, text: &str, near: Geo) -> Option<Geo> {
        let street = text.split(',').next()?;
        let (a, b) = street
            .split_once('&')
            .or_else(|| street.split_once(" and "))
            .or_else(|| street.split_once('/'))?;
        let (a, b) = (
            self.by_name.get(&street_key(a))?,
            self.by_name.get(&street_key(b))?,
        );
        let near = self.pack.plane().flat(near);
        let mut best: Option<(f32, [f32; 2])> = None;
        for &i in a {
            for &j in b {
                let (p, q) = (
                    &self.pack.roads[i as usize].points,
                    &self.pack.roads[j as usize].points,
                );
                for s in p.windows(2) {
                    for t in q.windows(2) {
                        let Some(at) = meet(s, t) else { continue };
                        let d = (at[0] - near[0]).hypot(at[1] - near[1]);
                        if best.is_none_or(|(b, _)| d < b) {
                            best = Some((d, at));
                        }
                    }
                }
            }
        }
        best.map(|(_, at)| self.pack.plane().globe(at))
    }
}

fn cells_under(class: Class, a: [f32; 2], b: [f32; 2]) -> Vec<Cell> {
    let side = CELL_M[class as usize];
    let (p, q) = (cell_at(class, a), cell_at(class, b));
    let mut out = Vec::with_capacity(1);
    for y in p.y.min(q.y)..=p.y.max(q.y) {
        for x in p.x.min(q.x)..=p.x.max(q.x) {
            let min = [x as f32 * side, y as f32 * side];
            let cell = Cell { x, y, ..p };
            if cell == p || cell == q || lines::clip(a, b, min, min.map(|v| v + side)).is_some() {
                out.push(cell);
            }
        }
    }
    out
}

fn cell_at(class: Class, p: [f32; 2]) -> Cell {
    let side = CELL_M[class as usize];
    Cell {
        class: class as u8,
        x: (p[0] / side).floor() as i32,
        y: (p[1] / side).floor() as i32,
    }
}

fn meet(s: &[[f32; 2]], t: &[[f32; 2]]) -> Option<[f32; 2]> {
    for i in 0..2 {
        let (lo, hi) = (s[0][i].min(s[1][i]), s[0][i].max(s[1][i]));
        if t[0][i].min(t[1][i]) > hi + MEETS_M || t[0][i].max(t[1][i]) < lo - MEETS_M {
            return None;
        }
    }
    let (d, e) = (
        [s[1][0] - s[0][0], s[1][1] - s[0][1]],
        [t[1][0] - t[0][0], t[1][1] - t[0][1]],
    );
    let cross = d[0] * e[1] - d[1] * e[0];
    if cross != 0.0 {
        let o = [t[0][0] - s[0][0], t[0][1] - s[0][1]];
        let (u, v) = (
            (o[0] * e[1] - o[1] * e[0]) / cross,
            (o[0] * d[1] - o[1] * d[0]) / cross,
        );
        if (0.0..=1.0).contains(&u) && (0.0..=1.0).contains(&v) {
            return Some([s[0][0] + d[0] * u, s[0][1] + d[1] * u]);
        }
    }
    [(s[0], t), (s[1], t), (t[0], s), (t[1], s)]
        .into_iter()
        .map(|(p, l)| (p, nearest_on(p, l[0], l[1])))
        .map(|(p, q)| ((p[0] - q[0]).hypot(p[1] - q[1]), q))
        .filter(|(d, _)| *d <= MEETS_M)
        .min_by(|a, b| a.0.total_cmp(&b.0))
        .map(|(_, q)| q)
}

/// "North Main Street" and "N. Main St" are one street.
pub fn street_key(name: &str) -> String {
    let lower = name.to_lowercase().replace(['.', '\''], "");
    let words: Vec<&str> = lower
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(|w| match w {
            "street" => "st",
            "avenue" | "av" => "ave",
            "road" => "rd",
            "drive" => "dr",
            "boulevard" => "blvd",
            "lane" => "ln",
            "freeway" => "fwy",
            "parkway" => "pkwy",
            "highway" => "hwy",
            "court" => "ct",
            "place" => "pl",
            "circle" => "cir",
            "trail" => "trl",
            "north" => "n",
            "south" => "s",
            "east" => "e",
            "west" => "w",
            w => w,
        })
        .collect();
    words.join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pack::Road;

    const HERE: Geo = Geo {
        lat: 29.76,
        lon: -95.37,
    };

    fn road(class: Class, name: u32, points: &[[f32; 2]]) -> Road {
        Road {
            class,
            name,
            points: points.to_vec(),
        }
    }

    fn map() -> RoadMap {
        RoadMap::new(Pack {
            origin: HERE,
            names: ["", "Kirby Drive", "Westheimer Road", "Elm Street"]
                .map(String::from)
                .to_vec(),
            roads: vec![
                road(Class::Primary, 2, &[[-500.0, 0.0], [500.0, 0.0]]),
                road(Class::Primary, 1, &[[100.0, -400.0], [100.0, 400.0]]),
                road(Class::Primary, 1, &[[-20_000.0, 5.0], [-20_000.0, 900.0]]),
                road(Class::Primary, 2, &[[-20_100.0, 0.0], [-19_900.0, 0.0]]),
                road(
                    Class::Street,
                    3,
                    &[[3000.0, 3000.0], [3100.0, 3000.0], [3100.0, 3100.0]],
                ),
            ],
        })
    }

    #[test]
    fn a_crossing_is_the_one_nearest_the_driver() {
        let m = map();
        let at = |near: [f32; 2]| {
            let g = m.crossing(
                "Kirby Dr & Westheimer Rd, Houston, TX",
                m.pack.plane().globe(near),
            )?;
            Some(m.pack.plane().flat(g))
        };
        let here = at([0.0, 0.0]).unwrap();
        assert!(
            (here[0] - 100.0).abs() < 1.0 && here[1].abs() < 1.0,
            "{here:?}"
        );
        let west = at([-15_000.0, 0.0]).unwrap();
        assert!((west[0] + 20_000.0).abs() < 1.0, "{west:?}");
    }

    #[test]
    fn what_is_not_a_crossing_is_not_guessed_at() {
        let m = map();
        for text in [
            "1200 Westheimer Rd",
            "Elm St & Kirby Dr",
            "Oak St & Kirby Dr",
            "",
            "&",
        ] {
            assert_eq!(m.crossing(text, HERE), None, "{text}");
        }
    }

    #[test]
    fn every_segment_is_drawn_once_in_each_cell_it_crosses() {
        let m = map();
        let all = View {
            min: [-99_000.0; 2],
            max: [99_000.0; 2],
            px_per_m: 0.01,
        };
        let mut drawn = std::collections::HashSet::new();
        for cell in Class::ALL.into_iter().flat_map(|c| m.cells_in(c, &all)) {
            let mut here = std::collections::HashSet::new();
            for q in m.ribbon(cell).points.chunks(4) {
                let ends = [q[0], q[2]].map(|p| p.map(f32::to_bits));
                assert!(here.insert(ends), "twice in {cell:?}");
            }
            drawn.extend(here);
        }
        assert_eq!(drawn.len(), 6);
    }

    #[test]
    fn labels_read_left_to_right_and_name_a_road_once_nearby() {
        let m = map();
        m.find_names();
        let view = View {
            min: [-600.0; 2],
            max: [600.0; 2],
            px_per_m: 0.5,
        };
        let labels = m.labels(&view, 0.0, &[Class::Primary], 10, &[]);
        let mut names: Vec<_> = labels.iter().map(|l| l.text.as_str()).collect();
        names.sort_unstable();
        assert!(
            names == ["Kirby Drive", "Westheimer Road"] || names == ["Westheimer Road"],
            "{names:?}"
        );
        assert!(
            labels
                .iter()
                .all(|l| l.angle.abs() <= std::f32::consts::FRAC_PI_2 + 1e-4)
        );
    }

    #[test]
    fn a_name_stays_where_it_is_while_it_fits() {
        let m = map();
        m.find_names();
        let view = |x: f32, px_per_m| View {
            min: [x - 600.0, -600.0],
            max: [x + 600.0, 600.0],
            px_per_m,
        };
        let label = |metres| Label {
            text: "Westheimer Road".into(),
            at: [-300.0, 0.0],
            angle: 0.0,
            class: Class::Primary,
            metres,
        };
        let named = |v: &View, l: &Label| {
            m.labels(v, 0.0, &[Class::Primary], 10, std::slice::from_ref(l))
                .contains(l)
        };
        assert!(named(&view(100.0, 0.5), &label(1000.0)), "moved a little");
        assert!(!named(&view(400.0, 0.5), &label(1000.0)), "off the view");
        assert!(
            !named(&view(0.0, 0.5), &label(50.0)),
            "too short at this zoom"
        );
    }
}
