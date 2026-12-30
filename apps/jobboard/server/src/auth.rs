use crate::error::ApiError;
use crate::state::{AppState, AuthMode, CachedAuth};
use axum::extract::FromRequestParts;
use axum::http::HeaderMap;
use axum::http::header::AUTHORIZATION;
use axum::http::request::Parts;
use jsonwebtoken::dangerous::insecure_decode;
use jsonwebtoken::{Algorithm, DecodingKey, Validation, decode};
use serde::Deserialize;
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};
use uuid::Uuid;

#[derive(Debug, Deserialize)]
pub struct SupabaseClaims {
    pub sub: String,
    pub exp: i64,
    #[serde(default)]
    pub kbve_username: String,
    #[serde(default)]
    pub role: String,
}

pub fn bearer_token(headers: &HeaderMap) -> Option<&str> {
    headers
        .get(AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| {
            v.strip_prefix("Bearer ")
                .or_else(|| v.strip_prefix("bearer "))
        })
        .map(str::trim)
        .filter(|t| !t.is_empty())
}

/// Read claims without trusting the signature. The signature is confirmed
/// out-of-band against live Supabase; this only extracts sub/username/role/exp.
/// Callers enforce `exp` separately so expired tokens skip the network.
fn decode_claims(token: &str) -> Result<SupabaseClaims, String> {
    insecure_decode::<SupabaseClaims>(token)
        .map(|d| d.claims)
        .map_err(|e| e.to_string())
}

/// Offline HS256 verification with the shared Supabase secret (prod mode).
fn verify_local(token: &str, secret: &[u8]) -> Result<(), ApiError> {
    if secret.is_empty() {
        return Err(ApiError::Internal(
            "SUPABASE_JWT_SECRET not configured".into(),
        ));
    }
    let mut validation = Validation::new(Algorithm::HS256);
    validation.validate_aud = false;
    let key = DecodingKey::from_secret(secret)
        .map_err(|e| ApiError::Internal(format!("SUPABASE_JWT_SECRET unusable: {e}")))?;
    let out = decode::<SupabaseClaims>(token, &key, &validation);
    jedi::jwks::record_verify(token, out.is_ok());
    out.map(|_| ())
        .map_err(|e| ApiError::Unauthorized(format!("invalid token: {e}")))
}

fn now_unix() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

/// Confirm the bearer is genuinely valid by resolving it against live Supabase
/// GoTrue (`/auth/v1/user`). A 200 means GoTrue verified the signature and the
/// token is not expired/revoked — no shared JWT secret needed on our side.
async fn remote_verify(app: &AppState, token: &str) -> Result<(), ApiError> {
    let url = format!("{}/auth/v1/user", app.supabase_url);
    let resp = app
        .http
        .get(&url)
        .header(AUTHORIZATION, format!("Bearer {token}"))
        .header("apikey", &app.anon_key)
        .send()
        .await
        .map_err(|e| ApiError::Unauthorized(format!("auth upstream unreachable: {e}")))?;
    if resp.status().is_success() {
        Ok(())
    } else {
        Err(ApiError::Unauthorized("token rejected by supabase".into()))
    }
}

/// Dev-only: insert the remotely-verified user into the local auth.users so FKs
/// resolve (the local DB has no Supabase users). Best-effort — a failure just
/// leaves the downstream insert to surface its own FK error.
async fn provision_dev_user(app: &AppState, user_id: Uuid) {
    let Ok(conn) = app.db.write().await else {
        return;
    };
    if let Err(e) = conn
        .execute(
            "INSERT INTO auth.users (id) VALUES ($1) ON CONFLICT (id) DO NOTHING",
            &[&user_id],
        )
        .await
    {
        tracing::warn!(error = %e, "dev user provision failed");
    }
}

pub struct AuthUser {
    pub user_id: Uuid,
    pub username: String,
    pub role: String,
}

/// Verify a bearer token and resolve it to an `AuthUser`. Transport-agnostic:
/// the axum extractor and the gRPC service both go through here. Caches verified
/// tokens until expiry so the common path skips the network/secret work.
pub async fn authenticate(app: &AppState, token: &str) -> Result<AuthUser, ApiError> {
    let now = now_unix();

    if let Some(hit) = {
        let mut cache = app.auth_cache.lock().unwrap();
        cache.get(token).filter(|c| c.exp > now).cloned()
    } {
        return Ok(AuthUser {
            user_id: hit.user_id,
            username: hit.username,
            role: hit.role,
        });
    }

    let claims =
        decode_claims(token).map_err(|e| ApiError::Unauthorized(format!("invalid token: {e}")))?;
    if claims.exp <= now {
        return Err(ApiError::Unauthorized("token expired".into()));
    }
    let user_id = Uuid::parse_str(&claims.sub)
        .map_err(|_| ApiError::Unauthorized("invalid sub claim".into()))?;

    match app.auth_mode {
        AuthMode::Local => match &app.verifier {
            Some(v) => {
                v.verify::<SupabaseClaims>(token)
                    .map_err(|e| ApiError::Unauthorized(format!("invalid token: {e}")))?;
            }
            None => verify_local(token, &app.jwt_secret)?,
        },
        AuthMode::Remote => {
            remote_verify(app, token).await?;
            // Dev: prod-issued users have no row in the local auth.users, so
            // every FK to it would fail. Mirror the verified user in once
            // (cache-miss path only). Never runs in prod (Local mode).
            provision_dev_user(app, user_id).await;
        }
    }

    let cached = CachedAuth {
        user_id,
        username: claims.kbve_username,
        role: claims.role,
        exp: claims.exp,
    };
    app.auth_cache
        .lock()
        .unwrap()
        .put(token.to_string(), cached.clone());

    Ok(AuthUser {
        user_id: cached.user_id,
        username: cached.username,
        role: cached.role,
    })
}

