mod auth;
#[cfg_attr(not(test), expect(dead_code, reason = "the task API is the caller"))]
mod jobs;
mod ledger;
mod memory;
mod store;
mod tasks;

use std::path::PathBuf;
use std::sync::Arc;

use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::{Json, Router};
use tracing_subscriber::EnvFilter;

use crate::auth::StaffAuth;
use crate::ledger::Ledger;
use crate::memory::Memory;
use crate::store::Store;
use crate::tasks::Tasks;

struct AppState {
    auth: Option<StaffAuth>,
    ledger: Ledger,
    memory: Option<Memory>,
    tasks: Tasks,
}

fn router(state: Arc<AppState>) -> Router {
    Router::new()
        .route("/health", get(|| async { "ok" }))
        .route("/v1/spend", get(spend))
        .merge(memory::routes())
        .merge(tasks::http::routes())
        .with_state(state)
}

async fn spend(State(state): State<Arc<AppState>>, headers: HeaderMap) -> Response {
    let Some(auth) = &state.auth else {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    if let Err(e) = auth.require_staff(&headers).await {
        return auth::session_status(&e).into_response();
    }
    match state.ledger.spend().await {
        Ok(spend) => Json(spend).into_response(),
        Err(e) => {
            tracing::error!(error = %e, "ledger read failed");
            StatusCode::INTERNAL_SERVER_ERROR.into_response()
        }
    }
}

/// `AGENT_CAP_USD` in micro-USD; unset or unreadable is zero, so nothing runs.
fn cap_from_env() -> u64 {
    std::env::var("AGENT_CAP_USD")
        .ok()
        .and_then(|v| v.trim().parse::<f64>().ok())
        .filter(|usd| usd.is_finite() && *usd > 0.0)
        .map_or(0, |usd| (usd * 1e6).round() as u64)
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| EnvFilter::new("kbve_agent=info"))
                .add_directive(jedi::jwks::HS256_LOG.parse().expect("a log directive")),
        )
        .init();

    let path = std::env::var("AGENT_LEDGER")
        .map(PathBuf::from)
        .unwrap_or_else(|_| "agent.db".into());
    let cap = cap_from_env();
    let store = Store::open(&path).await?;
    let ledger = Ledger::new(store.clone(), cap).await?;
    tracing::info!(ledger = %path.display(), cap_micro_usd = cap, "ledger open");

    let auth = StaffAuth::from_env();
    tracing::info!(staff_api = auth.is_some(), "staff auth");

    if let (Ok(url), Ok(anon)) = (
        std::env::var("SUPABASE_URL"),
        std::env::var("SUPABASE_ANON_KEY"),
    ) {
        jedi::key_auth::init_api_keys(url, anon);
    }
    let memory = Memory::from_env();
    tracing::info!(memory = memory.is_some(), "memory routes");

    let addr = std::env::var("AGENT_ADDR").unwrap_or_else(|_| "0.0.0.0:8080".into());
    let listener = tokio::net::TcpListener::bind(&addr).await?;
    tracing::info!(%addr, "agent listening");
    let state = Arc::new(AppState {
        auth,
        ledger,
        memory,
        tasks: Tasks::new(store),
    });
    axum::serve(listener, router(state))
        .with_graceful_shutdown(shutdown_signal())
        .await?;
    Ok(())
}

async fn shutdown_signal() {
    let ctrl_c = async {
        let _ = tokio::signal::ctrl_c().await;
    };

    #[cfg(unix)]
    let terminate = async {
        match tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()) {
            Ok(mut sig) => {
                sig.recv().await;
            }
            Err(_) => std::future::pending::<()>().await,
        }
    };

    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();

    tokio::select! {
        _ = ctrl_c => {}
        _ = terminate => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::body::Body;
    use axum::http::Request;
    use tower::ServiceExt;

    async fn app(dir: &tempfile::TempDir, auth: Option<StaffAuth>) -> Router {
        let store = Store::open(&dir.path().join("agent.db")).await.unwrap();
        router(Arc::new(AppState {
            auth,
            ledger: Ledger::new(store.clone(), 1).await.unwrap(),
            memory: None,
            tasks: Tasks::new(store),
        }))
    }

    async fn status(app: Router, uri: &str) -> StatusCode {
        let req = Request::get(uri).body(Body::empty()).unwrap();
        app.oneshot(req).await.unwrap().status()
    }

    #[tokio::test]
    async fn health_needs_no_session() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(
            status(app(&dir, None).await, "/health").await,
            StatusCode::OK
        );
    }

    #[tokio::test]
    async fn spend_needs_a_session() {
        let dir = tempfile::tempdir().unwrap();
        let auth = Some(StaffAuth::with_secret("s"));
        assert_eq!(
            status(app(&dir, auth).await, "/v1/spend").await,
            StatusCode::UNAUTHORIZED
        );
    }

    #[tokio::test]
    async fn spend_is_off_without_auth_configured() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(
            status(app(&dir, None).await, "/v1/spend").await,
            StatusCode::SERVICE_UNAVAILABLE
        );
    }
}
