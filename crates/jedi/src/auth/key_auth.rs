//! The one way a service accepts a KBVE API key: limited by client address
//! before the database is asked, resolved, then limited by key and owner.

use std::sync::Arc;
use std::time::Duration;

use axum::http::HeaderMap;
use tracing::warn;

use super::api_key::{ApiKeyError, get_api_key_resolver, init_api_key_resolver, key_id};
use super::client_ip::extract_client_ip;
use super::jwt_cache::TokenInfo;
use super::key_limits::{KeyLimits, get_key_limits, init_key_limits};

/// How a route asks for a key's scope.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Check {
    /// A read the database rechecks as the key, or nothing writes on: the
    /// 60 s cache may answer.
    Cached,
    /// A write made with the service role: always asks the database, so a
    /// key revoked a moment ago is refused.
    Fresh,
    /// A second scope on a request another call already counted.
    Uncounted,
}

/// Why a key was turned away, as the HTTP answer a service gives.
#[derive(Debug, PartialEq, Eq)]
pub struct KeyRefusal {
    pub status: u16,
    pub reason: &'static str,
    pub retry_after: Option<Duration>,
}

impl KeyRefusal {
    fn new(status: u16, reason: &'static str) -> Self {
        Self {
            status,
            reason,
            retry_after: None,
        }
    }
}

/// The key's owner, if `token` is a live key carrying `scope`. The owner comes
/// back with `role = "api_key"` and no staff bits: see [`is_key`].
pub async fn authenticate_key(
    headers: &HeaderMap,
    token: &str,
    scope: &str,
    check: Check,
) -> Result<Arc<TokenInfo>, KeyRefusal> {
    let resolver = get_api_key_resolver().ok_or_else(|| {
        warn!("api key resolver not initialized");
        KeyRefusal::new(503, "authentication unavailable")
    })?;
    let limits = get_key_limits();
    let fresh = check == Check::Fresh;
    // Only a lookup that reaches the database is counted by address, and only
    // a refused key stays counted.
    let asks_database = fresh || !resolver.is_cached(token, scope);
    let ip = extract_client_ip(headers).filter(|_| asks_database);
    if let (Some(limits), Some(ip)) = (limits, ip) {
        limits.begin_lookup(ip).await.map_err(rate_limited)?;
    }
    let resolved = if fresh {
        resolver.resolve_fresh(token, scope).await
    } else {
        resolver.resolve(token, scope).await
    };
    if let (false, Some(limits), Some(ip)) =
        (matches!(resolved, Err(ApiKeyError::Invalid)), limits, ip)
    {
        limits.lookup_succeeded(ip).await;
    }
    let user = resolved.map_err(|e| match e {
        ApiKeyError::Invalid => KeyRefusal::new(401, "invalid api key"),
        ApiKeyError::MissingScope(_) => KeyRefusal::new(403, "api key lacks scope"),
        ApiKeyError::Unavailable(why) => {
            warn!(error = %why, "api key resolution failed");
            KeyRefusal::new(503, "authentication unavailable")
        }
    })?;
    if let (true, Some(limits), Some(id)) = (check != Check::Uncounted, limits, key_id(token)) {
        limits
            .admit(id, &user.user_id)
            .await
            .map_err(rate_limited)?;
    }
    Ok(user)
}

/// Whether `info` came from a key. Staff routes refuse it whoever the owner is.
pub fn is_key(info: &TokenInfo) -> bool {
    info.role == "api_key"
}

fn rate_limited(wait: Duration) -> KeyRefusal {
    KeyRefusal {
        status: 429,
        reason: "rate_limited",
        retry_after: Some(wait),
    }
}

/// Sets up the resolver and the limits a service needs to accept keys.
pub fn init_api_keys(supabase_url: String, supabase_anon_key: String) {
    init_api_key_resolver(supabase_url, supabase_anon_key);
    init_key_limits(KeyLimits::from_env());
}

/// As [`init_api_keys`], counting the limits in the service's Valkey.
#[cfg(feature = "valkey")]
pub fn init_api_keys_with_kv(
    supabase_url: String,
    supabase_anon_key: String,
    kv: Arc<crate::state::kv::KvCache>,
) {
    init_api_key_resolver(supabase_url, supabase_anon_key);
    init_key_limits(KeyLimits::from_env().with_kv(kv));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_key_is_a_key() {
        let mut info = TokenInfo {
            user_id: "u".into(),
            kbve_username: "u".into(),
            email: None,
            role: "api_key".into(),
            staff_permissions: 0,
            expires_at: 0,
            verified_at: std::time::Instant::now(),
        };
        assert!(is_key(&info));
        info.role = "authenticated".into();
        assert!(!is_key(&info));
    }
}
