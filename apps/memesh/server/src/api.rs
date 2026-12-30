//! `/api/v1` -- the gateway in front of the meme edge function.
//!
//! The function (services/functions/deno/functions/meme) refuses any caller
//! that is not service_role and takes the acting user from `user_id` in the
//! body. That split is deliberate: the service key never leaves this process,
//! and a client cannot name a user it is not. Which means this is the half
//! that has to prove who the caller is, and it does so by asking GoTrue --
//! `/auth/v1/user` with the caller's own token -- rather than by verifying a
//! signature with a secret nothing here is given.
//!
//! # Env
//!
//! - `SUPABASE_URL` -- e.g. `https://supabase.kbve.com`
//! - `SUPABASE_ANON_KEY` -- the public apikey GoTrue expects
//! - `SUPABASE_SERVICE_ROLE_KEY` -- what authorises the edge function call

use std::{sync::Arc, time::Duration};

use axum::{
    Json, Router,
    extract::{Query, State},
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use serde::Deserialize;
use serde_json::{Value, json};
use tracing::warn;

#[derive(Clone)]
pub struct ApiState {
    client: reqwest::Client,
    supabase_url: String,
    anon_key: String,
    service_key: String,
}

impl ApiState {
    /// `None` when the environment does not describe a Supabase to talk to.
    /// The site still serves; `/api/v1` answers 503 and says why, which is a
    /// better local story than a binary that refuses to boot without secrets.
    pub fn from_env() -> Option<Arc<Self>> {
        let supabase_url = non_empty("SUPABASE_URL")?;
        let anon_key = non_empty("SUPABASE_ANON_KEY")?;
        let service_key = non_empty("SUPABASE_SERVICE_ROLE_KEY")?;

        let client = reqwest::Client::builder()
            .timeout(Duration::from_secs(8))
            .build()
            .ok()?;

        Some(Arc::new(Self {
            client,
            supabase_url: supabase_url.trim_end_matches('/').to_string(),
            anon_key,
            service_key,
        }))
    }

    async fn call(&self, command: &str, mut body: Value) -> Result<Value, ApiError> {
        body["command"] = json!(command);

        let response = self
            .client
            .post(format!("{}/functions/v1/meme", self.supabase_url))
            .header(
                header::AUTHORIZATION,
                format!("Bearer {}", self.service_key),
            )
            .header("apikey", &self.service_key)
            .json(&body)
            .send()
            .await
            .map_err(|err| {
                warn!(error = %err, command, "meme function unreachable");
                ApiError::Upstream
            })?;

        let status = response.status();
        let payload: Value = response.json().await.map_err(|err| {
            warn!(error = %err, command, "meme function returned a body that is not JSON");
            ApiError::Upstream
        })?;

        if !status.is_success() {
            // The function's own message, not ours: it is the half that knows
            // whether a meme id was malformed or a reaction out of range.
            let message = payload
                .get("error")
                .and_then(Value::as_str)
                .unwrap_or("request rejected")
                .to_string();
            return Err(ApiError::Rejected(
                StatusCode::from_u16(status.as_u16()).unwrap_or(StatusCode::BAD_GATEWAY),
                message,
            ));
        }

        Ok(payload)
    }

    /// The caller's user id, proven by GoTrue rather than by this process.
    async fn user_id(&self, headers: &HeaderMap) -> Result<String, ApiError> {
        let token = headers
            .get(header::AUTHORIZATION)
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.strip_prefix("Bearer "))
            .map(str::trim)
            .filter(|t| !t.is_empty())
            .ok_or(ApiError::Unauthenticated)?;

        let response = self
            .client
            .get(format!("{}/auth/v1/user", self.supabase_url))
            .header(header::AUTHORIZATION, format!("Bearer {token}"))
            .header("apikey", &self.anon_key)
            .send()
            .await
            .map_err(|err| {
                warn!(error = %err, "gotrue unreachable");
                ApiError::Upstream
            })?;

        if !response.status().is_success() {
            return Err(ApiError::Unauthenticated);
        }

        let user: Value = response.json().await.map_err(|_| ApiError::Upstream)?;
        user.get("id")
            .and_then(Value::as_str)
            .map(str::to_owned)
            .ok_or(ApiError::Unauthenticated)
    }
}

fn non_empty(key: &str) -> Option<String> {
    std::env::var(key).ok().filter(|v| !v.trim().is_empty())
}

pub enum ApiError {
    Unconfigured,
    Unauthenticated,
    Upstream,
    Rejected(StatusCode, String),
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let (status, message) = match self {
            Self::Unconfigured => (
                StatusCode::SERVICE_UNAVAILABLE,
                "this server has no Supabase configured".to_string(),
            ),
            Self::Unauthenticated => (StatusCode::UNAUTHORIZED, "sign in to do that".to_string()),
            Self::Upstream => (
                StatusCode::BAD_GATEWAY,
                "the meme service is unreachable".to_string(),
            ),
            Self::Rejected(status, message) => (status, message),
        };
        (status, Json(json!({ "error": message }))).into_response()
    }
}

