//! Notes agents share, over `memory_note*`: the caller's account is the owner,
//! and the server embeds the text itself.

mod embed;
mod store;

use std::sync::Arc;

use axum::extract::State;
use axum::extract::rejection::JsonRejection;
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::post;
use axum::{Json, Router};
use kbve_proto::kbve::memory::v1::{
    ForgetRequest, ForgetResponse, NoteRequest, NoteResponse, RecallRequest, RecallResponse,
    RecalledNote, SupersedeRequest, SupersedeResponse,
};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::AppState;
pub use embed::Embedder;
pub use store::Store;

pub const READ: &str = "memory:read";
pub const WRITE: &str = "memory:write";

const MAX_CONTENT: usize = 2000;
const MAX_METADATA: usize = 4096;
const DEFAULT_MAX_CHARS: u32 = 2000;
const MAX_LIMIT: u32 = 20;
const MAX_RECALL_CHARS: u32 = MAX_LIMIT * MAX_CONTENT as u32;

pub struct Memory {
    embedder: Embedder,
    store: Store,
}

impl Memory {
    pub fn new(embedder: Embedder, store: Store) -> Self {
        Self { embedder, store }
    }

    /// One embedding model for every scope, so recall compares like with like.
    pub fn from_env() -> Option<Self> {
        let env = |k: &str| std::env::var(k).ok().filter(|v| !v.trim().is_empty());
        let embedder = Embedder::new(
            &env("MEMORY_EMBED_URL").unwrap_or_else(|| "https://openrouter.ai/api/v1".into()),
            env("MEMORY_EMBED_KEY")?,
            env("MEMORY_EMBED_MODEL").unwrap_or_else(|| "openai/text-embedding-3-large".into()),
        );
        let store = Store::new(&env("SUPABASE_URL")?, env("SUPABASE_SERVICE_ROLE_KEY")?);
        Some(Self::new(embedder, store))
    }
}

pub fn routes() -> Router<Arc<AppState>> {
    Router::new()
        .route("/v1/memory/note", post(note))
        .route("/v1/memory/recall", post(recall))
        .route("/v1/memory/supersede", post(supersede))
        .route("/v1/memory/forget", post(forget))
}

#[derive(Debug)]
pub enum Fail {
    Off,
    Refused(StatusCode, &'static str),
    Invalid(String),
    Upstream(&'static str),
}

impl Fail {
    fn embedder(why: impl std::fmt::Display) -> Self {
        tracing::warn!(error = %why, "embedding failed");
        Fail::Upstream("embedding unavailable")
    }

    fn store(rpc: &str, why: impl std::fmt::Display) -> Self {
        tracing::warn!(rpc, error = %why, "memory store failed");
        Fail::Upstream("memory store error")
    }

    fn invalid(why: &str) -> Self {
        Fail::Invalid(why.to_string())
    }
}

impl IntoResponse for Fail {
    fn into_response(self) -> Response {
        let (status, reason) = match self {
            Fail::Off => (StatusCode::SERVICE_UNAVAILABLE, "memory unavailable".into()),
            Fail::Refused(status, why) => (status, why.to_string()),
            Fail::Invalid(why) => (StatusCode::BAD_REQUEST, why),
            Fail::Upstream(why) => (StatusCode::BAD_GATEWAY, why.to_string()),
        };
        (status, Json(json!({ "error": reason }))).into_response()
    }
}

type Answer<T> = Result<Json<T>, Fail>;

async fn caller<'a>(
    state: &'a AppState,
    headers: &HeaderMap,
    scope: &str,
    write: bool,
) -> Result<(&'a Memory, String), Fail> {
    let (Some(auth), Some(memory)) = (&state.auth, &state.memory) else {
        return Err(Fail::Off);
    };
    let owner = auth
        .account(headers, scope, write)
        .await
        .map_err(|(status, why)| Fail::Refused(status, why))?;
    Ok((memory, owner))
}

fn body<T>(b: Result<Json<T>, JsonRejection>) -> Result<T, Fail> {
    b.map(|Json(t)| t).map_err(|e| Fail::Invalid(e.body_text()))
}

fn check_scope(scope: &str) -> Result<(), Fail> {
    let b = scope.as_bytes();
    let first = b
        .first()
        .is_some_and(|c| c.is_ascii_lowercase() || c.is_ascii_digit());
    let rest = b[1.min(b.len())..]
        .iter()
        .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || b"_.:/-".contains(c));
    if first && rest && b.len() <= 128 {
        Ok(())
    } else {
        Err(Fail::invalid(
            "scope must match ^[a-z0-9][a-z0-9_.:/-]{0,127}$",
        ))
    }
}

fn check_text(text: &str, what: &str) -> Result<(), Fail> {
    match text.chars().count() {
        1..=MAX_CONTENT => Ok(()),
        _ => Err(Fail::Invalid(format!(
            "{what} must be 1 to {MAX_CONTENT} characters"
        ))),
    }
}

fn note_id(id: &str) -> Result<String, Fail> {
    uuid::Uuid::parse_str(id)
        .map(|u| u.hyphenated().to_string())
        .map_err(|_| Fail::invalid("a note id is a UUID"))
}

