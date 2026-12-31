use std::sync::{Arc, RwLock};

use jsonwebtoken::{Algorithm, DecodingKey, Validation};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tokio::sync::Semaphore;
use uuid::Uuid;

#[derive(Clone)]
pub struct SupabaseConfig {
    pub jwt_secret: Option<String>,
    pub url: Option<String>,
    /// Argon2 hash of the service role key (never plaintext).
    pub service_key_hash: Option<String>,
    /// Accept-both verifier (HS256 + ES256/JWKS) for the asymmetric-signing
    /// transition. `None` → HS256-only via the local secret.
    pub verifier: Option<jedi::jwks::JwtVerifier>,
    pub service_key_gate: Arc<ServiceKeyGate>,
}

/// Argon2 is slow by design, so it runs off the runtime behind a few permits,
/// and a key that verified once is remembered by digest: otherwise any request
/// carrying a junk `x-service-key` stalls a tokio worker, and a valid server
/// pays a full Argon2 on every WebSocket message.
pub struct ServiceKeyGate {
    verified: RwLock<Option<[u8; 32]>>,
    permits: Semaphore,
}

impl Default for ServiceKeyGate {
    fn default() -> Self {
        Self {
            verified: RwLock::new(None),
            permits: Semaphore::new(2),
        }
    }
}

impl ServiceKeyGate {
    fn is_verified(&self, digest: &[u8; 32]) -> bool {
        let known = *self.verified.read().unwrap_or_else(|e| e.into_inner());
        known.is_some_and(|k| k.iter().zip(digest).fold(0u8, |acc, (a, b)| acc | (a ^ b)) == 0)
    }

    fn remember(&self, digest: [u8; 32]) {
        *self.verified.write().unwrap_or_else(|e| e.into_inner()) = Some(digest);
    }
}

impl SupabaseConfig {
    /// All fields stay optional so ROWS still boots without Supabase (legacy mode).
    pub fn from_env() -> Self {
        let jwt_secret = std::env::var("SUPABASE_JWT_SECRET").ok();
        let url = std::env::var("SUPABASE_URL").ok();
        let verifier = std::env::var("SUPABASE_JWKS_URI")
            .ok()
            .filter(|s| !s.trim().is_empty())
            .or_else(|| {
                url.as_deref().map(str::trim).and_then(|u| {
                    let u = u.trim_end_matches('/');
                    (!u.is_empty()).then(|| format!("{u}/auth/v1/.well-known/jwks.json"))
                })
            })
            .map(|jwks_uri| {
                let issuer = std::env::var("SUPABASE_JWT_ISSUER")
                    .ok()
                    .filter(|s| !s.trim().is_empty());
                let secret = jwt_secret.as_deref().map(str::as_bytes);
                let v = jedi::jwks::JwtVerifier::new(jwks_uri, secret, issuer, None);
                let bg = v.clone();
                tokio::spawn(async move {
                    bg.start(std::time::Duration::from_secs(300)).await;
                });
                v
            });
        Self {
            jwt_secret,
            url,
            service_key_hash: std::env::var("SUPABASE_SERVICE_KEY_HASH").ok(),
            verifier,
            service_key_gate: Arc::default(),
        }
    }

    pub fn jwt_enabled(&self) -> bool {
        self.jwt_secret.is_some()
    }

    pub fn service_key_enabled(&self) -> bool {
        self.service_key_hash.is_some()
    }
}

#[derive(Debug, Deserialize, Serialize)]
pub struct SupabaseClaims {
    pub sub: String,
    #[serde(default)]
    pub aud: String,
    #[serde(default)]
    pub role: String,
    #[serde(default)]
    pub iat: i64,
    #[serde(default)]
    pub exp: i64,
    #[serde(default)]
    pub email: Option<String>,
    // Top-level only: GoTrue lets a user write `user_metadata` (where its own `email_verified`
    // lives), and with MAILER_AUTOCONFIRM on `email_confirmed_at` proves nothing either. Absent
    // unless the access-token hook asserts it, so an account merge keyed on email fails closed.
    #[serde(default)]
    pub email_verified: bool,
    #[serde(default)]
    pub app_metadata: Option<AppMetadata>,
}

#[derive(Debug, Deserialize, Serialize, Default)]
pub struct AppMetadata {
    #[serde(default)]
    pub customer_guid: Option<String>,
    #[serde(default)]
    pub is_admin: Option<bool>,
}

