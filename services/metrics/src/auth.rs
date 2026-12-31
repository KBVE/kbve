use axum::http::{HeaderMap, header};
use jedi::api_key::{ApiKeyError, ApiKeyResolver, is_api_key};
use kbve::gate::{AuthError, Claims, StaffGate, extract_token, validate_token};

/// What a KBVE key needs for the reads. The database grants it only to keys
/// whose owner holds DASHBOARD_VIEW.
pub const OPS_SCOPE: &str = "ops:read";

pub enum ReadDenied {
    Session(AuthError),
    Key(ApiKeyError),
    KeysOff,
}

pub struct StaffAuth {
    jwt_secret: String,
    staff: Option<StaffGate>,
    /// Accept-both verifier (HS256 + ES256/JWKS) for the asymmetric-signing
    /// transition. `None` → HS256-only via `validate_token`.
    verifier: Option<jedi::jwks::JwtVerifier>,
    keys: Option<ApiKeyResolver>,
}

impl StaffAuth {
    pub fn from_env() -> Option<Self> {
        let jwt_secret = std::env::var("SUPABASE_JWT_SECRET")
            .ok()
            .filter(|s| !s.is_empty())?;

        let keys = match (
            std::env::var("SUPABASE_URL").ok().filter(|s| !s.is_empty()),
            std::env::var("SUPABASE_ANON_KEY")
                .ok()
                .filter(|s| !s.is_empty()),
        ) {
            (Some(url), Some(anon)) => Some(ApiKeyResolver::new(url, anon)),
            _ => None,
        };

        let staff = match std::env::var("SUPABASE_URL").ok().filter(|s| !s.is_empty()) {
            Some(url) => {
                let apikey = std::env::var("SUPABASE_ANON_KEY")
                    .ok()
                    .filter(|s| !s.is_empty());
                let schema =
                    std::env::var("METRICS_STAFF_SCHEMA").unwrap_or_else(|_| "forum".into());
                let rpc = std::env::var("METRICS_STAFF_RPC").unwrap_or_else(|_| "is_staff".into());
                let ttl = std::env::var("METRICS_STAFF_TTL_SECS")
                    .ok()
                    .and_then(|v| v.parse().ok())
                    .unwrap_or(30);
                Some(StaffGate::new(
                    &url,
                    jwt_secret.clone(),
                    apikey,
                    schema,
                    &rpc,
                    ttl,
                ))
            }
            None => None,
        };

        let verifier = std::env::var("SUPABASE_JWKS_URI")
            .ok()
            .filter(|s| !s.trim().is_empty())
            .or_else(|| {
                std::env::var("SUPABASE_URL").ok().and_then(|u| {
                    let u = u.trim().trim_end_matches('/');
                    (!u.is_empty()).then(|| format!("{u}/auth/v1/.well-known/jwks.json"))
                })
            })
            .map(|jwks_uri| {
                let issuer = std::env::var("SUPABASE_JWT_ISSUER")
                    .ok()
                    .filter(|s| !s.trim().is_empty());
                let v = jedi::jwks::JwtVerifier::new(
                    jwks_uri,
                    Some(jwt_secret.as_bytes()),
                    issuer,
                    None,
                );
                let bg = v.clone();
                tokio::spawn(async move {
                    bg.start(std::time::Duration::from_secs(300)).await;
                });
                v
            });

        Some(Self {
            jwt_secret,
            staff,
            verifier,
            keys,
        })
    }

    /// HS256 against `secret` alone: no JWKS, no staff lookup.
    #[cfg(test)]
    pub fn with_secret(secret: &str) -> Self {
        Self {
            jwt_secret: secret.to_string(),
            staff: None,
            verifier: None,
            keys: None,
        }
    }

    #[cfg(test)]
    pub fn with_keys(mut self, keys: ApiKeyResolver) -> Self {
        self.keys = Some(keys);
        self
    }

    /// Whose signed token the request carries, staff or not.
    pub fn verify(&self, headers: &HeaderMap) -> Result<Claims, AuthError> {
        let auth = headers.get("authorization").and_then(|v| v.to_str().ok());
        let cookie = headers.get("cookie").and_then(|v| v.to_str().ok());
        let token = extract_token(auth, cookie, None).ok_or(AuthError::MissingToken)?;

        match &self.verifier {
            Some(v) => v.verify::<Claims>(&token).map_err(|e| match e {
                jedi::jwks::VerifyError::Expired => AuthError::TokenExpired,
                other => AuthError::InvalidToken(other.to_string()),
            }),
            None => Ok(validate_token(&token, &self.jwt_secret)?.claims),
        }
    }

