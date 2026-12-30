use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use axum::http::HeaderMap;
use jedi::client_ip::extract_client_ip;

/// Attempts per address per window, counted before auth and the captcha so a
/// flood never reaches GoTrue or hCaptcha. The per-voter caps live in
/// Postgres; this is what stops many accounts voting from one place.
pub struct IpLimit {
    max: u32,
    window: Duration,
    seen: Mutex<HashMap<String, (Instant, u32)>>,
}

const PRUNE_AT: usize = 10_000;

impl IpLimit {
    pub fn new(max: u32, window: Duration) -> Self {
        Self {
            max,
            window,
            seen: Mutex::default(),
        }
    }

    /// The seconds to wait when the address is over its limit.
    pub fn check(&self, ip: &str, now: Instant) -> Result<(), u64> {
        let mut seen = self.seen.lock().unwrap_or_else(|e| e.into_inner());
        if seen.len() >= PRUNE_AT {
            seen.retain(|_, (start, _)| now.duration_since(*start) < self.window);
        }
        let entry = seen.entry(ip.to_string()).or_insert((now, 0));
        if now.duration_since(entry.0) >= self.window {
            *entry = (now, 0);
        }
        if entry.1 >= self.max {
            let left = self.window.saturating_sub(now.duration_since(entry.0));
            return Err(left.as_secs().max(1));
        }
        entry.1 += 1;
        Ok(())
    }
}

/// Remembers a key for one window, so a reload does not count a view twice.
pub struct Dedup {
    window: Duration,
    seen: Mutex<HashMap<String, Instant>>,
}

impl Dedup {
    pub fn new(window: Duration) -> Self {
        Self {
            window,
            seen: Mutex::default(),
        }
    }

    /// True the first time a key is seen in its window.
    pub fn first(&self, key: String, now: Instant) -> bool {
        let mut seen = self.seen.lock().unwrap_or_else(|e| e.into_inner());
        if seen.len() >= PRUNE_AT {
            seen.retain(|_, at| now.duration_since(*at) < self.window);
        }
        match seen.get(&key) {
            Some(at) if now.duration_since(*at) < self.window => false,
            _ => {
                seen.insert(key, now);
                true
            }
        }
    }
}

/// The address a request is counted against, `unknown` when none can be told.
pub fn client_ip(headers: &HeaderMap) -> String {
    extract_client_ip(headers).map_or_else(|| "unknown".into(), |ip| ip.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_address_is_held_to_its_window() {
        let limit = IpLimit::new(2, Duration::from_secs(60));
        let t0 = Instant::now();
        assert!(limit.check("1.1.1.1", t0).is_ok());
        assert!(limit.check("1.1.1.1", t0).is_ok());
        assert_eq!(
            limit.check("1.1.1.1", t0 + Duration::from_secs(20)),
            Err(40)
        );
        assert!(limit.check("2.2.2.2", t0).is_ok());
        assert!(limit.check("1.1.1.1", t0 + Duration::from_secs(60)).is_ok());
    }

    #[test]
    fn a_key_counts_once_a_window() {
        let dedup = Dedup::new(Duration::from_secs(60));
        let t0 = Instant::now();
        assert!(dedup.first("a".into(), t0));
        assert!(!dedup.first("a".into(), t0 + Duration::from_secs(59)));
        assert!(dedup.first("b".into(), t0));
        assert!(dedup.first("a".into(), t0 + Duration::from_secs(60)));
    }

    #[test]
    fn cloudflare_names_the_client_only_as_the_peer() {
        let mut h = HeaderMap::new();
        h.insert("cf-connecting-ip", "1.1.1.1".parse().unwrap());
        h.insert("x-forwarded-for", "5.5.5.5".parse().unwrap());
        assert_eq!(client_ip(&h), "5.5.5.5");
        h.insert("x-forwarded-for", "6.6.6.6, 172.68.0.1".parse().unwrap());
        assert_eq!(client_ip(&h), "1.1.1.1");
        assert_eq!(client_ip(&HeaderMap::new()), "unknown");
    }
}
