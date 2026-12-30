//! Local Supabase JWT verification for the HS256 -> ES256 migration.
//!
//! Verifies a bearer token against BOTH the legacy HS256 shared secret AND the
//! ES256 keys published at GoTrue's JWKS endpoint, so every consumer (kbve-gate,
//! simgrid, axum-kbve) can accept either while the stack rotates its signing key.
//! One tested path instead of a hand-rolled decoder per service.
//!
//! Construct once, `start()` a background refresh, then `verify::<Claims>()` on
//! the hot path. Returns the deserialized claims (not `TokenData`) so callers do
//! not have to share a `jsonwebtoken` version.

use std::collections::HashMap;
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::{Arc, RwLock};
use std::time::Duration;

use jsonwebtoken::dangerous::insecure_decode;
use jsonwebtoken::jwk::JwkSet;
use jsonwebtoken::{Algorithm, DecodingKey, Header, Validation, decode, decode_header};
use serde::Deserialize;
use serde::de::DeserializeOwned;

/// Minimum spacing between unknown-`kid` refresh attempts, so a flood of bogus
/// kids cannot hammer the JWKS endpoint.
const MISS_REFRESH_MIN_SECS: i64 = 30;

const HS256_LOG_EVERY_SECS: i64 = 60;

pub(crate) const HS256_TARGET: &str = "jwt_hs256";

/// Filter directive that lets the HS256 line through a service that does not list it.
pub const HS256_LOG: &str = "jwt_hs256=warn";

#[derive(Debug, thiserror::Error)]
pub enum VerifyError {
    #[error("token expired")]
    Expired,
    #[error("no verification key for alg {0:?} kid {1:?}")]
    NoKey(Algorithm, Option<String>),
    #[error("invalid token: {0}")]
    Invalid(String),
    #[error("jwks fetch failed: {0}")]
    Fetch(String),
}

/// Verifier config + cached JWKS. Cheap to clone (shares one `Arc`).
#[derive(Clone)]
pub struct JwtVerifier {
    inner: Arc<Inner>,
}

struct Inner {
    hs256: Option<DecodingKey>,
    jwks_uri: String,
    issuer: Option<String>,
    audience: Option<String>,
    http: reqwest::Client,
    /// ES256 keys pre-parsed at refresh time so the per-request path is a map
    /// lookup, not a `DecodingKey::from_jwk` rebuild.
    es256: RwLock<Arc<HashMap<String, DecodingKey>>>,
    /// Single-flight gate + rate limit for refresh-on-unknown-kid.
    miss_refresh: tokio::sync::Mutex<()>,
    last_miss_refresh: AtomicI64,
}

impl JwtVerifier {
    /// `hs256_secret` is the legacy symmetric secret (pass `None` once HS256 is
    /// retired). `jwks_uri` is GoTrue's `/.well-known/jwks.json`. Issuer/audience
    /// are validated only when set.
    pub fn new(
        jwks_uri: impl Into<String>,
        hs256_secret: Option<&[u8]>,
        issuer: Option<String>,
        audience: Option<String>,
    ) -> Self {
        let http = reqwest::Client::builder()
            .timeout(Duration::from_secs(5))
            .build()
            .expect("jwt verifier http client");
        Self {
            inner: Arc::new(Inner {
                hs256: hs256_secret
                    .filter(|s| !s.is_empty())
                    .and_then(|s| DecodingKey::from_secret(s).ok()),
                jwks_uri: jwks_uri.into(),
                issuer: issuer.filter(|s| !s.trim().is_empty()),
                audience: audience.filter(|s| !s.trim().is_empty()),
                http,
                es256: RwLock::new(Arc::new(HashMap::new())),
                miss_refresh: tokio::sync::Mutex::new(()),
                last_miss_refresh: AtomicI64::new(0),
            }),
        }
    }

    /// The env kbve-gate reads, so a service and the gate agree on what a valid
    /// token is. `None` when there is nothing to verify against.
    pub fn from_env() -> Option<Self> {
        Self::from_vars(|k| std::env::var(k).ok())
    }

