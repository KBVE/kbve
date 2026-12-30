//! Every settlement's ways against the wagon, as the cart rule pulls it: down
//! each street two pass, down each lane one, and round every corner.

use bevy_math::{IVec2, Vec2};

use super::cart::{self, CartId, CartPose, Kind};
use crate::TILE_SIZE;
use crate::estate::Town;
use crate::streets::{Graph, Joins, Way, WayKind, graph};

const T: f32 = TILE_SIZE as f32;

/// Tiles a wagon takes across its wheels.
fn wagon_wide() -> f32 {
    2.0 * Kind::Wagon.bed().2
}

/// Tiles clear across a way at `at`, either side of its line, as far as a
/// wheel can roll.
fn clear(at: Vec2, across: Vec2) -> f32 {
    let side = |dir: Vec2| {
        let mut d = 0.0;
        while d < 12.0 * T && !cart::solid(at + dir * d, None) {
            d += 1.0;
        }
        d
    };
    (side(across) + side(-across)) / T
}

/// A way's middle line, in world units.
fn line(way: &Way) -> Vec<Vec2> {
    way.line
        .points()
        .iter()
        .map(|p| p.as_vec2() * T / 2.0)
        .collect()
}

/// Tiles across a way two wagons pass on: a through road's.
const TWO_WAGONS: u8 = kbve_registry::site::spacing::MAIN_STREET as u8;

/// How many wagons abreast a way is laid for.
fn abreast(way: &Way) -> Option<f32> {
    match way.kind {
        WayKind::Street | WayKind::Bridge if way.wide >= TWO_WAGONS => Some(2.0),
        WayKind::Street | WayKind::Lane | WayKind::Bridge => Some(1.0),
        WayKind::Alley | WayKind::Square => None,
    }
}

/// Where along a way's line, a tile from either end, it is too tight for
/// what it is laid for.
fn pinches(way: &Way) -> Vec<(Vec2, f32)> {
    let Some(abreast) = abreast(way) else {
        return Vec::new();
    };
    let wants = abreast * wagon_wide() + 0.25 * (abreast + 1.0);
    let mut tight = Vec::new();
    for seg in line(way).windows(2) {
        let (a, b) = (seg[0], seg[1]);
        let len = a.distance(b);
        if len < 3.0 * T {
            continue;
        }
        let along = (b - a) / len;
        let mut d = T;
        while d < len - T {
            let at = a + along * d;
            // A flight is stairs, and no wagon takes it.
            if on_a_flight(at, along.perp(), way.wide) {
                d += T;
                continue;
            }
            let room = clear(at, along.perp());
            if room < wants {
                tight.push((at / T, room));
            }
            d += T;
        }
    }
    tight
}

/// Whether a flight stands anywhere across a way `wide` tiles wide at `at`.
fn on_a_flight(at: Vec2, across: Vec2, wide: u8) -> bool {
    let half = (i32::from(wide) + 1) / 2;
    (-half..=half).any(|k| {
        let tile = crate::chunk::world_to_tile(at + across * k as f32 * T);
        crate::height::flight_at(tile).is_some()
    })
}

/// Each way through `node` out to `far` tiles and on, by its direction.
fn outs(graph: &Graph, way: u16, node: Vec2, far: f32) -> Vec<Vec2> {
    let Some((_, way)) = graph.ways.iter().find(|(index, _)| *index == way) else {
        return Vec::new();
    };
    let mut found = Vec::new();
    for seg in line(way).windows(2) {
        let (a, b) = (seg[0], seg[1]);
        let len = a.distance(b);
        if len < T {
            continue;
        }
        let dir = (b - a) / len;
        let along = (node - a).dot(dir);
        if (node - a - dir * along).length() > 2.0 * T || along < -T || along > len + T {
            continue;
        }
        if len - along >= far * T {
            found.push(dir);
        }
        if along >= far * T {
            found.push(-dir);
        }
    }
    found
}

/// Whether a wagon pulled in along `inward` to `node` and out along
/// `outward` gets round, or `None` where it could not stand to start: a way
/// in too short to hold it.
fn turns(node: Vec2, inward: Vec2, outward: Vec2) -> Option<bool> {
    let kind = Kind::Wagon;
    let start = node - inward * IN * T;
    let mut pose = CartPose {
        cart: CartId(0),
        at: start - inward * kind.reach(),
        heading: inward.to_angle(),
        held_by: None,
    };
    if cart::footprint(pose, kind)
        .into_iter()
        .any(|at| cart::solid(at, None))
    {
        return None;
    }
    let path = [(start, node), (node, node + outward * OUT * T)];
    for (from, to) in path {
        let steps = (from.distance(to) / (T / 4.0)).ceil() as usize;
        for k in 1..=steps {
            let hands = from.lerp(to, k as f32 / steps as f32);
            pose = cart::step(pose, hands, kind, |at| cart::solid(at, None));
            if cart::shafts_end(pose, kind).distance(hands) > cart::SLIPS_AT {
                return Some(false);
            }
        }
    }
    Some(true)
}

