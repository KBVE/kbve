use std::sync::Arc;

use axum::{
    Json,
    extract::State,
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
};
use jedi::request::extract_request_token;
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::bbs::claim::{claims, redeem_throttled};
use crate::bbs::online_count;
use crate::state::AppState;

#[derive(Deserialize)]
pub struct ClaimBody {
    /// Code shown on the terminal, dashes and case optional.
    pub code: String,
    /// Let the terminal's SSH key sign in as the caller from now on.
    #[serde(default)]
    pub remember_key: bool,
}

#[derive(Deserialize)]
pub struct InspectBody {
    pub code: String,
}

#[derive(Serialize)]
pub struct ClaimResult {
    pub ok: bool,
    /// What became of the terminal's SSH key, when it offered one and the caller asked.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ssh_key: Option<KeySave>,
}

#[derive(Serialize, Debug, PartialEq, Eq, Clone, Copy)]
#[serde(rename_all = "snake_case")]
pub enum KeySave {
    Saved,
    Already,
    Full,
    Failed,
}

#[derive(Serialize)]
pub struct InspectResult {
    pub ssh_key: Option<String>,
}

const MAX_SSH_KEYS: usize = 5;

#[derive(Serialize)]
pub struct BbsStatus {
    pub online: usize,
    pub host: String,
    pub petscii_port: u16,
    pub ansi_port: u16,
}

fn port_of(key: &str, default: u16) -> u16 {
    std::env::var(key)
        .ok()
        .and_then(|v| v.rsplit(':').next().and_then(|p| p.parse().ok()))
        .unwrap_or(default)
}

// The error is the early-return response itself, built at most once a request.
#[allow(clippy::result_large_err)]
async fn auth_user_id(state: &AppState, headers: &HeaderMap) -> Result<String, Response> {
    let token = extract_request_token(headers).ok_or_else(|| {
        (
            StatusCode::UNAUTHORIZED,
            Json(json!({"error": "Missing authentication"})),
        )
            .into_response()
    })?;

    let cache = state.jwt.as_ref().ok_or_else(|| {
        (
            StatusCode::SERVICE_UNAVAILABLE,
            Json(json!({"error": "Auth service unavailable"})),
        )
            .into_response()
    })?;

    cache
        .verify_and_cache(&token)
        .await
        .map(|info| info.user_id.clone())
        .map_err(|e| {
            tracing::warn!(error = %e, "JWT verify failed in bbs claim");
            (
                StatusCode::UNAUTHORIZED,
                Json(json!({"error": "Invalid or expired token"})),
            )
                .into_response()
        })
}

// The error is the early-return response itself.
#[allow(clippy::result_large_err)]
async fn caller_and_code(
    state: &AppState,
    headers: &HeaderMap,
    raw: &str,
) -> Result<(String, String), Response> {
    let user_id = auth_user_id(state, headers).await?;
    let code: String = raw.chars().filter(|c| c.is_ascii_alphanumeric()).collect();
    if code.len() < 6 || code.len() > 16 {
        return Err((
            StatusCode::BAD_REQUEST,
            Json(json!({"error": "Malformed code"})),
        )
            .into_response());
    }
    if redeem_throttled(state.kv.as_deref(), &user_id).await {
        return Err((
            StatusCode::TOO_MANY_REQUESTS,
            Json(json!({"error": "Too many redeem attempts"})),
        )
            .into_response());
    }
    Ok((user_id, code))
}

fn unknown_code() -> Response {
    (
        StatusCode::NOT_FOUND,
        Json(json!({"error": "Unknown or expired code"})),
    )
        .into_response()
}

/// `POST /api/v1/bbs/claim/inspect` — what a code would link, without redeeming it.
pub async fn inspect_code(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Json(body): Json<InspectBody>,
) -> Response {
    let code = match caller_and_code(&state, &headers, &body.code).await {
        Ok((_, code)) => code,
        Err(resp) => return resp,
    };
    match claims().peek(&code) {
        Some(slot) => Json(InspectResult {
            ssh_key: slot.ssh_key.clone(),
        })
        .into_response(),
        None => unknown_code(),
    }
}

/// `POST /api/v1/bbs/claim` — bind a waiting terminal session to the caller's account.
pub async fn claim_code(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Json(body): Json<ClaimBody>,
) -> Response {
    let (user_id, code) = match caller_and_code(&state, &headers, &body.code).await {
        Ok(pair) => pair,
        Err(resp) => return resp,
    };
    let Some(slot) = claims().take(&code) else {
        return unknown_code();
    };
    let ssh_key = match (&slot.ssh_key, body.remember_key) {
        (Some(fingerprint), true) => Some(remember_key(&state, &user_id, fingerprint).await),
        _ => None,
    };
    let saved = matches!(ssh_key, Some(KeySave::Saved | KeySave::Already));
    slot.grant(&user_id, saved).await;
    Json(ClaimResult { ok: true, ssh_key }).into_response()
}

async fn remember_key(state: &AppState, user_id: &str, fingerprint: &str) -> KeySave {
    let Some(profiles) = state.profiles.as_ref() else {
        return KeySave::Failed;
    };
    let mut keys = match profiles.ssh_keys(user_id).await {
        Ok(keys) => keys,
        Err(e) => {
            tracing::warn!(error = %e, "[bbs] ssh key list failed");
            return KeySave::Failed;
        }
    };
    if keys.iter().any(|k| k == fingerprint) {
        return KeySave::Already;
    }
    if keys.len() >= MAX_SSH_KEYS {
        return KeySave::Full;
    }
    keys.push(fingerprint.to_string());
    match profiles.set_ssh_keys(user_id, &keys).await {
        Ok(()) => KeySave::Saved,
        Err(e) => {
            tracing::warn!(error = %e, "[bbs] ssh key save failed");
            KeySave::Failed
        }
    }
}

/// `GET /api/v1/bbs/status` — dial-in details and current caller count.
pub async fn status() -> Response {
    Json(BbsStatus {
        online: online_count(),
        host: std::env::var("BBS_PUBLIC_HOST").unwrap_or_else(|_| "bbs.kbve.com".to_string()),
        petscii_port: port_of("BBS_PETSCII_ADDR", 6400),
        ansi_port: port_of("BBS_ANSI_ADDR", 6401),
    })
    .into_response()
}