    pub async fn require_staff(&self, headers: &HeaderMap) -> Result<Claims, AuthError> {
        let claims = self.verify(headers)?;

        if matches!(claims.role.as_str(), "service_role" | "supabase_admin") {
            return Ok(claims);
        }

        match &self.staff {
            Some(gate) if gate.is_staff(&claims.sub).await? => Ok(claims),
            _ => Err(AuthError::NotStaff),
        }
    }

    /// A staff session, or a KBVE key carrying [`OPS_SCOPE`].
    pub async fn require_reader(&self, headers: &HeaderMap) -> Result<(), ReadDenied> {
        let Some(key) = bearer_key(headers) else {
            return self
                .require_staff(headers)
                .await
                .map(|_| ())
                .map_err(ReadDenied::Session);
        };
        let keys = self.keys.as_ref().ok_or(ReadDenied::KeysOff)?;
        keys.resolve(key, OPS_SCOPE)
            .await
            .map(|_| ())
            .map_err(ReadDenied::Key)
    }
}

/// Keys come only in the Authorization header, never a cookie or query.
fn bearer_key(headers: &HeaderMap) -> Option<&str> {
    let value = headers.get(header::AUTHORIZATION)?.to_str().ok()?;
    let (scheme, token) = value.split_once(' ')?;
    let token = token.trim();
    (scheme.eq_ignore_ascii_case("bearer") && is_api_key(token)).then_some(token)
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::{HeaderValue, StatusCode};
    use axum::routing::post;
    use axum::{Json, Router};

    const OPS: &str = "kbve_0a1b2c3d_AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA";
    const MAIL: &str = "kbve_1b2c3d4e_BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB";

    /// PostgREST as prod answers it: the key's scopes decide, 42501 when short.
    async fn postgrest() -> String {
        let app = Router::new().route(
            "/rest/v1/rpc/kbve_api_key_resolve",
            post(|headers: HeaderMap| async move {
                match headers.get(jedi::api_key::KEY_HEADER).and_then(|v| v.to_str().ok()) {
                    Some(OPS) => (
                        StatusCode::OK,
                        Json(serde_json::json!({ "user_id": "u-1", "key_id": "0a1b2c3d", "scopes": [OPS_SCOPE] })),
                    ),
                    Some(MAIL) => (StatusCode::FORBIDDEN, Json(serde_json::json!({ "code": "42501" }))),
                    _ => (StatusCode::FORBIDDEN, Json(serde_json::json!({ "code": "28000" }))),
                }
            }),
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        format!("http://{addr}")
    }

    fn bearer(token: &str) -> HeaderMap {
        let mut h = HeaderMap::new();
        h.insert(
            header::AUTHORIZATION,
            HeaderValue::from_str(&format!("Bearer {token}")).unwrap(),
        );
        h
    }

    #[tokio::test]
    async fn a_key_reads_only_with_ops_read() {
        let url = postgrest().await;
        let auth = StaffAuth::with_secret("s").with_keys(ApiKeyResolver::new(url, "anon".into()));

        assert!(auth.require_reader(&bearer(OPS)).await.is_ok());
        assert!(matches!(
            auth.require_reader(&bearer(MAIL)).await,
            Err(ReadDenied::Key(ApiKeyError::MissingScope(_)))
        ));
        assert!(matches!(
            auth.require_reader(&bearer("kbve_ffffffff_CCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCC"))
                .await,
            Err(ReadDenied::Key(ApiKeyError::Invalid))
        ));
    }

    #[tokio::test]
    async fn anything_but_a_key_is_a_session() {
        let auth = StaffAuth::with_secret("s");
        assert!(matches!(
            auth.require_reader(&bearer("eyJ.not.signed")).await,
            Err(ReadDenied::Session(_))
        ));
        assert!(matches!(
            auth.require_reader(&HeaderMap::new()).await,
            Err(ReadDenied::Session(AuthError::MissingToken))
        ));
    }

    #[tokio::test]
    async fn a_key_without_a_resolver_is_refused() {
        let auth = StaffAuth::with_secret("s");
        assert!(matches!(
            auth.require_reader(&bearer(OPS)).await,
            Err(ReadDenied::KeysOff)
        ));
    }
}
