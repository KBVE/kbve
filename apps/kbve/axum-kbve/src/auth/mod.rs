pub mod jwt_cache;

pub use jwt_cache::{JwtCacheError, get_jwt_cache, init_jwt_cache};

use jsonwebtoken::{Algorithm, DecodingKey, TokenData, Validation, decode};
use serde::{Deserialize, Serialize};

// TODO: Thiserror for Auth Error

/*
use thiserror::Error;

#[derive(Debug, Error)]
pub enum AuthError {
    #[error("Missing authentication token")]
    MissingToken,

    #[error("Invalid token: {0}")]
    InvalidToken(String),

    #[error("Token has expired")]
    TokenExpired,

    #[error("JWT secret not configured")]
    MissingSecret,
}
*/

// TODO: Inline time
/*

#[inline]
fn now_epoch() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

pub fn is_token_expired(claims: &Claims, grace_seconds: i64) -> bool {
    claims.exp.saturating_add(grace_seconds) < now_epoch()
}

*/

// TODO: Adjust Claims

/*
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Claims {
    pub sub: String,
    pub iat: i64,
    pub exp: i64,

    #[serde(default)]
    pub iss: String,

    #[serde(default = "default_role")]
    pub role: String,

    #[serde(default)]
    pub email: Option<String>,

    #[serde(default)]
    pub phone: Option<String>,

    #[serde(default)]
    pub app_metadata: Option<serde_json::Value>,

    #[serde(default)]
    pub user_metadata: Option<serde_json::Value>,
}

fn default_role() -> String {
    "authenticated".to_string()
}

impl From<&Claims> for AuthUser {
    fn from(claims: &Claims) -> Self {
        Self {
            id: claims.sub.clone(),
            email: claims.email.clone(),
            role: claims.role.clone(),
        }
    }
}

impl From<Claims> for AuthUser {
    fn from(claims: Claims) -> Self {
        Self {
            id: claims.sub,
            email: claims.email,
            role: claims.role,
        }
    }
}

impl Claims {
    #[inline]
    pub fn is_expired(&self) -> bool {
        self.exp < now_epoch()
    }

    #[inline]
    pub fn is_expired_with_grace(&self, grace_seconds: i64) -> bool {
        self.exp.saturating_add(grace_seconds) < now_epoch()
    }
}
*/

#[allow(dead_code)]
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Claims {
    pub sub: String,
    pub iat: i64,
    pub exp: i64,
    #[serde(default)]
    pub iss: String,
    #[serde(default)]
    pub role: String,
    pub email: Option<String>,
    pub phone: Option<String>,
    pub app_metadata: Option<serde_json::Value>,
    pub user_metadata: Option<serde_json::Value>,
    /// Canonical KBVE username injected by the GoTrue Custom Access Token
    /// hook. Lets the gameserver skip a profile DB roundtrip on every auth
    /// when the JWT already carries it.
    #[serde(default)]
    pub kbve_username: Option<String>,
}

#[allow(dead_code)]
#[derive(Debug, Clone)]
pub struct AuthUser {
    pub id: String,
    pub email: Option<String>,
    pub role: String,
}

impl From<Claims> for AuthUser {
    fn from(claims: Claims) -> Self {
        Self {
            id: claims.sub,
            email: claims.email,
            role: claims.role,
        }
    }
}

#[allow(dead_code)]
#[derive(Debug)]
pub enum AuthError {
    MissingToken,
    InvalidToken(String),
    TokenExpired,
    MissingSecret,
}

impl std::fmt::Display for AuthError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            AuthError::MissingToken => write!(f, "Missing authentication token"),
            AuthError::InvalidToken(msg) => write!(f, "Invalid token: {}", msg),
            AuthError::TokenExpired => write!(f, "Token has expired"),
            AuthError::MissingSecret => write!(f, "JWT secret not configured"),
        }
    }
}

impl std::error::Error for AuthError {}

#[allow(dead_code)]
pub fn validate_token(token: &str, jwt_secret: &str) -> Result<TokenData<Claims>, AuthError> {
    let key = DecodingKey::from_secret(jwt_secret.as_bytes())
        .map_err(|e| AuthError::InvalidToken(e.to_string()))?;

    let mut validation = Validation::new(Algorithm::HS256);
    validation.validate_exp = true;

    // Pin the expected issuer when `SUPABASE_JWT_ISSUER` is set so a token
    // from a different GoTrue instance can't authenticate against this
    // gameserver. When unset, leave `validation.iss` as `None` (no constraint) —
    // `set_issuer(&[])` sets an *empty* allow-set, which rejects every token
    // that carries an `iss` claim (all real Supabase tokens do), breaking the
    // no-JWKS dev/test fallback this branch is meant to keep working.
    if let Ok(issuer) = std::env::var("SUPABASE_JWT_ISSUER") {
        let issuer = issuer.trim();
        if !issuer.is_empty() {
            validation.set_issuer(&[issuer]);
        }
    }

    decode::<Claims>(token, &key, &validation).map_err(|e| match e.kind() {
        jsonwebtoken::errors::ErrorKind::ExpiredSignature => AuthError::TokenExpired,
        _ => AuthError::InvalidToken(e.to_string()),
    })
}

