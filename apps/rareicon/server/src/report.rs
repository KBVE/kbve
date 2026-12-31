//! Sends what [`crate::stuck`] and [`crate::ticks`] hold to the metrics
//! service's events lens.
//!
//! Off unless `RAREICON_METRICS_URL` names where to send them, as the client's
//! frame times are off unless the page names it: a laptop run reports nothing.
//! The ingest takes rareicon's reports only from a signed-in player or a
//! service, and this is the service: `RAREICON_METRICS_TOKEN` is its token.

use std::time::Duration;

use bevy::prelude::*;
use mmorpg_net::PlayerId;
use mmorpg_net::dim2::{Companion, Position};
use serde::Serialize;

use crate::stuck::{Report, Stuck};
use crate::ticks::{Tally, Ticks};

/// Seconds between sends. The ingest limits each address to two a second,
/// and a stall is not news that spoils in half a minute.
const EVERY: f32 = 30.0;

#[derive(Resource, Clone)]
struct Sink {
    url: String,
    token: Option<String>,
    environment: String,
    client: reqwest::Client,
    runtime: tokio::runtime::Handle,
}

#[derive(Serialize)]
struct Event {
    project: &'static str,
    platform: &'static str,
    release: &'static str,
    environment: String,
    name: &'static str,
    extra: serde_json::Map<String, serde_json::Value>,
}

fn event(environment: &str, name: &'static str, extra: serde_json::Value) -> Event {
    Event {
        project: "rareicon",
        platform: "server",
        release: env!("CARGO_PKG_VERSION"),
        environment: environment.to_string(),
        name,
        extra: match extra {
            serde_json::Value::Object(map) => map,
            _ => serde_json::Map::new(),
        },
    }
}

fn halted(report: &Report) -> serde_json::Value {
    let mut extra = serde_json::json!({
        "walker": report.walker.name(),
        "x": report.tile.x,
        "y": report.tile.y,
        "storey": report.storey,
        "routed": report.routed,
        "on_flight": report.on_flight,
        "indoors": report.indoors,
    });
    if let Some(goal) = report.goal {
        extra["goal_x"] = goal.x.into();
        extra["goal_y"] = goal.y.into();
    }
    extra
}

fn ms(took: Duration) -> f64 {
    took.as_secs_f64() * 1000.0
}

fn tick_time(tally: &Tally, budget: Duration, bodies: usize, players: usize) -> serde_json::Value {
    let [
        under_5ms,
        under_10ms,
        under_budget,
        under_2x_budget,
        over_2x_budget,
    ] = tally.buckets;
    serde_json::json!({
        "ticks": tally.ticks,
        "over_budget": tally.over,
        "worst_ms": ms(tally.worst),
        "budget_ms": ms(budget),
        "under_5ms": under_5ms,
        "under_10ms": under_10ms,
        "under_budget": under_budget,
        "under_2x_budget": under_2x_budget,
        "over_2x_budget": over_2x_budget,
        "bodies": bodies,
        "players": players,
    })
}

fn body(
    environment: &str,
    reports: &[Report],
    dropped: u32,
    ticks: Option<serde_json::Value>,
) -> Option<String> {
    let mut events: Vec<Event> = reports
        .iter()
        .map(|report| event(environment, "walker_halted", halted(report)))
        .collect();
    if dropped > 0 {
        events.push(event(
            environment,
            "walker_halted_dropped",
            serde_json::json!({ "count": dropped }),
        ));
    }
    if let Some(ticks) = ticks {
        events.push(event(environment, "tick_time", ticks));
    }
    if events.is_empty() {
        return None;
    }
    serde_json::to_string(&serde_json::json!({ "events": events })).ok()
}

type Players = (With<PlayerId>, Without<Companion>);

