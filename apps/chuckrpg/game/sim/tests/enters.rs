//! One who comes back where a house has been built since is not shut in by it.

use psx_sim::{Input, Ride, Valley, Zone};

/// The middle and the turn of houses of `HAMLET` in src/valley.ts, one of each kind and some of the newest, and half of how wide and deep each is.
const HOUSES: [([f32; 5], &str); 16] = [
    ([89.55, 216.72, -0.115_1, 29.6, 9.7], "viking_longhouse_a"),
    ([-6.01, 95.02, 2.934_8, 10.5, 5.7], "inn"),
    ([4.37, 82.33, -1.804_7, 3.8, 3.2], "blacksmith_a"),
    (
        [-4.54, 66.81, 1.353_3, 5.0, 14.4],
        "merchants_house_half_timber_a",
    ),
    ([-10.82, 44.92, 1.499_1, 9.9, 13.1], "house_full_timber_a"),
    ([18.08, 93.95, 1.347_3, 3.2, 3.8], "peasant_house_small_a"),
    ([-1.98, 114.07, 4.584_5, 4.9, 3.3], "peasant_house_medium_a"),
    ([19.57, 80.66, 1.338_1, 5.0, 3.2], "peasants_house_medium_b"),
    ([12.16, 117.84, 1.454_2, 6.9, 3.2], "peasants_house_large_a"),
    ([27.75, 65.19, 2.956_2, 7.9, 6.1], "peasants_house_large_b"),
    ([13.98, 133.24, 4.688_1, 4.1, 6.1], "viking_small_house_a"),
    ([-4.15, 130.71, 3.106_2, 4.1, 6.7], "viking_medium_house_a"),
    ([-35.0, 14.0, 0.05, 7.9, 6.1], "peasants_house_large_b"),
    ([-96.0, -653.0, -2.827_4, 4.1, 6.7], "viking_medium_house_a"),
    (
        [-63.0, -690.0, 2.542_9, 5.0, 3.2],
        "peasants_house_medium_b",
    ),
    (
        [-82.0, -692.0, -2.975_8, 6.9, 3.2],
        "peasants_house_large_a",
    ),
];

#[test]
fn nobody_who_comes_in_where_a_house_stands_is_shut_in() {
    let mut zone = Zone::default();
    let mut from = Vec::new();
    for ([x, z, yaw, w, d], house) in HOUSES {
        let (s, c) = yaw.sin_cos();
        for i in 0..6 {
            for j in 0..6 {
                let (u, v) = ((i as f32 / 2.5 - 1.0) * w, (j as f32 / 2.5 - 1.0) * d);
                let id = from.len() as u32 + 1;
                let at = [x + u * c + v * s, 0.0, z - u * s + v * c];
                zone.join(id, at);
                from.push((house, at, zone.state(id).unwrap().foot));
            }
        }
    }
    let mut most = vec![0f32; from.len()];
    let mut ways = vec![0f32; from.len()];
    let mut own = 7u64;
    let mut dice = move || {
        own = own * 16_807 % 2_147_483_647;
        own as f32 / 2_147_483_647.0
    };
    for t in 0..600u32 {
        for id in 1..=from.len() as u32 {
            let way = &mut ways[id as usize - 1];
            if t % 20 == 0 {
                *way = dice() * std::f32::consts::TAU;
            }
            zone.input(
                id,
                Input {
                    seq: t + 1,
                    x: way.sin(),
                    z: way.cos(),
                    jump: t % 40 == 5,
                    ..Input::default()
                },
            );
        }
        zone.step();
        for (i, (_, _, was)) in from.iter().enumerate() {
            let [x, _, z] = zone.state(i as u32 + 1).unwrap().foot;
            most[i] = most[i].max((x - was[0]).hypot(z - was[2]));
        }
    }
    for ((house, at, was), most) in from.iter().zip(most) {
        assert!(
            most > 1.0,
            "{house}: put at {was:?} from {at:?}, went {most} m"
        );
        let moved = (was[0] - at[0]).hypot(was[2] - at[2]);
        assert!(moved < 5.0, "{house}: put {moved} m off {at:?}");
    }
}

#[test]
fn who_was_upstairs_in_the_inn_comes_in_there() {
    let mut zone = Zone::default();
    let at = [1.27, 6.56, 92.84];
    zone.join(1, at);
    for _ in 0..30 {
        zone.step();
    }
    let foot = zone.state(1).unwrap().foot;
    assert!(
        (0..3).all(|k| (foot[k] - at[k]).abs() < 0.2),
        "came in at {foot:?}"
    );
}

/// A place on the upper floor of a house of each kind that has one, and how far that is over the ground floor.
const UPSTAIRS: [([f32; 3], f32, &str); 3] = [
    ([0.88, 6.56, 94.10], 3.6, "inn"),
    ([8.81, 7.54, 70.28], 3.7, "merchants_house_half_timber_a"),
    ([-18.49, 5.96, 50.53], 3.8, "house_full_timber_a"),
];

