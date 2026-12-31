//! Where a street's name can be written: its pieces joined, then straightened
//! as far as the eye allows at each zoom.

use std::collections::HashMap;

use crate::pack::Pack;

/// Pixels per metre, from the whole city to one block.
const ZOOMS: [f32; 7] = [0.012, 0.024, 0.048, 0.096, 0.192, 0.384, 0.768];
/// How far from the road a straight stretch may stray, at its own zoom.
const STRAY_PX: f32 = 2.0;
const GLYPH_PX: f32 = 8.0;

type Point = [f32; 2];

#[derive(Clone, Copy, Debug)]
pub struct Run {
    pub name: u32,
    pub a: Point,
    pub b: Point,
}

pub fn width_px(text: &str) -> f32 {
    text.chars().count() as f32 * GLYPH_PX
}

/// A name may reach a little past the stretch it is written along.
pub fn fits(text: &str, px: f32) -> bool {
    px > width_px(text) * 0.7
}

pub fn level(px_per_m: f32) -> usize {
    ZOOMS.iter().rposition(|z| *z <= px_per_m).unwrap_or(0)
}

pub fn runs(pack: &Pack) -> Vec<[Vec<Run>; 6]> {
    let mut lines = joined(pack);
    let mut out: Vec<[Vec<Run>; 6]> = ZOOMS
        .iter()
        .rev()
        .map(|z| {
            let mut level: [Vec<Run>; 6] = Default::default();
            for (class, name, line) in &mut lines {
                *line = straightened(line, STRAY_PX / z);
                let text = &pack.names[*name as usize];
                level[usize::from(*class)].extend(line.windows(2).filter_map(|w| {
                    let metres = (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1]);
                    // Serves every zoom up to the next level, twice this one.
                    fits(text, metres * z * 2.0).then_some(Run {
                        name: *name,
                        a: w[0],
                        b: w[1],
                    })
                }));
            }
            level
        })
        .collect();
    out.reverse();
    out
}

/// The named roads, each piece joined to the next of the same name and class,
/// straight ahead where there is a choice.
fn joined(pack: &Pack) -> Vec<(u8, u32, Vec<Point>)> {
    let node = |p: Point| [(p[0] * 2.0).round() as i32, (p[1] * 2.0).round() as i32];
    let named = || {
        let roads = pack.roads.iter().enumerate();
        roads.filter(|(_, r)| r.name != 0 && r.points.len() > 1)
    };
    let mut ends: HashMap<(u8, u32, [i32; 2]), Vec<usize>> = HashMap::new();
    for (i, r) in named() {
        for p in [r.points[0], r.points[r.points.len() - 1]] {
            let key = (r.class as u8, r.name, node(p));
            ends.entry(key).or_default().push(i);
        }
    }
    let mut used = vec![false; pack.roads.len()];
    let mut out = Vec::new();
    for (i, r) in named() {
        if std::mem::replace(&mut used[i], true) {
            continue;
        }
        let mut line = r.points.clone();
        for _ in 0..2 {
            loop {
                let (last, prior) = (line[line.len() - 1], line[line.len() - 2]);
                let next = ends[&(r.class as u8, r.name, node(last))]
                    .iter()
                    .filter(|j| !used[**j])
                    .map(|&j| {
                        let p = &pack.roads[j].points;
                        let forward = node(p[0]) == node(last);
                        let then = if forward { p[1] } else { p[p.len() - 2] };
                        (ahead(prior, last, then), j, forward)
                    })
                    .max_by(|x, y| x.0.total_cmp(&y.0));
                let Some((_, j, forward)) = next.filter(|n| n.0 > 0.0) else {
                    break;
                };
                used[j] = true;
                let p = &pack.roads[j].points;
                if forward {
                    line.extend(&p[1..]);
                } else {
                    line.extend(p.iter().rev().skip(1));
                }
            }
            line.reverse();
        }
        out.push((r.class as u8, r.name, line));
    }
    out
}

