//! Shared Supabase JWT verification + LRU cache.
//!
//! Verifies a session JWT against GoTrue's `/auth/v1/user` (no local
//! `SUPABASE_JWT_SECRET` needed) and caches the result keyed by the raw token, so
//! the network hop happens once per token until it expires. Lifted out of
//! axum-kbve so any service (the axum gateway, the arpg game server) shares one
//! implementation. Staff permissions are pulled from a PostgREST RPC.

use dashmap::DashMap;
use dashmap::mapref::entry::Entry;
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};
use tokio::sync::Notify;
use tokio::time;
use tracing::{debug, info, warn};

const MAX_CACHE_SIZE: usize = 10_000;
const CLEANUP_INTERVAL: Duration = Duration::from_secs(60);
/// After a failed staff lookup, how long its token waits for the next one.
const STAFF_RETRY_PAUSE: Duration = Duration::from_secs(3);

/// Staff permission bitflags, sourced from the compiled `kbve.staff` proto so
/// the values can never drift from `kbve.staff.StaffPermission`.
#[allow(dead_code)]
pub mod staff_perm {
    use crate::proto::staff::StaffPermission as P;

    pub const STAFF: i32 = P::Staff as i32;
    pub const MODERATOR: i32 = P::Moderator as i32;
    pub const ADMIN: i32 = P::Admin as i32;
    pub const DASHBOARD_VIEW: i32 = P::DashboardView as i32;
    pub const DASHBOARD_MANAGE: i32 = P::DashboardManage as i32;
    pub const USER_VIEW: i32 = P::UserView as i32;
    pub const USER_MANAGE: i32 = P::UserManage as i32;
    pub const CONTENT_MODERATE: i32 = P::ContentModerate as i32;
    pub const CONTENT_DELETE: i32 = P::ContentDelete as i32;
    pub const STAFF_GRANT: i32 = P::StaffGrant as i32;
    pub const STAFF_REVOKE: i32 = P::StaffRevoke as i32;
    pub const SYSTEM_CONFIG: i32 = P::SystemConfig as i32;
    pub const AUDIT_VIEW: i32 = P::AuditView as i32;
    pub const SUPERADMIN: i32 = P::Superadmin as i32;
}

/// Cached, verified token claims.
#[derive(Debug, Clone)]
pub struct TokenInfo {
    pub user_id: String,
    pub kbve_username: String,
    pub email: Option<String>,
    pub role: String,
    pub staff_permissions: i32,
    pub expires_at: i64,
    pub verified_at: Instant,
}

impl TokenInfo {
    pub fn is_expired(&self) -> bool {
        jiff::Timestamp::now().as_second() >= self.expires_at
    }

    /// Any staff permission set.
    pub fn is_staff(&self) -> bool {
        self.staff_permissions > 0
    }

    /// Holds a specific permission flag (or is superadmin).
    pub fn has_permission(&self, flag: i32) -> bool {
        if self.staff_permissions & staff_perm::SUPERADMIN != 0 {
            return true;
        }
        self.staff_permissions & flag != 0
    }
}

#[derive(Clone)]
struct Cached {
    info: Arc<TokenInfo>,
    /// When the staff lookup last failed; `info` then carries no permissions.
    staff_failed_at: Option<Instant>,
}

struct LeaderGuard<'a> {
    map: &'a DashMap<String, Arc<Notify>>,
    key: &'a str,
    notify: Arc<Notify>,
}

impl Drop for LeaderGuard<'_> {
    fn drop(&mut self) {
        self.map.remove(self.key);
        self.notify.notify_waiters();
    }
}

/// JWT verification cache backed by GoTrue + a token-keyed DashMap.
#[derive(Clone)]
pub struct JwtCache {
    /// Verified tokens keyed by the raw JWT. Stored behind `Arc` so a cache hit
    /// clones a refcount, not the whole `TokenInfo` (several owned `String`s).
    tokens: Arc<DashMap<String, Cached>>,
    /// Tokens currently being verified against GoTrue. Lets concurrent cold
    /// requests for the same token wait on one round-trip (single-flight)
    /// instead of each stampeding Supabase.
    inflight: Arc<DashMap<String, Arc<Notify>>>,
    supabase_url: String,
    supabase_anon_key: String,
    http_client: reqwest::Client,
    staff_retry_pause: Duration,
}