/// Process-wide accept-both verifier (HS256 + ES256/JWKS) for the asymmetric
/// signing transition. Lazily built on first use from `SUPABASE_JWKS_URI` (or
/// derived from `SUPABASE_URL`) + `SUPABASE_JWT_SECRET`, with a background JWKS
/// refresh. `None` when no JWKS URI is configured (→ pure HS256 fallback).
fn shared_verifier() -> Option<&'static jedi::jwks::JwtVerifier> {
    static VERIFIER: std::sync::OnceLock<Option<jedi::jwks::JwtVerifier>> =
        std::sync::OnceLock::new();
    VERIFIER
        .get_or_init(|| {
            let jwks_uri = std::env::var("SUPABASE_JWKS_URI")
                .ok()
                .filter(|s| !s.trim().is_empty())
                .or_else(|| {
                    std::env::var("SUPABASE_URL").ok().and_then(|u| {
                        let u = u.trim().trim_end_matches('/');
                        (!u.is_empty()).then(|| format!("{u}/auth/v1/.well-known/jwks.json"))
                    })
                })?;
            let secret = std::env::var("SUPABASE_JWT_SECRET")
                .ok()
                .filter(|s| !s.is_empty());
            let issuer = std::env::var("SUPABASE_JWT_ISSUER")
                .ok()
                .filter(|s| !s.trim().is_empty());
            let verifier = jedi::jwks::JwtVerifier::new(
                jwks_uri,
                secret.as_deref().map(str::as_bytes),
                issuer,
                None,
            );
            let bg = verifier.clone();
            tokio::spawn(async move {
                bg.start(std::time::Duration::from_secs(300)).await;
            });
            Some(verifier)
        })
        .as_ref()
}

/// Verify a Supabase JWT accepting BOTH HS256 (shared secret) and ES256 (GoTrue
/// JWKS). Falls back to HS256-only when no JWKS URI is configured. Returns the
/// claims directly.
pub fn verify_token(token: &str, jwt_secret: &str) -> Result<Claims, AuthError> {
    if let Some(verifier) = shared_verifier() {
        return verifier.verify::<Claims>(token).map_err(|e| match e {
            jedi::jwks::VerifyError::Expired => AuthError::TokenExpired,
            other => AuthError::InvalidToken(other.to_string()),
        });
    }
    validate_token(token, jwt_secret).map(|d| d.claims)
}

pub fn extract_bearer_token(auth_header: &str) -> Option<&str> {
    auth_header
        .strip_prefix("Bearer ")
        .or_else(|| auth_header.strip_prefix("bearer "))
}

pub const SB_ACCESS_TOKEN_COOKIE: &str = "sb-access-token";

pub fn extract_cookie_value<'a>(cookie_header: &'a str, name: &str) -> Option<&'a str> {
    for pair in cookie_header.split(';') {
        let pair = pair.trim();
        if let Some((k, v)) = pair.split_once('=') {
            if k == name {
                return Some(v);
            }
        }
    }
    None
}

pub fn extract_request_token(headers: &axum::http::HeaderMap) -> Option<String> {
    if let Some(auth_header) = headers.get(axum::http::header::AUTHORIZATION) {
        if let Ok(s) = auth_header.to_str() {
            if let Some(t) = extract_bearer_token(s) {
                let trimmed = t.trim();
                if !trimmed.is_empty() {
                    return Some(trimmed.to_string());
                }
            }
        }
    }

    if let Some(cookie_header) = headers.get(axum::http::header::COOKIE) {
        if let Ok(cookie_str) = cookie_header.to_str() {
            if let Some(v) = extract_cookie_value(cookie_str, SB_ACCESS_TOKEN_COOKIE) {
                let trimmed = v.trim();
                if !trimmed.is_empty() {
                    return Some(trimmed.to_string());
                }
            }
        }
    }

    None
}

#[allow(dead_code)]
pub fn is_token_expired(claims: &Claims, grace_seconds: i64) -> bool {
    let now = chrono::Utc::now().timestamp();
    claims.exp.saturating_add(grace_seconds) < now
}
