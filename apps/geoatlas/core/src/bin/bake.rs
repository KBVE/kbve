//! An OpenStreetMap extract to the two files the app ships, for the box below.
//!
//! `cargo run --release -p geoatlas-core --features bake --bin bake -- <extract.osm.pbf> <map dir>`

use std::{
    collections::{HashMap, HashSet},
    error::Error,
    path::Path,
};

use geoatlas_core::{
    geo::{Geo, Plane},
    land::{self, Area, Kind, clipped, surface},
    pack::{Class, Pack, Road, simplify},
};
use osmpbf::{Element, ElementReader, RelMemberType};

const DOWNTOWN: Geo = Geo {
    lat: 29.7604,
    lon: -95.3698,
};
/// Conroe to Galveston, Rosenberg to past Baytown.
const SOUTH_WEST: [f64; 2] = [-95.95, 29.2];
const NORTH_EAST: [f64; 2] = [-94.65, 30.4];
/// Water and green from this size on show from far out.
const LARGE_M2: f32 = 80_000.0;

type Place = [f64; 2];
type Places = HashMap<i64, Place>;

struct Way {
    id: i64,
    tags: Tags,
    refs: Vec<i64>,
}

#[derive(Default)]
struct Tags {
    class: Option<Class>,
    name: Option<String>,
    kind: Option<Kind>,
    coast: bool,
}

struct Relation {
    kind: Kind,
    /// Way, and whether it is a hole's.
    ways: Vec<(i64, bool)>,
}

fn in_box(p: Place) -> bool {
    (0..2).all(|i| p[i] >= SOUTH_WEST[i] && p[i] <= NORTH_EAST[i])
}

fn read<'a>(tags: impl Iterator<Item = (&'a str, &'a str)>) -> Tags {
    let mut out = Tags::default();
    let (mut name, mut number, mut minor, mut area) = (None, None, false, false);
    let mut dry = false;
    for (k, v) in tags {
        let kind = match (k, v) {
            ("highway", v) => {
                out.class = Class::of_highway(v);
                None
            }
            ("name", v) => {
                name = Some(v.to_owned());
                None
            }
            ("ref", v) => {
                number = Some(v.to_owned());
                None
            }
            ("service", v) => {
                minor = matches!(v, "driveway" | "parking_aisle" | "drive-through");
                None
            }
            ("area", "yes") => {
                area = true;
                None
            }
            ("intermittent" | "seasonal", "yes") | ("basin", _) | ("water", "basin") => {
                dry = true;
                None
            }
            ("natural", "coastline") => {
                out.coast = true;
                None
            }
            ("building", v) if v != "no" => Some(Kind::Building),
            ("natural", "water") | ("waterway", "riverbank") => Some(Kind::Water),
            ("landuse", "reservoir") => Some(Kind::Water),
            ("landuse", "basin") => Some(Kind::Green),
            ("leisure", "park" | "golf_course" | "nature_reserve")
            | ("landuse", "cemetery" | "forest" | "recreation_ground")
            | ("natural", "wood") => Some(Kind::Green),
            ("aeroway", "aerodrome")
            | ("amenity", "school" | "university" | "college" | "hospital") => Some(Kind::Grounds),
            _ => None,
        };
        // A hospital's own building is a building; a lake in a park is water.
        out.kind = match (out.kind, kind) {
            (Some(Kind::Building), _) | (_, Some(Kind::Building)) => Some(Kind::Building),
            (Some(Kind::Water), _) | (_, Some(Kind::Water)) => Some(Kind::Water),
            (old, new) => old.or(new),
        };
    }
    if area || (minor && out.class == Some(Class::Lane)) {
        out.class = None;
    }
    // Houston's flood basins hold water for a few days a year.
    if dry && out.kind == Some(Kind::Water) {
        out.kind = Some(Kind::Green);
    }
    out.name = name.or(number);
    out
}

