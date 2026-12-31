//! Concurrent misses for one username share a single load through a per-key
//! mutex in `inflight`, so twenty simultaneous requests for a cold profile run
//! the enrichment pipeline once.

use std::future::Future;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use dashmap::DashMap;
use tokio::sync::Mutex;

use crate::profile::UserProfile;

const CACHE_TTL: Duration = Duration::from_secs(300);
const CACHE_MAX_SIZE: usize = 10_000;
// A profile missing a part that failed to load is retried soon after.
const DEGRADED_TTL: Duration = Duration::from_secs(30);
const CLEANUP_INTERVAL: Duration = Duration::from_secs(60);
const EVICTION_BATCH: usize = CACHE_MAX_SIZE / 10;
// Tombstones for unknown usernames, so an unauthenticated `/@bogus` flood cannot
// rerun the two-RPC pipeline on every hit.
const NEGATIVE_TTL: Duration = Duration::from_secs(30);
// Caps the tombstones between sweeps against a flood of distinct unknown names.
const NEGATIVE_MAX: usize = 4096;

type ProfileKey = String;

struct CacheEntry {
    profile: Arc<UserProfile>,
    inserted_at: Instant,
    last_accessed: Instant,
}

impl CacheEntry {
    fn new(profile: Arc<UserProfile>) -> Self {
        let now = Instant::now();
        Self {
            profile,
            inserted_at: now,
            last_accessed: now,
        }
    }

    fn is_expired(&self) -> bool {
        let ttl = if self.profile.degraded {
            DEGRADED_TTL
        } else {
            CACHE_TTL
        };
        self.inserted_at.elapsed() > ttl
    }
}

fn normalize_username(username: &str) -> ProfileKey {
    username.trim().to_ascii_lowercase()
}

#[derive(Clone, Default)]
pub struct ProfileCache {
    entries: Arc<DashMap<ProfileKey, CacheEntry>>,
    inflight: Arc<DashMap<ProfileKey, Arc<Mutex<()>>>>,
    negative: Arc<DashMap<ProfileKey, Instant>>,
    /// Bumped on every invalidation. A loader that sees it change mid-flight
    /// drops its result, or an invalidation racing a load would be overwritten
    /// by the stale profile it was meant to remove.
    generation: Arc<AtomicU64>,
}

/// Removal is conditional on `Arc::ptr_eq` so a late drop cannot clobber the
/// entry a later caller inserted for the same key.
struct InflightGuard {
    key: ProfileKey,
    mutex: Arc<Mutex<()>>,
    inflight: Arc<DashMap<ProfileKey, Arc<Mutex<()>>>>,
}

impl Drop for InflightGuard {
    fn drop(&mut self) {
        let expected = &self.mutex;
        self.inflight
            .remove_if(&self.key, |_, v| Arc::ptr_eq(v, expected));
    }
}

impl ProfileCache {
    fn get_by_key(&self, key: &str) -> Option<Arc<UserProfile>> {
        let mut entry = self.entries.get_mut(key)?;
        if entry.is_expired() {
            drop(entry);
            self.entries.remove(key);
            return None;
        }
        entry.last_accessed = Instant::now();
        Some(Arc::clone(&entry.profile))
    }

    fn insert(&self, key: ProfileKey, profile: Arc<UserProfile>) {
        if self.entries.len() >= CACHE_MAX_SIZE {
            self.evict_lru(EVICTION_BATCH);
        }
        self.entries.insert(key, CacheEntry::new(profile));
    }

    pub async fn get_or_load<F, Fut>(&self, username: &str, loader: F) -> Option<Arc<UserProfile>>
    where
        F: FnOnce(ProfileKey) -> Fut,
        Fut: Future<Output = Option<UserProfile>>,
    {
        let key = normalize_username(username);

        if let Some(profile) = self.get_by_key(&key) {
            return Some(profile);
        }
        if self.is_negative_cached(&key) {
            return None;
        }

        let lock = self
            .inflight
            .entry(key.clone())
            .or_insert_with(|| Arc::new(Mutex::new(())))
            .clone();

        // Declared before the lock is awaited so a cancellation while waiting
        // still clears the entry. Drops run in reverse: the mutex is released
        // first, waking waiters onto a populated cache, then the entry goes.
        let _inflight_guard = InflightGuard {
            key: key.clone(),
            mutex: Arc::clone(&lock),
            inflight: Arc::clone(&self.inflight),
        };
        let _lock_guard = lock.lock().await;

        if let Some(profile) = self.get_by_key(&key) {
            return Some(profile);
        }

        let generation = self.generation.load(Ordering::Relaxed);
        match loader(key.clone()).await {
            Some(profile) => {
                let arc = Arc::new(profile);
                if self.generation.load(Ordering::Relaxed) == generation {
                    self.negative.remove(&key);
                    self.insert(key, Arc::clone(&arc));
                }
                Some(arc)
            }
            None => {
                if self.generation.load(Ordering::Relaxed) == generation {
                    self.insert_negative(key);
                }
                None
            }
        }
    }

