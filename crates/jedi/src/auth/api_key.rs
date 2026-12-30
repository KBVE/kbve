//! KBVE account API keys (`kbve_<id>_<secret>`), resolved by the database.
//!
//! A key is never verified here. The `apikeys` schema
//! (`20261120010000_apikeys_schema_init`) holds only its hash and answers who
//! owns it through `public.kbve_api_key_resolve`, which reads the key from the
//! `x-kbve-key` header PostgREST exposes as `request.headers`. Nothing in a
//! service can mint a token from a key: only GoTrue signs.
//!
//! A service that also reads as the user forwards the same header to an RPC
//! that asks `apikeys.caller(scope)` for its identity; resolving here is for
//! the user id a service needs itself (rate limits, service-role writes).
//! Answers are cached per key and scope for [`CACHE_TTL`], so a revoked key
//! stops working within that window; [`ApiKeyResolver::resolve_fresh`] is for
//! writes the database does not recheck as the key.

use crate::jwt_cache::TokenInfo;
use dashmap::DashMap;
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};
use tracing::warn;

pub const KEY_PREFIX: &str = "kbve_";
pub const KEY_HEADER: &str = "x-kbve-key";
pub const CACHE_TTL: Duration = Duration::from_secs(60);
const MAX_CACHE_SIZE: usize = 10_000;

/// (key, scope) -> when it was resolved, and to whom.
type Cache = DashMap<(String, String), (Instant, Arc<TokenInfo>)>;

/// A bearer that is a KBVE API key rather than a session JWT.
pub fn is_api_key(token: &str) -> bool {
    token.starts_with(KEY_PREFIX)
}

/// The public id in `kbve_<id>_<secret>`: safe to log and to count by.
pub fn key_id(key: &str) -> Option<&str> {
    key.strip_prefix(KEY_PREFIX)?
        .split_once('_')
        .map(|(id, _)| id)
        .filter(|id| !id.is_empty())
}

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum ApiKeyError {
    #[error("invalid api key")]
    Invalid,
    #[error("api key lacks scope {0}")]
    MissingScope(String),
    #[error("key service unavailable: {0}")]
    Unavailable(String),
}

#[derive(Clone)]
pub struct ApiKeyResolver {
    cache: Arc<Cache>,
    supabase_url: String,
    supabase_anon_key: String,
    http: reqwest::Client,
}

#[derive(serde::Deserialize)]
struct Resolved {
    user_id: String,
}

impl ApiKeyResolver {
    pub fn new(supabase_url: String, supabase_anon_key: String) -> Self {
        Self {
            cache: Arc::new(DashMap::new()),
            supabase_url,
            supabase_anon_key,
            http: reqwest::Client::builder()
                // reqwest keeps `KEY_HEADER` on a change of host.
                .redirect(reqwest::redirect::Policy::none())
                .timeout(Duration::from_secs(5))
                .build()
                .expect("failed to create HTTP client"),
        }
    }

    /// The key's owner, if the key is live and carries `scope`.
    ///
    /// The returned `TokenInfo` has `role = "api_key"` and no staff
    /// permissions: a key never carries staff power, whoever owns it.
    pub async fn resolve(&self, key: &str, scope: &str) -> Result<Arc<TokenInfo>, ApiKeyError> {
        if !is_api_key(key) {
            return Err(ApiKeyError::Invalid);
        }
        if let Some(hit) = self.cache.get(&(key.to_owned(), scope.to_owned()))
            && hit.0.elapsed() < CACHE_TTL
        {
            return Ok(hit.1.clone());
        }
        self.lookup(key, scope).await
    }

    /// Whether [`resolve`](Self::resolve) would answer without asking the database.
    pub fn is_cached(&self, key: &str, scope: &str) -> bool {
        self.cache
            .get(&(key.to_owned(), scope.to_owned()))
            .is_some_and(|hit| hit.0.elapsed() < CACHE_TTL)
    }

    /// As [`resolve`](Self::resolve), but always asks the database, so a key
    /// revoked a moment ago is refused here and dropped from the cache.
    pub async fn resolve_fresh(
        &self,
        key: &str,
        scope: &str,
    ) -> Result<Arc<TokenInfo>, ApiKeyError> {
        if !is_api_key(key) {
            return Err(ApiKeyError::Invalid);
        }
        self.lookup(key, scope).await
    }