fn gather<T: Send>(
    from: &Path,
    pick: impl Fn(Element<'_>) -> Option<T> + Sync + Send,
) -> Result<Vec<T>, osmpbf::Error> {
    ElementReader::from_path(from)?.par_map_reduce(
        |e| pick(e).into_iter().collect(),
        Vec::new,
        |mut a: Vec<T>, mut b| {
            if a.len() < b.len() {
                std::mem::swap(&mut a, &mut b);
            }
            a.append(&mut b);
            a
        },
    )
}

fn places(
    from: &Path,
    want: impl Fn(i64, Place) -> bool + Sync + Send,
) -> Result<Places, osmpbf::Error> {
    let found = gather(from, |e| {
        let (id, p) = match e {
            Element::Node(n) => (n.id(), [n.lon(), n.lat()]),
            Element::DenseNode(n) => (n.id(), [n.lon(), n.lat()]),
            _ => return None,
        };
        want(id, p).then_some((id, p))
    })?;
    Ok(found.into_iter().collect())
}

/// Ways end to end, as chains of nodes. Direction is kept when `turn` is false.
fn chains(mut left: Vec<Vec<i64>>, turn: bool) -> Vec<Vec<i64>> {
    let mut out = Vec::new();
    while let Some(mut line) = left.pop() {
        while line.first() != line.last() {
            let (first, last) = (line[0], line[line.len() - 1]);
            let next = left.iter().position(|w| {
                let (a, b) = (w[0], w[w.len() - 1]);
                a == last || b == first || (turn && (b == last || a == first))
            });
            let Some(i) = next else { break };
            let mut w = left.swap_remove(i);
            if turn && w[0] != last && w[w.len() - 1] != first {
                w.reverse();
            }
            if w[0] == last {
                line.extend(&w[1..]);
            } else {
                w.extend(&line[1..]);
                line = w;
            }
        }
        out.push(line);
    }
    out
}

fn holds(ring: &[[f32; 2]], p: [f32; 2]) -> bool {
    let next = ring.iter().cycle().skip(1);
    ring.iter().zip(next).fold(false, |inside, (a, b)| {
        let crosses = (a[1] > p[1]) != (b[1] > p[1])
            && p[0] < (b[0] - a[0]) * (p[1] - a[1]) / (b[1] - a[1]) + a[0];
        inside != crosses
    })
}

/// Each outer ring with the holes that lie in it.
fn nested(kind: Kind, outer: Vec<Vec<[f32; 2]>>, inner: Vec<Vec<[f32; 2]>>) -> Vec<Area> {
    let mut out: Vec<Area> = outer
        .into_iter()
        .map(|r| Area {
            kind,
            rings: vec![r],
        })
        .collect();
    for hole in inner {
        if let Some(a) = out.iter_mut().find(|a| holds(&a.rings[0], hole[0])) {
            a.rings.push(hole);
        }
    }
    out
}

/// How far along the box's border a point on it is, clockwise from the south-west.
fn along(p: Place) -> f64 {
    let t = [0, 1].map(|i| (p[i] - SOUTH_WEST[i]) / (NORTH_EAST[i] - SOUTH_WEST[i]));
    let near = |v: f64| v.abs() < 1e-9;
    if near(t[0]) {
        t[1]
    } else if near(t[1] - 1.0) {
        1.0 + t[0]
    } else if near(t[0] - 1.0) {
        2.0 + (1.0 - t[1])
    } else {
        3.0 + (1.0 - t[0])
    }
}

/// The sea in the box. A coastline has the water on its right.
fn sea(coast: Vec<Vec<Place>>) -> (Vec<Vec<Place>>, Vec<Vec<Place>>) {
    let (mut water, mut islands, mut open) = (Vec::new(), Vec::new(), Vec::new());
    for mut line in coast {
        if line.iter().all(|p| in_box(*p)) && line.first() == line.last() {
            let next = line.iter().skip(1);
            let turn: f64 = line
                .iter()
                .zip(next)
                .map(|(a, b)| (b[0] - a[0]) * (b[1] + a[1]))
                .sum();
            if turn > 0.0 { &mut water } else { &mut islands }.push(line);
            continue;
        }
        // An island cut by the box: start outside, or its first piece is in two.
        if line.first() == line.last()
            && let Some(i) = line.iter().position(|p| !in_box(*p))
        {
            line.pop();
            line.rotate_left(i);
            line.push(line[0]);
        }
        let mut piece: Vec<Place> = Vec::new();
        for w in line.windows(2) {
            let (a, b) = (w[0], w[1]);
            let (mut from, mut to) = (0.0f64, 1.0f64);
            for i in 0..2 {
                let d = b[i] - a[i];
                let (s, t) = ((SOUTH_WEST[i] - a[i]) / d, (NORTH_EAST[i] - a[i]) / d);
                if d != 0.0 {
                    from = from.max(s.min(t));
                    to = to.min(s.max(t));
                } else if a[i] < SOUTH_WEST[i] || a[i] > NORTH_EAST[i] {
                    to = -1.0;
                }
            }
            if from >= to {
                continue;
            }
            let at = |t: f64| [0, 1].map(|i| a[i] + (b[i] - a[i]) * t);
            if piece.is_empty() {
                piece.push(at(from));
            }
            piece.push(at(to));
            if to < 1.0 {
                open.push(std::mem::take(&mut piece));
            }
        }
        if !piece.is_empty() {
            open.push(piece);
        }
    }
    // One that starts or ends inside is a coast the extract does not have whole.
    let edge = |p: Place| {
        (0..2).any(|i| {
            (p[i] - SOUTH_WEST[i])
                .abs()
                .min((p[i] - NORTH_EAST[i]).abs())
                < 1e-9
        })
    };
    let whole = open.len();
    open.retain(|l| edge(l[0]) && edge(l[l.len() - 1]));
    println!(
        "coast: {whole} pieces cross the box, {} of them whole",
        open.len()
    );
    let corners = [
        [SOUTH_WEST[0], NORTH_EAST[1]],
        NORTH_EAST,
        [NORTH_EAST[0], SOUTH_WEST[1]],
        SOUTH_WEST,
    ];
    let ahead = |from: f64, to: f64| (to - from).rem_euclid(4.0);
    while let Some(mut ring) = open.pop() {
        loop {
            let end = along(ring[ring.len() - 1]);
            let next = open
                .iter()
                .enumerate()
                .map(|(i, l)| (ahead(end, along(l[0])), i))
                .min_by(|a, b| a.0.total_cmp(&b.0));
            let home = ahead(end, along(ring[0]));
            let step = next.filter(|n| n.0 < home);
            let until = step.map_or(home, |n| n.0);
            let mut turns: Vec<(f64, Place)> = corners
                .iter()
                .enumerate()
                .map(|(i, c)| (ahead(end, i as f64 + 1.0), *c))
                .filter(|t| t.0 < until)
                .collect();
            turns.sort_by(|a, b| a.0.total_cmp(&b.0));
            ring.extend(turns.into_iter().map(|t| t.1));
            let Some((_, i)) = step else { break };
            ring.extend(open.swap_remove(i));
        }
        water.push(ring);
    }
    (water, islands)
}

fn main() -> Result<(), Box<dyn Error>> {
    let mut args = std::env::args().skip(1);
    let (Some(from), Some(to)) = (args.next(), args.next()) else {
        return Err("usage: bake <extract.osm.pbf> <map dir>".into());
    };
    let (from, to) = (Path::new(&from), Path::new(&to));

    let mut at = places(from, |_, p| in_box(p))?;
    println!("{} nodes in the box", at.len());
    let relations = gather(from, |e| {
        let Element::Relation(r) = e else { return None };
        if !r.tags().any(|t| t == ("type", "multipolygon")) {
            return None;
        }
        let kind = read(r.tags()).kind?;
        let ways = r
            .members()
            .filter(|m| m.member_type == RelMemberType::Way)
            .map(|m| (m.member_id, m.role().is_ok_and(|r| r == "inner")))
            .collect();
        Some(Relation { kind, ways })
    })?;
    let members: HashSet<i64> = relations
        .iter()
        .flat_map(|r| &r.ways)
        .map(|w| w.0)
        .collect();
    let ways = gather(from, |e| {
        let Element::Way(w) = e else { return None };
        let tags = read(w.tags());
        let member = members.contains(&w.id());
        if !member && tags.class.is_none() && tags.kind.is_none() && !tags.coast {
            return None;
        }
        let refs: Vec<i64> = w.refs().collect();
        (refs.len() > 1 && (member || refs.iter().any(|n| at.contains_key(n)))).then_some(Way {
            id: w.id(),
            tags,
            refs,
        })
    })?;
    let near = |w: &Way| w.refs.iter().any(|n| at.contains_key(n));
    let near_ids: HashSet<i64> = ways.iter().filter(|w| near(w)).map(|w| w.id).collect();
    let relations: Vec<Relation> = relations
        .into_iter()
        .filter(|r| r.ways.iter().any(|w| near_ids.contains(&w.0)))
        .collect();
    let members: HashSet<i64> = relations
        .iter()
        .flat_map(|r| &r.ways)
        .map(|w| w.0)
        .collect();
    let mut ways: Vec<Way> = ways
        .into_iter()
        .filter(|w| near_ids.contains(&w.id) || members.contains(&w.id))
        .collect();
    ways.sort_unstable_by_key(|w| w.id);
    let missing: HashSet<i64> = ways
        .iter()
        .flat_map(|w| &w.refs)
        .filter(|n| !at.contains_key(n))
        .copied()
        .collect();
    at.extend(places(from, |id, _| missing.contains(&id))?);
    println!("{} ways, {} relations", ways.len(), relations.len());

    let plane = Plane { origin: DOWNTOWN };
    let flat = |p: &Place| {
        plane.flat(Geo {
            lat: p[1],
            lon: p[0],
        })
    };
    let line =
        |refs: &[i64]| -> Vec<Place> { refs.iter().filter_map(|n| at.get(n)).copied().collect() };
    // None for a ring that is open, or that the extract does not have whole.
    let ring = |refs: &[i64]| -> Option<Vec<[f32; 2]>> {
        let whole = refs.len() > 3
            && refs.first() == refs.last()
            && refs.iter().all(|n| at.contains_key(n));
        whole.then(|| line(&refs[1..]).iter().map(flat).collect())
    };

    let mut names = vec![String::new()];
    let mut ids = HashMap::new();
    let mut roads = Vec::new();
    let mut areas = Vec::new();
    for w in &ways {
        if let Some(class) = w.tags.class
            && near_ids.contains(&w.id)
        {
            let name = w.tags.name.as_ref().map_or(0, |n| {
                *ids.entry(n.clone()).or_insert_with(|| {
                    names.push(n.clone());
                    (names.len() - 1) as u32
                })
            });
            let points: Vec<_> = line(&w.refs).iter().map(flat).collect();
            roads.push(Road {
                class,
                name,
                points: simplify(&points, 1.0),
            });
        }
        if let Some(kind) = w.tags.kind
            && let Some(r) = ring(&w.refs)
        {
            areas.push(Area {
                kind,
                rings: vec![r],
            });
        }
    }
    let by_id: HashMap<i64, &Way> = ways.iter().map(|w| (w.id, w)).collect();
    for r in &relations {
        let [outer, inner] = [false, true].map(|hole| {
            let of = r.ways.iter().filter(|w| w.1 == hole);
            let parts = of
                .filter_map(|w| Some(by_id.get(&w.0)?.refs.clone()))
                .collect();
            chains(parts, true).iter().filter_map(|c| ring(c)).collect()
        });
        areas.extend(nested(r.kind, outer, inner));
    }
    let coast = ways.iter().filter(|w| w.tags.coast);
    let coast = chains(coast.map(|w| w.refs.clone()).collect(), false);
    let (water, islands) = sea(coast.iter().map(|c| line(c)).collect());
    let [water, islands] =
        [water, islands].map(|rs| rs.iter().map(|r| r.iter().map(flat).collect()).collect());
    areas.extend(nested(Kind::Water, water, islands));

    let corner = |p: Place| {
        plane.flat(Geo {
            lat: p[1],
            lon: p[0],
        })
    };
    let [west, south] = corner(SOUTH_WEST);
    let [east, north] = corner(NORTH_EAST);
    for a in &mut areas {
        let out = |p: &[f32; 2]| p[0] < west || p[0] > east || p[1] < north || p[1] > south;
        if a.rings[0].iter().any(out) {
            for r in &mut a.rings {
                *r = clipped(r, [west, north], [east, south]);
            }
        }
    }
    areas.retain(|a| a.rings[0].len() > 2);
    for a in &mut areas {
        let size = surface(&a.rings[0]).abs();
        a.kind = match a.kind {
            Kind::Water if size < LARGE_M2 => Kind::Pond,
            Kind::Green if size < LARGE_M2 => Kind::Grove,
            k => k,
        };
    }
    areas.retain(|a| surface(&a.rings[0]).abs() > 20.0);
    for kind in Kind::ALL {
        println!(
            "{kind:?}: {}",
            areas.iter().filter(|a| a.kind == kind).count()
        );
    }
    for class in Class::ALL {
        println!(
            "{class:?}: {}",
            roads.iter().filter(|r| r.class == class).count()
        );
    }
    let pack = Pack {
        origin: DOWNTOWN,
        names,
        roads,
    };
    for (file, bytes) in [
        ("houston.pack", pack.encode()),
        ("houston.land", land::encode(&areas)),
    ] {
        println!("{file}: {} bytes", bytes.len());
        std::fs::write(to.join(file), bytes)?;
    }
    Ok(())
}
