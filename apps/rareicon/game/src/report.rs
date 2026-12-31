//! Frame times from signed-in players' own sessions, sent to
//! `metrics.rareicon.com` by the page, which holds the session.
//!
//! Off unless the page names where to send them: `play.astro` does on
//! rareicon.com, so a local or native run reports nothing.

use bevy::prelude::*;
use serde::Serialize;

use crate::actor::player::Player;
use crate::iso::GroundBuilding;
use crate::world::chunk::world_to_tile;
use crate::world::ready::Uncovered;

/// How long a window of frames is, in seconds.
const ROLLUP: f32 = 30.0;

/// A frame over the budget is a hitch, and is sent on its own with what was
/// happening.
const HITCH_MS: f32 = crate::hitch::MISSED * 1000.0;

/// The worst of a window's hitches that are sent; the rest are only counted.
const HITCHES: usize = 5;

#[derive(Resource)]
struct Sink {
    url: String,
    release: String,
    renderer: String,
    session: String,
}

#[derive(Clone, Copy, Serialize, PartialEq, Debug)]
struct Hitch {
    ms: f32,
    forging: usize,
    tile: Option<IVec2Wire>,
    at_s: f32,
}

#[derive(Clone, Copy, Serialize, PartialEq, Debug)]
struct IVec2Wire {
    x: i32,
    y: i32,
}

/// Set when the page was hidden since the last frame: the browser holds a
/// hidden page's frames, and the one after it spans however long the player
/// was away, which is not a frame anyone saw.
#[derive(Resource, Default)]
pub struct Unseen(pub bool);

#[derive(Resource, Default)]
struct Window {
    frames: Vec<f32>,
    seconds: f32,
    hitches: Vec<Hitch>,
    ready_sent: bool,
}

#[derive(PartialEq, Debug)]
struct Sample {
    metric: &'static str,
    value: f64,
    extra: serde_json::Map<String, serde_json::Value>,
}

impl Window {
    fn add(&mut self, ms: f32, hitch: impl FnOnce() -> Hitch) {
        self.frames.push(ms);
        self.seconds += ms / 1000.0;
        if ms < HITCH_MS {
            return;
        }
        let hitch = hitch();
        if self.hitches.len() < HITCHES {
            self.hitches.push(hitch);
            return;
        }
        if let Some(least) = self
            .hitches
            .iter_mut()
            .min_by(|a, b| a.ms.total_cmp(&b.ms))
            .filter(|least| least.ms < hitch.ms)
        {
            *least = hitch;
        }
    }

    fn full(&self) -> bool {
        self.seconds >= ROLLUP
    }

    /// Empties the window into what is sent for it.
    fn roll_up(&mut self) -> Vec<Sample> {
        let mut frames = std::mem::take(&mut self.frames);
        let hitches = std::mem::take(&mut self.hitches);
        self.seconds = 0.0;
        if frames.is_empty() {
            return Vec::new();
        }
        frames.sort_by(f32::total_cmp);
        let rank = |q: f32| frames[((frames.len() - 1) as f32 * q).round() as usize] as f64;
        let felt = frames.iter().filter(|ms| **ms >= HITCH_MS).count();
        let count = serde_json::Map::from_iter([
            ("frames".into(), frames.len().into()),
            ("hitches".into(), felt.into()),
        ]);
        let mut samples = vec![
            sample("frame_p50", rank(0.5), count.clone()),
            sample("frame_p95", rank(0.95), count.clone()),
            sample("frame_p99", rank(0.99), count.clone()),
            sample("frame_max", rank(1.0), count.clone()),
            sample(
                "slow_frames",
                frames.iter().filter(|ms| **ms > HITCH_MS).count() as f64,
                count,
            ),
        ];
        for hitch in hitches {
            let extra = match serde_json::to_value(hitch) {
                Ok(serde_json::Value::Object(extra)) => extra,
                _ => serde_json::Map::new(),
            };
            samples.push(sample("hitch", hitch.ms as f64, extra));
        }
        samples
    }
}

fn sample(
    metric: &'static str,
    value: f64,
    extra: serde_json::Map<String, serde_json::Value>,
) -> Sample {
    Sample {
        metric,
        value,
        extra,
    }
}

pub struct ReportPlugin;

impl Plugin for ReportPlugin {
    fn build(&self, app: &mut App) {
        let Some(sink) = asked() else {
            return;
        };
        app.insert_resource(sink)
            .init_resource::<Window>()
            .init_resource::<Unseen>()
            .add_systems(Last, watch);
    }
}

#[cfg(target_arch = "wasm32")]
fn asked() -> Option<Sink> {
    use crate::dev::asked;

    let url = asked("report").filter(|url| url.starts_with("https://"))?;
    Some(Sink {
        url,
        release: asked("release").unwrap_or_default(),
        renderer: asked("renderer").unwrap_or_default(),
        session: format!(
            "{:08x}{:08x}",
            (js_sys::Math::random() * u32::MAX as f64) as u32,
            (js_sys::Math::random() * u32::MAX as f64) as u32,
        ),
    })
}

#[cfg(not(target_arch = "wasm32"))]
fn asked() -> Option<Sink> {
    None
}

