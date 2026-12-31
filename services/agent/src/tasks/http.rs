//! `/v1/tasks/*` and `/v1/machines/*` for staff, `/v1/machine/*` for a machine
//! by its own key, over `kbve.agent.v1`.

use std::sync::Arc;

use axum::extract::rejection::JsonRejection;
use axum::extract::{Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use kbve_proto::kbve::agent::v1 as pb;
use serde::Deserialize;
use serde_json::json;

use super::{Lease, Locked, Machine, NewTask, Outcome};
use crate::AppState;
use crate::auth;

const MAX_TEXT: usize = 4000;
const MAX_SPEC: usize = 64 * 1024;
const DEFAULT_LIMIT: u32 = 50;
const MAX_LIMIT: u32 = 200;
const MACHINE_KEY: &str = "kbvem_";

pub fn routes() -> Router<Arc<AppState>> {
    Router::new()
        .route("/v1/tasks", get(list))
        .route("/v1/tasks/add", post(add))
        .route("/v1/tasks/say", post(say))
        .route("/v1/tasks/cancel", post(cancel))
        .route("/v1/tasks/requeue", post(requeue))
        .route("/v1/machines", get(list_machines))
        .route("/v1/machines/add", post(add_machine))
        .route("/v1/machines/revoke", post(revoke_machine))
        .route("/v1/machine/report", post(report))
        .route("/v1/machine/take", post(take))
        .route("/v1/machine/check-in", post(check_in))
        .route("/v1/machine/ask", post(ask))
        .route("/v1/machine/finish", post(finish))
        .route("/v1/machine/lock", post(lock))
        .route("/v1/machine/unlock", post(unlock))
}

#[derive(Debug)]
pub enum Fail {
    Off,
    Refused(StatusCode, &'static str),
    Invalid(String),
    Store,
}

impl IntoResponse for Fail {
    fn into_response(self) -> Response {
        let (status, reason) = match self {
            Fail::Off => (StatusCode::SERVICE_UNAVAILABLE, "tasks unavailable".into()),
            Fail::Refused(status, why) => (status, why.to_string()),
            Fail::Invalid(why) => (StatusCode::BAD_REQUEST, why),
            Fail::Store => (StatusCode::INTERNAL_SERVER_ERROR, "task store error".into()),
        };
        (status, Json(json!({ "error": reason }))).into_response()
    }
}

type Answer<T> = Result<Json<T>, Fail>;

fn now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64)
}

fn body<T>(b: Result<Json<T>, JsonRejection>) -> Result<T, Fail> {
    b.map(|Json(t)| t).map_err(|e| Fail::Invalid(e.body_text()))
}

fn stored<T>(r: embeddb::Result<T>) -> Result<T, Fail> {
    r.map_err(|e| {
        tracing::error!(error = %e, "task store failed");
        Fail::Store
    })
}

async fn staff(state: &AppState, headers: &HeaderMap, write: bool) -> Result<(), Fail> {
    let auth = state.auth.as_ref().ok_or(Fail::Off)?;
    let checked = if write {
        auth.require_staff_header(headers).await
    } else {
        auth.require_staff(headers).await
    };
    checked
        .map(|_| ())
        .map_err(|e| Fail::Refused(auth::session_status(&e), "staff only"))
}

async fn machine(state: &Arc<AppState>, headers: &HeaderMap) -> Result<Machine, Fail> {
    let key = auth::header_token(headers)
        .filter(|k| k.starts_with(MACHINE_KEY))
        .ok_or(Fail::Refused(
            StatusCode::UNAUTHORIZED,
            "a machine key is required",
        ))?;
    stored(state.tasks.machine(&key).await)?.ok_or(Fail::Refused(
        StatusCode::UNAUTHORIZED,
        "unknown or revoked machine key",
    ))
}

/// `^[a-z0-9][a-z0-9-]{0,max}$`.
fn name_ok(name: &str, max: usize) -> bool {
    let b = name.as_bytes();
    !b.is_empty()
        && b.len() <= max + 1
        && (b[0].is_ascii_lowercase() || b[0].is_ascii_digit())
        && b.iter()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || *c == b'-')
}

fn check_name(name: &str, max: usize, what: &str) -> Result<(), Fail> {
    if name_ok(name, max) {
        Ok(())
    } else {
        Err(Fail::Invalid(format!(
            "{what} must match ^[a-z0-9][a-z0-9-]{{0,{max}}}$"
        )))
    }
}

fn check_text(text: &str, min: usize, what: &str) -> Result<(), Fail> {
    let n = text.chars().count();
    if (min..=MAX_TEXT).contains(&n) {
        Ok(())
    } else {
        Err(Fail::Invalid(format!(
            "{what} must be {min} to {MAX_TEXT} characters"
        )))
    }
}

