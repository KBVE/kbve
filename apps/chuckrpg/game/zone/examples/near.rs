//! What a player is told a second, and how long a tick takes, by how many there are and how far apart.
use std::time::Instant;

use kbve_proto::kbve::chuckrpg::v1::{ZoneAlly, ZoneBand, ZoneInput, ZoneLook, ZonePose};
use kbve_proto::kbve::common::v1::{Vec2F, Vec3F};
use psx_zone::hub::Hub;

fn main() {
    let spread = [
        [2.0, 1.8, 40.0],
        [-5.0, 4.0, 114.0],
        [-60.0, 25.0, -688.0],
        [-93.0, 27.0, -648.0],
        [0.0, 3.0, -510.0],
        [0.0, 3.0, -250.0],
        [64.0, 61.0, 218.0],
    ];
    println!();
    for count in [2usize, 10, 50, 64] {
        for (name, all) in [("one green", false), ("spread", true)] {
            let mut hub = Hub::default();
            let mut ids = vec![];
            for n in 0..count {
                let below = all && n % 4 == 3;
                let [x, y, z] = if all {
                    spread[n % spread.len()]
                } else {
                    spread[0]
                };
                let k = (n / 7) as f32;
                let foot = if below {
                    Vec3F {
                        x: 60.0 * (n % 5) as f32,
                        y: 0.0,
                        z: 60.0 * (n % 3) as f32,
                    }
                } else {
                    Vec3F {
                        x: x + (k * 2.4).sin() * (2.0 + k),
                        y,
                        z: z + (k * 2.4).cos() * (2.0 + k),
                    }
                };
                let look = ZoneLook {
                    worn: ["iron-helm", "iron-cuirass", "iron-boots", "blue-cloak"]
                        .map(String::from)
                        .to_vec(),
                    held: "iron-sword".into(),
                    allies: vec![],
                };
                let Some((id, _)) =
                    hub.join("", None, &format!("bot{n}"), Some(foot), below, Some(look))
                else {
                    panic!("no seat for {n}: raise SEATS")
                };
                ids.push(id);
            }
            let (mut bytes, mut shots, mut spent, mut worst) = (0, 0, 0, 0);
            for t in 0..450u32 {
                for (n, &id) in ids.iter().enumerate() {
                    let yaw = n as f32 + (t / 60) as f32 * 1.7;
                    let at = hub.place(id).unwrap();
                    let [x, y, z] = at.foot;
                    let pose = ZonePose {
                        blows: t / 40,
                        drawn: 0.3,
                        ..Default::default()
                    };
                    let ally = |number| ZoneAlly {
                        number,
                        foot: Some(Vec3F {
                            x: x + number as f32,
                            y,
                            z,
                        }),
                        yaw,
                        pose: Some(pose),
                        ..Default::default()
                    };
                    hub.input(
                        id,
                        &ZoneInput {
                            seq: t + 1,
                            direction: Some(Vec2F {
                                x: yaw.sin(),
                                y: yaw.cos(),
                            }),
                            yaw,
                            pose: Some(pose),
                            band: Some(ZoneBand {
                                allies: vec![ally(1), ally(2)],
                            }),
                            ride: at.below.then_some(Vec3F { x, y, z }),
                            ..Default::default()
                        },
                    );
                }
                let from = Instant::now();
                let Some(frames) = hub.tick() else { continue };
                let took = from.elapsed().as_micros();
                (shots, spent, worst) = (shots + 1, spent + took, worst.max(took));
                bytes += frames.values().map(|f| f.len()).sum::<usize>();
            }
            let kb = bytes as f64 / (shots * count) as f64 * 15.0 / 1e3;
            println!(
                "{count:>4} {name:<10} {kb:>7.1} kB/s each, a tick {} us, at most {worst}",
                spent / shots as u128
            );
        }
    }
}
