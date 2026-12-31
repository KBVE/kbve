use std::sync::Arc;
use std::time::Duration;

use axum::{
    Json, Router,
    extract::State,
    http::{HeaderName, HeaderValue, StatusCode, header},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use serde_json::json;
use tower_http::set_header::SetResponseHeaderLayer;

use crate::api;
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
        // Shed at the shared limit; the timeout counts only admitted work.
        .load_shed()
        .layer(tower::limit::GlobalConcurrencyLimitLayer::new(max_inflight))
        .timeout(REQUEST_TIMEOUT)
        .layer(tower_http::limit::RequestBodyLimitLayer::new(1024 * 1024));

    Router::new()
        .route("/health", get(health))
        .route("/api/v1/bbs/claim", post(api::claim_code))
        .route("/api/v1/bbs/claim/inspect", post(api::inspect_code))
        .route("/api/v1/bbs/status", get(api::status))
        .with_state(state)
        .layer(middleware)
}

/// Ready while any listener is up: one replica serves the claim API too, so a
/// dead port alone should not take the rest of the board out of the Service.
async fn health(State(state): State<Arc<AppState>>) -> Response {
    let listeners = state.listeners.snapshot();
    let up = listeners.is_empty() || listeners.iter().any(|&(_, up)| up);
    let detail: serde_json::Map<String, serde_json::Value> = listeners
        .into_iter()
        .map(|(name, up)| (name.to_string(), up.into()))
        .collect();
    let status = if up {
        StatusCode::OK
    } else {
        StatusCode::SERVICE_UNAVAILABLE
    };
    let body = json!({
        "status": if up { "ok" } else { "down" },
        "listeners": detail,
        "kv_l2": jedi::state::kv::health_detail(state.kv.as_deref()),
    });
    (status, Json(body)).into_response()
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::Json;
    use axum::body::Body;
    use axum::http::{HeaderMap, Request};
    use base64::Engine;
    use http_body_util::BodyExt;
    use jedi::jwt_cache::JwtCache;
    use serde_json::json;
    use tower::ServiceExt;

    async fn send(state: AppState, req: Request<Body>) -> (StatusCode, HeaderMap, String) {
        let res = router(Arc::new(state)).oneshot(req).await.unwrap();
        let status = res.status();
        let headers = res.headers().clone();
        let bytes = res.into_body().collect().await.unwrap().to_bytes();
        (
            status,
            headers,
            String::from_utf8_lossy(&bytes).into_owned(),
        )
    }

    fn claim(body: &str, token: Option<&str>) -> Request<Body> {
        let mut req =
            Request::post("/api/v1/bbs/claim").header(header::CONTENT_TYPE, "application/json");
        if let Some(t) = token {
            req = req.header(header::AUTHORIZATION, format!("Bearer {t}"));
        }
        req.body(Body::from(body.to_string())).unwrap()
    }

    /// A GoTrue on loopback that accepts any token as `user`, so the claim can
    /// be redeemed without Supabase.
    async fn fake_gotrue(user: &'static str) -> JwtCache {
        let app = Router::new().route(
            "/auth/v1/user",
            get(move || async move {
                Json(json!({"id": user, "email": "u@kbve.com", "role": "authenticated"}))
            }),
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        JwtCache::new(format!("http://{addr}"), "anon".into())
    }

    fn token(sub: &str) -> String {
        let claims = base64::engine::general_purpose::URL_SAFE_NO_PAD
            .encode(json!({"sub": sub, "exp": 4_102_444_800_i64}).to_string());
        format!("e30.{claims}.sig")
    }

    #[tokio::test]
    async fn health_is_ok() {
        let (status, _, body) = send(
            AppState::default(),
            Request::get("/health").body(Body::empty()).unwrap(),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        let body: serde_json::Value = serde_json::from_str(&body).unwrap();
        assert_eq!(body["status"], "ok");
        assert_eq!(body.get("kv_l2"), Some(&serde_json::Value::Null));
    }

    /// Opens a board on `addrs` (petscii, ansi, ssh), waits until `up` of its
    /// listeners have bound, and reads `/health`.
    async fn health_of(addrs: [&str; 3], up: usize) -> (StatusCode, serde_json::Value) {
        let state = Arc::new(AppState::default());
        let [petscii, ansi, ssh] = addrs.map(String::from);
        crate::bbs::open_for_test(crate::bbs::Addrs { petscii, ansi, ssh }, state.clone());
        tokio::time::timeout(Duration::from_secs(10), async {
            while state.listeners.snapshot().iter().filter(|l| l.1).count() < up {
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
        })
        .await
        .expect("the free ports bind");
        // Time for the taken port's bind to fail, or be wrongly counted as up.
        tokio::time::sleep(Duration::from_millis(50)).await;
        let res = router(state)
            .oneshot(Request::get("/health").body(Body::empty()).unwrap())
            .await
            .unwrap();
        let status = res.status();
        let bytes = res.into_body().collect().await.unwrap().to_bytes();
        (status, serde_json::from_slice(&bytes).unwrap())
    }

    const FREE: &str = "127.0.0.1:0";

    #[tokio::test]
    async fn one_listener_down_is_named_and_the_board_stays_ready() {
        let held = tokio::net::TcpListener::bind(FREE).await.unwrap();
        let taken = held.local_addr().unwrap().to_string();
        for (addrs, down) in [
            ([taken.as_str(), FREE, FREE], "petscii"),
            ([FREE, taken.as_str(), FREE], "ansi"),
            ([FREE, FREE, taken.as_str()], "ssh"),
            ([FREE, "not an address", FREE], "ansi"),
        ] {
            let (status, body) = health_of(addrs, 2).await;
            assert_eq!(status, StatusCode::OK, "{body}");
            assert_eq!(body["status"], "ok");
            for name in ["petscii", "ansi", "ssh"] {
                assert_eq!(body["listeners"][name], name != down, "{name}: {body}");
            }
        }
    }

    #[tokio::test]
    async fn every_listener_down_is_unavailable() {
        let held = tokio::net::TcpListener::bind(FREE).await.unwrap();
        let taken = held.local_addr().unwrap().to_string();
        for addr in [taken.as_str(), "not an address"] {
            let (status, body) = health_of([addr; 3], 0).await;
            assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE, "{body}");
            assert_eq!(body["status"], "down");
            assert_eq!(
                body["listeners"],
                json!({"petscii": false, "ansi": false, "ssh": false})
            );
        }
    }

    #[tokio::test]
    async fn a_valkey_outage_shows_in_health_and_stays_ready() {
        use jedi::state::kv::{KvCache, KvCacheConfig, connect_valkey_pool};

        let pool = connect_valkey_pool("redis://127.0.0.1:1", 1).await.unwrap();
        let config = KvCacheConfig {
            l2_enabled: true,
            ..KvCacheConfig::from_env()
        };
        let state = AppState {
            kv: Some(KvCache::new(config, Some(pool))),
            ..AppState::default()
        };
        let (status, _, body) =
            send(state, Request::get("/health").body(Body::empty()).unwrap()).await;
        assert_eq!(status, StatusCode::OK);
        let body: serde_json::Value = serde_json::from_str(&body).unwrap();
        assert_eq!(body["status"], "ok");
        assert_eq!(body["kv_l2"], false);
    }

    #[tokio::test]
    async fn status_reports_the_dial_in_details() {
        let (status, _, body) = send(
            AppState::default(),
            Request::get("/api/v1/bbs/status")
                .body(Body::empty())
                .unwrap(),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        let v: serde_json::Value = serde_json::from_str(&body).unwrap();
        assert!(v["online"].is_u64(), "{body}");
        assert!(v["host"].is_string(), "{body}");
        assert!(
            v["petscii_port"].is_u64() && v["ansi_port"].is_u64(),
            "{body}"
        );
    }

    #[tokio::test]
    async fn a_claim_without_a_token_is_unauthorized() {
        let (status, _, body) =
            send(AppState::default(), claim(r#"{"code":"ABCD-EFGH"}"#, None)).await;
        assert_eq!(status, StatusCode::UNAUTHORIZED);
        assert!(body.contains("Missing authentication"), "{body}");
    }

    #[tokio::test]
    async fn a_claim_without_gotrue_is_unavailable() {
        let (status, _, _) = send(
            AppState::default(),
            claim(r#"{"code":"ABCD-EFGH"}"#, Some(&token("u1"))),
        )
        .await;
        assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
    }

    #[tokio::test]
    async fn a_malformed_code_is_refused_after_auth() {
        let state = AppState {
            jwt: Some(fake_gotrue("u-malformed").await),
            ..AppState::default()
        };
        let (status, _, _) = send(state, claim(r#"{"code":"AB"}"#, Some(&token("u1")))).await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
    }

    fn post_json(path: &str, body: &str, token: &str) -> Request<Body> {
        Request::post(path)
            .header(header::CONTENT_TYPE, "application/json")
            .header(header::AUTHORIZATION, format!("Bearer {token}"))
            .body(Body::from(body.to_string()))
            .unwrap()
    }

    #[tokio::test]
    async fn inspect_shows_the_terminal_key_and_leaves_the_code_live() {
        let slot = crate::bbs::claim::claims()
            .create(uuid::Uuid::new_v4(), Some("SHA256:abc".into()))
            .expect("a claim slot");
        let state = AppState {
            jwt: Some(fake_gotrue("u-inspector").await),
            ..AppState::default()
        };
        let body = json!({"code": slot.code}).to_string();
        let (status, _, reply) = send(
            state,
            post_json("/api/v1/bbs/claim/inspect", &body, &token("u-inspector")),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{reply}");
        let reply: serde_json::Value = serde_json::from_str(&reply).unwrap();
        assert_eq!(reply["ssh_key"], "SHA256:abc");
        assert!(crate::bbs::claim::claims().peek(&slot.code).is_some());
    }

    #[tokio::test]
    async fn a_claim_keeps_the_terminal_key_unless_asked() {
        let slot = crate::bbs::claim::claims()
            .create(uuid::Uuid::new_v4(), Some("SHA256:def".into()))
            .expect("a claim slot");
        let state = AppState {
            jwt: Some(fake_gotrue("u-victim").await),
            ..AppState::default()
        };
        let body = json!({"code": slot.code}).to_string();
        let (status, _, reply) = send(
            state,
            post_json("/api/v1/bbs/claim", &body, &token("u-victim")),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{reply}");
        let reply: serde_json::Value = serde_json::from_str(&reply).unwrap();
        assert!(reply.get("ssh_key").is_none(), "{reply}");
        assert_eq!(
            slot.wait(Duration::from_millis(50)).await.as_deref(),
            Some("u-victim")
        );
        assert!(!slot.key_saved());
    }

    #[tokio::test]
    async fn a_claim_signs_the_waiting_terminal_in() {
        let slot = crate::bbs::claim::claims()
            .create(uuid::Uuid::new_v4(), None)
            .expect("a claim slot");
        let state = AppState {
            jwt: Some(fake_gotrue("u-claimer").await),
            ..AppState::default()
        };
        let body = json!({"code": slot.code.to_ascii_lowercase()}).to_string();

        let (status, _, reply) = send(state, claim(&body, Some(&token("u-claimer")))).await;

        assert_eq!(status, StatusCode::OK, "{reply}");
        assert_eq!(
            slot.wait(Duration::from_millis(50)).await.as_deref(),
            Some("u-claimer")
        );
    }

    #[tokio::test]
    async fn an_unknown_code_is_not_found() {
        let state = AppState {
            jwt: Some(fake_gotrue("u-unknown").await),
            ..AppState::default()
        };
        let (status, _, _) = send(
            state,
            claim(r#"{"code":"2222-2222"}"#, Some(&token("u-unknown"))),
        )
        .await;
        assert_eq!(status, StatusCode::NOT_FOUND);
    }
}
