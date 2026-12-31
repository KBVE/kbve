use axum::{
    Json,
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Response},
};
use serde_json::json;
use uuid::Uuid;

pub use jedi::jwks::JwtVerifier;
pub use jedi::jwt_cache::JwtCache;
use jedi::key_auth;
pub use jedi::request::extract_request_token;
use jedi::request::{ServiceRoleError, verify_service_role};

use crate::state::AppState;

fn reply(status: StatusCode, body: serde_json::Value) -> Response {
    (status, Json(body)).into_response()
}

/// The caller's user id, from a session in the bearer header or the
/// `sb-access-token` cookie. A KBVE API key is refused: everything but the
/// `me/*` reads moves money or needs staff, and a key does neither.
#[allow(clippy::result_large_err)]
pub async fn auth_user_id(state: &AppState, headers: &HeaderMap) -> Result<String, Response> {
    let token = extract_request_token(headers).ok_or_else(|| {
        reply(
            StatusCode::UNAUTHORIZED,
            json!({"error": "Missing authentication"}),
        )
    })?;
    if jedi::api_key::is_api_key(&token) {
        return Err(reply(
            StatusCode::FORBIDDEN,
            json!({"error": "an api key can only read the wallet"}),
        ));
    }

    let jwt = state.jwt.as_ref().ok_or_else(|| {
        reply(
            StatusCode::SERVICE_UNAVAILABLE,
            json!({"error": "Auth service unavailable"}),
        )
    })?;

    jwt.verify_and_cache(&token)
        .await
        .map(|info| info.user_id.clone())
        .map_err(|e| {
            tracing::warn!(error = %e, "JWT verify failed in forum write");
            reply(
                StatusCode::UNAUTHORIZED,
                json!({"error": "Invalid or expired token"}),
            )
        })
}

#[allow(clippy::result_large_err)]
pub async fn resolve_user(state: &AppState, headers: &HeaderMap) -> Result<Uuid, Response> {
    let s = auth_user_id(state, headers).await?;
    Uuid::parse_str(&s).map_err(|_| {
        reply(
            StatusCode::UNAUTHORIZED,
            json!({"error": "JWT sub is not a valid UUID"}),
        )
    })
}

/// For the `me/*` reads: a session, or a KBVE API key with `wallet:read`.
#[allow(clippy::result_large_err)]
pub async fn resolve_reader(state: &AppState, headers: &HeaderMap) -> Result<Uuid, Response> {
    let token = extract_request_token(headers);
    let Some(key) = token.filter(|t| jedi::api_key::is_api_key(t)) else {
        return resolve_user(state, headers).await;
    };
    let info = key_auth::authenticate_key(headers, &key, "wallet:read", key_auth::Check::Cached)
        .await
        .map_err(|r| {
            let status = StatusCode::from_u16(r.status).unwrap_or(StatusCode::UNAUTHORIZED);
            let mut res = reply(status, json!({"error": r.reason}));
            if let Some(wait) = r.retry_after {
                res.headers_mut()
                    .insert(header::RETRY_AFTER, wait.as_secs().max(1).into());
            }
            res
        })?;
    Uuid::parse_str(&info.user_id).map_err(|_| {
        reply(
            StatusCode::UNAUTHORIZED,
            json!({"error": "key owner is not a valid UUID"}),
        )
    })
}

/// Unlike the user routes, no cookie and no trimming: a service caller sends
/// exactly `Bearer <service_role jwt>`.
fn extract_bearer_token(auth_header: &str) -> Option<&str> {
    auth_header
        .strip_prefix("Bearer ")
        .or_else(|| auth_header.strip_prefix("bearer "))
}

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

/// Answered here as well as in the SQL, so a non-staff caller is refused
/// before a write is attempted.
#[allow(clippy::result_large_err)]
pub async fn require_staff(state: &AppState, headers: &HeaderMap) -> Result<String, Response> {
    let user_id = auth_user_id(state, headers).await?;
    let svc = state.staff.as_ref().ok_or_else(|| {
        reply(
            StatusCode::SERVICE_UNAVAILABLE,
            json!({"error": "staff check service unavailable"}),
        )
    })?;
    match svc.is_staff(&user_id).await {
        Ok(true) => Ok(user_id),
        Ok(false) => Err(reply(
            StatusCode::FORBIDDEN,
            json!({"error": "staff permissions required"}),
        )),
        Err(e) => {
            tracing::error!("forum.is_staff lookup failed: {}", e);
            Err(reply(
                StatusCode::BAD_GATEWAY,
                json!({"error": "staff check upstream error"}),
            ))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_service_bearer_is_taken_as_sent() {
        assert_eq!(extract_bearer_token("Bearer abc"), Some("abc"));
        assert_eq!(extract_bearer_token("bearer abc"), Some("abc"));
        assert_eq!(extract_bearer_token("Bearer  abc"), Some(" abc"));
        assert_eq!(extract_bearer_token("BEARER abc"), None);
        assert_eq!(extract_bearer_token("Basic abc"), None);
    }
}