/// Tiles a turn's puller starts up the way in from the corner.
const IN: f32 = 10.0;
/// Tiles it walks out along the way out.
const OUT: f32 = 12.0;

/// Every turn at every meeting of two wagon ways that does not get round.
fn stuck_turns(graph: &Graph) -> Vec<(IVec2, u16, u16)> {
    let wagons = |way: u16| {
        graph
            .ways
            .iter()
            .find(|(index, _)| *index == way)
            .is_some_and(|(_, way)| abreast(way).is_some())
    };
    // A whole wagon behind its puller is on the way in, not past its end.
    let behind = IN + Kind::Wagon.reach() / T;
    let mut stuck = Vec::new();
    for node in &graph.nodes {
        let Joins::Meet(a, b) = node.joins else {
            continue;
        };
        if !wagons(a) || !wagons(b) {
            continue;
        }
        let at = node.at();
        for (from, to) in [(a, b), (b, a)] {
            for back in outs(graph, from, at, behind) {
                // A wagon is not turned back on its own shafts.
                for out in outs(graph, to, at, OUT)
                    .into_iter()
                    .filter(|out| out.dot(back) < 0.5)
                {
                    match turns(at, -back, out) {
                        Some(true) => {}
                        Some(false) => stuck.push((node.tile, from, to)),
                        None => {}
                    }
                }
            }
        }
    }
    stuck
}

/// Every way of `town` too tight anywhere for what it is laid for, and every
/// corner a wagon cannot be pulled round.
fn faults(town: Town) -> (Vec<String>, Vec<(IVec2, u16, u16)>) {
    let graph = graph(town);
    let tight = graph
        .ways
        .iter()
        .filter_map(|(index, way)| {
            let pinched = pinches(way);
            let (at, room) = pinched.iter().min_by(|x, y| x.1.total_cmp(&y.1))?;
            Some(format!(
                "way {index} {:?} {} wide {:?}: {} tiles tight, least {room:.1} at {at}",
                way.kind,
                way.wide,
                way.name.map(|name| name.as_str().to_string()),
                pinched.len(),
            ))
        })
        .collect();
    let what = |way: u16| {
        graph
            .ways
            .iter()
            .find(|(index, _)| *index == way)
            .map(|(_, way)| {
                format!(
                    "{:?} {} {:?}",
                    way.kind,
                    way.wide,
                    way.name.map(|n| n.as_str().to_string())
                )
            })
            .unwrap_or_default()
    };
    let stuck = stuck_turns(&graph)
        .into_iter()
        .inspect(|(tile, from, to)| println!("TURN at {tile}: {} -> {}", what(*from), what(*to)))
        .collect();
    (tight, stuck)
}

fn generated_towns() -> Vec<(String, Town)> {
    let mut by_tier = std::collections::HashMap::<String, usize>::new();
    let mut found = Vec::new();
    for site in crate::settle_gen::sites_near(IVec2::ZERO, 6) {
        let tier = format!("{:?}", site.tier);
        let n = by_tier.entry(tier.clone()).or_default();
        let region = crate::settle::region_of(site.centre);
        if *n >= 2 || crate::generated::place(region).is_none() {
            continue;
        }
        *n += 1;
        found.push((format!("{tier} at {region}"), Town::Region(region)));
    }
    found
}

#[test]
fn a_wagon_is_pulled_down_every_way_and_round_every_corner_of_a_generated_place() {
    let mut bad = Vec::new();
    for (name, town) in generated_towns() {
        let (tight, stuck) = faults(town);
        for fault in tight {
            bad.push(format!("{name}: {fault}"));
        }
        for (tile, from, to) in stuck {
            bad.push(format!(
                "{name}: stuck turning from way {from} onto {to} at {tile}"
            ));
        }
    }
    for line in &bad {
        println!("{line}");
    }
    assert!(bad.is_empty(), "{} faults", bad.len());
}

#[test]
fn a_wagon_is_pulled_down_every_way_and_round_every_corner_of_a_baked_place() {
    let mut bad = Vec::new();
    for row in crate::settlement::settlements() {
        if row.grounds.is_empty() {
            continue;
        }
        let (tight, stuck) = faults(Town::Row(row.id));
        for fault in tight {
            bad.push(format!("{}: {fault}", row.name));
        }
        for (tile, from, to) in stuck {
            bad.push(format!(
                "{}: stuck turning from way {from} onto {to} at {tile}",
                row.name
            ));
        }
    }
    for line in &bad {
        println!("{line}");
    }
    assert!(bad.is_empty(), "{} faults", bad.len());
}

#[test]
fn the_widths_are_the_wagons() {
    use kbve_registry::site::spacing::{LANE, MAIN_STREET};
    let wagon = wagon_wide();
    assert!(LANE as f32 >= wagon + 0.5, "a lane takes a wagon");
    assert!(
        MAIN_STREET as f32 >= 2.0 * wagon + 0.75,
        "two wagons pass on a main street"
    );
}
