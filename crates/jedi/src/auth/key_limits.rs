//! Request limits for KBVE API keys: one per key, one per owner across their keys,
//! and one on refused keys per client address, checked before the database is asked.
//!
//! Counted in Valkey when the service has it, so every replica and service shares
//! a window; in this process otherwise, or while Valkey does not answer.

use std::collections::HashMap;
use std::net::IpAddr;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

pub const WINDOW: Duration = Duration::from_secs(60);
const LOCAL_PRUNE_AT: usize = 4096;

pub struct KeyLimits {
    per_key: u64,
    per_user: u64,
    refused_per_ip: u64,
    local: Mutex<HashMap<String, (Instant, u64)>>,
    #[cfg(feature = "valkey")]
    kv: Option<std::sync::Arc<crate::state::kv::KvCache>>,
}

impl KeyLimits {
    pub fn new(per_key: u64, per_user: u64, refused_per_ip: u64) -> Self {
        Self {
            per_key,
            per_user,
            refused_per_ip,
            local: Mutex::new(HashMap::new()),
            #[cfg(feature = "valkey")]
            kv: None,
        }
    }

    /// `KBVE_KEY_RATE_PER_MINUTE` (120), `KBVE_KEY_USER_RATE_PER_MINUTE` (300)
    /// and `KBVE_KEY_REFUSED_PER_IP_MINUTE` (20).
    pub fn from_env() -> Self {
        let per_minute = |name: &str, default: u64| {
            std::env::var(name)
                .ok()
                .and_then(|v| v.parse().ok())
                .filter(|v| *v > 0)
                .unwrap_or(default)
        };
        Self::new(
            per_minute("KBVE_KEY_RATE_PER_MINUTE", 120),
            per_minute("KBVE_KEY_USER_RATE_PER_MINUTE", 300),
            per_minute("KBVE_KEY_REFUSED_PER_IP_MINUTE", 20),
        )
    }

    #[cfg(feature = "valkey")]
    pub fn with_kv(mut self, kv: std::sync::Arc<crate::state::kv::KvCache>) -> Self {
        self.kv = Some(kv);
        self
    }

    #[cfg(feature = "valkey")]
    pub fn kv(&self) -> Option<&crate::state::kv::KvCache> {
        self.kv.as_deref()
    }

    /// Counts one request; `Err(retry_after)` once the key or its owner is over.
    pub async fn admit(&self, key_id: &str, user_id: &str) -> Result<(), Duration> {
        self.admit_at(key_id, user_id, Instant::now()).await
    }

    /// Takes one of `ip`'s lookups for the window before the database is asked;
    /// `Err(retry_after)` once it is spent. Taken first so a burst cannot race past.
    pub async fn begin_lookup(&self, ip: IpAddr) -> Result<(), Duration> {
        self.count(&refused_slot(ip), self.refused_per_ip, Instant::now())
            .await
    }

    /// Hands back the lookup [`begin_lookup`](Self::begin_lookup) took: only
    /// refused keys stay counted against the address.
    pub async fn lookup_succeeded(&self, ip: IpAddr) {
        let slot = refused_slot(ip);
        #[cfg(feature = "valkey")]
        if let Some(kv) = &self.kv
            && kv.rate_undo(&slot).await.is_some()
        {
            return;
        }
        let mut hits = self.local.lock().unwrap_or_else(|p| p.into_inner());
        if let Some((_, n)) = hits.get_mut(&slot) {
            *n = n.saturating_sub(1);
        }
    }

    async fn admit_at(&self, key_id: &str, user_id: &str, now: Instant) -> Result<(), Duration> {
        let key = self
            .count(&format!("apikey:key:{key_id}"), self.per_key, now)
            .await;
        let user = self
            .count(&format!("apikey:user:{user_id}"), self.per_user, now)
            .await;
        match (key, user) {
            (Ok(()), Ok(())) => Ok(()),
            (Err(a), Err(b)) => Err(a.max(b)),
            (Err(a), Ok(())) | (Ok(()), Err(a)) => Err(a),
        }
    }

    async fn count(&self, slot: &str, max: u64, now: Instant) -> Result<(), Duration> {
        #[cfg(feature = "valkey")]
        if let Some(kv) = &self.kv
            && let Some(n) = kv.check_rate(slot, WINDOW.as_secs()).await
        {
            if n <= max {
                return Ok(());
            }
            return Err(kv.rate_ttl(slot, WINDOW.as_secs()).await.unwrap_or(WINDOW));
        }
        self.count_here(slot, max, now)
    }

