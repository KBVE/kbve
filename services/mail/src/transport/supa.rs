//! Bearer verification and the Supabase RPC call, for surfaces mail owns.
//!
//! `transport::mail` carries its own copies of all of this. That file is a
//! byte-for-byte mirror of `apps/herbmail/api/src/transport/mail.rs` and
//! `guards:lint` fails when it stops being one, so it cannot be the place a
//! second module imports from -- making its helpers `pub(super)` would be an
//! edit, and the edit is the thing the guard exists to catch.
//!
//! So a surface that only mail has gets its glue here instead. The duplication
//! is deliberate and temporary: at the cutover herbmail-api goes away, the
//! mirror constraint goes with it, and mail.rs's copies collapse into this.

use std::{sync::OnceLock, time::Duration};

use axum::{
    Json,
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Response},
};
use jedi::jwt_cache::{JwtCacheError, TokenInfo, get_jwt_cache};
use serde_json::{Value, json};
use tracing::warn;

#[derive(Debug)]
pub struct Reject(StatusCode, String);

impl IntoResponse for Reject {
    fn into_response(self) -> Response {
        (self.0, Json(json!({ "error": self.1 }))).into_response()
    }
}

pub fn error(status: StatusCode, reason: &str) -> Reject {
    Reject(status, reason.to_string())
}

fn http_client() -> &'static reqwest::Client {
    static CLIENT: OnceLock<reqwest::Client> = OnceLock::new();
    CLIENT.get_or_init(|| {
        reqwest::Client::builder()
            .timeout(Duration::from_secs(10))
            .build()
            .expect("reqwest client")
    })
}

pub fn bearer(headers: &HeaderMap) -> Result<String, Reject> {
    headers
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "))
        .map(str::trim)
        .filter(|t| !t.is_empty())
        .map(str::to_string)
        .ok_or_else(|| error(StatusCode::UNAUTHORIZED, "missing bearer token"))
}

pub async fn authenticate(headers: &HeaderMap) -> Result<std::sync::Arc<TokenInfo>, Reject> {
    let token = bearer(headers)?;
    let token = token.as_str();
    let cache = get_jwt_cache().ok_or_else(|| {
        warn!("jwt cache not initialized");
        error(
            StatusCode::SERVICE_UNAVAILABLE,
            "authentication unavailable",
        )
    })?;
    cache.verify_and_cache(token).await.map_err(|e| match e {
        JwtCacheError::TokenExpired => error(StatusCode::UNAUTHORIZED, "token expired"),
        JwtCacheError::InvalidToken(_) => error(StatusCode::UNAUTHORIZED, "invalid token"),
        other => {
            warn!(error = %other, "jwt verification failed");
            error(StatusCode::UNAUTHORIZED, "authentication failed")
        }
    })
}

pub struct Supabase {
    url: String,
    service_key: String,
    anon_key: String,
}

pub fn supabase() -> Result<Supabase, Reject> {
    let url = std::env::var("SUPABASE_URL").map_err(|_| {
        warn!("SUPABASE_URL not configured");
        error(StatusCode::SERVICE_UNAVAILABLE, "mail store unavailable")
    })?;
    let service_key = std::env::var("SUPABASE_SERVICE_ROLE_KEY").map_err(|_| {
        warn!("SUPABASE_SERVICE_ROLE_KEY not configured");
        error(StatusCode::SERVICE_UNAVAILABLE, "mail store unavailable")
    })?;
    let anon_key = std::env::var("SUPABASE_ANON_KEY").map_err(|_| {
        warn!("SUPABASE_ANON_KEY not configured");
        error(StatusCode::SERVICE_UNAVAILABLE, "mail store unavailable")
    })?;
    Ok(Supabase {
        url,
        service_key,
        anon_key,
    })
}

pub async fn rpc(db: &Supabase, name: &str, payload: Value) -> Result<Value, Reject> {
    let result = http_client()
        .post(format!("{}/rest/v1/rpc/{name}", db.url))
        .header("apikey", &db.service_key)
        .bearer_auth(&db.service_key)
        .json(&payload)
        .send()
        .await
        .and_then(|r| r.error_for_status());
    let response = match result {
        Ok(r) => r,
        Err(e) => {
            warn!(rpc = name, error = %e, "supabase rpc failed");
            return Err(error(StatusCode::BAD_GATEWAY, "mail store error"));
        }
    };
    response.json().await.map_err(|e| {
        warn!(rpc = name, error = %e, "supabase rpc returned invalid json");
        error(StatusCode::BAD_GATEWAY, "mail store error")
    })
}

/// Reads go to PostgREST as the user, never as the service key. See the twin of
/// this function in `transport::mail` for the reasoning; it is duplicated there
/// because that file is a byte-for-byte mirror of herbmail-api's.
pub async fn rpc_as_user(
    db: &Supabase,
    name: &str,
    payload: Value,
    token: &str,
) -> Result<Value, Reject> {
    let response = http_client()
        .post(format!("{}/rest/v1/rpc/{name}", db.url))
        .header("apikey", &db.anon_key)
        .bearer_auth(token)
        .json(&payload)
        .send()
        .await
        .map_err(|e| {
            warn!(rpc = name, error = %e, "supabase rpc failed");
            error(StatusCode::BAD_GATEWAY, "mail store error")
        })?;

    let status = response.status();
    if status == StatusCode::UNAUTHORIZED || status == StatusCode::FORBIDDEN {
        warn!(rpc = name, %status, "supabase rejected the caller's token");
        return Err(error(StatusCode::UNAUTHORIZED, "authentication failed"));
    }
    if !status.is_success() {
        warn!(rpc = name, %status, "supabase rpc returned an error status");
        return Err(error(StatusCode::BAD_GATEWAY, "mail store error"));
    }

    response.json().await.map_err(|e| {
        warn!(rpc = name, error = %e, "supabase rpc returned invalid json");
        error(StatusCode::BAD_GATEWAY, "mail store error")
    })
}