    fn from_vars(var: impl Fn(&str) -> Option<String>) -> Option<Self> {
        let secret = var("SUPABASE_JWT_SECRET").filter(|s| !s.is_empty());
        let jwks_uri = var("SUPABASE_JWKS_URI")
            .filter(|s| !s.trim().is_empty())
            .or_else(|| {
                var("SUPABASE_URL").and_then(|u| {
                    let u = u.trim().trim_end_matches('/');
                    (!u.is_empty()).then(|| format!("{u}/auth/v1/.well-known/jwks.json"))
                })
            });
        if secret.is_none() && jwks_uri.is_none() {
            return None;
        }
        Some(Self::new(
            jwks_uri.unwrap_or_default(),
            secret.as_deref().map(str::as_bytes),
            var("SUPABASE_JWT_ISSUER"),
            None,
        ))
    }

    /// Fetch the JWKS from GoTrue and swap the pre-parsed keys into the cache.
    pub async fn refresh(&self) -> Result<(), VerifyError> {
        let set: JwkSet = self
            .inner
            .http
            .get(&self.inner.jwks_uri)
            .send()
            .await
            .map_err(|e| VerifyError::Fetch(e.to_string()))?
            .error_for_status()
            .map_err(|e| VerifyError::Fetch(e.to_string()))?
            .json()
            .await
            .map_err(|e| VerifyError::Fetch(e.to_string()))?;
        self.install(&set);
        Ok(())
    }

    /// Parse a JWKS into per-kid `DecodingKey`s and swap them in. Keys that fail
    /// to parse are skipped (logged) rather than poisoning the whole set.
    fn install(&self, set: &JwkSet) {
        let mut keys = HashMap::with_capacity(set.keys.len());
        for jwk in &set.keys {
            let Some(kid) = jwk.common.key_id.clone() else {
                continue;
            };
            match DecodingKey::from_jwk(jwk) {
                Ok(key) => {
                    keys.insert(kid, key);
                }
                Err(e) => {
                    tracing::warn!(kid = %kid, error = %e, "skipping unparseable jwk");
                }
            }
        }
        *self.inner.es256.write().unwrap() = Arc::new(keys);
    }

    /// Fetch once, then refresh every `interval` in the background. Non-fatal:
    /// a failed initial fetch is logged, not returned — during the HS256->ES256
    /// transition HS256 tokens still verify and ES256 keys are picked up on the
    /// next refresh. Callers needing a guaranteed key should call `refresh`.
    pub async fn start(&self, interval: Duration) {
        if let Err(e) = self.refresh().await {
            tracing::warn!(error = %e, "initial jwks fetch failed; HS256 still verifies, will retry");
        }
        let me = self.clone();
        tokio::spawn(async move {
            loop {
                tokio::time::sleep(interval).await;
                if let Err(e) = me.refresh().await {
                    tracing::warn!(error = %e, "jwks refresh failed; serving cached keys");
                }
            }
        });
    }

    /// Verify and deserialize claims. HS256 uses the shared secret; ES256 selects
    /// the pre-parsed JWKS key by `kid`. Validates exp (+ issuer/audience when
    /// configured).
    pub fn verify<T: DeserializeOwned>(&self, token: &str) -> Result<T, VerifyError> {
        let out = self.check(token);
        record_verify(token, out.is_ok());
        out
    }

    fn check<T: DeserializeOwned>(&self, token: &str) -> Result<T, VerifyError> {
        let header = decode_header(token).map_err(|e| VerifyError::Invalid(e.to_string()))?;
        let key = self.key_for(&header)?;
        let mut validation = Validation::new(header.alg);
        validation.validate_exp = true;
        validation.validate_aud = self.inner.audience.is_some();
        if let Some(aud) = &self.inner.audience {
            validation.set_audience(&[aud]);
        }
        if let Some(iss) = &self.inner.issuer {
            validation.set_issuer(&[iss]);
        }
        decode::<T>(token, &key, &validation)
            .map(|data| data.claims)
            .map_err(|e| match e.kind() {
                jsonwebtoken::errors::ErrorKind::ExpiredSignature => VerifyError::Expired,
                _ => VerifyError::Invalid(e.to_string()),
            })
    }