/// The fields `tools/agentic/runner.py` knows (its `SPEC`). Only checked here: the
/// runner reads the text itself and holds the defaults.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
#[allow(dead_code)]
struct Spec {
    #[serde(default)]
    engine: Engine,
    prompt: String,
    #[serde(default)]
    check: String,
    #[serde(default)]
    subject: String,
    #[serde(default)]
    allow: Vec<String>,
    #[serde(default)]
    mr: bool,
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Engine {
    #[default]
    Claude,
    Agy,
    Codex,
    Openrouter,
}

fn check_spec(spec: &str) -> Result<(), Fail> {
    if spec.len() > MAX_SPEC {
        return Err(Fail::Invalid("a spec is at most 64 KiB".into()));
    }
    if !spec.trim_start().starts_with('{') {
        return Err(Fail::Invalid("a spec is a JSON object".into()));
    }
    let v: Spec =
        serde_json::from_str(spec).map_err(|e| Fail::Invalid(format!("a bad spec: {e}")))?;
    if v.prompt.trim().is_empty() {
        return Err(Fail::Invalid("a spec needs a prompt".into()));
    }
    Ok(())
}

fn lease(machine: &Machine, l: Option<pb::Lease>) -> Result<Lease, Fail> {
    let l = l.ok_or(Fail::Invalid("a lease is required".into()))?;
    Ok(Lease {
        machine: machine.id,
        task: l.task,
        attempt: l.attempt,
    })
}

#[derive(Deserialize)]
struct Limit {
    limit: Option<u32>,
}

async fn list(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Query(q): Query<Limit>,
) -> Answer<pb::ListTasksResponse> {
    staff(&state, &headers, false).await?;
    let limit = q.limit.unwrap_or(DEFAULT_LIMIT).clamp(1, MAX_LIMIT);
    let rows = stored(state.tasks.list(limit, now()).await)?;
    Ok(Json(pb::ListTasksResponse {
        tasks: rows
            .into_iter()
            .map(|r| pb::Task {
                id: r.id,
                slug: r.slug,
                state: r.state,
                attempt: r.attempt,
                machine: r.machine,
                lease_until: r.lease_until,
                question: r.question,
                summary: r.summary,
                updated_at: r.updated_at,
            })
            .collect(),
    }))
}

async fn add(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    req: Result<Json<pb::AddTaskRequest>, JsonRejection>,
) -> Answer<pb::AddTaskResponse> {
    staff(&state, &headers, true).await?;
    let req = body(req)?;
    check_name(&req.slug, 63, "a slug")?;
    check_spec(&req.spec)?;
    for tag in &req.needs {
        check_name(tag, 31, "a tag")?;
    }
    let id = {
        let needs: Vec<&str> = req.needs.iter().map(String::as_str).collect();
        let new = NewTask {
            slug: &req.slug,
            spec: &req.spec,
            needs: &needs,
            heavy: req.heavy,
        };
        stored(state.tasks.add(&new, now()).await)?
    };
    Ok(Json(pb::AddTaskResponse { id }))
}

async fn say(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    req: Result<Json<pb::SayRequest>, JsonRejection>,
) -> Answer<pb::SayResponse> {
    staff(&state, &headers, true).await?;
    let req = body(req)?;
    check_text(&req.body, 1, "a message")?;
    let said = stored(state.tasks.say(req.task, "owner", &req.body, now()).await)?;
    Ok(Json(pb::SayResponse { said }))
}

async fn cancel(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    req: Result<Json<pb::CancelTaskRequest>, JsonRejection>,
) -> Answer<pb::CancelTaskResponse> {
    staff(&state, &headers, true).await?;
    let req = body(req)?;
    check_text(&req.why, 0, "a reason")?;
    let cancelled = stored(state.tasks.cancel(req.task, &req.why, now()).await)?;
    Ok(Json(pb::CancelTaskResponse { cancelled }))
}

async fn requeue(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    req: Result<Json<pb::RequeueTaskRequest>, JsonRejection>,
) -> Answer<pb::RequeueTaskResponse> {
    staff(&state, &headers, true).await?;
    let req = body(req)?;
    let requeued = stored(state.tasks.requeue(req.task, now()).await)?;
    Ok(Json(pb::RequeueTaskResponse { requeued }))
}

async fn add_machine(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    req: Result<Json<pb::AddMachineRequest>, JsonRejection>,
) -> Answer<pb::AddMachineResponse> {
    staff(&state, &headers, true).await?;
    let req = body(req)?;
    check_name(&req.name, 31, "a machine name")?;
    for tag in &req.tags {
        check_name(tag, 31, "a tag")?;
    }
    let key = {
        let tags: Vec<&str> = req.tags.iter().map(String::as_str).collect();
        stored(state.tasks.add_machine(&req.name, &tags, now()).await)?
    };
    Ok(Json(pb::AddMachineResponse { key }))
}

async fn revoke_machine(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    req: Result<Json<pb::RevokeMachineRequest>, JsonRejection>,
) -> Answer<pb::RevokeMachineResponse> {
    staff(&state, &headers, true).await?;
    let req = body(req)?;
    let revoked = stored(state.tasks.revoke_machine(&req.name, now()).await)?;
    Ok(Json(pb::RevokeMachineResponse { revoked }))
}

async fn list_machines(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
) -> Answer<pb::ListMachinesResponse> {
    staff(&state, &headers, false).await?;
    let rows = stored(state.tasks.machines().await)?;
    Ok(Json(pb::ListMachinesResponse {
        machines: rows
            .into_iter()
            .map(|m| pb::MachineRow {
                name: m.name,
                tags: m.tags,
                status: m.status,
                seen_at: m.seen_at,
                revoked: m.revoked,
            })
            .collect(),
    }))
}

async fn report(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    req: Result<Json<pb::ReportRequest>, JsonRejection>,
) -> Answer<pb::ReportResponse> {
    let m = machine(&state, &headers).await?;
    let req = body(req)?;
    check_text(&req.status, 1, "a status")?;
    stored(state.tasks.report(m.id, &req.status, now()).await)?;
    Ok(Json(pb::ReportResponse {}))
}

async fn take(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    req: Result<Json<pb::TakeRequest>, JsonRejection>,
) -> Answer<pb::TakeResponse> {
    let m = machine(&state, &headers).await?;
    body(req)?;
    let taken = stored(state.tasks.take(m.id, now()).await)?;
    Ok(Json(match taken {
        Some(t) => pb::TakeResponse {
            lease: Some(pb::Lease {
                task: t.lease.task,
                attempt: t.lease.attempt,
            }),
            slug: t.slug,
            spec: t.spec,
            lease_until: t.until,
        },
        None => pb::TakeResponse::default(),
    }))
}

async fn check_in(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    req: Result<Json<pb::CheckInRequest>, JsonRejection>,
) -> Answer<pb::CheckInResponse> {
    let m = machine(&state, &headers).await?;
    let req = body(req)?;
    let l = lease(&m, req.lease)?;
    if let Some(status) = &req.status {
        check_text(status, 0, "a status")?;
    }
    let checked = stored(
        state
            .tasks
            .check_in(l, req.seen, req.status.as_deref(), now())
            .await,
    )?;
    Ok(Json(match checked {
        Some(c) => pb::CheckInResponse {
            held: true,
            lease_until: c.until,
            messages: c
                .messages
                .into_iter()
                .map(|m| pb::Message {
                    id: m.id,
                    sender: m.sender,
                    body: m.body,
                    at: m.at,
                })
                .collect(),
        },
        None => pb::CheckInResponse::default(),
    }))
}

async fn ask(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    req: Result<Json<pb::AskRequest>, JsonRejection>,
) -> Answer<pb::AskResponse> {
    let m = machine(&state, &headers).await?;
    let req = body(req)?;
    let l = lease(&m, req.lease)?;
    check_text(&req.question, 1, "a question")?;
    let asked = stored(state.tasks.ask(l, &req.question, now()).await)?;
    Ok(Json(pb::AskResponse { asked }))
}

async fn finish(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    req: Result<Json<pb::FinishRequest>, JsonRejection>,
) -> Answer<pb::FinishResponse> {
    let m = machine(&state, &headers).await?;
    let req = body(req)?;
    let l = lease(&m, req.lease)?;
    check_text(&req.summary, 0, "a summary")?;
    let outcome = if req.done {
        Outcome::Done
    } else {
        Outcome::Failed
    };
    let accepted = stored(state.tasks.finish(l, outcome, &req.summary, now()).await)?;
    Ok(Json(pb::FinishResponse { accepted }))
}

async fn lock(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    req: Result<Json<pb::LockRequest>, JsonRejection>,
) -> Answer<pb::LockResponse> {
    let m = machine(&state, &headers).await?;
    let req = body(req)?;
    let l = lease(&m, req.lease)?;
    check_name(&req.name, 63, "a lock name")?;
    let got = stored(state.tasks.lock(l, &req.name, now()).await)?;
    Ok(Json(match got {
        Locked::Yes => pb::LockResponse {
            locked: true,
            ..Default::default()
        },
        Locked::By(task) => pb::LockResponse {
            held_by: Some(task),
            ..Default::default()
        },
        Locked::Over => pb::LockResponse {
            over: true,
            ..Default::default()
        },
    }))
}

async fn unlock(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    req: Result<Json<pb::UnlockRequest>, JsonRejection>,
) -> Answer<pb::UnlockResponse> {
    let m = machine(&state, &headers).await?;
    let req = body(req)?;
    let l = lease(&m, req.lease)?;
    let unlocked = stored(state.tasks.unlock(l, &req.name, now()).await)?;
    Ok(Json(pb::UnlockResponse { unlocked }))
}

#[cfg(test)]
mod tests;
