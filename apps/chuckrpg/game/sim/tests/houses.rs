//! Whoever was in a house comes in within it, not under its floor, and walks out from there.

use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicUsize, Ordering};

use psx_sim::{Input, Valley, Zone};

const STEADS: &str = include_str!("../src/steads.txt");
/// How near each other two places are one, how far off the next is looked for in ticks, and in how many ways.
const CELL: f32 = 0.2;
const TICKS: u32 = 3;
const WAYS: usize = 8;
/// How high feet step, metres.
const STEP: f32 = 0.45;

struct House {
    at: [f32; 2],
    yaw: f32,
    wide: [f32; 2],
    floor: f32,
    hollow: bool,
}

impl House {
    fn all() -> Vec<Self> {
        let land = Valley::baked();
        let house = |line: &str| {
            let v: Vec<f32> = line.split(' ').map(|v| v.parse().unwrap()).collect();
            let hollow = v[5] - land.height(v[0], v[1]) > 1.0;
            Self {
                at: [v[0], v[1]],
                yaw: v[2],
                wide: [v[3], v[4]],
                floor: v[5],
                hollow,
            }
        };
        STEADS.lines().map(house).collect()
    }

    fn world(&self, [u, v]: [f32; 2], y: f32) -> [f32; 3] {
        let (s, c) = self.yaw.sin_cos();
        [self.at[0] + u * c + v * s, y, self.at[1] - u * s + v * c]
    }

    fn own(&self, [x, _, z]: [f32; 3]) -> [f32; 2] {
        let (s, c) = self.yaw.sin_cos();
        let (dx, dz) = (x - self.at[0], z - self.at[1]);
        [dx * c - dz * s, dx * s + dz * c]
    }

    fn holds(&self, foot: [f32; 3], by: f32) -> bool {
        let [u, v] = self.own(foot);
        u.abs() <= self.wide[0] / 2.0 + by && v.abs() <= self.wide[1] / 2.0 + by
    }

    fn sunk(&self, foot: [f32; 3]) -> bool {
        self.holds(foot, 0.0) && foot[1] < self.floor - STEP
    }

    fn spots(&self) -> Vec<[f32; 2]> {
        // Close by each other where there is room under the floor.
        let apart = if self.hollow {
            0.4
        } else {
            (self.wide[0] * self.wide[1] / 150.0).sqrt()
        };
        let along = |wide: f32| {
            (0..(wide / apart) as i32).map(move |i| i as f32 * apart + 0.1 - wide / 2.0)
        };
        along(self.wide[0])
            .flat_map(|u| along(self.wide[1]).map(move |v| [u, v]))
            .collect()
    }
}

fn comes(zone: &mut Zone, at: [f32; 3]) -> [f32; 3] {
    zone.join(1, at);
    let foot = zone.state(1).unwrap().foot;
    zone.leave(1);
    foot
}

type Key = [i32; 3];
fn key(foot: [f32; 3]) -> Key {
    foot.map(|v| (v / CELL).floor() as i32)
}