#[derive(Debug)]
pub struct ValidatedUser {
    pub user_id: Uuid,
    pub customer_guid: Uuid,
    pub role: String,
    pub email: Option<String>,
    pub email_verified: bool,
    pub is_admin: bool,
}

/// Validates locally with the JWT secret. Revocation is not checked here —
/// Supabase has no blocklist, so callers that need it must verify the DB session.
pub fn validate_jwt(token: &str, config: &SupabaseConfig) -> Result<ValidatedUser, JwtError> {
    let claims: SupabaseClaims = match &config.verifier {
        Some(v) => v
            .verify::<SupabaseClaims>(token)
            .map_err(|e| JwtError::Invalid(e.to_string()))?,
        None => {
            let secret = config.jwt_secret.as_ref().ok_or(JwtError::NotConfigured)?;
            let mut validation = Validation::new(Algorithm::HS256);
            // Supabase tokens carry aud="authenticated", but ROWS authorizes on
            // role/customer_guid, not audience — leave aud validation off.
            validation.validate_aud = false;
            let key = DecodingKey::from_secret(secret.as_bytes())
                .map_err(|e| JwtError::Invalid(e.to_string()))?;
            let out = jsonwebtoken::decode::<SupabaseClaims>(token, &key, &validation);
            jedi::jwks::record_verify(token, out.is_ok());
            out.map_err(|e| JwtError::Invalid(e.to_string()))?.claims
        }
    };

    let user_id = Uuid::parse_str(&claims.sub)
        .map_err(|_| JwtError::Invalid("Invalid sub (user_id) in JWT".into()))?;

    let customer_guid = claims
        .app_metadata
        .as_ref()
        .and_then(|m| m.customer_guid.as_ref())
        .and_then(|g| Uuid::parse_str(g).ok())
        .unwrap_or(Uuid::nil());

    let is_admin = claims
        .app_metadata
        .as_ref()
        .and_then(|m| m.is_admin)
        .unwrap_or(false);

    Ok(ValidatedUser {
        user_id,
        customer_guid,
        role: claims.role,
        email: claims.email,
        email_verified: claims.email_verified,
        is_admin,
    })
}

/// Verifies a presented service key against the stored argon2 hash (`SUPABASE_SERVICE_KEY_HASH`).
/// Used for trusted server-to-server callers (e.g. the UE dedicated server) that have no player
/// JWT. argon2 verification is constant-time, defeating timing attacks.
pub async fn validate_service_key(key: &str, config: &SupabaseConfig) -> Result<(), JwtError> {
    let hash = config
        .service_key_hash
        .clone()
        .ok_or(JwtError::NotConfigured)?;
    let gate = &config.service_key_gate;
    let digest: [u8; 32] = Sha256::digest(key.as_bytes()).into();
    if gate.is_verified(&digest) {
        return Ok(());
    }

    let _permit = gate
        .permits
        .acquire()
        .await
        .map_err(|_| JwtError::InvalidServiceKey)?;
    if gate.is_verified(&digest) {
        return Ok(());
    }
    let key = key.to_owned();
    tokio::task::spawn_blocking(move || verify_service_key_hash(&key, &hash))
        .await
        .map_err(|_| JwtError::InvalidServiceKey)??;
    gate.remember(digest);
    Ok(())
}

fn verify_service_key_hash(key: &str, hash: &str) -> Result<(), JwtError> {
    use argon2::{Argon2, PasswordHash, PasswordVerifier};

    let parsed = PasswordHash::new(hash).map_err(|_| JwtError::InvalidServiceKey)?;
    Argon2::default()
        .verify_password(key.as_bytes(), &parsed)
        .map_err(|_| JwtError::InvalidServiceKey)
}

#[derive(Debug, thiserror::Error)]
pub enum JwtError {
    #[error("JWT validation not configured (SUPABASE_JWT_SECRET not set)")]
    NotConfigured,
    #[error("Invalid JWT: {0}")]
    Invalid(String),
    #[error("Invalid service key")]
    InvalidServiceKey,
}

#[cfg(test)]
mod tests {
    use super::*;
    use jsonwebtoken::{EncodingKey, Header, encode};

    fn config(secret: &str) -> SupabaseConfig {
        SupabaseConfig {
            jwt_secret: Some(secret.to_string()),
            url: None,
            service_key_hash: None,
            verifier: None,
            service_key_gate: Arc::default(),
        }
    }