    fn insert_negative(&self, key: ProfileKey) {
        if self.negative.len() >= NEGATIVE_MAX {
            self.negative.retain(|_, at| at.elapsed() <= NEGATIVE_TTL);
        }
        self.negative.insert(key, Instant::now());
    }

    fn is_negative_cached(&self, key: &str) -> bool {
        if let Some(at) = self.negative.get(key) {
            if at.elapsed() <= NEGATIVE_TTL {
                return true;
            }
            drop(at);
            self.negative.remove(key);
        }
        false
    }

    /// Also clears a tombstone, so a name probed before it was claimed shows up
    /// at once rather than after the TTL.
    pub fn invalidate(&self, username: &str) {
        let key = normalize_username(username);
        self.generation.fetch_add(1, Ordering::Relaxed);
        self.entries.remove(&key);
        self.negative.remove(&key);
    }

    pub async fn run_cleanup_task(self) {
        tracing::info!("Starting profile cache cleanup task");
        let mut interval = tokio::time::interval(CLEANUP_INTERVAL);
        interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);

        loop {
            interval.tick().await;
            self.entries.retain(|_, e| !e.is_expired());
            self.negative.retain(|_, at| at.elapsed() <= NEGATIVE_TTL);

            let len = self.entries.len();
            if len > CACHE_MAX_SIZE {
                self.evict_lru(len - CACHE_MAX_SIZE);
            }

            tracing::debug!(
                cache_size = self.entries.len(),
                inflight_size = self.inflight.len(),
                "profile cache cleanup tick"
            );
        }
    }

    fn evict_lru(&self, count: usize) {
        if count == 0 || self.entries.is_empty() {
            return;
        }

        let mut entries: Vec<_> = self
            .entries
            .iter()
            .map(|e| (e.key().clone(), e.value().last_accessed))
            .collect();

        let target = count.min(entries.len());
        if target < entries.len() {
            entries.select_nth_unstable_by_key(target - 1, |(_, accessed)| *accessed);
            entries.truncate(target);
        }

        for (key, _) in entries {
            self.entries.remove(&key);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicUsize;

    fn profile(name: &str) -> UserProfile {
        UserProfile {
            user_id: format!("id-{name}"),
            username: name.into(),
            discord: None,
            github: None,
            twitch: None,
            google: false,
            rentearth: None,
            appearance: None,
            degraded: false,
        }
    }

    #[tokio::test]
    async fn a_hit_and_a_tombstone_both_skip_the_loader() {
        let cache = ProfileCache::default();
        let calls = AtomicUsize::new(0);
        let load = |found: bool| {
            let calls = &calls;
            move |k: String| async move {
                calls.fetch_add(1, Ordering::SeqCst);
                found.then(|| profile(&k))
            }
        };

        assert!(cache.get_or_load("Alice", load(true)).await.is_some());
        assert!(cache.get_or_load("alice ", load(true)).await.is_some());
        assert!(cache.get_or_load("ghost", load(false)).await.is_none());
        assert!(cache.get_or_load("ghost", load(true)).await.is_none());
        assert_eq!(calls.load(Ordering::SeqCst), 2);

        cache.invalidate("ghost");
        assert!(cache.get_or_load("ghost", load(true)).await.is_some());
        assert_eq!(calls.load(Ordering::SeqCst), 3);
    }

    #[test]
    fn a_degraded_profile_expires_well_before_a_whole_one() {
        let aged = |degraded: bool| {
            let mut entry = CacheEntry::new(Arc::new(UserProfile {
                degraded,
                ..profile("holy")
            }));
            entry.inserted_at = Instant::now() - DEGRADED_TTL - Duration::from_secs(1);
            entry
        };
        assert!(aged(true).is_expired());
        assert!(!aged(false).is_expired());
    }
}
