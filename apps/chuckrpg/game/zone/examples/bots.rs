//! Headless players for a load test, each predicting itself as the browser does:
//!
//!   cargo run --release -p psx-zone --example bots -- [count] [seconds] [url] [spread]

use std::time::{Duration, Instant};

use futures_util::{SinkExt, StreamExt};
use kbve_proto::kbve::chuckrpg::v1::{ZoneAlly, ZoneLook, ZonePose};
use kbve_proto::kbve::common::v1::Vec3F;
use psx_client::predict::CORRECTION_EPSILON;
use psx_client::{Hands, Heard, Predictor};
use psx_sim::Input;
use tokio_tungstenite::tungstenite::Message;

#[derive(Default)]
struct Tally {
    snapshots: u32,
    corrections: u32,
    worst: f32,
    bytes: usize,
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let mut args = std::env::args().skip(1);
    let count: u32 = args.next().and_then(|a| a.parse().ok()).unwrap_or(20);
    let seconds: u64 = args.next().and_then(|a| a.parse().ok()).unwrap_or(20);
    let url = args
        .next()
        .unwrap_or_else(|| "ws://127.0.0.1:7211/ws".into());
    let spread = args.next().is_some_and(|a| a == "spread");
    let until = Instant::now() + Duration::from_secs(seconds);
    let bots: Vec<_> = (0..count)
        .map(|n| tokio::spawn(bot(n, url.clone(), until, spread)))
        .collect();
    let mut all = Tally::default();
    for b in bots {
        let t = b.await??;
        all.snapshots += t.snapshots;
        all.corrections += t.corrections;
        all.worst = all.worst.max(t.worst);
        all.bytes += t.bytes;
    }
    println!(
        "{count} bots, {seconds} s: {} snapshots, {} corrected ({:.2}%), worst {:.0} cm, {:.1} kB/s each",
        all.snapshots,
        all.corrections,
        f64::from(all.corrections) * 100.0 / f64::from(all.snapshots.max(1)),
        all.worst * 100.0,
        all.bytes as f64 / 1e3 / seconds as f64 / f64::from(count),
    );
    Ok(())
}

/// Places all over the valley, far out of each other's sight.
const SPREAD: [[f32; 3]; 7] = [
    [2.0, 1.8, 40.0],
    [-5.0, 4.0, 114.0],
    [-60.0, 25.0, -688.0],
    [-93.0, 27.0, -648.0],
    [0.0, 3.0, -510.0],
    [0.0, 3.0, -250.0],
    [64.0, 61.0, 218.0],
];

async fn bot(n: u32, url: String, until: Instant, spread: bool) -> anyhow::Result<Tally> {
    let (ws, _) = tokio_tungstenite::connect_async(url).await?;
    let (mut tx, mut rx) = ws.split();
    let mut mind = Predictor::default();
    let look = ZoneLook {
        worn: vec!["blue-dress".into()],
        held: "iron-sword".into(),
        ..Default::default()
    };
    let at = if spread {
        let ([x, y, z], k) = (SPREAD[n as usize % SPREAD.len()], (n / 7) as f32);
        [
            x + (k * 2.4).sin() * (2.0 + k),
            y,
            z + (k * 2.4).cos() * (2.0 + k),
        ]
    } else {
        [13.0 - (n % 8) as f32, 0.0, 30.0 + (n / 8) as f32 * 2.0]
    };
    let join = mind.join(&format!("bot{n}"), "", at, false, look);
    tx.send(Message::Binary(join.into())).await?;
    let mut clock = tokio::time::interval(Duration::from_secs(1) / 30);
    let (mut t, mut tally) = (0u32, Tally::default());
    while Instant::now() < until {
        tokio::select! {
            _ = clock.tick() => {
                t += 1;
                let yaw = n as f32 + (t / 60) as f32 * 1.7;
                let much = if (t / 60 + n).is_multiple_of(4) { 0.0 } else { 1.0 };
                let input = Input {
                    x: yaw.sin() * much,
                    z: yaw.cos() * much,
                    yaw,
                    jump: (t + n * 7).is_multiple_of(150),
                    ..Input::default()
                };
                let hands = Hands { blows: t / 40, ..Hands::default() };
                if let Some(me) = mind.me() {
                    let [x, y, z] = me.foot;
                    let ally = |number| ZoneAlly {
                        number,
                        foot: Some(Vec3F { x: x + number as f32, y, z }),
                        yaw,
                        pose: Some(ZonePose { blows: t / 40, ..Default::default() }),
                        ..Default::default()
                    };
                    mind.band(vec![ally(1), ally(2)]);
                }
                if let Some(frame) = mind.input(input, hands) {
                    tx.send(Message::Binary(frame.into())).await?;
                }
            }
            frame = rx.next() => {
                let Some(Ok(Message::Binary(b))) = frame else { anyhow::bail!("bot {n}: the zone closed") };
                tally.bytes += b.len();
                if let Heard::Snapshot { correction, .. } = mind.hear(&b) {
                    tally.snapshots += 1;
                    if correction > CORRECTION_EPSILON {
                        tally.corrections += 1;
                        tally.worst = tally.worst.max(correction);
                    }
                }
            }
        }
    }
    let _ = tx.close().await;
    Ok(tally)
}
