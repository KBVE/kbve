use std::sync::Arc;
use std::time::Duration;

use axum::{
    Json, Router,
    extract::{Path, State},
    http::{HeaderName, HeaderValue, StatusCode, header},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use serde_json::json;
use tower_http::set_header::SetResponseHeaderLayer;

use crate::lots;
use crate::players::is_texture_hash;
use crate::state::AppState;

pub const REQUEST_TIMEOUT: Duration = Duration::from_secs(10);

pub fn router(state: Arc<AppState>) -> Router {
    let max_inflight = std::thread::available_parallelism().map_or(1, |n| n.get()) * 1024;

    let middleware = tower::ServiceBuilder::new()
        .layer(
            tower_http::trace::TraceLayer::new_for_http().make_span_with(
                tower_http::trace::DefaultMakeSpan::new().level(tracing::Level::INFO),
            ),
        )
        .layer(tower_http::cors::CorsLayer::permissive())
        .layer(SetResponseHeaderLayer::overriding(
            header::X_CONTENT_TYPE_OPTIONS,
            HeaderValue::from_static("nosniff"),
        ))
        .layer(SetResponseHeaderLayer::overriding(
            header::X_FRAME_OPTIONS,
            HeaderValue::from_static("DENY"),
        ))
        .layer(SetResponseHeaderLayer::overriding(
            HeaderName::from_static("referrer-policy"),
            HeaderValue::from_static("strict-origin-when-cross-origin"),
        ))
        .layer(axum::error_handling::HandleErrorLayer::new(
            |err: tower::BoxError| async move {
                if err.is::<tower::timeout::error::Elapsed>() {
                    (StatusCode::REQUEST_TIMEOUT, "request timed out")
                } else if err.is::<tower::load_shed::error::Overloaded>() {
                    (StatusCode::SERVICE_UNAVAILABLE, "service overloaded")
                } else {
                    tracing::warn!(error = %err, "middleware error");
                    (StatusCode::INTERNAL_SERVER_ERROR, "internal server error")
                }
            },
        ))
        .load_shed()
        .layer(tower::limit::GlobalConcurrencyLimitLayer::new(max_inflight))
        .timeout(REQUEST_TIMEOUT)
        .layer(tower_http::limit::RequestBodyLimitLayer::new(64 * 1024));

    Router::new()
        .route("/health", get(health))
        .route("/api/v1/mc/players", get(players))
        .route("/api/v1/mc/textures/{hash}", get(texture))
        .route("/api/v1/mc/lots/schematics", get(lots::list_schematics))
        .route("/api/v1/mc/lots/builds-open", get(lots::builds_open))
        .route("/api/v1/mc/lots/vacant", get(lots::list_vacant))
        .route("/api/v1/mc/lots/viewport", get(lots::list_viewport))
        .route("/api/v1/mc/lots/me/active", get(lots::list_my_active))
        .route(
            "/api/v1/mc/lots/me/transitional",
            get(lots::list_my_transitional),
        )
        .route("/api/v1/mc/lots/me/builds", get(lots::list_my_builds))
        .route("/api/v1/mc/lots/me/purchase", post(lots::me_purchase))
        .route("/api/v1/mc/lots/me/queue-build", post(lots::me_queue_build))
        .route(
            "/api/v1/mc/lots/me/queue-demolish",
            post(lots::me_queue_demolish),
        )
        .layer(middleware)
        .with_state(state)
}

async fn health() -> Json<serde_json::Value> {
    Json(json!({ "status": "ok", "version": env!("CARGO_PKG_VERSION") }))
}

async fn players(State(state): State<Arc<AppState>>) -> Response {
    if !state.players.is_configured() {
        return (
            StatusCode::SERVICE_UNAVAILABLE,
            Json(json!({ "error": "MC player service not configured" })),
        )
            .into_response();
    }
    (
        [(
            header::CACHE_CONTROL,
            "public, max-age=10, stale-while-revalidate=10",
        )],
        Json(state.players.get_players().await),
    )
        .into_response()
}

async fn texture(State(state): State<Arc<AppState>>, Path(hash): Path<String>) -> Response {
    if !is_texture_hash(&hash) {
        return StatusCode::BAD_REQUEST.into_response();
    }
    match state.players.fetch_texture(&hash).await {
        Some(bytes) => (
            [
                (header::CONTENT_TYPE, "image/png"),
                (header::CACHE_CONTROL, "public, max-age=86400, immutable"),
            ],
            bytes,
        )
            .into_response(),
        None => StatusCode::NOT_FOUND.into_response(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::body::Body;
    use axum::http::Request;
    use http_body_util::BodyExt;
    use tower::ServiceExt;

    async fn call(req: Request<Body>) -> (StatusCode, serde_json::Value) {
        let res = router(Arc::new(AppState::default()))
            .oneshot(req)
            .await
            .unwrap();
        let status = res.status();
        let bytes = res.into_body().collect().await.unwrap().to_bytes();
        (
            status,
            serde_json::from_slice(&bytes).unwrap_or(serde_json::Value::Null),
        )
    }

    fn get(uri: &str) -> Request<Body> {
        Request::get(uri).body(Body::empty()).unwrap()
    }

    #[tokio::test]
    async fn health_answers() {
        let (status, body) = call(get("/health")).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body["status"], "ok");
    }

    #[tokio::test]
    async fn players_without_rcon_is_unavailable() {
        let (status, body) = call(get("/api/v1/mc/players")).await;
        assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(body["error"], "MC player service not configured");
    }

    #[tokio::test]
    async fn a_malformed_texture_hash_is_refused() {
        let (status, _) = call(get("/api/v1/mc/textures/not-a-hash")).await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
    }

    #[tokio::test]
    async fn public_lot_reads_without_a_database_are_unavailable() {
        for uri in ["/api/v1/mc/lots/schematics", "/api/v1/mc/lots/builds-open"] {
            let (status, body) = call(get(uri)).await;
            assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE, "{uri}");
            assert_eq!(body["error"], "Lot service unavailable", "{uri}");
        }
    }

    #[tokio::test]
    async fn lot_reads_need_a_session() {
        for uri in [
            "/api/v1/mc/lots/vacant",
            "/api/v1/mc/lots/me/active",
            "/api/v1/mc/lots/me/transitional",
            "/api/v1/mc/lots/me/builds",
            "/api/v1/mc/lots/viewport?min_chunk_x=0&max_chunk_x=1&min_chunk_z=0&max_chunk_z=1",
        ] {
            let (status, body) = call(get(uri)).await;
            assert_eq!(status, StatusCode::UNAUTHORIZED, "{uri}");
            assert_eq!(body["error"], "Missing authentication", "{uri}");
        }
    }

    #[tokio::test]
    async fn lot_writes_need_a_session() {
        let body = json!({
            "lot_id": "lot_1",
            "schematic_id": "cottage",
            "idempotency_key": "00000000-0000-0000-0000-000000000001"
        })
        .to_string();
        for uri in [
            "/api/v1/mc/lots/me/purchase",
            "/api/v1/mc/lots/me/queue-build",
            "/api/v1/mc/lots/me/queue-demolish",
        ] {
            let req = Request::post(uri)
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(body.clone()))
                .unwrap();
            let (status, _) = call(req).await;
            assert_eq!(status, StatusCode::UNAUTHORIZED, "{uri}");
        }
    }

    #[tokio::test]
    async fn a_token_without_an_auth_service_is_unavailable() {
        let req = Request::get("/api/v1/mc/lots/me/active")
            .header(header::AUTHORIZATION, "Bearer abc.def.ghi")
            .body(Body::empty())
            .unwrap();
        let (status, body) = call(req).await;
        assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(body["error"], "Auth service unavailable");
    }
}