impl JwtCache {
    pub fn new(supabase_url: String, supabase_anon_key: String) -> Self {
        info!(url = %supabase_url, "initializing JWT cache");
        Self {
            tokens: Arc::new(DashMap::new()),
            inflight: Arc::new(DashMap::new()),
            supabase_url,
            supabase_anon_key,
            http_client: reqwest::Client::builder()
                .timeout(Duration::from_secs(5))
                .build()
                .expect("failed to create HTTP client"),
            staff_retry_pause: STAFF_RETRY_PAUSE,
        }
    }

    /// Return a cached, non-expired token if present.
    pub fn get(&self, token: &str) -> Option<Arc<TokenInfo>> {
        self.cached(token).map(|c| c.info)
    }

    fn cached(&self, token: &str) -> Option<Cached> {
        if let Some(entry) = self.tokens.get(token) {
            let cached = entry.value().clone();
            if !cached.info.is_expired() {
                return Some(cached);
            }
            drop(entry);
            self.tokens.remove(token);
        }
        None
    }

    /// Who is signed in. The staff permissions read 0 while their lookup
    /// fails, so a caller that decides on them uses [`Self::verify_staff`].
    pub async fn verify_and_cache(&self, token: &str) -> Result<Arc<TokenInfo>, JwtCacheError> {
        self.resolve(token, false).await.map(|c| c.info)
    }

    /// Who is signed in, with staff permissions the database answered for this
    /// token, or [`JwtCacheError::StaffUnavailable`].
    pub async fn verify_staff(&self, token: &str) -> Result<Arc<TokenInfo>, JwtCacheError> {
        let cached = self.resolve(token, true).await?;
        match cached.staff_failed_at {
            None => Ok(cached.info),
            Some(_) => Err(JwtCacheError::StaffUnavailable),
        }
    }

    /// The cached token, unless `staff` is wanted and a failed lookup is due again.
    fn settled(&self, token: &str, staff: bool) -> Option<Cached> {
        self.cached(token).filter(|c| {
            !staff
                || c.staff_failed_at
                    .is_none_or(|at| at.elapsed() < self.staff_retry_pause)
        })
    }

    /// Concurrent misses for the same token are coalesced into one round-trip.
    async fn resolve(&self, token: &str, staff: bool) -> Result<Cached, JwtCacheError> {
        // Single-flight: the first caller for a cold token becomes the leader and
        // does the GoTrue round-trip; concurrent callers wait for it, then read
        // the cache. A missed wake-up (or a leader error) just re-loops — the
        // waiter re-checks the cache and may become the next leader itself.
        let _leader = loop {
            if let Some(cached) = self.settled(token, staff) {
                return Ok(cached);
            }
            match self.inflight.entry(token.to_string()) {
                Entry::Vacant(e) => {
                    let n = Arc::new(Notify::new());
                    e.insert(n.clone());
                    // Removes the entry and wakes the waiters however the
                    // leader ends: a leader dropped mid-call used to leave
                    // it behind, and every request with this token waited
                    // out its timeout until the token expired.
                    break LeaderGuard {
                        map: &self.inflight,
                        key: token,
                        notify: n,
                    };
                }
                Entry::Occupied(e) => {
                    let n = e.get().clone();
                    // Registered while the entry is still held, so the
                    // leader's wake-up, which needs that entry to remove it,
                    // cannot slip in before this waiter is listening.
                    let notified = n.notified();
                    tokio::pin!(notified);
                    notified.as_mut().enable();
                    drop(e);
                    // Bounded as a backstop; the upstream timeout is 5s.
                    let _ = time::timeout(Duration::from_secs(6), notified).await;
                }
            }
        };

        // Another leader may have finished between the miss and the claim.
        if let Some(cached) = self.settled(token, staff) {
            return Ok(cached);
        }
        if let Some(cached) = self.cached(token) {
            return Ok(self.retry_staff(token, cached).await);
        }

        let api_start = Instant::now();
        let cached = self.verify_with_supabase(token).await?;
        self.insert(token.to_string(), cached.clone());
        info!(
            user_id = %cached.info.user_id,
            username = %cached.info.kbve_username,
            supabase_api_ms = %api_start.elapsed().as_millis(),
            "JWT verified via Supabase API and cached"
        );
        Ok(cached)
    }