/// Which of those places one walks out from under a house from, without a leap: up to its floor or out of it.
fn out(zone: &mut Zone, house: &House, from: &[[f32; 3]]) -> Vec<bool> {
    let mut places: HashMap<Key, [f32; 3]> = HashMap::new();
    let mut back: HashMap<Key, Vec<Key>> = HashMap::new();
    let mut next: Vec<Key> = vec![];
    for &foot in from {
        if places.insert(key(foot), foot).is_none() {
            next.push(key(foot));
        }
    }
    let mut free: Vec<Key> = vec![];
    while !next.is_empty() {
        let mut ids = vec![];
        for some in std::mem::take(&mut next) {
            if !house.sunk(places[&some]) {
                free.push(some);
                continue;
            }
            for way in 0..WAYS {
                let id = ids.len() as u32 + 1;
                zone.join_unsought(id, places[&some], places[&some]);
                ids.push((some, way as f32 * std::f32::consts::TAU / WAYS as f32));
            }
        }
        for seq in 1..=TICKS {
            for (i, (_, way)) in ids.iter().enumerate() {
                let input = Input {
                    seq,
                    x: way.sin(),
                    z: way.cos(),
                    ..Input::default()
                };
                zone.input(i as u32 + 1, input);
            }
            zone.step();
            for (i, (some, _)) in ids.iter().enumerate() {
                let foot = zone.state(i as u32 + 1).unwrap().foot;
                let to = key(foot);
                if places.insert(to, foot).is_none() {
                    next.push(to);
                }
                back.entry(to).or_default().push(*some);
            }
        }
        for id in 1..=ids.len() as u32 {
            zone.leave(id);
        }
    }
    let mut gets: HashSet<Key> = free.iter().copied().collect();
    while let Some(some) = free.pop() {
        for &was in back.get(&some).into_iter().flatten() {
            if gets.insert(was) {
                free.push(was);
            }
        }
    }
    from.iter().map(|&foot| gets.contains(&key(foot))).collect()
}

#[test]
fn whoever_was_in_a_house_comes_in_within_it_and_walks_out_from_under_its_floor() {
    let houses = House::all();
    // As a save without a height has it, one from the strip under the merchants' floor, one from the floor and one from upstairs.
    let ups = [f32::MIN, -1.11, 0.0, 3.5];
    let asked: Vec<_> = (0..houses.len())
        .flat_map(|i| ups.map(|up| (i, up)))
        .collect();
    // Shared out one at a time: some take far longer than others.
    let next = AtomicUsize::new(0);
    let hands = std::thread::available_parallelism().map_or(1, usize::from);
    let wrong: Vec<String> = std::thread::scope(|scope| {
        let hands: Vec<_> = (0..hands.min(asked.len()))
            .map(|_| scope.spawn(|| shut_in(&houses, &asked, &next)))
            .collect();
        hands
            .into_iter()
            .flat_map(|hand| hand.join().unwrap_or_else(|e| std::panic::resume_unwind(e)))
            .collect()
    });
    assert!(
        wrong.is_empty(),
        "{} {:#?}",
        wrong.len(),
        &wrong[..wrong.len().min(40)]
    );
}

fn shut_in(houses: &[House], asked: &[(usize, f32)], next: &AtomicUsize) -> Vec<String> {
    let (land, mut zone) = (Valley::baked(), Zone::default());
    let mut wrong = vec![];
    while let Some(&(i, up)) = asked.get(next.fetch_add(1, Ordering::Relaxed)) {
        let house = &houses[i];
        let at = |spot| house.world(spot, house.floor + up);
        let asked: Vec<_> = house.spots().into_iter().map(at).collect();
        let ends: Vec<_> = asked.iter().map(|&at| comes(&mut zone, at)).collect();
        let gets = out(&mut zone, house, &ends);
        for ((&at, &end), gets) in asked.iter().zip(&ends).zip(gets) {
            let within = land.borne([at[0], house.floor, at[2]], 0.0);
            if !gets || within && !house.holds(end, 0.0) {
                let ([u, v], [a, b]) = (house.own(at), house.own(end));
                let high = end[1] - house.floor;
                wrong.push(format!(
                        "house {i}: {u:.1},{v:.1} up {up:.1} to {a:.2},{b:.2} up {high:.2}, gets out: {gets}"
                    ));
            }
        }
    }
    wrong
}

