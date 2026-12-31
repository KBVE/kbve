use dashmap::DashMap;
use std::time::{Duration, Instant};

const MAX_FAILURES: u32 = 10;
const WINDOW: Duration = Duration::from_secs(15 * 60);
const MAX_TRACKED: usize = 10_000;

/// Failed legacy logins per email. Keyed by account rather than client IP: the public route sits
/// behind Cloudflare and a Cilium gateway, so the peer address is never the player's.
#[derive(Default)]
pub struct LoginThrottle {
    failures: DashMap<String, (Instant, u32)>,
}

impl LoginThrottle {
    pub fn blocked(&self, email: &str, now: Instant) -> bool {
        self.failures
            .get(&key(email))
            .is_some_and(|e| now.duration_since(e.0) < WINDOW && e.1 >= MAX_FAILURES)
    }

    pub fn failed(&self, email: &str, now: Instant) {
        let key = key(email);
        if self.failures.len() >= MAX_TRACKED && !self.failures.contains_key(&key) {
            self.failures
                .retain(|_, (start, _)| now.duration_since(*start) < WINDOW);
            if self.failures.len() >= MAX_TRACKED {
                return;
            }
        }
        let mut entry = self.failures.entry(key).or_insert((now, 0));
        if now.duration_since(entry.0) >= WINDOW {
            *entry = (now, 0);
        }
        entry.1 += 1;
    }

    pub fn succeeded(&self, email: &str) {
        self.failures.remove(&key(email));
    }
}

fn key(email: &str) -> String {
    email.trim().to_ascii_lowercase()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blocks_after_max_failures_within_window() {
        let t = LoginThrottle::default();
        let now = Instant::now();
        for _ in 0..MAX_FAILURES - 1 {
            t.failed("A@x.com", now);
        }
        assert!(!t.blocked("a@x.com", now));
        t.failed(" a@X.com ", now);
        assert!(t.blocked("a@x.com", now));
        assert!(!t.blocked("b@x.com", now));
    }

    #[test]
    fn window_expiry_and_success_clear_the_count() {
        let t = LoginThrottle::default();
        let now = Instant::now();
        for _ in 0..MAX_FAILURES {
            t.failed("a@x.com", now);
        }
        assert!(!t.blocked("a@x.com", now + WINDOW));
        t.failed("a@x.com", now + WINDOW);
        assert!(!t.blocked("a@x.com", now + WINDOW));

        for _ in 0..MAX_FAILURES {
            t.failed("c@x.com", now);
        }
        t.succeeded("c@x.com");
        assert!(!t.blocked("c@x.com", now));
    }
}