    fn count_here(&self, slot: &str, max: u64, now: Instant) -> Result<(), Duration> {
        let mut hits = self.local.lock().unwrap_or_else(|p| p.into_inner());
        if hits.len() > LOCAL_PRUNE_AT {
            hits.retain(|_, (start, _)| now.duration_since(*start) < WINDOW);
        }
        let (start, n) = hits.entry(slot.to_owned()).or_insert((now, 0));
        if now.duration_since(*start) >= WINDOW {
            *start = now;
            *n = 0;
        }
        *n += 1;
        if *n <= max {
            Ok(())
        } else {
            Err(WINDOW.saturating_sub(now.duration_since(*start)))
        }
    }
}

/// IPv6 is counted by /64, the block one subscriber is usually handed.
fn refused_slot(ip: IpAddr) -> String {
    match ip.to_canonical() {
        IpAddr::V4(v4) => format!("apikey:refused:{v4}"),
        IpAddr::V6(v6) => {
            let s = v6.segments();
            format!(
                "apikey:refused:{:x}:{:x}:{:x}:{:x}::/64",
                s[0], s[1], s[2], s[3]
            )
        }
    }
}

static LIMITS: OnceLock<KeyLimits> = OnceLock::new();

/// Sets the global limits once; later calls keep the first.
pub fn init_key_limits(limits: KeyLimits) -> &'static KeyLimits {
    LIMITS.get_or_init(|| limits)
}

pub fn get_key_limits() -> Option<&'static KeyLimits> {
    LIMITS.get()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn a_key_is_held_to_its_own_limit() {
        let l = KeyLimits::new(2, 100, 20);
        let t0 = Instant::now();
        assert!(l.admit_at("k1", "u", t0).await.is_ok());
        assert!(l.admit_at("k1", "u", t0).await.is_ok());
        let wait = l.admit_at("k1", "u", t0).await.unwrap_err();
        assert!(wait > Duration::ZERO && wait <= WINDOW);
        assert!(l.admit_at("k2", "u", t0).await.is_ok());
    }

    #[tokio::test]
    async fn an_owner_is_held_across_all_their_keys() {
        let l = KeyLimits::new(100, 2, 20);
        let t0 = Instant::now();
        assert!(l.admit_at("k1", "u", t0).await.is_ok());
        assert!(l.admit_at("k2", "u", t0).await.is_ok());
        assert!(l.admit_at("k3", "u", t0).await.is_err());
        assert!(l.admit_at("k4", "someone-else", t0).await.is_ok());
    }

    #[tokio::test]
    async fn an_address_is_stopped_after_its_refused_keys() {
        let l = KeyLimits::new(100, 100, 2);
        let ip: IpAddr = "203.0.113.9".parse().unwrap();
        assert!(l.begin_lookup(ip).await.is_ok());
        l.lookup_succeeded(ip).await;
        assert!(l.begin_lookup(ip).await.is_ok());
        assert!(l.begin_lookup(ip).await.is_ok());
        assert!(
            l.begin_lookup(ip).await.is_err(),
            "two refused, the third waits"
        );
        assert!(
            l.begin_lookup("203.0.113.10".parse().unwrap())
                .await
                .is_ok()
        );
    }

    #[tokio::test]
    async fn a_burst_cannot_race_past_the_limit() {
        let l = std::sync::Arc::new(KeyLimits::new(100, 100, 5));
        let ip: IpAddr = "203.0.113.9".parse().unwrap();
        let tries = (0..50).map(|_| {
            let l = l.clone();
            tokio::spawn(async move { l.begin_lookup(ip).await.is_ok() })
        });
        let mut let_through = 0;
        for t in tries {
            let_through += usize::from(t.await.unwrap());
        }
        assert_eq!(let_through, 5);
    }

    #[test]
    fn one_ipv6_subscriber_is_one_address() {
        let a = refused_slot("2001:db8:1:2:aaaa::1".parse().unwrap());
        let b = refused_slot("2001:db8:1:2:bbbb::9".parse().unwrap());
        assert_eq!(a, b);
        assert_ne!(a, refused_slot("2001:db8:1:3::1".parse().unwrap()));
        assert_eq!(
            refused_slot("::ffff:203.0.113.9".parse().unwrap()),
            refused_slot("203.0.113.9".parse().unwrap())
        );
    }

    #[tokio::test]
    async fn the_window_reopens() {
        let l = KeyLimits::new(1, 100, 20);
        let t0 = Instant::now();
        assert!(l.admit_at("k", "u", t0).await.is_ok());
        assert!(l.admit_at("k", "u", t0).await.is_err());
        assert!(l.admit_at("k", "u", t0 + WINDOW).await.is_ok());
    }
}