impl FromRequestParts<Arc<AppState>> for AuthUser {
    type Rejection = ApiError;

    async fn from_request_parts(
        parts: &mut Parts,
        app: &Arc<AppState>,
    ) -> Result<Self, Self::Rejection> {
        let token = bearer_token(&parts.headers)
            .ok_or_else(|| ApiError::Unauthorized("missing bearer token".into()))?;
        authenticate(app, token).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::HeaderValue;
    use jsonwebtoken::{EncodingKey, Header, encode};
    use serde::Serialize;

    #[derive(Serialize)]
    struct TestClaims {
        sub: String,
        exp: i64,
        #[serde(skip_serializing_if = "Option::is_none")]
        kbve_username: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        role: Option<String>,
    }

    fn claims(exp: i64) -> TestClaims {
        TestClaims {
            sub: "8f14e45f-ceea-467a-9f1a-1f0dbd2b1f6e".to_string(),
            exp,
            kbve_username: Some("h0lybyte".to_string()),
            role: Some("authenticated".to_string()),
        }
    }

    fn sign(claims: &TestClaims, secret: &[u8]) -> String {
        encode(
            &Header::default(),
            claims,
            &EncodingKey::from_secret(secret).unwrap(),
        )
        .unwrap()
    }

    fn headers(value: &str) -> HeaderMap {
        let mut h = HeaderMap::new();
        h.insert(AUTHORIZATION, HeaderValue::from_str(value).unwrap());
        h
    }

    #[test]
    fn bearer_token_accepts_either_case_of_the_scheme() {
        assert_eq!(
            bearer_token(&headers("Bearer abc.def.ghi")),
            Some("abc.def.ghi")
        );
        assert_eq!(
            bearer_token(&headers("bearer abc.def.ghi")),
            Some("abc.def.ghi")
        );
    }

    #[test]
    fn bearer_token_trims_the_token() {
        assert_eq!(
            bearer_token(&headers("Bearer   abc.def.ghi  ")),
            Some("abc.def.ghi")
        );
    }

    /// A header that is present but carries nothing usable has to read as
    /// absent, or the caller sends an empty token to Supabase and waits for a
    /// round trip to learn what it could have known here.
    #[test]
    fn bearer_token_rejects_what_it_cannot_use() {
        assert_eq!(bearer_token(&HeaderMap::new()), None);
        assert_eq!(bearer_token(&headers("Bearer")), None);
        assert_eq!(bearer_token(&headers("Bearer    ")), None);
        assert_eq!(bearer_token(&headers("Basic dXNlcjpwYXNz")), None);
        assert_eq!(bearer_token(&headers("Token abc")), None);
    }

    #[test]
    fn decode_claims_reads_the_payload_without_a_key() {
        let token = sign(&claims(4102444800), b"a-secret-this-test-does-not-share");

        let decoded = decode_claims(&token).unwrap();

        assert_eq!(decoded.sub, "8f14e45f-ceea-467a-9f1a-1f0dbd2b1f6e");
        assert_eq!(decoded.kbve_username, "h0lybyte");
        assert_eq!(decoded.role, "authenticated");
        assert_eq!(decoded.exp, 4102444800);
    }

    /// Supabase omits `kbve_username` until the profile hook has run, and the
    /// role is absent on some tokens. Neither is a reason to reject a bearer.
    #[test]
    fn a_token_without_the_optional_claims_still_decodes() {
        let mut c = claims(4102444800);
        c.kbve_username = None;
        c.role = None;
        let token = sign(&c, b"secret");

        let decoded = decode_claims(&token).unwrap();

        assert_eq!(decoded.kbve_username, "");
        assert_eq!(decoded.role, "");
    }

    #[test]
    fn decode_claims_rejects_a_token_that_is_not_one() {
        assert!(decode_claims("not-a-jwt").is_err());
        assert!(decode_claims("").is_err());
    }

    #[test]
    fn verify_local_accepts_a_token_signed_with_the_shared_secret() {
        let secret = b"shared-supabase-secret";
        let token = sign(&claims(4102444800), secret);

        assert!(verify_local(&token, secret).is_ok());
    }

    #[test]
    fn verify_local_rejects_another_signer() {
        let token = sign(&claims(4102444800), b"someone-elses-secret");

        let err = verify_local(&token, b"shared-supabase-secret").unwrap_err();

        assert!(matches!(err, ApiError::Unauthorized(_)));
    }

    /// An expired token is rejected by the signature check too, so a stale
    /// bearer cannot ride a valid signature past this gate.
    #[test]
    fn verify_local_rejects_an_expired_token() {
        let secret = b"shared-supabase-secret";
        let token = sign(&claims(1_000_000), secret);

        let err = verify_local(&token, secret).unwrap_err();

        assert!(matches!(err, ApiError::Unauthorized(_)));
    }

    /// No secret is a deployment mistake, not a rejected user: answering 401
    /// would send everyone to the login screen to fix a missing env var.
    #[test]
    fn verify_local_without_a_secret_is_an_internal_error() {
        let token = sign(&claims(4102444800), b"secret");

        let err = verify_local(&token, b"").unwrap_err();

        assert!(matches!(err, ApiError::Internal(_)));
        assert_eq!(err.status(), axum::http::StatusCode::INTERNAL_SERVER_ERROR);
    }
}
