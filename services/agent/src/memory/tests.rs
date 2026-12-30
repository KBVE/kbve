use std::sync::{Arc, Mutex};

use axum::body::Body;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, Request, StatusCode};
use axum::routing::post;
use axum::{Json, Router};
use serde_json::{Value, json};
use tower::ServiceExt;

use super::embed::DIMENSIONS;
use super::*;
use crate::auth::StaffAuth;
use crate::ledger::Ledger;

const SECRET: &str = "memory-test-secret-at-least-32-bytes";
const ALICE: &str = "00000000-0000-4000-8000-00000000000a";
const BOB: &str = "00000000-0000-4000-8000-00000000000b";
const SCOPE: &str = "repo:kbve/workspace";
const MODEL: &str = "test/embed-2048";

struct FakeNote {
    id: String,
    user: String,
    scope: String,
    content: String,
    superseded_by: Option<String>,
}

#[derive(Default)]
struct Upstream {
    notes: Vec<FakeNote>,
    embedded: Vec<String>,
    calls: Vec<(String, Value)>,
}

type Shared = Arc<Mutex<Upstream>>;

async fn embeddings(
    State(up): State<Shared>,
    headers: HeaderMap,
    Json(b): Json<Value>,
) -> Json<Value> {
    assert_eq!(headers["authorization"], "Bearer embed-key");
    assert_eq!(b["model"], MODEL);
    assert_eq!(b["dimensions"], DIMENSIONS);
    let text = b["input"].as_str().unwrap().to_string();
    let mut v = vec![0.01; DIMENSIONS];
    v[text.len() % DIMENSIONS] = 1.0;
    up.lock().unwrap().embedded.push(text);
    Json(json!({ "data": [{ "embedding": v }] }))
}

/// The memory_note* functions, as far as these routes can tell them apart.
/// Recall ignores the budget, so the route's own cap is what is tested.
async fn rpc(
    State(up): State<Shared>,
    Path(name): Path<String>,
    headers: HeaderMap,
    Json(p): Json<Value>,
) -> (StatusCode, Json<Value>) {
    assert_eq!(headers["authorization"], "Bearer service-key");
    let mut up = up.lock().unwrap();
    up.calls.push((name.clone(), p.clone()));
    let user = p["p_user_id"].as_str().unwrap().to_string();
    let s = |k: &str| p[k].as_str().map(String::from);
    let answer = match name.as_str() {
        "memory_note" => {
            let dims = p["p_embedding"].as_str().unwrap().split(',').count();
            assert_eq!(dims, DIMENSIONS);
            assert_eq!(p["p_model"], MODEL);
            let (scope, content) = (s("p_scope").unwrap(), s("p_content").unwrap());
            let held = up
                .notes
                .iter_mut()
                .find(|n| n.user == user && n.scope == scope && n.content == content);
            if let Some(n) = held {
                n.superseded_by = None;
                json!(n.id)
            } else {
                let id = format!("00000000-0000-4000-8000-{:012}", up.notes.len() + 1);
                up.notes.push(FakeNote {
                    id: id.clone(),
                    user,
                    scope,
                    content,
                    superseded_by: None,
                });
                json!(id)
            }
        }
        "memory_note_recall" => {
            let scope = s("p_scope").unwrap();
            let rows: Vec<Value> = up
                .notes
                .iter()
                .filter(|n| n.user == user && n.scope == scope && n.superseded_by.is_none())
                .enumerate()
                .map(|(i, n)| {
                    json!({
                        "id": n.id, "content": n.content, "metadata": {},
                        "similarity": 0.9 - i as f64 / 100.0,
                        "created_at": "2026-12-16T00:00:00+00:00",
                    })
                })
                .collect();
            json!(rows)
        }
        "memory_note_supersede" => {
            let (old, new) = (s("p_old").unwrap(), s("p_new").unwrap());
            let new_scope = up
                .notes
                .iter()
                .find(|n| n.id == new && n.user == user && n.superseded_by.is_none())
                .map(|n| n.scope.clone());
            let old = up
                .notes
                .iter_mut()
                .find(|n| n.id == old && n.user == user && Some(&n.scope) == new_scope.as_ref());
            match old {
                Some(n) => {
                    n.superseded_by = Some(new);
                    json!(true)
                }
                None => json!(false),
            }
        }
        "memory_note_forget" => {
            let (scope, id) = (s("p_scope").unwrap(), s("p_id"));
            let before = up.notes.len();
            up.notes.retain(|n| {
                !(n.user == user && n.scope == scope && id.as_ref().is_none_or(|i| *i == n.id))
            });
            json!(before - up.notes.len())
        }
        _ => return (StatusCode::NOT_FOUND, Json(json!({}))),
    };
    (StatusCode::OK, Json(answer))
}