fn watch(
    time: Res<Time<Real>>,
    forge: Res<GroundBuilding>,
    sink: Res<Sink>,
    online: Option<Res<crate::net::Online>>,
    uncovered: Option<Res<Uncovered>>,
    player: Query<&GlobalTransform, With<Player>>,
    mut window: ResMut<Window>,
    mut unseen: ResMut<Unseen>,
) {
    // Before the cover lifts the frames are loading, which `ready` measures.
    if uncovered.is_none() {
        return;
    }
    if !window.ready_sent {
        window.ready_sent = true;
        send(
            &sink,
            online.is_some(),
            vec![sample(
                "ready",
                time.elapsed_secs_f64() * 1000.0,
                Default::default(),
            )],
        );
        return;
    }

    if std::mem::take(&mut unseen.0) {
        return;
    }

    let ms = time.delta_secs() * 1000.0;
    window.add(ms, || Hitch {
        ms,
        forging: forge.in_flight(),
        tile: player.single().ok().map(|at| {
            let tile = world_to_tile(at.translation().truncate());
            IVec2Wire {
                x: tile.x,
                y: tile.y,
            }
        }),
        at_s: time.elapsed_secs(),
    });
    if window.full() {
        let samples = window.roll_up();
        send(&sink, online.is_some(), samples);
    }
}

#[derive(Serialize)]
struct Event<'a> {
    project: &'static str,
    platform: &'static str,
    release: &'a str,
    metric: &'static str,
    value: f64,
    url: &'static str,
    session_id: &'a str,
    extra: serde_json::Map<String, serde_json::Value>,
}

fn body(sink: &Sink, online: bool, samples: Vec<Sample>) -> Option<String> {
    let events: Vec<Event> = samples
        .into_iter()
        .map(|sample| {
            let mut extra = sample.extra;
            extra.insert("renderer".into(), sink.renderer.clone().into());
            extra.insert("online".into(), online.into());
            Event {
                project: "rareicon",
                platform: "web",
                release: &sink.release,
                metric: sample.metric,
                value: sample.value,
                url: "/play",
                session_id: &sink.session,
                extra,
            }
        })
        .collect();
    if events.is_empty() {
        return None;
    }
    serde_json::to_string(&serde_json::json!({ "events": events })).ok()
}

/// By the page, as whoever is signed in there: a guest sends nothing.
#[cfg(target_arch = "wasm32")]
fn send(sink: &Sink, online: bool, samples: Vec<Sample>) {
    if let Some(body) = body(sink, online, samples) {
        crate::page::report(&sink.url, &body);
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn send(sink: &Sink, online: bool, samples: Vec<Sample>) {
    let _ = (&sink.url, body(sink, online, samples));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hitch(ms: f32) -> Hitch {
        Hitch {
            ms,
            forging: 0,
            tile: None,
            at_s: 0.0,
        }
    }

    fn sink() -> Sink {
        Sink {
            url: "https://metrics.rareicon.com/api/v1/ingest/perf".into(),
            release: "0.1.40".into(),
            renderer: "webgpu".into(),
            session: "ab".into(),
        }
    }

    #[test]
    fn a_window_is_its_tail_and_its_worst_hitches() {
        let mut window = Window::default();
        for _ in 0..3750 {
            window.add(8.0, || hitch(8.0));
        }
        for ms in [60.0, 90.0, 55.0, 120.0, 70.0, 80.0, 40.0] {
            window.add(ms, || hitch(ms));
        }
        assert!(window.full());

        let samples = window.roll_up();
        let value = |metric: &str| {
            samples
                .iter()
                .find(|sample| sample.metric == metric)
                .map(|sample| sample.value)
        };
        assert_eq!(value("frame_p50"), Some(8.0));
        assert_eq!(value("frame_max"), Some(120.0));
        assert_eq!(value("slow_frames"), Some(7.0));

        let mut sent: Vec<f64> = samples
            .iter()
            .filter(|sample| sample.metric == "hitch")
            .map(|sample| sample.value)
            .collect();
        sent.sort_by(f64::total_cmp);
        assert_eq!(sent, [60.0, 70.0, 80.0, 90.0, 120.0], "the five worst");
        assert!(!window.full() && window.frames.is_empty());
    }

    #[test]
    fn a_batch_fits_what_the_collector_takes() {
        let mut window = Window::default();
        for _ in 0..2000 {
            window.add(70.0, || hitch(70.0));
        }
        let samples = window.roll_up();
        assert!(samples.len() <= 50, "the collector's batch cap");

        let body = body(&sink(), true, samples).expect("a body");
        let parsed: serde_json::Value = serde_json::from_str(&body).unwrap();
        let first = &parsed["events"][0];
        assert_eq!(first["project"], "rareicon");
        assert_eq!(first["release"], "0.1.40");
        assert_eq!(first["extra"]["renderer"], "webgpu");
        assert_eq!(first["extra"]["online"], true);
    }

    #[test]
    fn nothing_is_sent_for_an_empty_window() {
        assert!(Window::default().roll_up().is_empty());
        assert!(body(&sink(), false, Vec::new()).is_none());
    }
}
