//! Minimal HTTP health server for k8s probes and e2e smoke tests.
//!
//! Runs on a separate port (default 4322) alongside the Discord gateway.
//! Provides `/health` (JSON) and `/healthz` (plain text) endpoints.

use std::sync::Arc;
use std::time::Duration;

use axum::{Json, Router, extract::State, http::StatusCode, response::IntoResponse, routing::get};
use jedi::state::kv::KvCache;
use serde_json::json;

use crate::state::AppState;

const DEFAULT_PORT: u16 = 4322;

/// Start the health HTTP server. Runs until the task is cancelled.
pub async fn serve(state: Arc<AppState>) -> anyhow::Result<()> {
    let port: u16 = std::env::var("HEALTH_PORT")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(DEFAULT_PORT);

    let app = Router::new()
        .route("/health", get(health_json))
        .route("/healthz", get(health_plain))
        .with_state(state);

    let addr = std::net::SocketAddr::from(([0, 0, 0, 0], port));
    tracing::info!(%addr, "Health server listening");

    let listener = tokio::net::TcpListener::bind(addr).await?;
    axum::serve(listener, app).await?;

    Ok(())
}

async fn health_json(State(state): State<Arc<AppState>>) -> impl IntoResponse {
    Json(health_body(state.start_time.elapsed(), &state.kv))
}

fn health_body(uptime: Duration, kv: &KvCache) -> serde_json::Value {
    json!({
        "status": "ok",
        "version": env!("CARGO_PKG_VERSION"),
        "uptime_secs": uptime.as_secs(),
        "kv_l2": jedi::state::kv::health_detail(Some(kv)),
    })
}

async fn health_plain() -> impl IntoResponse {
    (StatusCode::OK, "ok")
}

#[cfg(test)]
mod tests {
    use super::*;
    use jedi::state::kv::{KvCacheConfig, connect_valkey_pool};

    #[tokio::test]
    async fn a_valkey_outage_shows_in_health() {
        let pool = connect_valkey_pool("redis://127.0.0.1:1", 1).await.unwrap();
        let config = KvCacheConfig {
            l2_enabled: true,
            ..KvCacheConfig::from_env()
        };
        let kv = KvCache::new(config, Some(pool));
        let body = health_body(Duration::from_secs(7), &kv);
        assert_eq!(body["status"], "ok");
        assert_eq!(body["uptime_secs"], 7);
        assert_eq!(body["kv_l2"], false);
    }
}
