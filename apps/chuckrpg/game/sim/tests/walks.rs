//! The zone walks as the game's own feet do: `walks.json` is what those did.

use psx_sim::{Input, Zone};

/// Where the game's own feet catch on a sill or a corner the zone gets past, or a trunk or a log is met so squarely that millimetres decide the side.
const FREER: [&str; 7] = [
    "tarn 2",
    "far road 5",
    "far road 8",
    "wild 17",
    "viking_longhouse_a door 3",
    "road 9 leaping",
    // A leap just reaches the sill of the window across from it.
    "peasants_house_large_b door 0 leaping",
];

#[derive(serde::Deserialize)]
struct Walk {
    name: String,
    from: [f32; 3],
    ways: Vec<f32>,
    every: usize,
    /// The tick of each turn they leap on, if they do.
    leap: Option<usize>,
    trail: Vec<[f32; 3]>,
}

#[test]
fn the_zone_goes_where_the_games_own_feet_went() {
    let walks: Vec<Walk> = serde_json::from_str(include_str!("walks.json")).unwrap();
    let mut zone = Zone::default();
    let mut off = Vec::new();
    for (i, w) in walks.iter().enumerate() {
        let id = i as u32 + 1;
        zone.join(id, w.from);
        let (mut most, mut high, mut when) = (0f32, 0f32, 0);
        for t in 0..w.trail.len() * 10 {
            let way = w.ways[t / w.every];
            zone.input(
                id,
                Input {
                    seq: t as u32 + 1,
                    x: way.sin(),
                    z: way.cos(),
                    jump: Some(t % w.every) == w.leap,
                    ..Input::default()
                },
            );
            zone.step();
            if t % 10 == 9 {
                let [x, y, z] = zone.state(id).unwrap().foot;
                let to = w.trail[t / 10];
                let far = (x - to[0]).hypot(z - to[2]);
                if far > 0.5 && most <= 0.5 {
                    when = t;
                }
                most = most.max(far);
                high = high.max((y - to[1]).abs());
            }
        }
        zone.leave(id);
        println!(
            "{:42} {most:6.2} m off, {high:5.2} m high, from tick {when}",
            w.name
        );
        if most > 0.5 && !FREER.contains(&w.name.as_str()) {
            off.push(w.name.clone());
        }
    }
    assert!(
        off.is_empty(),
        "{} of {} strayed: {off:?}",
        off.len(),
        walks.len()
    );
}

/// The village inn's place, turn and floor, as `HAMLET` of src/valley.ts has it.
const INN: [f32; 4] = [-6.048_477, 95.219_27, 2.934_849, 2.942_853_8];

#[test]
fn nobody_who_jumps_about_the_inn_goes_through_its_ceiling() {
    let [x, z, yaw, floor] = INN;
    let (s, c) = yaw.sin_cos();
    let mut own = 7u64;
    let mut dice = move || {
        own = own * 16_807 % 2_147_483_647;
        own as f32 / 2_147_483_647.0
    };
    let mut zone = Zone::default();
    let starts = [(-1.5, 2.0), (6.0, 0.0), (0.5, 1.8), (3.0, 3.0)];
    for id in 1..=120 {
        let (u, v) = starts[id as usize % starts.len()];
        zone.join(id, [x + u * c + v * s, floor + 0.02, z - u * s + v * c]);
    }
    let mut ways = [0f32; 121];
    let mut was = [floor; 121];
    for t in 0..900 {
        for id in 1..=120u32 {
            let way = &mut ways[id as usize];
            if t == 0 || dice() < 0.04 {
                *way = dice() * std::f32::consts::TAU;
            }
            zone.input(
                id,
                Input {
                    seq: t + 1,
                    x: way.sin(),
                    z: way.cos(),
                    jump: dice() < 0.08,
                    ..Input::default()
                },
            );
        }
        zone.step();
        for id in 1..=120u32 {
            let y = zone.state(id).unwrap().foot[1];
            let up = y - was[id as usize];
            // The most is a stair at the height of a leap.
            assert!(up < 0.7, "{id} went up {up} m at once, tick {t}");
            was[id as usize] = y;
        }
    }
}