    fn service_key_config(key: &str) -> SupabaseConfig {
        use argon2::password_hash::{PasswordHasher, SaltString};
        let salt = SaltString::from_b64("cm93cy10ZXN0LXNhbHQ").unwrap();
        let hash = argon2::Argon2::default()
            .hash_password(key.as_bytes(), &salt)
            .unwrap()
            .to_string();
        SupabaseConfig {
            service_key_hash: Some(hash),
            ..config("unused")
        }
    }

    #[tokio::test]
    async fn the_service_key_verifies_and_is_remembered() {
        let cfg = service_key_config("the-service-key");
        validate_service_key("the-service-key", &cfg).await.unwrap();
        let digest: [u8; 32] = Sha256::digest(b"the-service-key").into();
        assert!(cfg.service_key_gate.is_verified(&digest));
        validate_service_key("the-service-key", &cfg).await.unwrap();
    }

    #[tokio::test]
    async fn a_wrong_service_key_fails_and_is_never_remembered() {
        let cfg = service_key_config("the-service-key");
        for _ in 0..2 {
            assert!(matches!(
                validate_service_key("not-the-key", &cfg).await,
                Err(JwtError::InvalidServiceKey)
            ));
        }
        let digest: [u8; 32] = Sha256::digest(b"not-the-key").into();
        assert!(!cfg.service_key_gate.is_verified(&digest));

        validate_service_key("the-service-key", &cfg).await.unwrap();
        assert!(matches!(
            validate_service_key("not-the-key", &cfg).await,
            Err(JwtError::InvalidServiceKey)
        ));
    }

    #[tokio::test]
    async fn no_hash_means_no_service_key_auth() {
        assert!(matches!(
            validate_service_key("anything", &config("s")).await,
            Err(JwtError::NotConfigured)
        ));
    }

    fn sign(secret: &str, claims: &SupabaseClaims) -> String {
        encode(
            &Header::new(Algorithm::HS256),
            claims,
            &EncodingKey::from_secret(secret.as_bytes()).unwrap(),
        )
        .expect("signing an HS256 token should succeed")
    }

    fn sample_claims() -> SupabaseClaims {
        SupabaseClaims {
            sub: "cc274223-6acc-4a2e-9bb4-09eebffb83cb".into(),
            aud: "authenticated".into(),
            role: "authenticated".into(),
            iat: 0,
            // Year 2286 — keeps the default `exp` validation happy without wall-clock flakiness.
            exp: 9_999_999_999,
            email: Some("player@example.com".into()),
            email_verified: false,
            app_metadata: Some(AppMetadata {
                customer_guid: Some("cc274223-6acc-4a2e-9bb4-09eebffb83cb".into()),
                is_admin: Some(true),
            }),
        }
    }

    /// Regression for #12660: verifying a real HS256 token must NOT panic.
    /// Before the `rust_crypto` feature was enabled, no crypto provider was compiled
    /// in and `jsonwebtoken`'s verifier_factory panicked the tokio worker → 503.
    #[test]
    fn hs256_token_verifies_against_matching_secret() {
        let secret = "super-secret-gotrue-hs256-key";
        let token = sign(secret, &sample_claims());

        let user = validate_jwt(&token, &config(secret)).expect("valid token should verify");

        assert_eq!(
            user.user_id.to_string(),
            "cc274223-6acc-4a2e-9bb4-09eebffb83cb"
        );
        assert_eq!(user.role, "authenticated");
        assert_eq!(user.email.as_deref(), Some("player@example.com"));
        assert!(user.is_admin);
    }

    #[test]
    fn email_verified_is_read_from_the_signed_top_level_only() {
        let secret = "super-secret-gotrue-hs256-key";
        let mut claims = serde_json::to_value(sample_claims()).unwrap();
        claims["user_metadata"] = serde_json::json!({ "email_verified": true });
        claims.as_object_mut().unwrap().remove("email_verified");
        let token = encode(
            &Header::new(Algorithm::HS256),
            &claims,
            &EncodingKey::from_secret(secret.as_bytes()).unwrap(),
        )
        .unwrap();
        let user = validate_jwt(&token, &config(secret)).unwrap();
        assert!(!user.email_verified);

        let mut verified = sample_claims();
        verified.email_verified = true;
        let user = validate_jwt(&sign(secret, &verified), &config(secret)).unwrap();
        assert!(user.email_verified);
    }

    /// A token signed with a different secret must return an auth error, not panic.
    #[test]
    fn wrong_secret_returns_error_not_panic() {
        let token = sign("the-real-secret", &sample_claims());

        let result = validate_jwt(&token, &config("a-different-secret"));

        assert!(matches!(result, Err(JwtError::Invalid(_))));
    }
}
