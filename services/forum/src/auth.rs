pub use jedi::jwks::JwtVerifier;
pub use jedi::jwt_cache::{JwtCache, JwtCacheError};
pub use jedi::request::extract_request_token;
use jedi::request::{ServiceRoleError, verify_service_role};

use axum::{
    Json,
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Response},
};
use serde_json::json;

use crate::state::AppState;

fn reply(status: StatusCode, body: serde_json::Value) -> Response {
    (status, Json(body)).into_response()
}

/// Unlike the user routes, no cookie and no trimming: a service caller sends
/// exactly `Bearer <service_role jwt>`, as it does to the wallet.
fn extract_bearer_token(auth_header: &str) -> Option<&str> {
    auth_header
        .strip_prefix("Bearer ")
        .or_else(|| auth_header.strip_prefix("bearer "))
}

/// The wallet's `require_service_role`, message for message, so a backend
/// calling both handles their refusals the same way.
#[allow(clippy::result_large_err)]
pub async fn require_service_role(state: &AppState, headers: &HeaderMap) -> Result<(), Response> {
    let auth_header = headers
        .get(header::AUTHORIZATION)
        .and_then(|h| h.to_str().ok())
        .ok_or_else(|| {
            reply(
                StatusCode::UNAUTHORIZED,
                json!({"error": "Missing Authorization header"}),
            )
        })?;

    let token = extract_bearer_token(auth_header).ok_or_else(|| {
        reply(
            StatusCode::UNAUTHORIZED,
            json!({"error": "Invalid bearer token"}),
        )
    })?;

    let verifier = state.verifier.as_ref().ok_or_else(|| {
        reply(
            StatusCode::SERVICE_UNAVAILABLE,
            json!({"error": "Auth service unavailable"}),
        )
    })?;

    verify_service_role(verifier, token)
        .await
        .map_err(|e| match e {
            ServiceRoleError::Invalid(e) => {
                tracing::warn!(error = %e, "JWT verify failed on service route");
                reply(
                    StatusCode::UNAUTHORIZED,
                    json!({"error": "Invalid or expired token"}),
                )
            }
            ServiceRoleError::NotServiceRole(_) => reply(
                StatusCode::FORBIDDEN,
                json!({"error": "service_role required"}),
            ),
        })
}
