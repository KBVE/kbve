use std::sync::Arc;

use axum::body::Body;
use axum::http::{Request, StatusCode};
use serde_json::{Value, json};
use tower::ServiceExt;

use crate::AppState;
use crate::auth::StaffAuth;
use crate::ledger::Ledger;
use crate::store::Store;
use crate::tasks::Tasks;

const SECRET: &str = "test-secret";

struct Env {
    app: axum::Router,
    _dir: tempfile::TempDir,
}

async fn env() -> Env {
    let dir = tempfile::tempdir().unwrap();
    let file = Store::open(&dir.path().join("agent.db")).await.unwrap();
    let state = AppState {
        auth: Some(StaffAuth::with_secret(SECRET)),
        ledger: Ledger::new(file.clone(), 1).await.unwrap(),
        memory: None,
        tasks: Tasks::new(file),
    };
    Env {
        app: crate::router(Arc::new(state)),
        _dir: dir,
    }
}

fn session(role: &str) -> String {
    let exp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs()
        + 600;
    jsonwebtoken::encode(
        &jsonwebtoken::Header::default(),
        &json!({ "sub": "00000000-0000-0000-0000-000000000001", "role": role, "exp": exp }),
        &jsonwebtoken::EncodingKey::from_secret(SECRET.as_bytes()).unwrap(),
    )
    .unwrap()
}

