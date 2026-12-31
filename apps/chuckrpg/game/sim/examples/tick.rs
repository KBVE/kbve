//! What a tick costs: `cargo run --release -p psx-sim --example tick -- 64`.

use std::time::Instant;

use psx_sim::{Input, Zone};

fn main() {
    let many = std::env::args()
        .nth(1)
        .and_then(|n| n.parse().ok())
        .unwrap_or(64u32);
    let began = Instant::now();
    let mut zone = Zone::default();
    println!("built in {:?}", began.elapsed());
    for id in 1..=many {
        zone.join(id, [id as f32 % 20.0 - 10.0, 0.0, 60.0 + id as f32]);
    }
    let began = Instant::now();
    for t in 1..=600u32 {
        for id in 1..=many {
            let yaw = (id * 7 + t / 45) as f32;
            zone.input(
                id,
                Input {
                    seq: t,
                    x: yaw.sin(),
                    z: yaw.cos(),
                    yaw,
                    ..Input::default()
                },
            );
        }
        zone.step();
    }
    println!("{many} players: {:?} a tick", began.elapsed() / 600);
}