async fn note(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    req: Result<Json<NoteRequest>, JsonRejection>,
) -> Answer<NoteResponse> {
    let (memory, owner) = caller(&state, &headers, WRITE, true).await?;
    let req = body(req)?;
    check_scope(&req.scope)?;
    check_text(&req.content, "a note")?;
    let metadata: Value = if req.metadata.is_empty() {
        json!({})
    } else {
        serde_json::from_str(&req.metadata).map_err(|_| Fail::invalid("metadata is JSON"))?
    };
    if req.metadata.len() > MAX_METADATA {
        return Err(Fail::invalid(
            "metadata must be a JSON object of at most 4 KiB",
        ));
    }
    let embedding = memory.embedder.embed(&req.content).await?;
    let id = memory
        .store
        .rpc(
            "memory_note",
            json!({
                "p_user_id": owner,
                "p_scope": req.scope,
                "p_content": req.content,
                "p_embedding": embedding,
                "p_model": memory.embedder.model(),
                "p_metadata": metadata,
            }),
        )
        .await?;
    let id = id
        .as_str()
        .ok_or_else(|| Fail::store("memory_note", "no id returned"))?;
    Ok(Json(NoteResponse { id: id.to_string() }))
}

#[derive(Deserialize)]
struct Row {
    id: String,
    content: String,
    #[serde(default)]
    metadata: Value,
    similarity: f64,
    created_at: String,
}

async fn recall(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    req: Result<Json<RecallRequest>, JsonRejection>,
) -> Answer<RecallResponse> {
    let (memory, owner) = caller(&state, &headers, READ, false).await?;
    let req = body(req)?;
    check_scope(&req.scope)?;
    check_text(&req.query, "a query")?;
    if req.limit.is_some_and(|l| !(1..=MAX_LIMIT).contains(&l)) {
        return Err(Fail::Invalid(format!("limit must be 1 to {MAX_LIMIT}")));
    }
    let max_chars = req.max_chars.unwrap_or(DEFAULT_MAX_CHARS);
    if !(1..=MAX_RECALL_CHARS).contains(&max_chars) {
        return Err(Fail::Invalid(format!(
            "max_chars must be 1 to {MAX_RECALL_CHARS}"
        )));
    }
    if req
        .min_similarity
        .is_some_and(|s| !(-1.0..=1.0).contains(&s))
    {
        return Err(Fail::invalid("min_similarity must be between -1 and 1"));
    }
    let embedding = memory.embedder.embed(&req.query).await?;
    let rows = memory
        .store
        .rpc(
            "memory_note_recall",
            json!({
                "p_user_id": owner,
                "p_scope": req.scope,
                "p_embedding": embedding,
                "p_model": memory.embedder.model(),
                "p_limit": req.limit.unwrap_or(5),
                "p_max_chars": max_chars,
                "p_min_similarity": req.min_similarity,
            }),
        )
        .await?;
    let rows: Vec<Row> =
        serde_json::from_value(rows).map_err(|e| Fail::store("memory_note_recall", e))?;
    let notes = rows
        .into_iter()
        .map(|r| RecalledNote {
            id: r.id,
            content: r.content,
            metadata: if r.metadata.is_object() {
                r.metadata.to_string()
            } else {
                "{}".into()
            },
            similarity: r.similarity,
            created_at: r.created_at,
        })
        .collect();
    Ok(Json(RecallResponse {
        notes: within_budget(notes, max_chars as usize),
    }))
}

/// The function's own rule, kept here too so no answer outgrows the budget:
/// the first note whatever its length, then notes while the total fits.
fn within_budget(notes: Vec<RecalledNote>, max_chars: usize) -> Vec<RecalledNote> {
    let mut running = 0;
    notes
        .into_iter()
        .enumerate()
        .take_while(|(i, n)| {
            running += n.content.chars().count();
            *i == 0 || running <= max_chars
        })
        .map(|(_, n)| n)
        .collect()
}

async fn supersede(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    req: Result<Json<SupersedeRequest>, JsonRejection>,
) -> Answer<SupersedeResponse> {
    let (memory, owner) = caller(&state, &headers, WRITE, true).await?;
    let req = body(req)?;
    let (old, new) = (note_id(&req.old_id)?, note_id(&req.new_id)?);
    if old == new {
        return Err(Fail::invalid("a note cannot supersede itself"));
    }
    let done = memory
        .store
        .rpc(
            "memory_note_supersede",
            json!({ "p_user_id": owner, "p_old": old, "p_new": new }),
        )
        .await?;
    let superseded = done
        .as_bool()
        .ok_or_else(|| Fail::store("memory_note_supersede", "no answer"))?;
    Ok(Json(SupersedeResponse { superseded }))
}

async fn forget(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    req: Result<Json<ForgetRequest>, JsonRejection>,
) -> Answer<ForgetResponse> {
    let (memory, owner) = caller(&state, &headers, WRITE, true).await?;
    let req = body(req)?;
    check_scope(&req.scope)?;
    let id = req.id.as_deref().map(note_id).transpose()?;
    let n = memory
        .store
        .rpc(
            "memory_note_forget",
            json!({ "p_user_id": owner, "p_scope": req.scope, "p_id": id }),
        )
        .await?;
    let forgotten = n
        .as_u64()
        .and_then(|n| u32::try_from(n).ok())
        .ok_or_else(|| Fail::store("memory_note_forget", "no count"))?;
    Ok(Json(ForgetResponse { forgotten }))
}

#[cfg(test)]
mod tests;
