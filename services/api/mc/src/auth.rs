use axum::{
    Json,
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
};
use serde_json::json;
use uuid::Uuid;

pub use jedi::jwt_cache::JwtCache;
use jedi::request::extract_request_token;

use crate::state::AppState;

fn reply(status: StatusCode, error: &str) -> Response {
    (status, Json(json!({ "error": error }))).into_response()
}

/// The caller's user id, from a session in the bearer header or the
/// `sb-access-token` cookie.
#[allow(clippy::result_large_err)]
pub async fn resolve_user(state: &AppState, headers: &HeaderMap) -> Result<Uuid, Response> {
    let token = extract_request_token(headers)
        .ok_or_else(|| reply(StatusCode::UNAUTHORIZED, "Missing authentication"))?;
    let jwt = state
        .jwt
        .as_ref()
        .ok_or_else(|| reply(StatusCode::SERVICE_UNAVAILABLE, "Auth service unavailable"))?;
    let user_id = jwt
        .verify_and_cache(&token)
        .await
        .map(|info| info.user_id.clone())
        .map_err(|e| {
            tracing::warn!(error = %e, "JWT verify failed");
            reply(StatusCode::UNAUTHORIZED, "Invalid or expired token")
        })?;
    Uuid::parse_str(&user_id)
        .map_err(|_| reply(StatusCode::UNAUTHORIZED, "JWT sub is not a valid UUID"))
}
