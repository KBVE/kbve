use std::sync::Arc;

use axum::{
    Json,
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Response},
};
use jedi::api_key::{ApiKeyError, ApiKeyResolver, is_api_key};
use jedi::jwks::JwtVerifier;
use jedi::jwt_cache::{JwtCache, JwtCacheError, TokenInfo, staff_perm};
use serde::Deserialize;
use serde_json::json;
use tracing::warn;

use crate::policy::Need;

pub struct Gate {
    verifier: JwtVerifier,
    sessions: JwtCache,
    keys: Option<ApiKeyResolver>,
}

/// The scope a KBVE key needs for the read-only routes. The database refuses it
/// on every resolve unless the key's owner holds DASHBOARD_VIEW.
pub const OPS_SCOPE: &str = "ops:read";

/// The scope a KBVE key needs to play a pipeline schedule; its owner must hold DASHBOARD_MANAGE.
pub const RUN_SCOPE: &str = "ops:run";

pub struct Caller {
    pub token: String,
    pub info: Arc<TokenInfo>,
}

#[derive(Deserialize)]
struct Claims {
    sub: String,
}

/// Only the header. A `.kbve.com` cookie rides along on requests from every
/// sibling subdomain, and a query token ends up in logs and Referer.
pub fn bearer(headers: &HeaderMap) -> Option<&str> {
    let value = headers.get(header::AUTHORIZATION)?.to_str().ok()?;
    let (scheme, token) = value.split_once(' ')?;
    let token = token.trim();
    (scheme.eq_ignore_ascii_case("bearer") && !token.is_empty()).then_some(token)
}

pub enum Denied {
    Missing,
    Invalid,
    Forbidden(Need),
    Unavailable,
}

impl IntoResponse for Denied {
    fn into_response(self) -> Response {
        let (status, body) = match self {
            Denied::Missing => (
                StatusCode::UNAUTHORIZED,
                json!({
                    "error": "Missing Authorization header",
                    "hint": "Include 'Authorization: Bearer <token>'"
                }),
            ),
            Denied::Invalid => (
                StatusCode::UNAUTHORIZED,
                json!({"error": "Invalid or expired token"}),
            ),
            Denied::Unavailable => (
                StatusCode::SERVICE_UNAVAILABLE,
                json!({"error": "authentication unavailable"}),
            ),
            Denied::Forbidden(need) => {
                let message = match need {
                    Need::View => "You do not have permission to access the dashboard",
                    Need::Manage => "This action requires DASHBOARD_MANAGE permission",
                };
                (
                    StatusCode::FORBIDDEN,
                    json!({"error": "Access restricted", "message": message}),
                )
            }
        };
        (status, Json(body)).into_response()
    }
}

impl Gate {
    pub fn new(verifier: JwtVerifier, sessions: JwtCache) -> Self {
        Self {
            verifier,
            sessions,
            keys: None,
        }
    }

    pub fn with_keys(mut self, keys: ApiKeyResolver) -> Self {
        self.keys = Some(keys);
        self
    }

    /// A session with DASHBOARD_VIEW, or a KBVE key with [`OPS_SCOPE`]. Only
    /// the typed read routes take a key; the forwarding proxy never does.
    pub async fn check_read(
        &self,
        headers: &HeaderMap,
        svc: &str,
    ) -> Result<Arc<TokenInfo>, Denied> {
        self.check_or_key(headers, Need::View, OPS_SCOPE, svc).await
    }

    /// A session holding `need`, or a KBVE key with `scope`. A key for a
    /// write is asked of the database every time, so a revoked one stops at once.
    pub async fn check_or_key(
        &self,
        headers: &HeaderMap,
        need: Need,
        scope: &str,
        svc: &str,
    ) -> Result<Arc<TokenInfo>, Denied> {
        let token = bearer(headers).ok_or(Denied::Missing)?;
        if !is_api_key(token) {
            return self.check(headers, need, svc).await.map(|c| c.info);
        }
        let keys = self.keys.as_ref().ok_or(Denied::Unavailable)?;
        let resolved = match need {
            Need::View => keys.resolve(token, scope).await,
            Need::Manage => keys.resolve_fresh(token, scope).await,
        };
        resolved.map_err(|e| match e {
            ApiKeyError::Invalid => Denied::Invalid,
            ApiKeyError::MissingScope(_) => Denied::Forbidden(need),
            ApiKeyError::Unavailable(why) => {
                warn!(svc, error = %why, "api key resolution failed");
                Denied::Unavailable
            }
        })
    }

    pub async fn check(
        &self,
        headers: &HeaderMap,
        need: Need,
        svc: &str,
    ) -> Result<Caller, Denied> {
        let token = bearer(headers).ok_or(Denied::Missing)?;
        // The signature is checked here, before GoTrue is asked, so a forged
        // or expired token never costs an upstream round-trip.
        let claims = self
            .verifier
            .verify_refreshed::<Claims>(token)
            .await
            .map_err(|e| {
                warn!(svc, error = %e, "token rejected");
                Denied::Invalid
            })?;
        let info = self.sessions.verify_staff(token).await.map_err(|e| {
            warn!(svc, error = %e, "session rejected");
            match e {
                JwtCacheError::StaffUnavailable => Denied::Unavailable,
                _ => Denied::Invalid,
            }
        })?;
        if info.user_id != claims.sub {
            return Err(Denied::Invalid);
        }
        let flag = match need {
            Need::View => staff_perm::DASHBOARD_VIEW,
            Need::Manage => staff_perm::DASHBOARD_MANAGE,
        };
        if !info.has_permission(flag) {
            warn!(svc, user_id = %info.user_id, ?need, "permission missing");
            return Err(Denied::Forbidden(need));
        }
        Ok(Caller {
            token: token.to_string(),
            info,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::HeaderValue;

    fn with(name: header::HeaderName, value: &'static str) -> HeaderMap {
        let mut h = HeaderMap::new();
        h.insert(name, HeaderValue::from_static(value));
        h
    }

    #[test]
    fn bearer_reads_only_the_authorization_header() {
        assert_eq!(
            bearer(&with(header::AUTHORIZATION, "Bearer abc")),
            Some("abc")
        );
        assert_eq!(
            bearer(&with(header::AUTHORIZATION, "bearer abc")),
            Some("abc")
        );
        assert_eq!(bearer(&with(header::AUTHORIZATION, "Basic abc")), None);
        assert_eq!(bearer(&with(header::AUTHORIZATION, "Bearer ")), None);
        assert_eq!(bearer(&with(header::COOKIE, "sb-access-token=abc")), None);
        assert_eq!(bearer(&HeaderMap::new()), None);
    }
}