    async fn lookup(&self, key: &str, scope: &str) -> Result<Arc<TokenInfo>, ApiKeyError> {
        let result = self.ask_database(key, scope).await;
        match &result {
            Ok(info) => {
                if self.cache.len() >= MAX_CACHE_SIZE {
                    self.cache.retain(|_, (at, _)| at.elapsed() < CACHE_TTL);
                }
                self.cache.insert(
                    (key.to_owned(), scope.to_owned()),
                    (Instant::now(), info.clone()),
                );
            }
            Err(ApiKeyError::Invalid) => self.cache.retain(|(k, _), _| k != key),
            Err(_) => {}
        }
        result
    }

    async fn ask_database(&self, key: &str, scope: &str) -> Result<Arc<TokenInfo>, ApiKeyError> {
        let res = self
            .http
            .post(format!(
                "{}/rest/v1/rpc/kbve_api_key_resolve",
                self.supabase_url
            ))
            .header("apikey", &self.supabase_anon_key)
            .header(
                "Authorization",
                format!("Bearer {}", self.supabase_anon_key),
            )
            .header(KEY_HEADER, key)
            .json(&serde_json::json!({ "p_scope": scope }))
            .send()
            .await
            .map_err(|e| ApiKeyError::Unavailable(e.to_string()))?;

        match res.status().as_u16() {
            200 => {}
            // PostgREST answers both SQLSTATEs with 403 when the role is anon,
            // so the code in the body, not the status, says which it was.
            401 | 403 => {
                let code = res
                    .json::<serde_json::Value>()
                    .await
                    .ok()
                    .and_then(|v| v["code"].as_str().map(str::to_owned));
                return Err(match code.as_deref() {
                    Some("42501") => ApiKeyError::MissingScope(scope.to_owned()),
                    _ => ApiKeyError::Invalid,
                });
            }
            s => {
                warn!(status = s, "kbve_api_key_resolve failed");
                return Err(ApiKeyError::Unavailable(format!("status {s}")));
            }
        }
        let body: Resolved = res
            .json()
            .await
            .map_err(|e| ApiKeyError::Unavailable(e.to_string()))?;

        Ok(Arc::new(TokenInfo {
            kbve_username: body.user_id.clone(),
            user_id: body.user_id,
            email: None,
            role: "api_key".into(),
            staff_permissions: 0,
            expires_at: jiff::Timestamp::now().as_second() + CACHE_TTL.as_secs() as i64,
            verified_at: Instant::now(),
        }))
    }
}

static RESOLVER: OnceLock<ApiKeyResolver> = OnceLock::new();

/// Initialize the global resolver (idempotent).
pub fn init_api_key_resolver(supabase_url: String, supabase_anon_key: String) -> ApiKeyResolver {
    RESOLVER
        .get_or_init(|| ApiKeyResolver::new(supabase_url, supabase_anon_key))
        .clone()
}

