use std::sync::Arc;
use std::time::Duration;

use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;
use axum::response::{Html, IntoResponse, Redirect};
use serde_json::json;

#[cfg(test)]
use crate::state::Sinks;
use crate::state::{AppState, Schema, refused};

const READINESS_TIMEOUT: Duration = Duration::from_secs(2);
const TELEMETRY_DASHBOARD: &str = "https://kbve.com/dashboard/telemetry";

pub async fn index() -> Html<&'static str> {
    Html(include_str!("index.html"))
}

/// The dashboard lives on kbve.com behind the same staff gate as every other
/// one, so this service shipping a second copy only created a second URL that
/// looks authoritative and answers differently. Permanent, because the old page
/// is gone rather than moved aside.
pub async fn dashboard() -> Redirect {
    Redirect::permanent(TELEMETRY_DASHBOARD)
}

pub async fn health() -> Json<serde_json::Value> {
    Json(json!({
        "status": "healthy",
        "service": "metrics",
        "version": env!("CARGO_PKG_VERSION"),
    }))
}

pub async fn readiness(State(app): State<Arc<AppState>>) -> impl IntoResponse {
    // Bounded so a hung ClickHouse fails fast to "degraded" instead of hanging
    // until the kube probe deadline.
    let ping = tokio::time::timeout(READINESS_TIMEOUT, app.ch.execute_select("SELECT 1")).await;
    let reachable = matches!(ping, Ok(Ok(_)));
    // Reachable is not the same as usable. The telemetry schema comes from a
    // one-shot setup job, and when that job has not run the service happily
    // accepts events and drops every one of them on the floor — 202 to the
    // client, an error in a log nobody is reading. Not ready is the honest
    // answer to that, and it is the answer that makes the deployment say so.
    let schema = if reachable {
        tokio::time::timeout(READINESS_TIMEOUT, app.schema())
            .await
            .unwrap_or(Schema::Unanswered)
    } else if matches!(&ping, Ok(Err(error)) if refused(error)) {
        // A dropped database or a bad password fails even `SELECT 1`.
        Schema::Refused
    } else {
        Schema::Unanswered
    };
    // A restart or a stall is ridden out: unready would turn clients away from a service that is
    // holding their rows. A refusal is not.
    let holding = schema == Schema::Unanswered && app.within_outage_grace();
    let ready = schema == Schema::Present || holding;
    let status = if ready {
        StatusCode::OK
    } else {
        StatusCode::SERVICE_UNAVAILABLE
    };
    let body = json!({
        "status": if ready { "ready" } else { "degraded" },
        "service": "metrics",
        "version": env!("CARGO_PKG_VERSION"),
        "uptime_seconds": app.started_at.elapsed().as_secs(),
        "clickhouse": reachable,
        "errors_table": schema == Schema::Present,
        "holding": holding,
    });
    (status, Json(body))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Config;
    use crate::queue::queue;
    use jedi::state::sidecar::ClickHouseConfig;
    use tower::ServiceExt;

    /// A ClickHouse that is up but has no telemetry schema — `SELECT 1` succeeds,
    /// anything touching the errors table does not.
    ///
    /// A stub rather than an unreachable port, because unreachable makes *both*
    /// checks fail and the test then passes whether or not the table check is
    /// wired in at all. This is the only shape that can tell the new verdict
    /// apart from the old one.
    async fn clickhouse_without_the_schema() -> String {
        let app = axum::Router::new().fallback(|body: String| async move {
            if body.contains("errors_distributed") {
                (
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Code: 60. DB::Exception: Table telemetry.errors_distributed does not exist",
                )
            } else {
                (StatusCode::OK, "1\n")
            }
        });
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            let _ = axum::serve(listener, app).await;
        });
        format!("http://{addr}")
    }

    fn state_against(url: String) -> Arc<AppState> {
        let (errors, _e) = queue(8, 1024);
        let (perf, _p) = queue(8, 1024);
        let (events, _v) = queue(8, 1024);
        Arc::new(AppState::new(
            Config::from_env(),
            ClickHouseConfig {
                url,
                user: "test".to_string(),
                password: String::new(),
                database: "telemetry".to_string(),
            },
            Sinks {
                errors,
                perf,
                events,
            },
            None,
        ))
    }

    async fn readiness_of(state: Arc<AppState>) -> (StatusCode, serde_json::Value) {
        let resp = crate::rest::router(state)
            .oneshot(
                axum::http::Request::builder()
                    .uri("/readiness")
                    .body(axum::body::Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        let status = resp.status();
        let body = axum::body::to_bytes(resp.into_body(), 64 * 1024)
            .await
            .unwrap();
        (status, serde_json::from_slice(&body).unwrap())
    }

    #[tokio::test]
    async fn a_reachable_clickhouse_with_no_errors_table_is_not_ready() {
        let (status, json) =
            readiness_of(state_against(clickhouse_without_the_schema().await)).await;

        // The old probe ran `SELECT 1`, which this stub answers happily, and would
        // have called the service ready while every ingested event was dropped for
        // want of a table to put it in.
        assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(json["status"], "degraded");
        assert_eq!(json["clickhouse"], true, "the server is up, and says so");
        assert_eq!(json["errors_table"], false, "but the schema is not there");
    }

    /// Answers everything until told to stall, then answers nothing.
    async fn clickhouse_that_can_stall() -> (String, Arc<std::sync::atomic::AtomicBool>) {
        let stalled = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let flag = stalled.clone();
        let app = axum::Router::new().fallback(move || {
            let stall = flag.load(std::sync::atomic::Ordering::Relaxed);
            async move {
                if stall {
                    std::future::pending::<()>().await;
                }
                "1\n"
            }
        });
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            let _ = axum::serve(listener, app).await;
        });
        (format!("http://{addr}"), stalled)
    }

    #[tokio::test]
    async fn a_clickhouse_that_stops_answering_is_ridden_out_only_for_the_grace() {
        for (grace_ms, expected) in [
            (60_000, StatusCode::OK),
            (0, StatusCode::SERVICE_UNAVAILABLE),
        ] {
            let (url, stalled) = clickhouse_that_can_stall().await;
            let mut state = state_against(url);
            Arc::get_mut(&mut state).unwrap().cfg.outage_grace_ms = grace_ms;
            assert_eq!(readiness_of(state.clone()).await.0, StatusCode::OK);

            stalled.store(true, std::sync::atomic::Ordering::Relaxed);
            let (status, json) = readiness_of(state).await;
            assert_eq!(status, expected);
            assert_eq!(json["clickhouse"], false, "the outage is still reported");
        }
    }

    #[tokio::test]
    async fn a_clickhouse_that_refuses_gets_no_grace() {
        let refusing = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let flag = refusing.clone();
        let app = axum::Router::new().fallback(move || {
            let refuse = flag.load(std::sync::atomic::Ordering::Relaxed);
            async move {
                if refuse {
                    (
                        StatusCode::NOT_FOUND,
                        "Code: 81. DB::Exception: Database telemetry does not exist",
                    )
                } else {
                    (StatusCode::OK, "1\n")
                }
            }
        });
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let state = state_against(format!("http://{}", listener.local_addr().unwrap()));
        tokio::spawn(async move {
            let _ = axum::serve(listener, app).await;
        });
        assert_eq!(readiness_of(state.clone()).await.0, StatusCode::OK);

        refusing.store(true, std::sync::atomic::Ordering::Relaxed);
        assert_eq!(readiness_of(state).await.0, StatusCode::SERVICE_UNAVAILABLE);
    }

    #[tokio::test]
    async fn a_clickhouse_that_answers_with_a_passing_error_is_ridden_out() {
        for (status, body) in [
            (StatusCode::SERVICE_UNAVAILABLE, "no healthy upstream"),
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                "Code: 242. DB::Exception: Table is in readonly mode",
            ),
        ] {
            let failing = Arc::new(std::sync::atomic::AtomicBool::new(false));
            let flag = failing.clone();
            let app = axum::Router::new().fallback(move || {
                let fail = flag.load(std::sync::atomic::Ordering::Relaxed);
                async move {
                    if fail {
                        (status, body)
                    } else {
                        (StatusCode::OK, "1\n")
                    }
                }
            });
            let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
            let state = state_against(format!("http://{}", listener.local_addr().unwrap()));
            tokio::spawn(async move {
                let _ = axum::serve(listener, app).await;
            });
            assert_eq!(readiness_of(state.clone()).await.0, StatusCode::OK);

            failing.store(true, std::sync::atomic::Ordering::Relaxed);
            let (code, json) = readiness_of(state).await;
            assert_eq!(code, StatusCode::OK, "{body}");
            assert_eq!(json["holding"], true, "{body}");
        }
    }

    #[tokio::test]
    async fn an_unreachable_clickhouse_is_not_ready_either() {
        let (status, json) = readiness_of(state_against("http://127.0.0.1:1".to_string())).await;
        assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(json["clickhouse"], false);
        assert_eq!(json["errors_table"], false);
    }
}
