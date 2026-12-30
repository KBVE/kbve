use axum::{
    Json,
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Response},
};
use jedi::jwks::JwtVerifier;
use jedi::jwt_cache::{JwtCache, JwtCacheError, staff_perm};
use serde::Deserialize;
use serde_json::json;
use tracing::warn;

use crate::hub::scrub;
use crate::policy::{Need, Route};

pub const KASM_COOKIE: &str = "kasm_session";
pub const GUAC_COOKIE: &str = "guac_session";

pub struct Gate {
    verifier: JwtVerifier,
    sessions: JwtCache,
}

pub struct Pass {
    pub token: String,
    pub user: String,
    /// The staff grants read with this token, for this request alone.
    pub staff: i32,
}

pub struct Caller {
    pub user: String,
    pub staff: i32,
}

#[derive(Deserialize)]
struct Claims {
    sub: String,
}

pub fn bearer(headers: &HeaderMap) -> Option<&str> {
    let value = headers.get(header::AUTHORIZATION)?.to_str().ok()?;
    let (scheme, token) = value.split_once(' ')?;
    let token = token.trim();
    (scheme.eq_ignore_ascii_case("bearer") && !token.is_empty()).then_some(token)
}

pub enum Denied {
    Missing,
    Invalid,
    Ticket,
    Forbidden(Need),
    Unavailable,
}

impl IntoResponse for Denied {
    fn into_response(self) -> Response {
        let (status, body) = match self {
            Denied::Missing => (
                StatusCode::UNAUTHORIZED,
                json!({
                    "error": "Missing Authorization header or ticket query param",
                    "hint": "Include 'Authorization: Bearer <token>' header, or ?ticket=<ticket> from POST /dashboard/tickets"
                }),
            ),
            Denied::Invalid => (
                StatusCode::UNAUTHORIZED,
                json!({"error": "Invalid or expired token"}),
            ),
            Denied::Ticket => (
                StatusCode::UNAUTHORIZED,
                json!({"error": "Ticket expired, already used or for another path"}),
            ),
            Denied::Unavailable => (
                StatusCode::SERVICE_UNAVAILABLE,
                json!({"error": "Your permissions could not be checked. Try again in a moment."}),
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
        Self { verifier, sessions }
    }

    /// Only ever the header: a token in a URL is not read.
    pub async fn check(&self, headers: &HeaderMap, route: Route) -> Result<Pass, Denied> {
        let token = bearer(headers).ok_or(Denied::Missing)?;
        let Caller { user, staff } = self.user(token, route).await?;
        Ok(Pass {
            token: token.to_string(),
            user,
            staff,
        })
    }

    /// Who is behind `token`, if they may use `route`.
    pub async fn user(&self, token: &str, route: Route) -> Result<Caller, Denied> {
        let svc = route.label();
        // Signature first, so a forged or expired token never costs GoTrue a call.
        let claims = self
            .verifier
            .verify_refreshed::<Claims>(token)
            .await
            .map_err(|e| {
                warn!(svc, error = %scrub(&e.to_string()), "token rejected");
                Denied::Invalid
            })?;
        let info = self.sessions.verify_staff(token).await.map_err(|e| {
            warn!(svc, error = %scrub(&e.to_string()), "session rejected");
            match e {
                JwtCacheError::StaffUnavailable => Denied::Unavailable,
                _ => Denied::Invalid,
            }
        })?;
        if info.user_id != claims.sub {
            return Err(Denied::Invalid);
        }
        let need = route.need();
        let flag = match need {
            Need::View => staff_perm::DASHBOARD_VIEW,
            Need::Manage => staff_perm::DASHBOARD_MANAGE,
        };
        if !info.has_permission(flag) {
            warn!(svc, user_id = %info.user_id, ?need, "permission missing");
            return Err(Denied::Forbidden(need));
        }
        Ok(Caller {
            user: info.user_id.clone(),
            staff: info.staff_permissions,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::HeaderValue;

    fn with(pairs: &[(header::HeaderName, &'static str)]) -> HeaderMap {
        let mut h = HeaderMap::new();
        for (k, v) in pairs {
            h.append(k.clone(), HeaderValue::from_static(v));
        }
        h
    }

    #[test]
    fn only_a_bearer_header_is_a_token() {
        let h = with(&[
            (header::AUTHORIZATION, "Bearer abc"),
            (header::COOKIE, "kasm_session=c"),
        ]);
        assert_eq!(bearer(&h), Some("abc"));
        for h in [
            with(&[(header::AUTHORIZATION, "Basic abc")]),
            with(&[(header::AUTHORIZATION, "Bearer ")]),
            with(&[(
                header::COOKIE,
                "sb-access-token=s; dashboard_session=d; kasm_session=k; guac_session=g",
            )]),
        ] {
            assert_eq!(bearer(&h), None);
        }
    }
}