    /// Only the staff lookup again; GoTrue has already vouched for the token.
    async fn retry_staff(&self, token: &str, cached: Cached) -> Cached {
        let next = match self.fetch_staff_permissions(token).await {
            Some(staff_permissions) => Cached {
                info: Arc::new(TokenInfo {
                    staff_permissions,
                    ..(*cached.info).clone()
                }),
                staff_failed_at: None,
            },
            None => Cached {
                staff_failed_at: Some(Instant::now()),
                ..cached
            },
        };
        if let Some(mut entry) = self.tokens.get_mut(token) {
            *entry = next.clone();
        }
        next
    }

    async fn verify_with_supabase(&self, token: &str) -> Result<Cached, JwtCacheError> {
        // Decode `exp` locally first — an already-expired token is rejected
        // without touching the network.
        let claims = decode_jwt_claims(token).unwrap_or_default();
        let expires_at = claims["exp"]
            .as_i64()
            .ok_or_else(|| JwtCacheError::InvalidToken("missing exp claim".into()))?;
        if jiff::Timestamp::now().as_second() >= expires_at {
            return Err(JwtCacheError::TokenExpired);
        }

        // User verification and staff-permission lookup are independent GoTrue /
        // PostgREST calls — run them concurrently, then discard the perms result
        // if user verification failed.
        let (user_res, staff_permissions) =
            tokio::join!(self.fetch_user(token), self.fetch_staff_permissions(token));
        let user_data = user_res?;

        let user_id = user_data["id"]
            .as_str()
            .ok_or_else(|| JwtCacheError::InvalidResponse("missing user id".into()))?
            .to_string();
        let email = user_data["email"].as_str().map(|s| s.to_string());
        let role = user_data["role"]
            .as_str()
            .unwrap_or("authenticated")
            .to_string();

        let kbve_username = username_claim(&claims).unwrap_or(&user_id).to_string();

        let now = Instant::now();
        Ok(Cached {
            info: Arc::new(TokenInfo {
                user_id,
                kbve_username,
                email,
                role,
                staff_permissions: staff_permissions.unwrap_or(0),
                expires_at,
                verified_at: now,
            }),
            staff_failed_at: staff_permissions.is_none().then_some(now),
        })
    }

    /// GoTrue `/auth/v1/user` verification; returns the parsed user object.
    async fn fetch_user(&self, token: &str) -> Result<serde_json::Value, JwtCacheError> {
        let url = format!("{}/auth/v1/user", self.supabase_url);
        let response = self
            .http_client
            .get(&url)
            .header("apikey", &self.supabase_anon_key)
            .bearer_auth(token)
            .send()
            .await
            .map_err(|e| {
                warn!(error = %e, "failed to call Supabase API");
                JwtCacheError::SupabaseApiError(e.to_string())
            })?;

        let status = response.status();
        if !status.is_success() {
            let body = response.text().await.unwrap_or_default();
            warn!(status = %status, body = %body, "Supabase API returned error");
            if body.contains("session_not_found") {
                return Err(JwtCacheError::SessionNotFound);
            }
            if body.contains("token is expired") || body.contains("jwt expired") {
                return Err(JwtCacheError::TokenExpired);
            }
            return Err(JwtCacheError::InvalidToken(format!(
                "Status: {status}, Body: {body}"
            )));
        }

        response
            .json()
            .await
            .map_err(|e| JwtCacheError::InvalidResponse(e.to_string()))
    }

    /// Staff permission bitmask via PostgREST RPC: 0 when the database refuses
    /// the caller, `None` when it gave no answer.
    async fn fetch_staff_permissions(&self, token: &str) -> Option<i32> {
        let url = format!("{}/rest/v1/rpc/staff_permissions", self.supabase_url);
        let response = self
            .http_client
            .post(&url)
            .header("apikey", &self.supabase_anon_key)
            .header("Content-Type", "application/json")
            .bearer_auth(token)
            .body("{}")
            .send()
            .await
            .inspect_err(|e| warn!(error = %e, "staff permission lookup got no response"))
            .ok()?;
        let status = response.status();
        if matches!(status.as_u16(), 401 | 403) {
            return Some(0);
        }
        if !status.is_success() {
            warn!(status = %status, "staff permission lookup failed");
            return None;
        }
        let body = response
            .text()
            .await
            .inspect_err(
                |e| warn!(status = %status, error = %e, "staff permission lookup broke off"),
            )
            .ok()?;
        let permissions = body.trim().parse().ok();
        if permissions.is_none() {
            warn!(status = %status, "staff permission lookup answered no number");
        }
        permissions
    }

