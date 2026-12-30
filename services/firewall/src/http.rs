use std::fmt::Write;
use std::sync::Arc;

use axum::extract::State;
use axum::http::{StatusCode, header};
use axum::response::IntoResponse;
use axum::routing::get;
use axum::{Json, Router};

use crate::publish::{Publisher, Stage};

pub fn router(p: Arc<Publisher>) -> Router {
    Router::new()
        .route("/health", get(health))
        .route("/ready", get(ready))
        .route("/metrics", get(metrics))
        .with_state(p)
}

async fn health(State(p): State<Arc<Publisher>>) -> impl IntoResponse {
    let s = p.status();
    Json(serde_json::json!({
        "ready": s.written.is_some_and(|t| t.elapsed() < crate::publish::STALE),
        "version": s.version,
        "age_seconds": s.written.map(|t| t.elapsed().as_secs()),
        "words": s.words,
        "bans": s.bans,
        "limits": s.limits,
        "error": s.error,
    }))
}

async fn ready(State(p): State<Arc<Publisher>>) -> StatusCode {
    if p.ready() {
        StatusCode::OK
    } else {
        StatusCode::SERVICE_UNAVAILABLE
    }
}

async fn metrics(State(p): State<Arc<Publisher>>) -> impl IntoResponse {
    let s = p.status();
    let mut out = String::new();
    let gauge = |out: &mut String, name: &str, help: &str, v: f64| {
        let _ = write!(
            out,
            "# HELP {name} {help}\n# TYPE {name} gauge\n{name} {v}\n"
        );
    };
    gauge(
        &mut out,
        "fw_publisher_version",
        "Version of the snapshot last written to Valkey.",
        s.version.unwrap_or(0) as f64,
    );
    gauge(
        &mut out,
        "fw_publisher_age_seconds",
        "Seconds since the snapshot was last written; -1 before the first.",
        s.written
            .map_or(-1.0, |t| t.elapsed().as_secs_f64().floor()),
    );
    gauge(
        &mut out,
        "fw_publisher_words",
        "Word rules in the last snapshot.",
        s.words as f64,
    );
    gauge(
        &mut out,
        "fw_publisher_bans",
        "Bans in force in the last snapshot.",
        s.bans as f64,
    );
    gauge(
        &mut out,
        "fw_publisher_limits",
        "Limit rules in the last snapshot.",
        s.limits as f64,
    );
    out.push_str(
        "# HELP fw_publisher_failures_total Publish attempts that failed, by stage.\n\
         # TYPE fw_publisher_failures_total counter\n",
    );
    for stage in Stage::ALL {
        let _ = writeln!(
            out,
            "fw_publisher_failures_total{{stage=\"{}\"}} {}",
            stage.name(),
            s.failures[stage as usize]
        );
    }
    ([(header::CONTENT_TYPE, "text/plain; version=0.0.4")], out)
}