async fn upstream() -> (String, Shared) {
    let up = Shared::default();
    let app = Router::new()
        .route("/embeddings", post(embeddings))
        .route("/rest/v1/rpc/{name}", post(rpc))
        .with_state(up.clone());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    (format!("http://{addr}"), up)
}

struct Env {
    app: Router,
    up: Shared,
    _dir: tempfile::TempDir,
}

async fn env() -> Env {
    let (url, up) = upstream().await;
    let dir = tempfile::tempdir().unwrap();
    let file = crate::store::Store::open(&dir.path().join("agent.db"))
        .await
        .unwrap();
    let memory = Memory::new(
        Embedder::new(&url, "embed-key".into(), MODEL.into()),
        Store::new(&url, "service-key".into()),
    );
    let state = AppState {
        auth: Some(StaffAuth::with_secret(SECRET)),
        ledger: Ledger::new(file.clone(), 1).await.unwrap(),
        memory: Some(memory),
        tasks: crate::tasks::Tasks::new(file),
    };
    Env {
        app: crate::router(Arc::new(state)),
        up,
        _dir: dir,
    }
}

fn session(sub: &str, role: &str) -> String {
    let exp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs()
        + 600;
    jsonwebtoken::encode(
        &jsonwebtoken::Header::default(),
        &json!({ "sub": sub, "role": role, "exp": exp }),
        &jsonwebtoken::EncodingKey::from_secret(SECRET.as_bytes()).unwrap(),
    )
    .unwrap()
}

async fn call(env: &Env, token: Option<&str>, route: &str, body: Value) -> (StatusCode, Value) {
    let mut req =
        Request::post(format!("/v1/memory/{route}")).header("content-type", "application/json");
    if let Some(t) = token {
        req = req.header("authorization", format!("Bearer {t}"));
    }
    let res = env
        .app
        .clone()
        .oneshot(req.body(Body::from(body.to_string())).unwrap())
        .await
        .unwrap();
    let status = res.status();
    let bytes = axum::body::to_bytes(res.into_body(), usize::MAX)
        .await
        .unwrap();
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    )
}

async fn as_user(env: &Env, user: &str, route: &str, body: Value) -> Value {
    let (status, body) = call(env, Some(&session(user, "authenticated")), route, body).await;
    assert_eq!(status, StatusCode::OK, "{route}: {body}");
    body
}

async fn note(env: &Env, user: &str, content: &str) -> String {
    let b = as_user(
        env,
        user,
        "note",
        json!({ "scope": SCOPE, "content": content }),
    )
    .await;
    b["id"].as_str().unwrap().to_string()
}

