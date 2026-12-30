use std::sync::Arc;

use axum::{
    Json, Router,
    body::Bytes,
    extract::{Path, Query, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use hmac::{Hmac, KeyInit, Mac};
use jedi::jwt_cache::{JwtCache, JwtCacheError, staff_perm};
use serde::Deserialize;
use serde_json::{Value, json};
use sha2::Sha256;
use uuid::Uuid;

use crate::def::Definition;
use crate::exec::Engine;
use crate::store::TriggerKind;

pub enum Auth {
    Jwt(JwtCache),
    /// Every caller holds these permissions; tests only.
    #[cfg(test)]
    Fixed(i32),
}

pub struct AppState {
    pub defs: Vec<Definition>,
    pub load_errors: Vec<String>,
    pub runtimes: Value,
    pub engine: Arc<Engine>,
    pub auth: Option<Auth>,
    pub hook_secret: Option<String>,
    pub seen_hooks: std::sync::Mutex<std::collections::HashMap<Vec<u8>, i64>>,
}

/// How far a webhook's timestamp may be from ours, either way.
const HOOK_SKEW_SECS: i64 = 300;

type S = Arc<AppState>;

fn err(status: StatusCode, msg: impl Into<String>) -> Response {
    (status, Json(json!({ "error": msg.into() }))).into_response()
}

struct Caller {
    id: Option<Uuid>,
}

/// Same shape as ballot's: the refusal is the response itself.
#[allow(clippy::result_large_err)]
async fn caller(state: &AppState, headers: &HeaderMap, need: i32) -> Result<Caller, Response> {
    match state.auth.as_ref() {
        None => Err(err(
            StatusCode::SERVICE_UNAVAILABLE,
            "auth is not configured",
        )),
        #[cfg(test)]
        Some(Auth::Fixed(perms)) => {
            if perms & need != 0 {
                Ok(Caller { id: None })
            } else {
                Err(err(StatusCode::FORBIDDEN, "staff access required"))
            }
        }
        Some(Auth::Jwt(jwt)) => {
            let token = jedi::request::extract_request_token(headers)
                .ok_or_else(|| err(StatusCode::UNAUTHORIZED, "sign in first"))?;
            let info = jwt.verify_staff(&token).await.map_err(|e| match e {
                JwtCacheError::StaffUnavailable => err(
                    StatusCode::SERVICE_UNAVAILABLE,
                    "your permissions could not be checked, try again in a moment",
                ),
                _ => err(StatusCode::UNAUTHORIZED, "session is not valid"),
            })?;
            if !info.has_permission(need) {
                return Err(err(StatusCode::FORBIDDEN, "staff access required"));
            }
            Ok(Caller {
                id: Uuid::parse_str(&info.user_id).ok(),
            })
        }
    }
}

pub fn router(state: S) -> Router {
    Router::new()
        .route("/health", get(|| async { "ok" }))
        .route("/api/workflows", get(overview))
        .route("/api/workflows/runs", get(list_runs).post(start_run))
        .route("/api/workflows/runs/{id}", get(get_run))
        .route("/api/workflows/runs/{id}/cancel", post(cancel_run))
        .route("/api/workflows/hooks/{slug}", post(hook))
        .layer(tower_http::limit::RequestBodyLimitLayer::new(256 * 1024))
        .layer(tower_http::trace::TraceLayer::new_for_http())
        .with_state(state)
}

async fn overview(State(s): State<S>, headers: HeaderMap) -> Response {
    if let Err(r) = caller(&s, &headers, staff_perm::DASHBOARD_VIEW).await {
        return r;
    }
    Json(json!({
        "definitions": s.defs,
        "runtimes": s.runtimes,
        "errors": s.load_errors,
    }))
    .into_response()
}

#[derive(Deserialize)]
struct ListQuery {
    slug: Option<String>,
    limit: Option<u32>,
}

async fn list_runs(State(s): State<S>, headers: HeaderMap, Query(q): Query<ListQuery>) -> Response {
    if let Err(r) = caller(&s, &headers, staff_perm::DASHBOARD_VIEW).await {
        return r;
    }
    let limit = q.limit.unwrap_or(25).clamp(1, 100);
    match s.engine.store().list(q.slug.as_deref(), limit).await {
        Ok(runs) => Json(json!({ "runs": runs })).into_response(),
        Err(e) => err(StatusCode::BAD_GATEWAY, e),
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct StartBody {
    slug: String,
    #[serde(default)]
    input: Value,
}

async fn start_run(
    State(s): State<S>,
    headers: HeaderMap,
    body: Option<Json<StartBody>>,
) -> Response {
    let who = match caller(&s, &headers, staff_perm::DASHBOARD_MANAGE).await {
        Ok(c) => c,
        Err(r) => return r,
    };
    let Some(Json(body)) = body else {
        return err(StatusCode::BAD_REQUEST, "body must be {slug, input}");
    };
    let Some(def) = s.defs.iter().find(|d| d.slug == body.slug) else {
        return err(StatusCode::NOT_FOUND, "no such workflow");
    };
    if !def.trigger.manual {
        return err(StatusCode::CONFLICT, "this workflow is not started by hand");
    }
    match s
        .engine
        .start(def, &body.input, who.id, TriggerKind::Manual)
        .await
    {
        Ok(id) => (StatusCode::ACCEPTED, Json(json!({ "id": id }))).into_response(),
        Err(e) => err(StatusCode::BAD_REQUEST, e),
    }
}

async fn get_run(State(s): State<S>, headers: HeaderMap, Path(id): Path<Uuid>) -> Response {
    if let Err(r) = caller(&s, &headers, staff_perm::DASHBOARD_VIEW).await {
        return r;
    }
    match s.engine.store().get(id).await {
        Ok(Some(d)) => Json(d).into_response(),
        Ok(None) => err(StatusCode::NOT_FOUND, "no such run"),
        Err(e) => err(StatusCode::BAD_GATEWAY, e),
    }
}

async fn cancel_run(State(s): State<S>, headers: HeaderMap, Path(id): Path<Uuid>) -> Response {
    if let Err(r) = caller(&s, &headers, staff_perm::DASHBOARD_MANAGE).await {
        return r;
    }
    if s.engine.cancel(id) {
        (StatusCode::ACCEPTED, Json(json!({ "canceled": id }))).into_response()
    } else {
        err(StatusCode::CONFLICT, "that run is not in flight here")
    }
}

/// `x-kbve-timestamp: <unix seconds>` and
/// `x-kbve-signature: sha256=<hex hmac of "<timestamp>.<slug>.<raw body>">`,
/// keyed by WORKFLOWS_HOOK_SECRET. The body is the run's input. Binding the
/// slug stops a signature for one hook starting another; the timestamp and
/// the seen-set stop a captured request being replayed.
async fn hook(
    State(s): State<S>,
    headers: HeaderMap,
    Path(slug): Path<String>,
    body: Bytes,
) -> Response {
    let Some(secret) = s.hook_secret.as_deref() else {
        return err(
            StatusCode::SERVICE_UNAVAILABLE,
            "webhooks are not configured",
        );
    };
    let Some(def) = s.defs.iter().find(|d| d.slug == slug && d.trigger.webhook) else {
        return err(StatusCode::NOT_FOUND, "no such webhook");
    };
    let sig = headers
        .get("x-kbve-signature")
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("sha256="))
        .and_then(|h| hex::decode(h).ok());
    let Some(sig) = sig else {
        return err(StatusCode::UNAUTHORIZED, "missing signature");
    };
    let now = jiff::Timestamp::now().as_second();
    let Some(ts) = headers
        .get("x-kbve-timestamp")
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.parse::<i64>().ok())
        .filter(|t| (now - t).abs() <= HOOK_SKEW_SECS)
    else {
        return err(StatusCode::UNAUTHORIZED, "missing or stale timestamp");
    };
    let Ok(mut mac) = Hmac::<Sha256>::new_from_slice(secret.as_bytes()) else {
        return err(StatusCode::SERVICE_UNAVAILABLE, "bad webhook secret");
    };
    mac.update(format!("{ts}.{slug}.").as_bytes());
    mac.update(&body);
    if mac.verify_slice(&sig).is_err() {
        return err(StatusCode::UNAUTHORIZED, "bad signature");
    }
    {
        let mut seen = s.seen_hooks.lock().unwrap();
        seen.retain(|_, t| now - *t <= HOOK_SKEW_SECS);
        if seen.insert(sig, ts).is_some() {
            return err(StatusCode::CONFLICT, "this request was already accepted");
        }
    }
    let input: Value = if body.is_empty() {
        Value::Null
    } else {
        match serde_json::from_slice(&body) {
            Ok(v) => v,
            Err(e) => return err(StatusCode::BAD_REQUEST, format!("body is not JSON: {e}")),
        }
    };
    match s
        .engine
        .start(def, &input, None, TriggerKind::Webhook)
        .await
    {
        Ok(id) => (StatusCode::ACCEPTED, Json(json!({ "id": id }))).into_response(),
        Err(e) => err(StatusCode::BAD_REQUEST, e),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::exec::{Connector, Started};
    use crate::store::MemoryStore;
    use async_trait::async_trait;
    use axum::body::Body;
    use axum::http::Request;
    use http_body_util::BodyExt;
    use tower::ServiceExt;

    struct Echo;

    #[async_trait]
    impl Connector for Echo {
        async fn call(&self, a: &crate::def::Action, _: &Started) -> Result<Value, String> {
            Ok(json!(a.target()))
        }
    }

    fn app(perms: i32) -> Router {
        app_with(Auth::Fixed(perms))
    }

    fn app_with(auth: Auth) -> Router {
        let def = crate::def::parse(
            "hello",
            "---\ntitle: Hello\nworkflow:\n  trigger: { webhook: true }\n  input:\n    who: { default: you }\n  steps:\n    - id: a\n      edge: { function: health }\n---\n",
        )
        .unwrap()
        .unwrap();
        router(Arc::new(AppState {
            defs: vec![def],
            load_errors: vec![],
            runtimes: json!({}),
            engine: Engine::new(Arc::new(Echo), Arc::new(MemoryStore::default())),
            auth: Some(auth),
            hook_secret: Some("s3cret".into()),
            seen_hooks: Default::default(),
        }))
    }

    async fn call(app: &Router, req: Request<Body>) -> (StatusCode, Value) {
        let resp = app.clone().oneshot(req).await.unwrap();
        let status = resp.status();
        let bytes = resp.into_body().collect().await.unwrap().to_bytes();
        (
            status,
            serde_json::from_slice(&bytes).unwrap_or(Value::Null),
        )
    }

    fn post_json(uri: &str, body: Value) -> Request<Body> {
        Request::post(uri)
            .header("content-type", "application/json")
            .body(Body::from(body.to_string()))
            .unwrap()
    }

    #[tokio::test]
    async fn viewers_read_but_only_managers_start() {
        let view = app(staff_perm::DASHBOARD_VIEW);
        let (s, v) = call(
            &view,
            Request::get("/api/workflows").body(Body::empty()).unwrap(),
        )
        .await;
        assert_eq!(s, StatusCode::OK);
        assert_eq!(v["definitions"][0]["slug"], "hello");
        let (s, _) = call(
            &view,
            post_json("/api/workflows/runs", json!({ "slug": "hello" })),
        )
        .await;
        assert_eq!(s, StatusCode::FORBIDDEN);

        let manage = app(staff_perm::DASHBOARD_VIEW | staff_perm::DASHBOARD_MANAGE);
        let (s, v) = call(
            &manage,
            post_json(
                "/api/workflows/runs",
                json!({ "slug": "hello", "input": { "who": "me" } }),
            ),
        )
        .await;
        assert_eq!(s, StatusCode::ACCEPTED);
        let id = v["id"].as_str().unwrap().to_string();
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        let (s, v) = call(
            &manage,
            Request::get(format!("/api/workflows/runs/{id}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await;
        assert_eq!(s, StatusCode::OK);
        assert_eq!(v["status"], "succeeded");
        assert_eq!(v["input"], json!({ "who": "me" }));
        assert_eq!(v["steps"][0]["output"], "health");
    }

    #[tokio::test]
    async fn a_failed_staff_lookup_is_try_again_not_a_refusal() {
        for (lookup, want) in [
            (StatusCode::BAD_GATEWAY, StatusCode::SERVICE_UNAVAILABLE),
            (StatusCode::OK, StatusCode::FORBIDDEN),
        ] {
            let supabase = Router::new()
                .route(
                    "/auth/v1/user",
                    get(|| async { Json(json!({ "id": "user-1" })) }),
                )
                .route(
                    "/rest/v1/rpc/staff_permissions",
                    post(move || async move { (lookup, "0") }),
                );
            let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
            let url = format!("http://{}", listener.local_addr().unwrap());
            tokio::spawn(async move { axum::serve(listener, supabase).await });
            let app = app_with(Auth::Jwt(JwtCache::new(url, "anon".into())));
            let req = Request::get("/api/workflows")
                // Unsigned, expires in 2100.
                .header("authorization", "Bearer h.eyJleHAiOjQxMDI0NDQ4MDB9.s")
                .body(Body::empty())
                .unwrap();
            let (s, v) = call(&app, req).await;
            assert_eq!(s, want, "{v}");
        }
    }

    #[tokio::test]
    async fn unknown_workflows_and_bad_input_are_refused() {
        let manage = app(staff_perm::DASHBOARD_MANAGE);
        let (s, _) = call(
            &manage,
            post_json("/api/workflows/runs", json!({ "slug": "nope" })),
        )
        .await;
        assert_eq!(s, StatusCode::NOT_FOUND);
        let (s, v) = call(
            &manage,
            post_json(
                "/api/workflows/runs",
                json!({ "slug": "hello", "input": { "x": 1 } }),
            ),
        )
        .await;
        assert_eq!(s, StatusCode::BAD_REQUEST);
        assert!(v["error"].as_str().unwrap().contains("unknown input"));
    }

    #[tokio::test]
    async fn a_webhook_needs_the_right_signature() {
        let a = app(0);
        let body = r#"{"who":"hook"}"#;
        let ts = jiff::Timestamp::now().as_second();
        let sign = |ts: i64, slug: &str| {
            let mut mac = Hmac::<Sha256>::new_from_slice(b"s3cret").unwrap();
            mac.update(format!("{ts}.{slug}.{body}").as_bytes());
            hex::encode(mac.finalize().into_bytes())
        };
        let good = sign(ts, "hello");
        let req_at = |sig: &str, ts: i64| {
            Request::post("/api/workflows/hooks/hello")
                .header("x-kbve-timestamp", ts.to_string())
                .header("x-kbve-signature", format!("sha256={sig}"))
                .body(Body::from(body))
                .unwrap()
        };
        let (s, _) = call(&a, req_at(&"0".repeat(64), ts)).await;
        assert_eq!(s, StatusCode::UNAUTHORIZED);
        let (s, _) = call(&a, req_at(&sign(ts, "other"), ts)).await;
        assert_eq!(s, StatusCode::UNAUTHORIZED, "a signature for another hook");
        let old = ts - 600;
        let (s, _) = call(&a, req_at(&sign(old, "hello"), old)).await;
        assert_eq!(s, StatusCode::UNAUTHORIZED, "stale");
        let (s, v) = call(&a, req_at(&good, ts)).await;
        assert_eq!(s, StatusCode::ACCEPTED, "{v}");
        let (s, _) = call(&a, req_at(&good, ts)).await;
        assert_eq!(s, StatusCode::CONFLICT, "replayed");
    }
}