pub fn get_api_key_resolver() -> Option<ApiKeyResolver> {
    RESOLVER.get().cloned()
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{Json, Router, http::HeaderMap, http::StatusCode, routing::post};
    use std::sync::atomic::{AtomicUsize, Ordering};

    const GOOD: &str = "kbve_0a1b2c3d_AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA";

    async fn fake_postgrest(hits: Arc<AtomicUsize>) -> String {
        let app = Router::new().route(
            "/rest/v1/rpc/kbve_api_key_resolve",
            post(move |headers: HeaderMap, Json(body): Json<serde_json::Value>| {
                let hits = hits.clone();
                async move {
                    hits.fetch_add(1, Ordering::SeqCst);
                    assert_eq!(headers.get("apikey").unwrap(), "anon");
                    if headers.get(KEY_HEADER).map(|v| v.to_str().unwrap()) != Some(GOOD) {
                        // As prod's PostgREST does: 403 for anon, SQLSTATE in the body.
                        return (StatusCode::FORBIDDEN, Json(serde_json::json!({ "code": "28000" })));
                    }
                    if body["p_scope"] != "mail:read" {
                        return (StatusCode::FORBIDDEN, Json(serde_json::json!({ "code": "42501" })));
                    }
                    (
                        StatusCode::OK,
                        Json(serde_json::json!({ "user_id": "u-1", "key_id": "0a1b2c3d", "scopes": ["mail:read"] })),
                    )
                }
            }),
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        format!("http://{addr}")
    }

    #[test]
    fn the_id_is_the_part_before_the_secret() {
        assert_eq!(key_id(GOOD), Some("0a1b2c3d"));
        assert_eq!(key_id("kbve__secret"), None);
        assert_eq!(key_id("kbve_nosecret"), None);
        assert_eq!(key_id("eyJ.x.y"), None);
    }

    #[tokio::test]
    async fn a_fresh_check_sees_a_revoke_the_cache_has_not() {
        let hits = Arc::new(AtomicUsize::new(0));
        let live = Arc::new(std::sync::atomic::AtomicBool::new(true));
        let app = Router::new().route(
            "/rest/v1/rpc/kbve_api_key_resolve",
            post({
                let (hits, live) = (hits.clone(), live.clone());
                move || {
                    let (hits, live) = (hits.clone(), live.clone());
                    async move {
                        hits.fetch_add(1, Ordering::SeqCst);
                        if live.load(Ordering::SeqCst) {
                            (
                                StatusCode::OK,
                                Json(serde_json::json!({ "user_id": "u-1" })),
                            )
                        } else {
                            (
                                StatusCode::FORBIDDEN,
                                Json(serde_json::json!({ "code": "28000" })),
                            )
                        }
                    }
                }
            }),
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let r = ApiKeyResolver::new(format!("http://{addr}"), "anon".into());

        r.resolve(GOOD, "mail:read").await.unwrap();
        live.store(false, Ordering::SeqCst);
        assert!(
            r.resolve(GOOD, "mail:read").await.is_ok(),
            "reads keep the cached answer"
        );
        assert_eq!(
            r.resolve_fresh(GOOD, "mail:send").await.unwrap_err(),
            ApiKeyError::Invalid
        );
        assert_eq!(
            r.resolve(GOOD, "mail:read").await.unwrap_err(),
            ApiKeyError::Invalid,
            "a refused key leaves the cache for every scope"
        );
        assert_eq!(hits.load(Ordering::SeqCst), 3);
    }

    #[tokio::test]
    async fn a_redirect_does_not_take_the_key_along() {
        let hits = Arc::new(AtomicUsize::new(0));
        let to = fake_postgrest(hits.clone()).await + "/rest/v1/rpc/kbve_api_key_resolve";
        let app = Router::new().fallback(move || {
            let to = to.clone();
            async move { axum::response::Redirect::temporary(&to) }
        });
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });

        let r = ApiKeyResolver::new(format!("http://{addr}"), "anon".into());
        assert_eq!(
            r.resolve(GOOD, "mail:read").await.unwrap_err(),
            ApiKeyError::Unavailable("status 307".into())
        );
        assert_eq!(hits.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn only_the_prefix_marks_a_key() {
        assert!(is_api_key(GOOD));
        assert!(!is_api_key("eyJhbGciOiJFUzI1NiJ9.e30.sig"));
    }

    #[tokio::test]
    async fn a_live_key_resolves_to_its_owner_with_no_staff_power() {
        let hits = Arc::new(AtomicUsize::new(0));
        let r = ApiKeyResolver::new(fake_postgrest(hits.clone()).await, "anon".into());
        let info = r.resolve(GOOD, "mail:read").await.unwrap();
        assert_eq!(info.user_id, "u-1");
        assert_eq!(info.role, "api_key");
        assert!(!info.is_staff());
    }

    #[tokio::test]
    async fn answers_are_cached_per_key_and_scope() {
        let hits = Arc::new(AtomicUsize::new(0));
        let r = ApiKeyResolver::new(fake_postgrest(hits.clone()).await, "anon".into());
        r.resolve(GOOD, "mail:read").await.unwrap();
        r.resolve(GOOD, "mail:read").await.unwrap();
        assert_eq!(hits.load(Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn the_database_decides_invalid_and_out_of_scope() {
        let hits = Arc::new(AtomicUsize::new(0));
        let r = ApiKeyResolver::new(fake_postgrest(hits.clone()).await, "anon".into());
        assert_eq!(
            r.resolve(
                "kbve_ffffffff_BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB",
                "mail:read"
            )
            .await
            .unwrap_err(),
            ApiKeyError::Invalid
        );
        assert_eq!(
            r.resolve(GOOD, "mail:send").await.unwrap_err(),
            ApiKeyError::MissingScope("mail:send".into())
        );
    }

    #[tokio::test]
    async fn a_non_key_is_refused_without_a_round_trip() {
        let hits = Arc::new(AtomicUsize::new(0));
        let r = ApiKeyResolver::new(fake_postgrest(hits.clone()).await, "anon".into());
        assert_eq!(
            r.resolve("not-a-key", "mail:read").await.unwrap_err(),
            ApiKeyError::Invalid
        );
        assert_eq!(hits.load(Ordering::SeqCst), 0);
    }
}