/// 1 straight on, 0 a right angle, -1 back.
fn ahead(a: Point, b: Point, c: Point) -> f32 {
    let (u, v) = ([b[0] - a[0], b[1] - a[1]], [c[0] - b[0], c[1] - b[1]]);
    let long = u[0].hypot(u[1]) * v[0].hypot(v[1]);
    if long == 0.0 {
        1.0
    } else {
        (u[0] * v[0] + u[1] * v[1]) / long
    }
}

/// Douglas-Peucker, without recursion: a freeway has thousands of points.
fn straightened(line: &[Point], stray: f32) -> Vec<Point> {
    let mut keep = vec![false; line.len()];
    keep[0] = true;
    keep[line.len() - 1] = true;
    let mut todo = vec![(0, line.len() - 1)];
    while let Some((i, j)) = todo.pop() {
        let worst = (i + 1..j)
            .map(|k| (k, off(line[k], line[i], line[j])))
            .max_by(|x, y| x.1.total_cmp(&y.1));
        if let Some((k, _)) = worst.filter(|w| w.1 > stray) {
            keep[k] = true;
            todo.extend([(i, k), (k, j)]);
        }
    }
    let mut kept = keep.into_iter();
    line.iter()
        .copied()
        .filter(|_| kept.next().unwrap_or(false))
        .collect()
}

/// Metres from `p` to the stretch `a` to `b`.
fn off(p: Point, a: Point, b: Point) -> f32 {
    let (d, q) = ([b[0] - a[0], b[1] - a[1]], [p[0] - a[0], p[1] - a[1]]);
    let long = d[0] * d[0] + d[1] * d[1];
    let t = if long == 0.0 {
        0.0
    } else {
        ((q[0] * d[0] + q[1] * d[1]) / long).clamp(0.0, 1.0)
    };
    (q[0] - d[0] * t).hypot(q[1] - d[1] * t)
}

/// The part of `a` to `b` inside the rectangle.
pub fn clip(a: Point, b: Point, min: Point, max: Point) -> Option<(Point, Point)> {
    let (mut from, mut to) = (0.0f32, 1.0f32);
    for i in 0..2 {
        let d = b[i] - a[i];
        if d == 0.0 {
            if a[i] < min[i] || a[i] > max[i] {
                return None;
            }
            continue;
        }
        let (s, t) = ((min[i] - a[i]) / d, (max[i] - a[i]) / d);
        from = from.max(s.min(t));
        to = to.min(s.max(t));
    }
    let at = |t: f32| [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t];
    (from < to).then(|| (at(from), at(to)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        geo::Geo,
        pack::{Class, Road},
    };

    #[test]
    fn a_road_in_pieces_is_one_line_whichever_way_they_run() {
        let piece = |points: &[Point]| Road {
            class: Class::Freeway,
            name: 1,
            points: points.to_vec(),
        };
        let pack = Pack {
            origin: Geo { lat: 0.0, lon: 0.0 },
            names: vec![String::new(), "Katy Freeway".into()],
            roads: vec![
                piece(&[[1000.0, 0.0], [2000.0, 5.0]]),
                piece(&[[1000.0, 0.0], [0.0, 0.0]]),
                piece(&[[2000.0, 5.0], [3000.0, 0.0]]),
                piece(&[[1000.0, 0.0], [1000.0, 900.0]]),
            ],
        };
        let mut lengths: Vec<_> = joined(&pack).iter().map(|l| l.2.len()).collect();
        lengths.sort_unstable();
        assert_eq!(lengths, [2, 4], "the side road stays apart");
        let far = &runs(&pack)[level(0.03)][Class::Freeway as usize];
        assert_eq!(far.len(), 1, "{far:?}");
        assert!((far[0].a[0] - far[0].b[0]).abs() > 2999.0);
    }

    #[test]
    fn only_what_is_inside_is_clipped_out() {
        let clip = |a, b| clip(a, b, [0.0; 2], [10.0; 2]);
        assert_eq!(
            clip([-10.0, 5.0], [20.0, 5.0]),
            Some(([0.0, 5.0], [10.0, 5.0]))
        );
        assert_eq!(clip([-10.0, 11.0], [20.0, 11.0]), None);
        assert_eq!(clip([-5.0, 0.0], [0.0, 20.0]), None);
    }
}