    /// `verify`, plus a rate-limited single-flight JWKS refresh when an ES256
    /// token carries an unknown `kid` — so a freshly rotated signing key
    /// verifies immediately instead of failing until the next timer tick.
    pub async fn verify_refreshed<T: DeserializeOwned>(
        &self,
        token: &str,
    ) -> Result<T, VerifyError> {
        let out = self.check_refreshed(token).await;
        record_verify(token, out.is_ok());
        out
    }

    async fn check_refreshed<T: DeserializeOwned>(&self, token: &str) -> Result<T, VerifyError> {
        match self.check(token) {
            Err(VerifyError::NoKey(Algorithm::ES256, _)) => {}
            other => return other,
        }
        let _flight = self.inner.miss_refresh.lock().await;
        match self.check(token) {
            Err(VerifyError::NoKey(Algorithm::ES256, _)) => {}
            other => return other,
        }
        let now = jiff::Timestamp::now().as_second();
        let last = self.inner.last_miss_refresh.load(Ordering::Acquire);
        if now - last >= MISS_REFRESH_MIN_SECS {
            self.inner.last_miss_refresh.store(now, Ordering::Release);
            if let Err(e) = self.refresh().await {
                tracing::warn!(error = %e, "jwks refresh-on-miss failed; serving cached keys");
            }
        }
        self.check(token)
    }

    fn key_for(&self, header: &Header) -> Result<DecodingKey, VerifyError> {
        match header.alg {
            Algorithm::HS256 => self
                .inner
                .hs256
                .clone()
                .ok_or_else(|| VerifyError::NoKey(Algorithm::HS256, header.kid.clone())),
            Algorithm::ES256 => {
                let kid = header
                    .kid
                    .as_deref()
                    .ok_or(VerifyError::NoKey(Algorithm::ES256, None))?;
                let keys = self.inner.es256.read().unwrap().clone();
                keys.get(kid)
                    .cloned()
                    .ok_or_else(|| VerifyError::NoKey(Algorithm::ES256, Some(kid.to_string())))
            }
            other => Err(VerifyError::NoKey(other, header.kid.clone())),
        }
    }
}

/// Logs and counts one verification, so each HS256 holder shows up before the
/// secret is withdrawn. `role`/`iss` come only from a verified token, keeping labels bounded.
pub fn record_verify(token: &str, ok: bool) {
    let seen = Seen::read(token, ok);
    tracing::debug!(
        alg = seen.alg,
        kid = seen.kid.as_deref().unwrap_or(""),
        role = %seen.role,
        iss = %seen.iss,
        ok,
        "jwt verify"
    );
    static HS256_NEXT: AtomicI64 = AtomicI64::new(0);
    if hs256_due(&HS256_NEXT, jiff::Timestamp::now().as_second(), &seen, ok) {
        let service = std::env::current_exe()
            .ok()
            .and_then(|p| Some(p.file_stem()?.to_string_lossy().into_owned()))
            .unwrap_or_default();
        // Vector's level_gate drops info before ClickHouse.
        tracing::warn!(target: HS256_TARGET, alg = seen.alg, service = %service, "legacy jwt verified");
    }
    #[cfg(feature = "prometheus")]
    metrics::counter!(
        "jwt_verify_total",
        "alg" => seen.alg,
        "role" => seen.role,
        "iss" => seen.iss,
        "result" => if ok { "ok" } else { "error" }
    )
    .increment(1);
}

fn hs256_due(next: &AtomicI64, now: i64, seen: &Seen, ok: bool) -> bool {
    ok && seen.alg == "HS256"
        && next
            .try_update(Ordering::AcqRel, Ordering::Acquire, |at| {
                (now >= at).then_some(now + HS256_LOG_EVERY_SECS)
            })
            .is_ok()
}

#[derive(Debug, Default, PartialEq)]
struct Seen {
    alg: &'static str,
    kid: Option<String>,
    role: String,
    iss: String,
}

#[derive(Default, Deserialize)]
struct RoleIss {
    #[serde(default)]
    role: String,
    #[serde(default)]
    iss: String,
}