/// Each line is where one was and where `entered` of `src/entered.ts` has them begin.
#[test]
fn the_zone_and_the_page_have_whoever_was_in_the_merchants_house_at_the_same_places() {
    let (houses, mut zone) = (House::all(), Zone::default());
    let mut wrong = vec![];
    for line in include_str!("begun.txt").lines() {
        let v: Vec<f32> = line.split(' ').map(|v| v.parse().unwrap()).collect();
        let (at, page) = ([v[0], v[1], v[2]], [v[3], v[4], v[5]]);
        let house = houses.iter().find(|h| h.holds(at, 0.0)).unwrap();
        let (own, asked) = (comes(&mut zone, at), comes(&mut zone, page));
        let far = (asked[0] - page[0]).hypot(asked[2] - page[2]);
        // One who was within a post may come in on its other side, in the open.
        let same = !house.holds(own, 0.0) || house.sunk(own) == house.sunk(page);
        if !same || house.sunk(asked) != house.sunk(page) || far > 2.0 {
            let tell = |p: [f32; 3]| {
                let [u, v] = house.own(p);
                format!("{u:.2},{v:.2} up {:.2}", p[1] - house.floor)
            };
            let [was, page, own, asked] = [at, page, own, asked].map(tell);
            wrong.push(format!(
                "{was}: page {page}, zone {own}, asked for the page's {asked}"
            ));
        }
    }
    assert!(wrong.is_empty(), "{} {wrong:#?}", wrong.len());
}

/// On furniture and between it only a leap leads out; the last four are as pages ask for them, the two of those in the inn within something. Each is a place and how far off it one may come in.
const LEAPT: [[f32; 4]; 8] = [
    [98.104, 60.484, 220.269, 0.0],
    [-10.31, 2.943, 94.837, 0.0],
    [-10.31, 3.281, 94.837, 0.0],
    [-5.745, 2.12, 46.182, 0.0],
    [80.27, 59.284, 218.662, 0.0],
    [83.9, 59.684, 222.102, 0.0],
    [-10.127, 3.343, 95.182, 1.0],
    [2.028, 6.543, 95.686, 0.52],
];

#[test]
fn whoever_is_where_only_a_leap_leads_out_stays_there() {
    let mut zone = Zone::default();
    let moved = LEAPT.iter().filter_map(|&[x, y, z, far]| {
        let foot = comes(&mut zone, [x, y, z]);
        let off = (foot[0] - x).hypot(foot[2] - z);
        (off > far + 0.02).then(|| format!("{x} {y} {z}: {off} m off, {foot:?}"))
    });
    let moved: Vec<_> = moved.collect();
    assert!(moved.is_empty(), "{} {moved:#?}", moved.len());
}

/// Saves from between the two sheets of the merchants' outer wall, which one could leap into; the third is from the slit by its side door. Then two from on top of a wall of its ground floor, and three from the slot at its end that only the right leap led out of.
const WALLED: [[f32; 3]; 8] = [
    [4.7, 3.84, 73.6],
    [-16.8, 4.939, 59.6],
    [-14.75, 2.85, 69.31],
    [1.911, 5.0, 72.849],
    [-18.757, 5.0, 66.739],
    [-18.422, 3.8, 64.764],
    [-18.28, 4.2, 64.41],
    [-18.3, 4.2, 64.48],
];

#[test]
fn whoever_was_where_a_wall_is_now_comes_in_beside_it_and_walks_off() {
    let mut zone = Zone::default();
    for at in WALLED {
        let begun = comes(&mut zone, at);
        let far = |foot: [f32; 3], from: [f32; 3]| (foot[0] - from[0]).hypot(foot[2] - from[2]);
        assert!((0.2..4.0).contains(&far(begun, at)), "{at:?} to {begun:?}");
        let walks = (0..16).any(|way| {
            let (x, z) = (way as f32 * std::f32::consts::TAU / 16.0).sin_cos();
            zone.join_unsought(1, begun, begun);
            for seq in 1..=30 {
                zone.input(
                    1,
                    Input {
                        seq,
                        x,
                        z,
                        ..Input::default()
                    },
                );
                zone.step();
            }
            let foot = zone.state(1).unwrap().foot;
            zone.leave(1);
            far(foot, begun) > 1.0
        });
        assert!(walks, "{at:?} is held at {begun:?}");
    }
}