enum Who<'a> {
    Nobody,
    Bearer(&'a str),
    Cookie(&'a str),
}

async fn call(
    env: &Env,
    who: Who<'_>,
    method: &str,
    uri: &str,
    body: Value,
) -> (StatusCode, Value) {
    let mut req = Request::builder()
        .method(method)
        .uri(uri)
        .header("content-type", "application/json");
    match who {
        Who::Nobody => {}
        Who::Bearer(t) => req = req.header("authorization", format!("Bearer {t}")),
        Who::Cookie(t) => req = req.header("cookie", format!("sb-access-token={t}")),
    }
    let body = if method == "GET" {
        Body::empty()
    } else {
        Body::from(body.to_string())
    };
    let res = env
        .app
        .clone()
        .oneshot(req.body(body).unwrap())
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

async fn staff(env: &Env, uri: &str, body: Value) -> Value {
    let (status, out) = call(
        env,
        Who::Bearer(&session("service_role")),
        "POST",
        uri,
        body,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{uri}: {out}");
    out
}

async fn as_machine(env: &Env, key: &str, uri: &str, body: Value) -> Value {
    let (status, out) = call(env, Who::Bearer(key), "POST", uri, body).await;
    assert_eq!(status, StatusCode::OK, "{uri}: {out}");
    out
}

async fn air(env: &Env) -> String {
    let out = staff(
        env,
        "/v1/machines/add",
        json!({ "name": "air", "tags": ["mac"] }),
    )
    .await;
    out["key"].as_str().unwrap().to_string()
}

fn task(slug: &str, needs: &[&str]) -> Value {
    json!({
        "slug": slug,
        "spec": json!({ "engine": "claude", "prompt": "fix it" }).to_string(),
        "needs": needs,
        "heavy": false,
    })
}

#[tokio::test]
async fn a_task_goes_from_the_dashboard_to_a_machine_and_back() {
    let env = env().await;
    let key = air(&env).await;
    let id = staff(&env, "/v1/tasks/add", task("fix-typo", &["mac"])).await["id"].clone();
    assert!(id.is_i64());

    let taken = as_machine(&env, &key, "/v1/machine/take", json!({})).await;
    assert_eq!(taken["slug"], "fix-typo");
    let lease = taken["lease"].clone();
    assert_eq!(lease["task"], id);

    let asked = as_machine(
        &env,
        &key,
        "/v1/machine/ask",
        json!({ "lease": lease, "question": "which file?" }),
    )
    .await;
    assert_eq!(asked["asked"], true);
    let listed = call(
        &env,
        Who::Bearer(&session("service_role")),
        "GET",
        "/v1/tasks",
        json!({}),
    )
    .await
    .1;
    assert_eq!(listed["tasks"][0]["question"], "which file?");
    assert_eq!(listed["tasks"][0]["machine"], "air");

    staff(
        &env,
        "/v1/tasks/say",
        json!({ "task": id, "body": "README.md" }),
    )
    .await;
    let checked = as_machine(
        &env,
        &key,
        "/v1/machine/check-in",
        json!({ "lease": lease, "seen": 0, "status": "editing" }),
    )
    .await;
    assert_eq!(checked["held"], true);
    assert_eq!(checked["messages"][0]["body"], "README.md");
    assert_eq!(checked["messages"][0]["sender"], "owner");

    let done = as_machine(
        &env,
        &key,
        "/v1/machine/finish",
        json!({ "lease": lease, "done": true, "summary": "mr opened" }),
    )
    .await;
    assert_eq!(done["accepted"], true);
    let listed = call(
        &env,
        Who::Bearer(&session("service_role")),
        "GET",
        "/v1/tasks?limit=5",
        json!({}),
    )
    .await
    .1;
    assert_eq!(listed["tasks"][0]["state"], "done");
    assert_eq!(listed["tasks"][0]["summary"], "mr opened");
}

#[tokio::test]
async fn a_machine_only_takes_what_its_tags_allow() {
    let env = env().await;
    let key = air(&env).await;
    staff(&env, "/v1/tasks/add", task("windows-only", &["windows"])).await;
    let taken = as_machine(&env, &key, "/v1/machine/take", json!({})).await;
    assert!(taken.get("lease").is_none_or(Value::is_null), "{taken}");
}

#[tokio::test]
async fn a_revoked_machine_is_refused_and_its_result_dropped() {
    let env = env().await;
    let key = air(&env).await;
    staff(&env, "/v1/tasks/add", task("a", &[])).await;
    let lease = as_machine(&env, &key, "/v1/machine/take", json!({})).await["lease"].clone();
    staff(&env, "/v1/machines/revoke", json!({ "name": "air" })).await;
    let (status, _) = call(
        &env,
        Who::Bearer(&key),
        "POST",
        "/v1/machine/finish",
        json!({ "lease": lease, "done": true, "summary": "" }),
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn a_name_in_use_gets_no_second_key() {
    let env = env().await;
    air(&env).await;
    let again = staff(
        &env,
        "/v1/machines/add",
        json!({ "name": "air", "tags": [] }),
    )
    .await;
    assert!(again.get("key").is_none_or(Value::is_null), "{again}");
}

#[tokio::test]
async fn staff_routes_refuse_anyone_else() {
    let env = env().await;
    let user = session("authenticated");
    for (who, want) in [
        (Who::Nobody, StatusCode::UNAUTHORIZED),
        (Who::Bearer(&user), StatusCode::FORBIDDEN),
        (Who::Bearer("kbvem_00"), StatusCode::UNAUTHORIZED),
    ] {
        let (status, _) = call(&env, who, "POST", "/v1/tasks/add", task("a", &[])).await;
        assert_eq!(status, want);
    }
}

#[tokio::test]
async fn a_cookie_reads_the_queue_but_cannot_write_it() {
    let env = env().await;
    let admin = session("service_role");
    let (read, _) = call(&env, Who::Cookie(&admin), "GET", "/v1/tasks", json!({})).await;
    assert_eq!(read, StatusCode::OK);
    let (write, _) = call(
        &env,
        Who::Cookie(&admin),
        "POST",
        "/v1/tasks/add",
        task("a", &[]),
    )
    .await;
    assert_eq!(write, StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn machine_routes_take_only_a_known_machine_key() {
    let env = env().await;
    for who in [
        Who::Nobody,
        Who::Bearer("kbvem_not-a-key"),
        Who::Bearer("not-a-machine-key"),
    ] {
        let (status, _) = call(&env, who, "POST", "/v1/machine/take", json!({})).await;
        assert_eq!(status, StatusCode::UNAUTHORIZED);
    }
}

#[tokio::test]
async fn a_bad_slug_or_spec_is_refused() {
    let env = env().await;
    let admin = session("service_role");
    for body in [
        task("Has Spaces", &[]),
        json!({ "slug": "a", "spec": "not json", "needs": [], "heavy": false }),
        json!({ "slug": "a", "spec": "{\"engine\":\"claude\"}", "needs": [], "heavy": false }),
        json!({ "slug": "a", "spec": "{\"prompt\":\"p\"}", "needs": ["Bad Tag"], "heavy": false }),
    ] {
        let (status, out) = call(&env, Who::Bearer(&admin), "POST", "/v1/tasks/add", body).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{out}");
    }
}

#[test]
fn a_spec_holds_only_what_the_runner_reads() {
    let full =
        r#"{"engine":"agy","prompt":"p","check":"c","subject":"s","allow":["ls"],"mr":false}"#;
    for good in [r#"{"prompt":"p"}"#, full] {
        assert!(super::check_spec(good).is_ok(), "{good}");
    }
    for bad in [
        r#"{"prompt":" "}"#,
        r#"{"prompt":"p","mr_":false}"#,
        r#"{"prompt":"p","mr":"false"}"#,
        r#"{"prompt":"p","check":null}"#,
        r#"{"prompt":"p","engine":"sh"}"#,
        r#"["claude","p"]"#,
    ] {
        assert!(super::check_spec(bad).is_err(), "{bad}");
    }
}

#[tokio::test]
async fn one_open_task_per_slug() {
    let env = env().await;
    staff(&env, "/v1/tasks/add", task("a", &[])).await;
    let again = staff(&env, "/v1/tasks/add", task("a", &[])).await;
    assert!(again.get("id").is_none_or(Value::is_null), "{again}");
}

#[tokio::test]
async fn a_named_lock_has_one_holder_and_is_freed_with_its_lease() {
    let env = env().await;
    let key = air(&env).await;
    staff(&env, "/v1/tasks/add", task("one", &[])).await;
    staff(&env, "/v1/tasks/add", task("two", &[])).await;
    let first = as_machine(&env, &key, "/v1/machine/take", json!({})).await["lease"].clone();
    let second = as_machine(&env, &key, "/v1/machine/take", json!({})).await["lease"].clone();

    let got = as_machine(
        &env,
        &key,
        "/v1/machine/lock",
        json!({ "lease": first, "name": "main-push" }),
    )
    .await;
    assert_eq!(got["locked"], true);
    let refused = as_machine(
        &env,
        &key,
        "/v1/machine/lock",
        json!({ "lease": second, "name": "main-push" }),
    )
    .await;
    assert_eq!(refused["held_by"], first["task"]);

    as_machine(
        &env,
        &key,
        "/v1/machine/finish",
        json!({ "lease": first, "done": true, "summary": "" }),
    )
    .await;
    let got = as_machine(
        &env,
        &key,
        "/v1/machine/lock",
        json!({ "lease": second, "name": "main-push" }),
    )
    .await;
    assert_eq!(got["locked"], true);
    let freed = as_machine(
        &env,
        &key,
        "/v1/machine/unlock",
        json!({ "lease": second, "name": "main-push" }),
    )
    .await;
    assert_eq!(freed["unlocked"], true);
}

#[tokio::test]
async fn the_board_lists_machines_with_what_each_runner_last_said() {
    let env = env().await;
    let key = air(&env).await;
    as_machine(
        &env,
        &key,
        "/v1/machine/report",
        json!({ "status": "busy: on battery" }),
    )
    .await;
    let admin = session("service_role");
    let (status, listed) = call(&env, Who::Bearer(&admin), "GET", "/v1/machines", json!({})).await;
    assert_eq!(status, StatusCode::OK, "{listed}");
    let row = &listed["machines"][0];
    assert_eq!(row["name"], "air");
    assert_eq!(row["status"], "busy: on battery");
    assert_eq!(row["tags"], json!(["mac"]));
    assert!(row["seen_at"].as_i64().is_some());

    let (status, _) = call(&env, Who::Bearer(&key), "GET", "/v1/machines", json!({})).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    let (status, _) = call(
        &env,
        Who::Bearer(&admin),
        "POST",
        "/v1/machine/report",
        json!({ "status": "x" }),
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    let (status, _) = call(
        &env,
        Who::Bearer(&key),
        "POST",
        "/v1/machine/report",
        json!({ "status": "" }),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
}