fn comes_in(at: [f32; 3]) -> [f32; 3] {
    let mut zone = Zone::default();
    zone.join(1, at);
    let first = zone.state(1).unwrap().foot;
    for _ in 0..30 {
        zone.step();
    }
    let then = zone.state(1).unwrap().foot;
    assert!(first[1] - then[1] < 0.1, "fell from {first:?} to {then:?}");
    then
}

#[test]
fn who_was_upstairs_comes_in_there_and_walks_off() {
    for (at, _, house) in UPSTAIRS {
        let came = comes_in(at);
        let near = (0..3).all(|k| (came[k] - at[k]).abs() < 0.2);
        assert!(near, "{house}: came in at {came:?} from {at:?}");
        let gets = (0..8u8).map(|way| {
            let mut zone = Zone::default();
            zone.join(1, at);
            let (x, z) = (f32::from(way) * std::f32::consts::FRAC_PI_4).sin_cos();
            for seq in 1..=30 {
                let input = Input {
                    seq,
                    x,
                    z,
                    ..Input::default()
                };
                zone.input(1, input);
                zone.step();
            }
            let to = zone.state(1).unwrap().foot;
            (to[0] - at[0]).hypot(to[2] - at[2])
        });
        assert!(gets.fold(0.0, f32::max) > 1.5, "{house}: is held");
    }
}

#[test]
fn a_height_without_a_floor_is_the_nearest_floor_below_or_the_ground() {
    for ([x, y, z], up, house) in UPSTAIRS {
        for above in [0.6, 1.5] {
            let came = comes_in([x, y + above, z]);
            assert!((came[1] - y).abs() < 0.1, "{house}: {above} over it");
        }
        for under in [y - up + 1.0, -1e9] {
            let came = comes_in([x, under, z]);
            // There may be something to stand on down there.
            assert!(came[1] < y - 1.5, "{house}: from {under} at {came:?}");
        }
    }
    let [x, _, z] = psx_sim::zone::DOOR;
    let ground = comes_in([x, 0.0, z]);
    for y in [3.0, 15.0, 1e9] {
        assert_eq!(comes_in([x, y, z]), ground);
    }
}

fn rides(seq: u32, foot: [f32; 3]) -> Input {
    Input {
        seq,
        ride: Some(Ride { foot }),
        ..Input::default()
    }
}

/// Has a page say that whoever came in is where the zone put them, which moves nobody.
fn stays_when_told(at: &[[f32; 3]], house: &str) {
    let [mut told, mut left] = [Zone::default(), Zone::default()];
    for (id, &at) in (1..).zip(at) {
        for zone in [&mut told, &mut left] {
            zone.join(id, at);
        }
        told.input(id, rides(1, told.state(id).unwrap().foot));
    }
    for _ in 0..30 {
        told.step();
        left.step();
    }
    for (id, at) in (1..).zip(at) {
        let [a, b] = [&told, &left].map(|zone| zone.state(id).unwrap().foot);
        let near = (0..3).all(|k| (a[k] - b[k]).abs() < 0.1);
        assert!(near, "{house}: from {at:?} at {a:?} and not {b:?}");
    }
}

#[test]
fn who_comes_in_upstairs_is_still_there_when_their_page_says_so() {
    for (at, _, house) in UPSTAIRS {
        stays_when_told(&[at], house);
    }
}

#[test]
fn a_page_puts_nobody_on_a_roof_or_a_wall_or_in_the_air() {
    let land = Valley::baked();
    let over = |[x, y, z]: [f32; 3]| y - land.height(x, z);
    let (mut zone, mut high) = (Zone::default(), 0);
    for ([x, y, z], up, house) in UPSTAIRS {
        for from in [[x, y, z], [x, y - up, z]] {
            // Over the floor and about the house, at the heights of all three.
            for i in 0..11u8 {
                for j in 0..11u8 {
                    let by = |n: u8| f32::from(n) * 2.0 - 10.0;
                    for tall in [1.0, 2.5, 5.0, 10.0, -1.0, 6.56 - y, 7.54 - y, 5.96 - y] {
                        let to = [x + by(i), y + tall, z + by(j)];
                        if land.borne(to, 0.12) {
                            continue;
                        }
                        zone.leave(1);
                        zone.join(1, from);
                        zone.input(1, rides(1, to));
                        zone.step();
                        let foot = zone.state(1).unwrap().foot;
                        high += usize::from(over(to) > 4.0);
                        assert!(
                            over(foot) < 4.01 || land.borne(foot, 0.12),
                            "{house}: put at {foot:?} by {to:?}"
                        );
                    }
                }
            }
        }
    }
    assert!(high > 1000, "{high} of them high up");
}

