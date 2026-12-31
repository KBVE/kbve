//! Whoever leaps about on what is in the inn, or by the merchants' end wall, gets away from it again.

use psx_sim::{Input, Zone};

/// The village inn's place, turn and floor, as `HAMLET` of src/valley.ts has it.
const INN: [f32; 4] = [-6.048_477, 95.219_27, 2.934_849, 2.942_853_8];
const MERCHANTS: [f32; 4] = [-4.537, 66.813, 1.353, 3.8];
const MANY: u32 = 200;
const TICKS: u32 = 3600;
/// Nobody goes about for this long and gets no further than that, ticks and metres.
const LONG: u32 = 1200;
const FAR: f32 = 1.2;

fn dice(mut own: u64) -> impl FnMut() -> f32 {
    move || {
        own = own * 16_807 % 2_147_483_647;
        own as f32 / 2_147_483_647.0
    }
}

/// Has `many` leap about a house `from` where each begins, and tells where each was held.
fn held(
    [x, z, yaw, floor]: [f32; 4],
    many: u32,
    seed: u64,
    from: impl Fn(u32) -> [f32; 3],
) -> Vec<String> {
    let (s, c) = yaw.sin_cos();
    let mut dice = dice(seed);
    let mut zone = Zone::default();
    for id in 1..=many {
        zone.join(id, from(id));
    }
    let mut ways = vec![0f32; many as usize];
    let mut last = vec![([0f32; 3], 0f32); many as usize];
    for t in 0..TICKS {
        for id in 1..=many {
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
        for (id, (from, most)) in (1..).zip(&mut last) {
            let foot = zone.state(id).unwrap().foot;
            if t < TICKS - LONG {
                *from = foot;
            }
            *most = most.max((foot[0] - from[0]).hypot(foot[2] - from[2]));
        }
    }
    last.into_iter()
        .filter(|(_, most)| *most < FAR)
        .map(|([fx, fy, fz], most)| {
            let (dx, dz) = (fx - x, fz - z);
            let (u, v) = (dx * c - dz * s, dx * s + dz * c);
            format!(
                "{fx},{fy},{fz}, in the plan {u:.2},{v:.2} up {:.2}, went {most:.2} m",
                fy - floor
            )
        })
        .collect()
}

#[test]
fn nobody_who_leaps_about_the_inn_is_held_there() {
    let all: Vec<_> = (1..=4)
        .map(|seed| {
            std::thread::spawn(move || held(INN, MANY / 4, seed * 7, |_| [-7.36, 4.2, 91.24]))
        })
        .collect();
    let held: Vec<_> = all.into_iter().flat_map(|t| t.join().unwrap()).collect();
    assert!(held.is_empty(), "{} of {MANY}: {held:#?}", held.len());
}

#[test]
fn nobody_about_the_notch_in_its_end_wall_is_held_there() {
    let held = held(INN, 49, 7, |id| {
        let (i, j) = ((id - 1) / 7, (id - 1) % 7);
        [
            -14.94 + (i as f32 - 3.0) * 0.13,
            2.91,
            88.6 + (j as f32 - 3.0) * 0.21,
        ]
    });
    assert!(held.is_empty(), "{held:#?}");
}

/// Places people were held in: by a table where a leap ends after 12 cm, under
/// a beam too low to stand up on what is there, and among the merchants' goods.
#[test]
fn nobody_is_held_where_a_leap_does_not_get_them_out() {
    const PLACES: [[f32; 3]; 3] = [
        [2.817_524, 2.903_484, 91.711_17],
        [-10.923_402, 4.539_074, 95.348_854],
        [-18.194_76, 4.887_878, 64.567_924],
    ];
    let held = held(INN, 48, 7, |id| PLACES[id as usize % 3]);
    assert!(held.is_empty(), "{held:#?}");
}

/// The starts are those two were set down at who were found in the slot at its end, on the floor and a leap over it.
#[test]
fn nobody_who_leaps_at_the_merchants_end_wall_is_held_in_its_slot() {
    let held = held(MERCHANTS, 64, 3, |id| {
        let [x, z] = [[-17.38, 63.6], [-17.91, 63.26]][id as usize % 2];
        let (s, c) = ((id / 4) as f32 * std::f32::consts::TAU / 16.0).sin_cos();
        [
            x + s * 1.5,
            3.8 + [0.05, 1.25][id as usize / 2 % 2],
            z + c * 1.5,
        ]
    });
    assert!(held.is_empty(), "{held:#?}");
}

/// Few leaps end in that slot, but nobody got out of it again.
#[test]
fn there_is_no_room_for_anyone_in_that_slot() {
    const ELSE: [f32; 3] = [-7.36, 4.2, 91.24];
    let mut zone = Zone::default();
    let mut stood = vec![];
    for x in 0..=8 {
        for z in 0..=8 {
            for y in 0..=9 {
                let at = [
                    -18.4 + x as f32 * 0.05,
                    3.8 + y as f32 * 0.2,
                    64.3 + z as f32 * 0.05,
                ];
                zone.join_unsought(1, at, ELSE);
                let foot = zone.state(1).unwrap().foot;
                zone.leave(1);
                if (foot[0] - at[0]).hypot(foot[2] - at[2]) < 0.2 && foot[1] < 5.6 {
                    stood.push(foot);
                }
            }
        }
    }
    assert!(
        stood.is_empty(),
        "{} {:?}",
        stood.len(),
        &stood[..stood.len().min(12)]
    );
}