async fn recalled(env: &Env, user: &str, extra: Value) -> Vec<String> {
    let mut req = json!({ "scope": SCOPE, "query": "how is moon run" });
    req.as_object_mut()
        .unwrap()
        .extend(extra.as_object().unwrap().clone());
    let b = as_user(env, user, "recall", req).await;
    b["notes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|n| n["content"].as_str().unwrap().to_string())
        .collect()
}

#[tokio::test]
async fn a_note_is_embedded_by_the_server_and_saved_as_the_caller() {
    let env = env().await;
    let b = as_user(
        &env,
        ALICE,
        "note",
        json!({
            "scope": SCOPE, "content": "moon sync is off",
            "metadata": { "source": "AGENTS.md" }, "user_id": BOB, "p_user_id": BOB,
        }),
    )
    .await;
    assert!(b["id"].is_string());
    let up = env.up.lock().unwrap();
    assert_eq!(up.embedded, ["moon sync is off"]);
    let (name, p) = &up.calls[0];
    assert_eq!(name, "memory_note");
    assert_eq!(p["p_user_id"], ALICE);
    assert_eq!(p["p_metadata"], json!({ "source": "AGENTS.md" }));
}

#[tokio::test]
async fn the_same_text_is_the_same_note() {
    let env = env().await;
    assert_eq!(note(&env, ALICE, "x").await, note(&env, ALICE, "x").await);
}

#[tokio::test]
async fn recall_embeds_the_query_and_answers_nearest_first() {
    let env = env().await;
    note(&env, ALICE, "moon sync is off").await;
    note(&env, ALICE, "never git add -A").await;
    let b = as_user(
        &env,
        ALICE,
        "recall",
        json!({ "scope": SCOPE, "query": "git" }),
    )
    .await;
    let notes = b["notes"].as_array().unwrap();
    assert_eq!(notes.len(), 2);
    assert_eq!(notes[0]["metadata"], json!({}));
    assert!(notes[0]["similarity"].as_f64() > notes[1]["similarity"].as_f64());
    let up = env.up.lock().unwrap();
    assert_eq!(up.embedded.last().unwrap(), "git");
    let (_, p) = up.calls.last().unwrap();
    assert_eq!(
        (p["p_limit"].as_u64(), p["p_max_chars"].as_u64()),
        (Some(5), Some(2000))
    );
}

#[tokio::test]
async fn owners_never_see_or_touch_each_others_notes() {
    let env = env().await;
    let a = note(&env, ALICE, "alice's finding").await;
    let b = note(&env, BOB, "bob's finding").await;
    assert_eq!(recalled(&env, ALICE, json!({})).await, ["alice's finding"]);
    assert_eq!(recalled(&env, BOB, json!({})).await, ["bob's finding"]);

    let s = as_user(&env, BOB, "supersede", json!({ "old_id": a, "new_id": b })).await;
    assert_eq!(s["superseded"], false);
    let f = as_user(&env, BOB, "forget", json!({ "scope": SCOPE, "id": a })).await;
    assert_eq!(f["forgotten"], 0);
    assert_eq!(recalled(&env, ALICE, json!({})).await, ["alice's finding"]);
}

#[tokio::test]
async fn recall_keeps_to_the_character_budget() {
    let env = env().await;
    for (c, n) in [('a', 1500), ('b', 400), ('c', 200)] {
        note(&env, ALICE, &c.to_string().repeat(n)).await;
    }
    let lens = |v: Vec<String>| v.iter().map(String::len).collect::<Vec<_>>();
    assert_eq!(lens(recalled(&env, ALICE, json!({})).await), [1500, 400]);
    assert_eq!(
        lens(recalled(&env, ALICE, json!({ "max_chars": 1900 })).await),
        [1500, 400]
    );
    assert_eq!(
        lens(recalled(&env, ALICE, json!({ "max_chars": 1899 })).await),
        [1500]
    );
    // The first note comes back whatever its length.
    assert_eq!(
        lens(recalled(&env, ALICE, json!({ "max_chars": 10 })).await),
        [1500]
    );
}

#[tokio::test]
async fn a_superseded_note_leaves_recall_and_saving_it_again_brings_it_back() {
    let env = env().await;
    let old = note(&env, ALICE, "deploys are manual").await;
    let new = note(&env, ALICE, "deploys run themselves").await;
    let s = as_user(
        &env,
        ALICE,
        "supersede",
        json!({ "old_id": old, "new_id": new }),
    )
    .await;
    assert_eq!(s["superseded"], true);
    assert_eq!(
        recalled(&env, ALICE, json!({})).await,
        ["deploys run themselves"]
    );

    note(&env, ALICE, "deploys are manual").await;
    assert_eq!(recalled(&env, ALICE, json!({})).await.len(), 2);

    let (status, _) = call(
        &env,
        Some(&session(ALICE, "authenticated")),
        "supersede",
        json!({ "old_id": old, "new_id": old }),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn forget_drops_one_note_or_the_whole_scope() {
    let env = env().await;
    let a = note(&env, ALICE, "one").await;
    note(&env, ALICE, "two").await;
    note(&env, ALICE, "three").await;
    let f = as_user(&env, ALICE, "forget", json!({ "scope": SCOPE, "id": a })).await;
    assert_eq!(f["forgotten"], 1);
    let f = as_user(&env, ALICE, "forget", json!({ "scope": SCOPE })).await;
    assert_eq!(f["forgotten"], 2);
    assert!(recalled(&env, ALICE, json!({})).await.is_empty());
}

#[tokio::test]
async fn only_a_kbve_account_is_an_owner() {
    let env = env().await;
    let body = json!({ "scope": SCOPE, "content": "x" });
    for (token, want) in [
        (None, StatusCode::UNAUTHORIZED),
        (Some("not-a-jwt".to_string()), StatusCode::UNAUTHORIZED),
        (Some(session(ALICE, "anon")), StatusCode::FORBIDDEN),
        (Some(session(ALICE, "service_role")), StatusCode::FORBIDDEN),
        (
            Some(session("not-a-uuid", "authenticated")),
            StatusCode::FORBIDDEN,
        ),
    ] {
        for route in ["note", "recall", "supersede", "forget"] {
            let (status, b) = call(&env, token.as_deref(), route, body.clone()).await;
            assert_eq!(status, want, "{route} {token:?}");
            assert!(b["error"].is_string());
        }
    }
    assert!(env.up.lock().unwrap().calls.is_empty());
}

#[tokio::test]
async fn a_key_is_refused_while_no_resolver_can_check_its_scope() {
    let env = env().await;
    let key = "kbve_0a1b2c3d_AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA";
    let (status, _) = call(
        &env,
        Some(key),
        "recall",
        json!({ "scope": SCOPE, "query": "q" }),
    )
    .await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
}

#[tokio::test]
async fn bad_input_is_refused_before_anything_is_embedded() {
    let env = env().await;
    let long = "x".repeat(2001);
    for (route, body) in [
        ("note", json!({ "scope": "Repo:Bad", "content": "x" })),
        ("note", json!({ "scope": SCOPE, "content": "" })),
        ("note", json!({ "scope": SCOPE, "content": long })),
        (
            "note",
            json!({ "scope": SCOPE, "content": "x", "metadata": [1] }),
        ),
        (
            "note",
            json!({ "scope": SCOPE, "content": "x", "metadata": { "k": "v".repeat(5000) } }),
        ),
        ("recall", json!({ "scope": SCOPE, "query": "" })),
        (
            "recall",
            json!({ "scope": SCOPE, "query": "q", "limit": 21 }),
        ),
        (
            "recall",
            json!({ "scope": SCOPE, "query": "q", "max_chars": 0 }),
        ),
        (
            "recall",
            json!({ "scope": SCOPE, "query": "q", "max_chars": 3_000_000_000u32 }),
        ),
        (
            "recall",
            json!({ "scope": SCOPE, "query": "q", "min_similarity": 2.0 }),
        ),
        ("supersede", json!({ "old_id": "../x", "new_id": ALICE })),
        ("forget", json!({ "scope": SCOPE, "note_id": ALICE })),
        ("forget", json!({ "scope": SCOPE, "id": "nope" })),
    ] {
        let (status, b) = call(
            &env,
            Some(&session(ALICE, "authenticated")),
            route,
            body.clone(),
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{route} {body}: {b}");
        assert!(b["error"].is_string());
    }
    let up = env.up.lock().unwrap();
    assert!(up.embedded.is_empty() && up.calls.is_empty());
}

#[tokio::test]
async fn memory_is_off_until_configured() {
    let dir = tempfile::tempdir().unwrap();
    let file = crate::store::Store::open(&dir.path().join("agent.db"))
        .await
        .unwrap();
    let state = AppState {
        auth: Some(StaffAuth::with_secret(SECRET)),
        ledger: Ledger::new(file.clone(), 1).await.unwrap(),
        memory: None,
        tasks: crate::tasks::Tasks::new(file),
    };
    let env = Env {
        app: crate::router(Arc::new(state)),
        up: Shared::default(),
        _dir: dir,
    };
    let (status, _) = call(
        &env,
        Some(&session(ALICE, "authenticated")),
        "forget",
        json!({ "scope": SCOPE }),
    )
    .await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
}

#[test]
fn the_budget_keeps_the_first_note_and_stops_at_the_cap() {
    let n = |c: &str| RecalledNote {
        content: c.into(),
        ..Default::default()
    };
    let kept = |max| {
        within_budget(vec![n("aaaa"), n("bb"), n("c"), n("dddd")], max)
            .into_iter()
            .map(|n| n.content)
            .collect::<Vec<_>>()
    };
    assert_eq!(kept(1), ["aaaa"]);
    assert_eq!(kept(6), ["aaaa", "bb"]);
    assert_eq!(kept(7), ["aaaa", "bb", "c"]);
    assert_eq!(kept(100).len(), 4);
}