    fn insert(&self, token: String, cached: Cached) {
        if self.tokens.len() >= MAX_CACHE_SIZE {
            // Entries self-expire, so reaping them usually frees enough room
            // without evicting anything still live.
            self.cleanup_expired();
            if self.tokens.len() >= MAX_CACHE_SIZE {
                self.evict_oldest(MAX_CACHE_SIZE / 10);
            }
        }
        self.tokens.insert(token, cached);
    }

    /// Evict the oldest N entries (by verification time). Partitions with
    /// `select_nth_unstable` — O(n) instead of sorting the whole map — since
    /// this only runs on the rare insert that hits the hard cap (entries
    /// normally expire via `exp` and the cleanup task first).
    fn evict_oldest(&self, count: usize) {
        let mut entries: Vec<_> = self
            .tokens
            .iter()
            .map(|e| (e.key().clone(), e.value().info.verified_at))
            .collect();
        if count == 0 || entries.is_empty() {
            return;
        }
        let pivot = count.min(entries.len()) - 1;
        entries.select_nth_unstable_by_key(pivot, |(_, verified_at)| *verified_at);
        let mut removed = 0;
        for (token, _) in entries.into_iter().take(count) {
            if self.tokens.remove(&token).is_some() {
                removed += 1;
            }
        }
        info!(removed, "evicted oldest JWT cache entries");
    }

    fn cleanup_expired(&self) {
        let now = jiff::Timestamp::now().as_second();
        let expired: Vec<String> = self
            .tokens
            .iter()
            .filter(|e| e.value().info.expires_at <= now)
            .map(|e| e.key().clone())
            .collect();
        let removed = expired.len();
        for token in expired {
            self.tokens.remove(&token);
        }
        if removed > 0 {
            info!(removed, "cleaned up expired JWT cache entries");
        }
    }

    pub fn size(&self) -> usize {
        self.tokens.len()
    }

    /// Periodic cleanup; spawn in tokio.
    pub async fn run_cleanup_task(self) {
        let mut interval = time::interval(CLEANUP_INTERVAL);
        loop {
            interval.tick().await;
            self.cleanup_expired();
            if self.tokens.len() > MAX_CACHE_SIZE {
                self.evict_oldest(self.tokens.len() - MAX_CACHE_SIZE);
            }
            debug!(cache_size = self.tokens.len(), "JWT cache cleanup tick");
        }
    }
}

/// Decode a JWT's claims payload WITHOUT verifying the signature — only safe
/// after GoTrue has authenticated the token; used to read `exp` / `kbve_username`.
fn decode_jwt_claims(token: &str) -> Option<serde_json::Value> {
    let payload = token.split('.').nth(1)?;
    let bytes = base64_url_decode(payload)?;
    serde_json::from_slice(&bytes).ok()
}

/// The access-token hook's username; `user_metadata` is writable by its own user, so it never names one.
fn username_claim(claims: &serde_json::Value) -> Option<&str> {
    claims["kbve_username"].as_str().filter(|s| !s.is_empty())
}

/// Minimal base64url (no padding) decoder for JWT segments.
fn base64_url_decode(input: &str) -> Option<Vec<u8>> {
    const fn val(c: u8) -> Option<u8> {
        match c {
            b'A'..=b'Z' => Some(c - b'A'),
            b'a'..=b'z' => Some(c - b'a' + 26),
            b'0'..=b'9' => Some(c - b'0' + 52),
            b'-' => Some(62),
            b'_' => Some(63),
            _ => None,
        }
    }
    let mut out = Vec::with_capacity(input.len() * 3 / 4);
    let mut buf = 0u32;
    let mut bits = 0u32;
    for &c in input.as_bytes() {
        let v = val(c)? as u32;
        buf = (buf << 6) | v;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((buf >> bits) as u8);
        }
    }
    Some(out)
}

