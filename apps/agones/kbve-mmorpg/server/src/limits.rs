//! What this pod will and will not accept.
//!
//! One process holds the whole world: `maxReplicas: 1`, one 30 Hz bevy sim on
//! one thread. Nothing in front of it sheds load -- the gateway routes, it does
//! not throttle -- so the only place that can say no is here, and a server that
//! never says no degrades for everybody already in it rather than for the
//! person arriving.
//!
//! Both limits are deliberately global rather than per-IP. Behind the Cilium
//! gateway every request arrives from the gateway's address, so a per-peer
//! counter would see one client; and the honest threat is "this pod is at
//! capacity", which is a property of the pod and not of who is asking.
//! `X-Forwarded-For` could recover the caller, but it is attacker-controlled on
//! an endpoint that needs no credential, so keying limits on it would hand the
//! bypass to exactly the traffic the limit exists for.

use bevy::prelude::Resource;

use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Instant;

/// How many players may be in the world at once.
pub const DEFAULT_MAX_PLAYERS: usize = 64;

/// Sustained tokens per second, and how many may be spent at once.
///
/// A burst well above the sustained rate is the point: a class opening the itch
/// page together is the traffic this server exists for, and it should not look
/// like an attack. The sustained rate is what stops a loop.
pub const DEFAULT_MINT_PER_SEC: f64 = 5.0;
pub const DEFAULT_MINT_BURST: f64 = 40.0;

/// How many players the sim currently has.
///
/// Written by the bevy thread on connect and disconnect, read by the HTTP
/// thread when deciding whether to mint. Relaxed throughout: the two are
/// racing by nature -- a token is minted before its player connects -- so an
/// exactly-consistent read would not buy an exact answer.
#[derive(Resource, Clone, Default)]
pub struct PlayerCount(std::sync::Arc<AtomicUsize>);

impl PlayerCount {
    pub fn joined(&self) {
        self.0.fetch_add(1, Ordering::Relaxed);
    }

    /// Saturating, because a disconnect for a player who never finished
    /// connecting would otherwise wrap the count to `usize::MAX` and lock
    /// everyone out of a world that is in fact empty.
    pub fn left(&self) {
        let _ = self
            .0
            .fetch_update(Ordering::Relaxed, Ordering::Relaxed, |n| {
                Some(n.saturating_sub(1))
            });
    }

    pub fn get(&self) -> usize {
        self.0.load(Ordering::Relaxed)
    }
}

/// A token bucket over a caller-supplied clock.
///
/// The clock is a parameter so the tests can run a day of traffic without
/// sleeping through it.
pub struct RateLimit {
    inner: Mutex<Bucket>,
    per_sec: f64,
    burst: f64,
}

struct Bucket {
    tokens: f64,
    last: Instant,
}

impl RateLimit {
    pub fn new(per_sec: f64, burst: f64) -> Self {
        Self {
            inner: Mutex::new(Bucket {
                tokens: burst,
                last: Instant::now(),
            }),
            per_sec,
            burst,
        }
    }

    /// Take one token if there is one.
    pub fn allow(&self) -> bool {
        self.allow_at(Instant::now())
    }

    pub fn allow_at(&self, now: Instant) -> bool {
        // A poisoned mutex here would mean a panic while holding a float and an
        // Instant, which cannot happen; treating it as "allow" rather than
        // unwrapping keeps a limiter from being the thing that takes the server
        // down.
        let Ok(mut bucket) = self.inner.lock() else {
            return true;
        };
        let elapsed = now.saturating_duration_since(bucket.last).as_secs_f64();
        bucket.last = now;
        bucket.tokens = (bucket.tokens + elapsed * self.per_sec).min(self.burst);
        if bucket.tokens >= 1.0 {
            bucket.tokens -= 1.0;
            true
        } else {
            false
        }
    }
}

/// Read a positive number from the environment, falling back when it is unset
/// or unreadable.
pub fn env_or<T: std::str::FromStr>(key: &str, fallback: T) -> T {
    std::env::var(key)
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(fallback)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    fn at(base: Instant, secs: f64) -> Instant {
        base + Duration::from_secs_f64(secs)
    }

    #[test]
    fn a_burst_of_arrivals_is_allowed() {
        let limit = RateLimit::new(5.0, 40.0);
        let t0 = Instant::now();
        for i in 0..40 {
            assert!(
                limit.allow_at(t0),
                "arrival {i} within the burst was refused"
            );
        }
    }

    #[test]
    fn a_loop_is_refused_once_the_burst_is_spent() {
        let limit = RateLimit::new(5.0, 40.0);
        let t0 = Instant::now();
        for _ in 0..40 {
            limit.allow_at(t0);
        }
        assert!(!limit.allow_at(t0), "the 41st request in one instant");
    }

    #[test]
    fn waiting_refills_at_the_sustained_rate() {
        let limit = RateLimit::new(5.0, 40.0);
        let t0 = Instant::now();
        for _ in 0..40 {
            limit.allow_at(t0);
        }
        // Two seconds at five per second is ten.
        let later = at(t0, 2.0);
        for i in 0..10 {
            assert!(limit.allow_at(later), "refilled token {i}");
        }
        assert!(!limit.allow_at(later), "but not an eleventh");
    }

    #[test]
    fn the_bucket_does_not_fill_past_its_burst() {
        let limit = RateLimit::new(5.0, 40.0);
        let t0 = Instant::now();
        // An hour of quiet must not bank an hour of requests.
        let later = at(t0, 3600.0);
        for _ in 0..40 {
            assert!(limit.allow_at(later));
        }
        assert!(!limit.allow_at(later), "the burst is the ceiling");
    }

    #[test]
    fn a_player_count_tracks_arrivals_and_departures() {
        let count = PlayerCount::default();
        count.joined();
        count.joined();
        assert_eq!(count.get(), 2);
        count.left();
        assert_eq!(count.get(), 1);
    }

    /// A client that drops mid-handshake is disconnected without ever having
    /// been counted as joined. Wrapping to usize::MAX there would refuse every
    /// future player from an empty world.
    #[test]
    fn leaving_an_empty_world_does_not_wrap() {
        let count = PlayerCount::default();
        count.left();
        assert_eq!(count.get(), 0);
    }
}