/// Has everybody in `zone` leap about for so many ticks, each their own way.
fn leaps_about(zone: &mut Zone, many: u32, ticks: u32, mut on: impl FnMut(&Zone, u32)) {
    for t in 0..ticks {
        for id in 1..=many {
            let turn = (id * 7 + t / 20 * 13) as f32 * 2.4;
            let input = Input {
                seq: t + 1,
                x: turn.sin(),
                z: turn.cos(),
                jump: t % 40 == 5,
                ..Input::default()
            };
            zone.input(id, input);
        }
        zone.step();
        on(zone, t);
    }
}

#[test]
fn who_leaves_on_whatever_there_is_to_stand_on_upstairs_comes_back_there_and_gets_off_it() {
    const MANY: u32 = 289;
    let mut raised = 0;
    for ([x, y, z], _, house) in UPSTAIRS {
        let mut zone = Zone::default();
        for id in 1..=MANY {
            // From over whatever stands about there.
            let (i, j) = ((id - 1) / 17, (id - 1) % 17);
            let by = |n: u32| n as f32 * 0.9 - 7.2;
            zone.join(id, [x + by(i), y + 1.3, z + by(j)]);
        }
        let mut left = Vec::new();
        leaps_about(&mut zone, MANY, 400, |zone, t| {
            // Just before a leap: all who are up on something, and some of the rest.
            let some = (1..=MANY).filter(|_| t % 40 == 4 && t > 40);
            let stand = some.filter_map(|id| Some((id, zone.state(id)?)));
            let stand = stand.filter(|(id, s)| {
                s.rise.is_none() && s.foot[1] > y + if id % 9 == 0 { -0.2 } else { 0.3 }
            });
            left.extend(stand.map(|(_, s)| s.foot));
        });
        let up = left.iter().filter(|at| at[1] > y + 0.3).count();
        assert!(up > 0, "{house} has nothing to stand on");
        raised += up;

        let mut zone = Zone::default();
        let many = left.len() as u32;
        for (id, &at) in (1..).zip(&left) {
            zone.join(id, at);
            let came = zone.state(id).unwrap().foot;
            assert!(
                (came[1] - at[1]).abs() < 0.5 && (came[0] - at[0]).hypot(came[2] - at[2]) < 2.0,
                "{house}: came in at {came:?} from {at:?}"
            );
        }
        stays_when_told(&left, house);
        let mut most = vec![0f32; left.len()];
        leaps_about(&mut zone, many, 900, |zone, _| {
            for ((id, at), most) in (1..).zip(&left).zip(&mut most) {
                let [x, _, z] = zone.state(id).unwrap().foot;
                *most = most.max((x - at[0]).hypot(z - at[2]));
            }
        });
        for (at, most) in left.iter().zip(most) {
            assert!(most > 1.2, "{house}: from {at:?} went {most} m");
        }
    }
    assert!(raised > 20, "{raised} on something");
}

/// The leatherworker's rack and bench and the tailor's table, as `TABLES` of src/worktables.ts has them: the middle of each, and half of how wide and deep it is. They all look along x.
const TABLES: [[f32; 4]; 3] = [
    [-4.1, 80.4, 0.68, 0.43],
    [-3.5, 83.0, 0.625, 0.31],
    [-3.5, 88.5, 0.675, 0.33],
];

/// How far a place is out from the sides of a table, less than none within it.
fn off([x, z, w, d]: [f32; 4], at: [f32; 3]) -> f32 {
    ((at[2] - z).abs() - w).max((at[0] - x).abs() - d)
}

#[test]
fn nobody_walks_into_a_work_table_or_comes_in_within_one() {
    let mut zone = Zone::default();
    let mut all = Vec::new();
    for table in TABLES {
        let [x, z, ..] = table;
        for way in 0..16u8 {
            let (s, c) = (f32::from(way) * std::f32::consts::FRAC_PI_8).sin_cos();
            // From without, and from within it.
            for far in [1.7, 0.3, 0.0] {
                let id = all.len() as u32 + 1;
                zone.join(id, [x + s * far, 0.0, z + c * far]);
                let came = zone.state(id).unwrap().foot;
                assert!(off(table, came) > 0.25, "{table:?}: came in at {came:?}");
                let moved = (came[0] - x).hypot(came[2] - z);
                assert!(far > 1.0 || moved < 2.5, "came in at {came:?}");
                all.push((table, [-s, -c]));
            }
        }
    }
    for seq in 1..=45 {
        for (i, &(_, [x, z])) in all.iter().enumerate() {
            let input = Input {
                seq,
                x,
                z,
                ..Input::default()
            };
            zone.input(i as u32 + 1, input);
        }
        zone.step();
        for (i, &(table, _)) in all.iter().enumerate() {
            let foot = zone.state(i as u32 + 1).unwrap().foot;
            assert!(off(table, foot) > 0.25, "{table:?}: got to {foot:?}");
        }
    }
}
