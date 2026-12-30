use std::sync::{Arc, Mutex};

use axum::{
    Json, Router,
    body::{Body, Bytes},
    extract::Path,
    http::{HeaderMap, Request, StatusCode, header},
    response::IntoResponse,
    routing::{get, post},
};
use base64::Engine;
use http_body_util::BodyExt;
use jedi::jwt_cache::JwtCache;
use jedi::supabase::SupabaseConfig;
use serde_json::{Value, json};
use tower::ServiceExt;

use crate::captcha::Captcha;
use crate::discord::Discord;
use crate::state::AppState;
use crate::vote::Ballot;

pub const LISTING: &str = "900000000000000001";
pub const BOT: &str = "900000000000000002";
pub const HUMAN: &str = "900000000000000003";

pub type Calls = Arc<Mutex<Vec<(String, Value)>>>;

/// How PostgREST answers one function or table read.
pub type Answer = fn(&str, &Value) -> (StatusCode, Value);

pub fn missing() -> (StatusCode, Value) {
    (
        StatusCode::NOT_FOUND,
        json!({"code": "PGRST202", "message": "Could not find the function"}),
    )
}

pub fn ok(v: Value) -> (StatusCode, Value) {
    (StatusCode::OK, v)
}

async fn serve(app: Router) -> String {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    format!("http://{addr}")
}

/// GoTrue taking any token as `u1`, hCaptcha passing only "pass", Discord
/// knowing BOT as a bot, HUMAN as a person and invite `ours` as LISTING's,
/// and PostgREST answering every `service_*` call and table read with
/// `answer`, recording each as (name, args). A table read records its
/// query string as the args.
pub async fn mock(answer: Answer) -> (AppState, Calls) {
    let calls: Calls = Arc::default();
    let (rpc_calls, table_calls, dm_calls) = (calls.clone(), calls.clone(), calls.clone());
    let app = Router::new()
        .route(
            "/auth/v1/user",
            get(|| async { Json(json!({"id": "u1", "role": "authenticated"})) }),
        )
        .route(
            "/siteverify",
            post(|body: String| async move {
                Json(json!({"success": body.contains("response=pass")}))
            }),
        )
        .route(
            "/discord/users/{id}",
            get(|Path(id): Path<String>| async move {
                match id.as_str() {
                    BOT => Json(json!({"id": BOT, "username": "Botty", "avatar": "av", "bot": true}))
                        .into_response(),
                    HUMAN => Json(json!({"id": HUMAN, "username": "Person", "avatar": null}))
                        .into_response(),
                    _ => StatusCode::NOT_FOUND.into_response(),
                }
            }),
        )
        .route(
            "/discord/invites/{code}",
            get(|Path(code): Path<String>| async move {
                match code.as_str() {
                    "ours" => Json(json!({
                        "guild": {"id": LISTING, "name": "Our Guild", "icon": "abc"},
                        "approximate_member_count": 42,
                        "approximate_presence_count": 7
                    }))
                    .into_response(),
                    "theirs" => {
                        Json(json!({"guild": {"id": "900000000000000777"}})).into_response()
                    }
                    "flaky" => StatusCode::TOO_MANY_REQUESTS.into_response(),
                    _ => StatusCode::NOT_FOUND.into_response(),
                }
            }),
        )
        .route(
            "/discord/users/@me/channels",
            post(move |Json(args): Json<Value>| async move {
                dm_calls.lock().unwrap().push(("discord:channel".into(), args));
                Json(json!({"id": "c1"}))
            }),
        )
        .route(
            "/discord/channels/{id}/messages",
            post(|| async { Json(json!({"id": "m1"})) }),
        )
        .route(
            "/rest/v1/rpc/{function}",
            post(move |Path(function): Path<String>, Json(args): Json<Value>| async move {
                // JwtCache asks for staff_permissions on the same host.
                if function.starts_with("service_") || function == "is_moderator" {
                    rpc_calls.lock().unwrap().push((function.clone(), args.clone()));
                    let (status, body) = answer(&function, &args);
                    (status, Json(body)).into_response()
                } else {
                    StatusCode::NOT_FOUND.into_response()
                }
            }),
        )
        .route(
            "/rest/v1/{table}",
            get(
                move |Path(table): Path<String>,
                      axum::extract::RawQuery(query): axum::extract::RawQuery| async move {
                    let query = json!(query.unwrap_or_default());
                    table_calls.lock().unwrap().push((table.clone(), query.clone()));
                    let (status, body) = answer(&table, &query);
                    (status, Json(body)).into_response()
                },
            ),
        );
    let url = serve(app).await;
    let state = AppState {
        jwt: Some(JwtCache::new(url.clone(), "anon".into())),
        captcha: Captcha::new("secret".into(), format!("{url}/siteverify")),
        ballot: Ballot::from_config(&SupabaseConfig {
            url: url.clone(),
            service_role_key: Some("service-key".into()),
        }),
        discord: Some(Discord::with_token("bot", format!("{url}/discord"))),
        ..AppState::default()
    };
    (state, calls)
}

pub fn token() -> String {
    let claims = base64::engine::general_purpose::URL_SAFE_NO_PAD
        .encode(json!({"sub": "u1", "exp": 4_102_444_800_i64}).to_string());
    format!("e30.{claims}.sig")
}

pub fn request(method: &str, uri: &str, auth: bool, body: Option<Value>) -> Request<Body> {
    let mut req = Request::builder().method(method).uri(uri);
    if auth {
        req = req.header(header::AUTHORIZATION, format!("Bearer {}", token()));
    }
    match body {
        Some(b) => req
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(b.to_string()))
            .unwrap(),
        None => req.body(Body::empty()).unwrap(),
    }
}

pub async fn send_raw(state: AppState, req: Request<Body>) -> (StatusCode, HeaderMap, Bytes) {
    let res = crate::http::router(Arc::new(state))
        .oneshot(req)
        .await
        .unwrap();
    let (parts, body) = res.into_parts();
    (
        parts.status,
        parts.headers,
        body.collect().await.unwrap().to_bytes(),
    )
}

pub async fn send(state: AppState, req: Request<Body>) -> (StatusCode, Value) {
    let (status, _, bytes) = send_raw(state, req).await;
    (status, serde_json::from_slice(&bytes).unwrap_or_default())
}

pub fn called(calls: &Calls, name: &str) -> Vec<Value> {
    calls
        .lock()
        .unwrap()
        .iter()
        .filter(|(n, _)| n == name)
        .map(|(_, a)| a.clone())
        .collect()
}