impl Seen {
    fn read(token: &str, ok: bool) -> Self {
        let Ok(header) = decode_header(token) else {
            return Self {
                alg: "invalid",
                ..Self::default()
            };
        };
        let RoleIss { role, iss } = if ok {
            insecure_decode::<RoleIss>(token)
                .map(|d| d.claims)
                .unwrap_or_default()
        } else {
            RoleIss::default()
        };
        let alg = match header.alg {
            Algorithm::HS256 => "HS256",
            Algorithm::ES256 => "ES256",
            _ => "other",
        };
        Self {
            alg,
            kid: header.kid,
            role,
            iss,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use jsonwebtoken::{EncodingKey, Header, encode};
    use serde::{Deserialize, Serialize};

    #[derive(Serialize, Deserialize, PartialEq, Debug)]
    struct TestClaims {
        sub: String,
        exp: i64,
    }

    const ES256_PEM: &str = "-----BEGIN PRIVATE KEY-----
MIGHAgEAMBMGByqGSM49AgEGCCqGSM49AwEHBG0wawIBAQQgcQKUcXyjWM4V3Gsv
hgr4Y9UmEnfYaHnLNsULig02JTKhRANCAASPauAQkujSBFsB4Du7tolD77HvIP7k
yyfz2pDnPyf9CnGecKIzKxs/kG+/eRJw5squYKKhDR+TX5jIMpMfiiVf
-----END PRIVATE KEY-----
";
    const ES256_JWKS: &str = r#"{"keys":[{"kty":"EC","crv":"P-256","x":"j2rgEJLo0gRbAeA7u7aJQ--x7yD-5Msn89qQ5z8n_Qo","y":"cZ5wojMrGz-Qb795EnDmyq5goqENH5NfmMgykx-KJV8","kid":"test-es256","alg":"ES256","use":"sig"}]}"#;

    fn future() -> i64 {
        jiff::Timestamp::now().as_second() + 3600
    }

    fn sign(alg: Algorithm, kid: Option<&str>, key: &EncodingKey, sub: &str) -> String {
        let mut header = Header::new(alg);
        header.kid = kid.map(String::from);
        let claims = TestClaims {
            sub: sub.into(),
            exp: future(),
        };
        encode(&header, &claims, key).unwrap()
    }

    fn with_jwks(v: &JwtVerifier) {
        let set: JwkSet = serde_json::from_str(ES256_JWKS).unwrap();
        v.install(&set);
    }

    #[test]
    fn hs256_roundtrip() {
        let secret = b"legacy-shared-secret";
        let v = JwtVerifier::new("http://unused", Some(secret), None, None);
        let token = sign(
            Algorithm::HS256,
            None,
            &EncodingKey::from_secret(secret).unwrap(),
            "u1",
        );
        let got: TestClaims = v.verify(&token).unwrap();
        assert_eq!(got.sub, "u1");
    }

    #[test]
    fn es256_roundtrip_via_jwks() {
        let v = JwtVerifier::new("http://unused", None, None, None);
        with_jwks(&v);
        let key = EncodingKey::from_ec_pem(ES256_PEM.as_bytes()).unwrap();
        let token = sign(Algorithm::ES256, Some("test-es256"), &key, "u2");
        let got: TestClaims = v.verify(&token).unwrap();
        assert_eq!(got.sub, "u2");
    }

    #[test]
    fn dual_key_accepts_both() {
        let secret = b"legacy-shared-secret";
        let v = JwtVerifier::new("http://unused", Some(secret), None, None);
        with_jwks(&v);
        let hs = sign(
            Algorithm::HS256,
            None,
            &EncodingKey::from_secret(secret).unwrap(),
            "hs",
        );
        let es = sign(
            Algorithm::ES256,
            Some("test-es256"),
            &EncodingKey::from_ec_pem(ES256_PEM.as_bytes()).unwrap(),
            "es",
        );
        assert_eq!(v.verify::<TestClaims>(&hs).unwrap().sub, "hs");
        assert_eq!(v.verify::<TestClaims>(&es).unwrap().sub, "es");
    }

    #[test]
    fn es256_unknown_kid_rejected() {
        let v = JwtVerifier::new("http://unused", None, None, None);
        let key = EncodingKey::from_ec_pem(ES256_PEM.as_bytes()).unwrap();
        let token = sign(Algorithm::ES256, Some("missing"), &key, "x");
        assert!(matches!(
            v.verify::<TestClaims>(&token),
            Err(VerifyError::NoKey(Algorithm::ES256, _))
        ));
    }

    #[test]
    fn hs256_rejected_when_secret_absent() {
        let v = JwtVerifier::new("http://unused", None, None, None);
        let token = sign(
            Algorithm::HS256,
            None,
            &EncodingKey::from_secret(b"x").unwrap(),
            "x",
        );
        assert!(matches!(
            v.verify::<TestClaims>(&token),
            Err(VerifyError::NoKey(Algorithm::HS256, _))
        ));
    }

    #[test]
    fn seen_reads_claims_only_from_a_verified_token() {
        let key = EncodingKey::from_secret(b"s").unwrap();
        let claims =
            serde_json::json!({"sub": "u", "exp": future(), "role": "service_role", "iss": "sb"});
        let token = encode(&Header::new(Algorithm::HS256), &claims, &key).unwrap();
        assert_eq!(
            Seen::read(&token, true),
            Seen {
                alg: "HS256",
                kid: None,
                role: "service_role".into(),
                iss: "sb".into(),
            }
        );
        let rejected = Seen::read(&token, false);
        assert_eq!((rejected.alg, rejected.role.as_str()), ("HS256", ""));
        assert_eq!(Seen::read("not-a-jwt", false).alg, "invalid");
    }

    #[test]
    fn only_a_verified_hs256_token_is_announced_and_once_a_window() {
        let seen = |alg| Seen {
            alg,
            ..Seen::default()
        };
        let next = AtomicI64::new(0);
        assert!(!hs256_due(&next, 1_000, &seen("ES256"), true));
        assert!(!hs256_due(&next, 1_000, &seen("HS256"), false));
        assert!(hs256_due(&next, 1_000, &seen("HS256"), true));
        let reopens = 1_000 + HS256_LOG_EVERY_SECS;
        assert!(!hs256_due(&next, reopens - 1, &seen("HS256"), true));
        assert!(hs256_due(&next, reopens, &seen("HS256"), true));
    }

    fn vars(pairs: &'static [(&'static str, &'static str)]) -> impl Fn(&str) -> Option<String> {
        move |k| {
            pairs
                .iter()
                .find(|(n, _)| *n == k)
                .map(|(_, v)| v.to_string())
        }
    }

    #[test]
    fn from_vars_needs_a_secret_or_a_jwks_uri() {
        assert!(JwtVerifier::from_vars(vars(&[])).is_none());
        assert!(JwtVerifier::from_vars(vars(&[("SUPABASE_JWT_SECRET", "")])).is_none());
        assert!(JwtVerifier::from_vars(vars(&[("SUPABASE_JWT_ISSUER", "supabase")])).is_none());
    }

    #[test]
    fn from_vars_derives_the_jwks_uri_from_the_supabase_url() {
        let v = JwtVerifier::from_vars(vars(&[("SUPABASE_URL", " https://sb.example/ ")])).unwrap();
        assert_eq!(
            v.inner.jwks_uri,
            "https://sb.example/auth/v1/.well-known/jwks.json"
        );
        assert!(v.inner.hs256.is_none());
        let v = JwtVerifier::from_vars(vars(&[
            ("SUPABASE_URL", "https://sb.example"),
            ("SUPABASE_JWKS_URI", "https://keys.example/jwks"),
        ]))
        .unwrap();
        assert_eq!(v.inner.jwks_uri, "https://keys.example/jwks");
    }

    #[test]
    fn from_vars_holds_tokens_to_the_issuer() {
        let v = JwtVerifier::from_vars(vars(&[
            ("SUPABASE_JWT_SECRET", "legacy-shared-secret"),
            ("SUPABASE_JWT_ISSUER", "supabase"),
        ]))
        .unwrap();
        let key = EncodingKey::from_secret(b"legacy-shared-secret").unwrap();
        let mint = |iss: &str| {
            let claims = serde_json::json!({"sub": "u1", "exp": future(), "iss": iss});
            encode(&Header::new(Algorithm::HS256), &claims, &key).unwrap()
        };
        assert_eq!(v.verify::<TestClaims>(&mint("supabase")).unwrap().sub, "u1");
        assert!(matches!(
            v.verify::<TestClaims>(&mint("elsewhere")),
            Err(VerifyError::Invalid(_))
        ));
    }

    // Unknown kid + unreachable JWKS endpoint: verify_refreshed attempts one
    // refresh (which fails fast) and still surfaces NoKey instead of hanging.
    // The second call lands inside the rate-limit window, so it must skip the
    // fetch and resolve immediately.
    #[tokio::test]
    async fn verify_refreshed_unknown_kid_survives_fetch_failure() {
        let v = JwtVerifier::new("http://127.0.0.1:9/unused", None, None, None);
        with_jwks(&v);
        let key = EncodingKey::from_ec_pem(ES256_PEM.as_bytes()).unwrap();
        let token = sign(Algorithm::ES256, Some("rotated"), &key, "x");
        assert!(matches!(
            v.verify_refreshed::<TestClaims>(&token).await,
            Err(VerifyError::NoKey(Algorithm::ES256, _))
        ));
        assert!(matches!(
            v.verify_refreshed::<TestClaims>(&token).await,
            Err(VerifyError::NoKey(Algorithm::ES256, _))
        ));
    }

    // A known key must never trigger the refresh path.
    #[tokio::test]
    async fn verify_refreshed_hits_cached_key() {
        let v = JwtVerifier::new("http://127.0.0.1:9/unused", None, None, None);
        with_jwks(&v);
        let key = EncodingKey::from_ec_pem(ES256_PEM.as_bytes()).unwrap();
        let token = sign(Algorithm::ES256, Some("test-es256"), &key, "ok");
        let got: TestClaims = v.verify_refreshed(&token).await.unwrap();
        assert_eq!(got.sub, "ok");
    }

    /// Serve `ES256_JWKS` on an ephemeral port, counting requests.
    async fn jwks_server() -> (String, Arc<std::sync::atomic::AtomicUsize>) {
        use axum::{Router, routing::get};
        use std::sync::atomic::AtomicUsize;
        let hits = Arc::new(AtomicUsize::new(0));
        let h = hits.clone();
        let app = Router::new().route(
            "/jwks",
            get(move || {
                h.fetch_add(1, Ordering::SeqCst);
                async { ES256_JWKS }
            }),
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            axum::serve(listener, app).await.unwrap();
        });
        (format!("http://{addr}/jwks"), hits)
    }

    // Rotation path against a live endpoint: the verifier starts with no keys,
    // so plain verify fails, but verify_refreshed fetches the JWKS on the kid
    // miss (exactly once) and the token then verifies.
    #[tokio::test]
    async fn verify_refreshed_fetches_rotated_key() {
        let (uri, hits) = jwks_server().await;
        let v = JwtVerifier::new(uri, None, None, None);
        let key = EncodingKey::from_ec_pem(ES256_PEM.as_bytes()).unwrap();
        let token = sign(Algorithm::ES256, Some("test-es256"), &key, "rotated");
        assert!(v.verify::<TestClaims>(&token).is_err());
        let got: TestClaims = v.verify_refreshed(&token).await.unwrap();
        assert_eq!(got.sub, "rotated");
        assert_eq!(hits.load(Ordering::SeqCst), 1);
    }

    // A kid the upstream does not serve must not refetch more than once per
    // rate-limit window, no matter how many tokens carry it.
    #[tokio::test]
    async fn verify_refreshed_missing_kid_is_rate_limited() {
        let (uri, hits) = jwks_server().await;
        let v = JwtVerifier::new(uri, None, None, None);
        let key = EncodingKey::from_ec_pem(ES256_PEM.as_bytes()).unwrap();
        let token = sign(Algorithm::ES256, Some("never-published"), &key, "x");
        for _ in 0..3 {
            assert!(matches!(
                v.verify_refreshed::<TestClaims>(&token).await,
                Err(VerifyError::NoKey(Algorithm::ES256, _))
            ));
        }
        assert_eq!(hits.load(Ordering::SeqCst), 1);
    }
}