type ApiResult = Result<Response, ApiError>;

pub fn router(state: Option<Arc<ApiState>>) -> Router {
    Router::new()
        .route("/api/v1/feed", get(feed))
        .route("/api/v1/view", post(view))
        .route("/api/v1/share", post(share))
        .route("/api/v1/react", post(react))
        .route("/api/v1/unreact", post(unreact))
        .route("/api/v1/save", post(save))
        .route("/api/v1/unsave", post(unsave))
        .with_state(state)
}

fn require(state: &Option<Arc<ApiState>>) -> Result<&Arc<ApiState>, ApiError> {
    state.as_ref().ok_or(ApiError::Unconfigured)
}

#[derive(Debug, Deserialize)]
pub struct FeedQuery {
    limit: Option<u32>,
    cursor: Option<String>,
    tag: Option<String>,
}

/// The feed is public, so no token is asked for and none is checked.
///
/// The response is renamed on the way through: the function answers
/// `{memes, nextCursor, hasMore}` and the site reads `{memes, next_cursor}`.
/// Translating here keeps that difference in one place rather than in every
/// caller -- and the site's copy is the older of the two spellings, so the
/// edge function is free to keep its own.
async fn feed(
    State(state): State<Option<Arc<ApiState>>>,
    Query(query): Query<FeedQuery>,
) -> ApiResult {
    let state = require(&state)?;

    let payload = state
        .call(
            "feed.list",
            json!({
                "limit": query.limit.unwrap_or(20),
                "cursor": query.cursor,
                "tag": query.tag,
            }),
        )
        .await?;

    Ok(Json(json!({
        "memes": payload.get("memes").cloned().unwrap_or_else(|| json!([])),
        "next_cursor": payload.get("nextCursor").cloned().unwrap_or(Value::Null),
    }))
    .into_response())
}

#[derive(Debug, Deserialize)]
pub struct MemeBody {
    meme_id: String,
}

#[derive(Debug, Deserialize)]
pub struct ReactBody {
    meme_id: String,
    reaction: i16,
}

/// Views and shares are counters on a published meme, incremented for signed-out
/// readers too -- which is the whole point of counting them.
async fn view(State(state): State<Option<Arc<ApiState>>>, Json(body): Json<MemeBody>) -> ApiResult {
    let state = require(&state)?;
    let payload = state
        .call("feed.view", json!({ "meme_id": body.meme_id }))
        .await?;
    Ok(Json(payload).into_response())
}

async fn share(
    State(state): State<Option<Arc<ApiState>>>,
    Json(body): Json<MemeBody>,
) -> ApiResult {
    let state = require(&state)?;
    let payload = state
        .call("feed.share", json!({ "meme_id": body.meme_id }))
        .await?;
    Ok(Json(payload).into_response())
}

async fn react(
    State(state): State<Option<Arc<ApiState>>>,
    headers: HeaderMap,
    Json(body): Json<ReactBody>,
) -> ApiResult {
    let state = require(&state)?;
    let user_id = state.user_id(&headers).await?;
    let payload = state
        .call(
            "reaction.add",
            json!({
                "user_id": user_id,
                "meme_id": body.meme_id,
                "reaction": body.reaction,
            }),
        )
        .await?;
    Ok(Json(payload).into_response())
}

async fn unreact(
    State(state): State<Option<Arc<ApiState>>>,
    headers: HeaderMap,
    Json(body): Json<MemeBody>,
) -> ApiResult {
    let state = require(&state)?;
    let user_id = state.user_id(&headers).await?;
    let payload = state
        .call(
            "reaction.remove",
            json!({ "user_id": user_id, "meme_id": body.meme_id }),
        )
        .await?;
    Ok(Json(payload).into_response())
}

async fn save(
    State(state): State<Option<Arc<ApiState>>>,
    headers: HeaderMap,
    Json(body): Json<MemeBody>,
) -> ApiResult {
    let state = require(&state)?;
    let user_id = state.user_id(&headers).await?;
    let payload = state
        .call(
            "save.add",
            json!({ "user_id": user_id, "meme_id": body.meme_id }),
        )
        .await?;
    Ok(Json(payload).into_response())
}

async fn unsave(
    State(state): State<Option<Arc<ApiState>>>,
    headers: HeaderMap,
    Json(body): Json<MemeBody>,
) -> ApiResult {
    let state = require(&state)?;
    let user_id = state.user_id(&headers).await?;
    let payload = state
        .call(
            "save.remove",
            json!({ "user_id": user_id, "meme_id": body.meme_id }),
        )
        .await?;
    Ok(Json(payload).into_response())
}