/// JWT cache errors.
#[derive(Debug, thiserror::Error)]
pub enum JwtCacheError {
    #[error("Supabase API error: {0}")]
    SupabaseApiError(String),
    #[error("Invalid token: {0}")]
    InvalidToken(String),
    #[error("Invalid response from Supabase: {0}")]
    InvalidResponse(String),
    #[error("Session not found - user must re-authenticate")]
    SessionNotFound,
    #[error("Token expired")]
    TokenExpired,
    #[error("Staff permissions could not be looked up")]
    StaffUnavailable,
}

static JWT_CACHE: OnceLock<JwtCache> = OnceLock::new();

/// Initialize the global JWT cache (idempotent).
pub fn init_jwt_cache(supabase_url: String, supabase_anon_key: String) -> JwtCache {
    JWT_CACHE
        .get_or_init(|| JwtCache::new(supabase_url, supabase_anon_key))
        .clone()
}

/// Get the global JWT cache if initialized.
pub fn get_jwt_cache() -> Option<JwtCache> {
    JWT_CACHE.get().cloned()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};

    fn token_with_perms(perms: i32) -> TokenInfo {
        TokenInfo {
            user_id: "00000000-0000-0000-0000-000000000001".into(),
            kbve_username: "tester".into(),
            email: Some("mock@kbve.com".into()),
            role: "authenticated".into(),
            staff_permissions: perms,
            expires_at: jiff::Timestamp::now().as_second() + 3600,
            verified_at: Instant::now(),
        }
    }

    /// A listener that accepts and never answers, so a verification hangs
    /// until it is cancelled.
    async fn silent_upstream() -> String {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            let mut held = Vec::new();
            while let Ok((socket, _)) = listener.accept().await {
                held.push(socket);
            }
        });
        format!("http://{addr}")
    }

    /// Expires in 2100; unsigned, which only GoTrue would notice.
    fn unexpired_token() -> String {
        "eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiJ1IiwiZXhwIjo0MTAyNDQ0ODAwfQ.sig".to_string()
    }

    #[tokio::test]
    async fn a_cancelled_leader_does_not_strand_its_token() {
        let cache = JwtCache::new(silent_upstream().await, "anon".into());
        let token = unexpired_token();

        let cancelled =
            time::timeout(Duration::from_millis(50), cache.verify_and_cache(&token)).await;
        assert!(cancelled.is_err(), "the upstream should not have answered");
        assert!(
            cache.inflight.is_empty(),
            "a dropped leader must take its in-flight entry with it"
        );
    }

    #[derive(Clone, Copy)]
    enum Staff {
        Says(u16, &'static str),
        Hangs,
    }

    #[derive(Clone)]
    struct Supabase {
        staff: Arc<std::sync::Mutex<Staff>>,
        /// Requests seen: GoTrue's, then the staff lookup's.
        asked: Arc<[AtomicUsize; 2]>,
    }

    impl Supabase {
        async fn start(staff: Staff) -> (Self, JwtCache) {
            use axum::routing::{get, post};
            let up = Self {
                staff: Arc::new(std::sync::Mutex::new(staff)),
                asked: Arc::default(),
            };
            let (users, perms) = (up.clone(), up.clone());
            let app = axum::Router::new()
                .route(
                    "/auth/v1/user",
                    get(move || async move {
                        users.asked[0].fetch_add(1, SeqCst);
                        axum::Json(serde_json::json!({ "id": "user-1" }))
                    }),
                )
                .route(
                    "/rest/v1/rpc/staff_permissions",
                    post(move || async move {
                        perms.asked[1].fetch_add(1, SeqCst);
                        let staff = *perms.staff.lock().unwrap();
                        time::sleep(Duration::from_millis(20)).await;
                        match staff {
                            Staff::Says(status, body) => {
                                (axum::http::StatusCode::from_u16(status).unwrap(), body)
                            }
                            Staff::Hangs => std::future::pending().await,
                        }
                    }),
                );
            let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
            let url = format!("http://{}", listener.local_addr().unwrap());
            tokio::spawn(async move { axum::serve(listener, app).await });
            let mut cache = JwtCache::new(url, "anon".into());
            cache.http_client = reqwest::Client::builder()
                .timeout(Duration::from_millis(500))
                .build()
                .unwrap();
            (up, cache)
        }

        fn now(&self, staff: Staff) {
            *self.staff.lock().unwrap() = staff;
        }

        fn asked(&self) -> [usize; 2] {
            [0, 1].map(|i| self.asked[i].load(SeqCst))
        }
    }

    const FAILURES: [Staff; 7] = [
        Staff::Says(500, "0"),
        Staff::Says(503, ""),
        Staff::Says(404, "{}"),
        Staff::Says(429, ""),
        Staff::Says(200, "<html>"),
        Staff::Says(200, ""),
        Staff::Hangs,
    ];

    #[tokio::test]
    async fn a_failed_staff_lookup_is_asked_again() {
        for failure in FAILURES {
            let (up, mut cache) = Supabase::start(failure).await;
            cache.staff_retry_pause = Duration::ZERO;
            let token = unexpired_token();
            assert!(matches!(
                cache.verify_staff(&token).await,
                Err(JwtCacheError::StaffUnavailable)
            ));
            up.now(Staff::Says(200, "256"));
            let info = cache.verify_staff(&token).await.unwrap();
            assert!(info.has_permission(staff_perm::DASHBOARD_VIEW));
            cache.verify_staff(&token).await.unwrap();
            assert_eq!(up.asked(), [1, 2], "GoTrue once, and the answer is kept");
        }
    }

    #[tokio::test]
    async fn a_refused_connection_is_not_an_answer() {
        let cache = JwtCache::new("http://127.0.0.1:9".into(), "anon".into());
        assert_eq!(cache.fetch_staff_permissions("t").await, None);
    }

    #[tokio::test]
    async fn no_failure_makes_anyone_staff_or_stops_a_sign_in() {
        for failure in FAILURES {
            let (up, cache) = Supabase::start(failure).await;
            let token = unexpired_token();
            for _ in 0..3 {
                let info = cache.verify_and_cache(&token).await.unwrap();
                assert_eq!(info.user_id, "user-1");
                assert!(!info.is_staff());
            }
            assert_eq!(up.asked(), [1, 1], "a sign-in never waits on a retry");
        }
    }

    #[tokio::test]
    async fn an_answer_or_a_refusal_is_kept() {
        for (status, body, want) in [(200, "0", 0), (200, "257", 257), (401, "", 0), (403, "", 0)] {
            let (up, mut cache) = Supabase::start(Staff::Says(status, body)).await;
            cache.staff_retry_pause = Duration::ZERO;
            let token = unexpired_token();
            assert_eq!(
                cache.verify_staff(&token).await.unwrap().staff_permissions,
                want
            );
            up.now(Staff::Says(200, "1073741824"));
            assert_eq!(
                cache.verify_staff(&token).await.unwrap().staff_permissions,
                want
            );
            assert_eq!(up.asked(), [1, 1], "{status} {body}");
        }
    }

    #[tokio::test]
    async fn a_crowd_asks_once_and_then_once_a_pause() {
        let (up, mut cache) = Supabase::start(Staff::Says(500, "")).await;
        let token = unexpired_token();
        let crowd = |cache: JwtCache| {
            let token = token.clone();
            async move {
                let asks = (0..50).map(|_| cache.verify_staff(&token));
                futures_util::future::join_all(asks).await
            }
        };
        assert!(crowd(cache.clone()).await.iter().all(Result::is_err));
        assert!(crowd(cache.clone()).await.iter().all(Result::is_err));
        assert_eq!(up.asked(), [1, 1], "the pause holds the second crowd");

        // Out of the first failure's pause; the retry starts a new one.
        let failed_at = Instant::now().checked_sub(STAFF_RETRY_PAUSE);
        cache.tokens.get_mut(&token).unwrap().staff_failed_at = failed_at;
        assert!(crowd(cache.clone()).await.iter().all(Result::is_err));
        assert_eq!(up.asked(), [1, 2], "one retry for the whole crowd");

        up.now(Staff::Says(200, "256"));
        cache.staff_retry_pause = Duration::ZERO;
        assert!(crowd(cache.clone()).await.iter().all(Result::is_ok));
        assert_eq!(up.asked(), [1, 3]);
    }

    async fn username_for(user_metadata: serde_json::Value, claim: Option<&str>) -> String {
        let user = serde_json::json!({
            "id": "user-1",
            "role": "authenticated",
            "user_metadata": user_metadata,
        });
        let gotrue = axum::Router::new().route(
            "/auth/v1/user",
            axum::routing::get(move || async move { axum::Json(user) }),
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        tokio::spawn(async move { axum::serve(listener, gotrue).await });

        let mut claims = serde_json::json!({ "exp": 4102444800u64 });
        if let Some(name) = claim {
            claims["kbve_username"] = name.into();
        }
        let token = jsonwebtoken::encode(
            &jsonwebtoken::Header::default(),
            &claims,
            &jsonwebtoken::EncodingKey::from_secret(b"secret").unwrap(),
        )
        .unwrap();
        let info = JwtCache::new(url, "anon".into())
            .verify_and_cache(&token)
            .await
            .unwrap();
        info.kbve_username.clone()
    }

    #[tokio::test]
    async fn the_username_claim_wins_over_user_metadata() {
        let meta = serde_json::json!({ "kbve_username": "victim" });
        assert_eq!(username_for(meta, Some("me")).await, "me");
    }

    #[tokio::test]
    async fn the_username_claim_stands_without_user_metadata() {
        let meta = serde_json::json!({});
        assert_eq!(username_for(meta, Some("me")).await, "me");
    }

    #[tokio::test]
    async fn a_user_metadata_name_is_never_a_username() {
        for claim in [None, Some("")] {
            let meta = serde_json::json!({ "kbve_username": "victim" });
            assert_eq!(username_for(meta, claim).await, "user-1", "{claim:?}");
        }
    }

    #[tokio::test]
    async fn no_name_anywhere_is_the_user_id() {
        assert_eq!(username_for(serde_json::json!({}), None).await, "user-1");
    }

    #[test]
    fn staff_perm_matches_proto_layout() {
        assert_eq!(staff_perm::STAFF, 0x0000_0001);
        assert_eq!(staff_perm::DASHBOARD_VIEW, 0x0000_0100);
        assert_eq!(staff_perm::STAFF_GRANT, 0x0001_0000);
        assert_eq!(staff_perm::SUPERADMIN, 0x4000_0000);
    }

    #[test]
    fn non_staff_denied_dashboard() {
        let info = token_with_perms(0);
        assert!(!info.has_permission(staff_perm::DASHBOARD_VIEW));
        assert!(!info.is_staff());
    }

    #[test]
    fn permission_is_flag_scoped() {
        let info = token_with_perms(staff_perm::DASHBOARD_VIEW);
        assert!(info.has_permission(staff_perm::DASHBOARD_VIEW));
        assert!(!info.has_permission(staff_perm::DASHBOARD_MANAGE));
        assert!(info.is_staff());
    }

    #[test]
    fn superadmin_implies_all() {
        let info = token_with_perms(staff_perm::SUPERADMIN);
        assert!(info.has_permission(staff_perm::USER_MANAGE));
        assert!(info.has_permission(staff_perm::SYSTEM_CONFIG));
    }

    #[test]
    fn expiry_uses_clock() {
        let mut info = token_with_perms(0);
        info.expires_at = jiff::Timestamp::now().as_second() - 1;
        assert!(info.is_expired());
        info.expires_at = jiff::Timestamp::now().as_second() + 60;
        assert!(!info.is_expired());
    }

    #[test]
    fn base64url_decodes_jwt_segment() {
        // {"exp":123,"kbve_username":"al"} base64url, no padding
        let claims = decode_jwt_claims("h.eyJleHAiOjEyMywia2J2ZV91c2VybmFtZSI6ImFsIn0.s").unwrap();
        assert_eq!(claims["exp"].as_i64(), Some(123));
        assert_eq!(claims["kbve_username"].as_str(), Some("al"));
    }

    // exp=123 (1970) is long past, so verify_with_supabase must reject it via the
    // local pre-check before any network call. The unroutable upstream means this
    // test would error with SupabaseApiError (or stall) if the pre-check regressed.
    #[tokio::test]
    async fn expired_token_short_circuits_without_network() {
        let cache = JwtCache::new("http://127.0.0.1:9/unused".into(), "anon".into());
        let token = "h.eyJleHAiOjEyMywia2J2ZV91c2VybmFtZSI6ImFsIn0.s";
        let err = cache.verify_and_cache(token).await.unwrap_err();
        assert!(matches!(err, JwtCacheError::TokenExpired));
        assert_eq!(cache.size(), 0);
    }
}