fn send(
    time: Res<Time>,
    mut since: Local<f32>,
    sink: Res<Sink>,
    mut stuck: ResMut<Stuck>,
    ticks: Option<ResMut<Ticks>>,
    bodies: Query<(), With<Position>>,
    players: Query<(), Players>,
) {
    *since += time.delta_secs();
    if *since < EVERY {
        return;
    }
    *since = 0.0;
    let (reports, dropped) = stuck.take();
    let ticks = ticks.and_then(|mut ticks| {
        let tally = ticks.take();
        (tally.ticks > 0).then(|| {
            tick_time(
                &tally,
                ticks.budget(),
                bodies.iter().count(),
                players.iter().count(),
            )
        })
    });
    let Some(body) = body(&sink.environment, &reports, dropped, ticks) else {
        return;
    };
    let sink = sink.clone();
    // On the door's runtime: a report waited on would cost the tick, and one
    // that is lost costs nothing.
    sink.runtime.clone().spawn(async move {
        let mut request = sink
            .client
            .post(&sink.url)
            .header("content-type", "application/json")
            .body(body);
        if let Some(token) = &sink.token {
            request = request.header("x-kbve-service", token);
        }
        match request.send().await {
            Ok(answer) if !answer.status().is_success() => {
                warn!("metrics refused reports: {}", answer.status());
            }
            Err(error) => warn!("reports were not sent: {error}"),
            Ok(_) => {}
        }
    });
}

fn var(name: &str) -> Option<String> {
    std::env::var(name)
        .ok()
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
}

pub struct ReportPlugin;

impl Plugin for ReportPlugin {
    fn build(&self, app: &mut App) {
        let Some(url) = var("RAREICON_METRICS_URL") else {
            return;
        };
        let runtime = app
            .world()
            .get_resource::<crate::door::Reactor>()
            .expect("ReportPlugin must be added after DoorPlugin, which owns the runtime")
            .0
            .handle()
            .clone();
        info!("reports go to {url}");
        app.insert_resource(Sink {
            url,
            token: var("RAREICON_METRICS_TOKEN"),
            environment: var("RAREICON_METRICS_ENVIRONMENT").unwrap_or("production".into()),
            client: reqwest::Client::new(),
            runtime,
        })
        .add_systems(Update, send);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stuck::Walker;

    /// The fields the events lens reads, named as it names them.
    #[test]
    fn a_batch_is_what_the_events_lens_takes() {
        let reports = [Report {
            walker: Walker::Companion,
            tile: IVec2::new(-217, 326),
            storey: 0,
            goal: Some(IVec2::new(-214, 326)),
            routed: true,
            on_flight: true,
            indoors: false,
        }];
        let sent: serde_json::Value =
            serde_json::from_str(&body("production", &reports, 3, None).unwrap()).unwrap();
        let events = sent["events"].as_array().unwrap();
        assert_eq!(events.len(), 2);
        let first = &events[0];
        assert_eq!(first["project"], "rareicon");
        assert_eq!(first["platform"], "server");
        assert_eq!(first["name"], "walker_halted");
        assert_eq!(first["extra"]["walker"], "companion");
        assert_eq!(first["extra"]["x"], -217);
        assert_eq!(first["extra"]["goal_x"], -214);
        assert_eq!(first["extra"]["on_flight"], true);
        assert_eq!(events[1]["name"], "walker_halted_dropped");
        assert_eq!(events[1]["extra"]["count"], 3);
    }

    #[test]
    fn nothing_to_say_is_not_sent() {
        assert!(body("production", &[], 0, None).is_none());
    }

    #[test]
    fn tick_times_go_as_one_event() {
        let tally = Tally {
            ticks: 900,
            over: 4,
            worst: Duration::from_micros(141_500),
            buckets: [850, 30, 16, 3, 1],
        };
        let ticks = tick_time(&tally, Duration::from_millis(33), 412, 3);
        let sent: serde_json::Value =
            serde_json::from_str(&body("production", &[], 0, Some(ticks)).unwrap()).unwrap();
        let events = sent["events"].as_array().unwrap();
        assert_eq!(events.len(), 1);
        let tick = &events[0];
        assert_eq!(tick["name"], "tick_time");
        assert_eq!(tick["platform"], "server");
        let extra = &tick["extra"];
        assert_eq!(extra["ticks"], 900);
        assert_eq!(extra["over_budget"], 4);
        assert_eq!(extra["worst_ms"], 141.5);
        assert_eq!(extra["budget_ms"], 33.0);
        assert_eq!(extra["under_5ms"], 850);
        assert_eq!(extra["under_10ms"], 30);
        assert_eq!(extra["under_budget"], 16);
        assert_eq!(extra["under_2x_budget"], 3);
        assert_eq!(extra["over_2x_budget"], 1);
        assert_eq!(extra["bodies"], 412);
        assert_eq!(extra["players"], 3);
    }
}
