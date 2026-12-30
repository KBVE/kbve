//! KvCache — two-tier read-through cache, Valkey-backed L2.
//!
//! Slots into the read fallback chain:
//!
//! ```text
//! L1 in-process LRU  →  L2 Valkey (shared)  →  caller fetch fn (PgCluster read)
//! ```
//!
//! Misses propagate down; populates fire up. L2 errors are swallowed
//! (best-effort cache; Valkey being sick must never fail the request).
//!
//! Single-flight stampede protection via `DashMap<key, broadcast::Sender>`
//! so on a hot-key miss only one task hits the fetch fn; the rest park
//! on the broadcast.
//!
//! Environment:
//!
//!   - `KBVE_KV_NAMESPACE`         (default `"kbve:cache"`)
//!   - `KBVE_KV_L1_CAPACITY`       (default 1024 entries)
//!   - `KBVE_KV_L1_TTL_MS`         (default 500ms)
//!   - `KBVE_KV_L2_TTL_S`          (default 5s)
//!   - `KBVE_KV_L2_ENABLED`        (default `true`)

use std::{
    num::NonZeroUsize,
    sync::{Arc, Weak},
    time::{Duration, Instant},
};

use dashmap::{DashMap, mapref::entry::Entry};
use fred::clients::Pool as ValkeyPool;
use fred::prelude::*;
use fred::types::{Expiration, SetOptions};
use lru::LruCache;
use serde::{Serialize, de::DeserializeOwned};
use tokio::sync::{Mutex, broadcast};

use crate::entity::error::JediError;

/// Hard ceiling on a single L2 (Valkey) op. Valkey normally answers in <10ms;
/// this only trips when a connection is stale/blocked, in which case the cache
/// degrades to a miss rather than hanging the request.
const L2_OP_TIMEOUT: Duration = Duration::from_millis(250);
/// INCRBY, and an expiry for a counter that has none, as one step.
const WINDOW_ADD: &str = "local n = redis.call('INCRBY', KEYS[1], ARGV[1]) \
     if redis.call('PTTL', KEYS[1]) < 0 then redis.call('PEXPIRE', KEYS[1], ARGV[2]) end \
     return n";
const L2_CONNECT_WAIT: Duration = Duration::from_secs(3);
const L2_WATCH_EVERY: Duration = Duration::from_secs(5);

#[derive(Debug, Clone)]
pub struct KvCacheConfig {
    pub namespace: String,
    pub l1_capacity: NonZeroUsize,
    pub l1_default_ttl: Duration,
    pub l2_default_ttl: Duration,
    pub l2_enabled: bool,
}

impl KvCacheConfig {
    pub fn from_env() -> Self {
        let namespace =
            std::env::var("KBVE_KV_NAMESPACE").unwrap_or_else(|_| "kbve:cache".to_string());
        let l1_capacity =
            NonZeroUsize::new(parse_env::<usize>("KBVE_KV_L1_CAPACITY").unwrap_or(1024))
                .unwrap_or(NonZeroUsize::new(1024).expect("static 1024"));
        let l1_default_ttl =
            Duration::from_millis(parse_env::<u64>("KBVE_KV_L1_TTL_MS").unwrap_or(500));
        let l2_default_ttl = Duration::from_secs(parse_env::<u64>("KBVE_KV_L2_TTL_S").unwrap_or(5));
        let l2_enabled = parse_bool_env("KBVE_KV_L2_ENABLED").unwrap_or(true);
        Self {
            namespace,
            l1_capacity,
            l1_default_ttl,
            l2_default_ttl,
            l2_enabled,
        }
    }
}

struct L1Entry {
    body: Arc<[u8]>,
    tags: Arc<[Arc<str>]>,
    expires_at: Instant,
}

pub struct KvCache {
    cfg: KvCacheConfig,
    l1: Mutex<LruCache<String, L1Entry>>,
    l2: Option<ValkeyPool>,
    #[allow(clippy::type_complexity)]
    inflight: Inflight,
    /// `tag → set<qualified_key>` reverse index for L1 invalidation.
    /// L2 mirrors this in `<namespace>:tag:<tag>` Redis SETs.
    tag_index: DashMap<Arc<str>, dashmap::DashSet<Arc<str>>>,
}

impl KvCache {
    pub fn new(cfg: KvCacheConfig, l2: Option<ValkeyPool>) -> Arc<Self> {
        let l2 = if cfg.l2_enabled { l2 } else { None };
        let l1 = Mutex::new(LruCache::new(cfg.l1_capacity));
        let cache = Arc::new(Self {
            cfg,
            l1,
            l2,
            inflight: DashMap::new(),
            tag_index: DashMap::new(),
        });
        if cache.l2.is_some()
            && let Ok(rt) = tokio::runtime::Handle::try_current()
        {
            rt.spawn(watch_l2(Arc::downgrade(&cache), cache.l2_connected()));
        }
        cache
    }

    /// Construct from env. Builds a fred pool against
    /// `KBVE_KV_URL` / `REDIS_URL` (size `KBVE_KV_POOL_SIZE`,
    /// default 4) when `KBVE_KV_L2_ENABLED` is on. A Valkey that is not up
    /// yet is retried in the background; only a URL or pool that cannot be
    /// built leaves the cache L1-only.
    pub async fn from_env() -> Arc<Self> {
        let cfg = KvCacheConfig::from_env();
        let l2 = if cfg.l2_enabled {
            match build_valkey_pool().await {
                Ok(p) => Some(p),
                Err(e) => {
                    tracing::warn!(error = %e, "[KvCache] L2 disabled: Valkey pool build failed");
                    None
                }
            }
        } else {
            None
        };
        Self::new(cfg, l2)
    }

    pub fn l2_connected(&self) -> bool {
        self.l2
            .as_ref()
            .is_some_and(|pool| pool.clients().iter().any(|c| c.is_connected()))
    }

    pub fn config(&self) -> &KvCacheConfig {
        &self.cfg
    }

    pub async fn get_or_fetch_json<T, F, Fut>(
        &self,
        key: &str,
        ttl: Option<Duration>,
        fetch: F,
    ) -> Result<T, JediError>
    where
        T: Serialize + DeserializeOwned + Send,
        F: FnOnce() -> Fut + Send,
        Fut: std::future::Future<Output = Result<T, JediError>> + Send,
    {
        self.get_or_fetch_json_tagged(key, ttl, fetch, |_| Vec::new())
            .await
    }

    /// Same as [`get_or_fetch_json`] but the caller supplies a closure
    /// that derives a tag list from the fetched value. Tags are
    /// registered alongside the cached body so a later
    /// [`KvCache::invalidate_tag`] can purge every key carrying the
    /// tag — useful when writes are keyed differently from reads
    /// (e.g. `service/credit` knows the `account_id` while
    /// `/me/balance` is keyed by `user_id`).
    pub async fn get_or_fetch_json_tagged<T, F, Fut, TagFn>(
        &self,
        key: &str,
        ttl: Option<Duration>,
        fetch: F,
        tag_fn: TagFn,
    ) -> Result<T, JediError>
    where
        T: Serialize + DeserializeOwned + Send,
        F: FnOnce() -> Fut + Send,
        Fut: std::future::Future<Output = Result<T, JediError>> + Send,
        TagFn: FnOnce(&T) -> Vec<String> + Send,
    {
        let qualified = self.qualified(key);
        let l1_ttl = ttl.unwrap_or(self.cfg.l1_default_ttl);
        let l2_ttl = ttl.unwrap_or(self.cfg.l2_default_ttl);

        if let Some(bytes) = self.l1_get(&qualified).await {
            metrics_inc("kbve_kv_l1_hit");
            return serde_json::from_slice(&bytes).map_err(json_err);
        }
        metrics_inc("kbve_kv_l1_miss");

        if let Some(bytes) = self.l2_get(&qualified).await {
            metrics_inc("kbve_kv_l2_hit");
            let arc: Arc<[u8]> = Arc::from(bytes.into_boxed_slice());
            self.l1_put(qualified.clone(), Arc::clone(&arc), Vec::new(), l1_ttl)
                .await;
            return serde_json::from_slice(&arc).map_err(json_err);
        }
        metrics_inc("kbve_kv_l2_miss");

        let bytes = self
            .single_flight(&qualified, fetch, tag_fn, l1_ttl, l2_ttl)
            .await?;
        serde_json::from_slice(&bytes).map_err(json_err)
    }

    async fn single_flight<T, F, Fut, TagFn>(
        &self,
        qualified: &str,
        fetch: F,
        tag_fn: TagFn,
        l1_ttl: Duration,
        l2_ttl: Duration,
    ) -> Result<Arc<[u8]>, JediError>
    where
        T: Serialize + Send,
        F: FnOnce() -> Fut + Send,
        Fut: std::future::Future<Output = Result<T, JediError>> + Send,
        TagFn: FnOnce(&T) -> Vec<String> + Send,
    {
        // A leader that is dropped mid-fetch -- a client gone, a request
        // timeout -- used to leave its entry behind, and every later caller
        // for the key waited on a sender that would never send. The guard
        // removes it however the leader ends; followers see the channel close
        // and one of them leads instead.
        let mut guard = loop {
            let receiver = match self.inflight.entry(qualified.to_string()) {
                Entry::Occupied(o) => {
                    metrics_inc("kbve_kv_inflight_share");
                    o.get().subscribe()
                }
                Entry::Vacant(v) => {
                    let (tx, _rx) = broadcast::channel(1);
                    v.insert(tx);
                    break InflightGuard {
                        map: &self.inflight,
                        key: qualified,
                        armed: true,
                    };
                }
            };
            let mut rx = receiver;
            match rx.recv().await {
                Ok(Ok(bytes)) => return Ok(bytes),
                Ok(Err(s)) => {
                    return Err(JediError::Internal(
                        format!("kv single-flight upstream: {s}").into(),
                    ));
                }
                Err(_) => continue,
            }
        };

        let outcome = fetch().await;
        let (bytes, tags, err_str): (Option<Arc<[u8]>>, Vec<String>, Option<String>) =
            match &outcome {
                Ok(v) => match serde_json::to_vec(v) {
                    Ok(b) => (Some(Arc::from(b.into_boxed_slice())), tag_fn(v), None),
                    Err(e) => (None, Vec::new(), Some(format!("kv encode: {e}"))),
                },
                Err(e) => (None, Vec::new(), Some(e.to_string())),
            };

        guard.armed = false;
        if let Some((_, tx)) = self.inflight.remove(qualified) {
            let payload = match (&bytes, &err_str) {
                (Some(b), _) => Ok(Arc::clone(b)),
                (_, Some(s)) => Err(s.clone()),
                _ => Err("kv: empty outcome".to_string()),
            };
            let _ = tx.send(payload);
        }

        outcome?;
        let bytes = bytes.ok_or_else(|| {
            JediError::Internal(err_str.unwrap_or_else(|| "kv: missing body".into()).into())
        })?;

        self.l1_put(
            qualified.to_string(),
            Arc::clone(&bytes),
            tags.clone(),
            l1_ttl,
        )
        .await;
        self.l2_put(qualified, bytes.as_ref(), &tags, l2_ttl).await;

        Ok(bytes)
    }

    pub async fn invalidate(&self, key: &str) -> Result<(), JediError> {
        let q = self.qualified(key);
        let tags = self.l1_pop(&q).await;
        self.tag_index_remove_key(&q, &tags);
        if let Some(pool) = &self.l2 {
            let _: Result<i64, _> = pool.del(&*q).await;
        }
        Ok(())
    }

    pub async fn invalidate_prefix(&self, prefix: &str) -> Result<(), JediError> {
        let q = self.qualified(prefix);
        let victims: Vec<(String, Arc<[Arc<str>]>)> = {
            let mut l1 = self.l1.lock().await;
            let keys: Vec<String> = l1
                .iter()
                .filter_map(|(k, _)| {
                    if k.starts_with(&q) {
                        Some(k.clone())
                    } else {
                        None
                    }
                })
                .collect();
            keys.into_iter()
                .filter_map(|k| {
                    let entry = l1.pop(&k)?;
                    Some((k, entry.tags))
                })
                .collect()
        };
        for (k, tags) in victims {
            self.tag_index_remove_key(&k, &tags);
        }
        Ok(())
    }

    /// Drop every cached entry registered under `tag` from L1 + L2.
    /// Returns the number of L1 keys purged (L2 deletes happen
    /// best-effort and may exceed the L1 count when other pods have
    /// also cached entries under the same tag).
    ///
    /// `tag` is namespaced internally — callers pass the bare tag
    /// (e.g. `"wallet:account:<uuid>"`).
    pub async fn invalidate_tag(&self, tag: &str) -> Result<usize, JediError> {
        let qualified_tag: Arc<str> = self.qualified(tag).into();

        let l1_keys: Vec<Arc<str>> = self
            .tag_index
            .remove(&qualified_tag)
            .map(|(_, set)| set.into_iter().collect())
            .unwrap_or_default();
        let l1_count = l1_keys.len();
        let popped: Vec<(Arc<str>, L1Entry)> = {
            let mut l1 = self.l1.lock().await;
            l1_keys
                .iter()
                .filter_map(|k| l1.pop(&**k).map(|e| (Arc::clone(k), e)))
                .collect()
        };
        for (key, entry) in &popped {
            let others: Vec<Arc<str>> = entry
                .tags
                .iter()
                .filter(|t| **t != qualified_tag)
                .cloned()
                .collect();
            self.tag_index_remove_key(key, &others);
        }

        if let Some(pool) = &self.l2 {
            let tag_set_key = self.tag_set_key(&qualified_tag);
            let members: Vec<String> = match pool.smembers::<Vec<String>, _>(&*tag_set_key).await {
                Ok(m) => m,
                Err(e) => {
                    tracing::warn!(error = %e, tag = %tag, "[KvCache] L2 SMEMBERS failed");
                    Vec::new()
                }
            };
            // One DEL for the members and the set, under the L2 bound: this
            // runs on the write path, where a member-at-a-time loop against
            // a slow Valkey cost a round trip per key.
            let mut keys: Vec<String> = members;
            keys.push(tag_set_key.to_string());
            let del = pool.del::<i64, _>(keys);
            if tokio::time::timeout(L2_OP_TIMEOUT, del).await.is_err() {
                tracing::warn!(tag = %tag, "[KvCache] L2 tag invalidation timed out");
            }
        }

        Ok(l1_count)
    }

    fn tag_set_key(&self, qualified_tag: &str) -> String {
        format!("{}:__tag:{qualified_tag}", self.cfg.namespace)
    }

    fn tag_index_register(&self, qualified_key: &Arc<str>, tags: &[Arc<str>]) {
        for tag in tags {
            self.tag_index
                .entry(Arc::clone(tag))
                .or_default()
                .insert(Arc::clone(qualified_key));
        }
    }

    fn tag_index_remove_key(&self, qualified_key: &str, tags: &[Arc<str>]) {
        for tag in tags {
            if let Some(set) = self.tag_index.get(tag) {
                set.remove(qualified_key);
            }
            self.tag_index.remove_if(tag, |_, set| set.is_empty());
        }
    }

    fn qualified(&self, key: &str) -> String {
        format!("{}:{}", self.cfg.namespace, key)
    }

    /// A hit counts as use, so the LRU keeps what is read rather than what
    /// was written last.
    async fn l1_get(&self, key: &str) -> Option<Arc<[u8]>> {
        let mut l1 = self.l1.lock().await;
        let body = match l1.get(key) {
            Some(e) if e.expires_at > Instant::now() => Some(Arc::clone(&e.body)),
            Some(_) => None,
            None => return None,
        };
        if body.is_none()
            && let Some(expired) = l1.pop(key)
        {
            drop(l1);
            self.tag_index_remove_key(key, &expired.tags);
        }
        body
    }

    async fn l1_pop(&self, key: &str) -> Arc<[Arc<str>]> {
        match self.l1.lock().await.pop(key) {
            Some(e) => e.tags,
            None => Arc::from(Vec::<Arc<str>>::new().into_boxed_slice()),
        }
    }

    async fn l1_put(&self, key: String, body: Arc<[u8]>, tags: Vec<String>, ttl: Duration) {
        let qualified_key: Arc<str> = key.clone().into();
        let tag_arcs: Vec<Arc<str>> = tags
            .into_iter()
            .map(|t| Arc::<str>::from(self.qualified(&t).into_boxed_str()))
            .collect();
        let tag_slice: Arc<[Arc<str>]> = Arc::from(tag_arcs.clone().into_boxed_slice());
        self.tag_index_register(&qualified_key, &tag_arcs);
        let entry = L1Entry {
            body,
            tags: tag_slice,
            expires_at: Instant::now() + ttl,
        };
        // Whatever the put displaces -- the LRU's oldest, or this key's own
        // previous entry -- leaves the tag index with it, which otherwise
        // grew by every key ever cached for the life of the pod.
        let displaced = self.l1.lock().await.push(key, entry);
        if let Some((old_key, old)) = displaced {
            let stale: Vec<Arc<str>> = if *old_key == *qualified_key {
                old.tags
                    .iter()
                    .filter(|t| !tag_arcs.contains(t))
                    .cloned()
                    .collect()
            } else {
                old.tags.to_vec()
            };
            self.tag_index_remove_key(&old_key, &stale);
        }
    }

    async fn l2_get(&self, key: &str) -> Option<Vec<u8>> {
        let pool = self.l2.as_ref()?;
        // A stale/blocked Valkey connection must not hang the request — bound
        // the op so a non-responsive cache degrades to a miss (→ caller fetch).
        match tokio::time::timeout(L2_OP_TIMEOUT, pool.get::<Vec<u8>, _>(key)).await {
            Ok(Ok(b)) if !b.is_empty() => Some(b),
            Ok(_) => None,
            Err(_) => {
                metrics_inc("kbve_kv_l2_timeout");
                tracing::warn!(key = %key, "[KvCache] L2 get timed out; treating as miss");
                None
            }
        }
    }

    async fn l2_put(&self, key: &str, body: &[u8], tags: &[String], ttl: Duration) {
        let Some(pool) = &self.l2 else { return };
        let ttl_ms = ttl.as_millis() as i64;
        let set_fut =
            pool.set::<(), _, _>(key, body, Some(Expiration::PX(ttl_ms.max(1))), None, false);
        match tokio::time::timeout(L2_OP_TIMEOUT, set_fut).await {
            Ok(Ok(())) => {}
            Ok(Err(e)) => {
                tracing::warn!(error = %e, key = %key, "[KvCache] L2 put failed");
                return;
            }
            Err(_) => {
                metrics_inc("kbve_kv_l2_timeout");
                tracing::warn!(key = %key, "[KvCache] L2 put timed out");
                return;
            }
        }
        let set_ttl_secs = (ttl.as_secs().saturating_mul(2)).max(1);
        for tag in tags {
            let qualified_tag = self.qualified(tag);
            let tag_set_key = self.tag_set_key(&qualified_tag);
            let _: Result<i64, _> = pool.sadd(&*tag_set_key, key).await;
            let _: Result<i64, _> = pool.expire(&*tag_set_key, set_ttl_secs as i64, None).await;
        }
    }

    /// Atomic per-window counter for rate limiting, shared via valkey across
    /// every service pointed at the same `KBVE_KV_URL`. Increments the counter
    /// for `key` in the current window and returns the post-increment count, or
    /// `None` when L2 (valkey) is unavailable so callers can fall back to an
    /// in-process limiter. The key expires after `window_secs`, so the window
    /// is fixed (resets once the counter ages out).
    pub async fn check_rate(&self, key: &str, window_secs: u64) -> Option<u64> {
        let pool = self.l2.as_ref()?;
        let rkey = self.qualified(&format!("rl:{key}"));
        let count = window_incr(pool, &rkey, 1, Duration::from_secs(window_secs))
            .await
            .ok()?;
        Some(count.max(0) as u64)
    }

    /// Takes back one count [`check_rate`](Self::check_rate) added for `key`.
    pub async fn rate_undo(&self, key: &str) -> Option<()> {
        let pool = self.l2.as_ref()?;
        let rkey = self.qualified(&format!("rl:{key}"));
        pool.decr::<i64, _>(&rkey).await.ok().map(drop)
    }

    /// Time left in the window [`check_rate`](Self::check_rate) opened for `key`.
    /// A counter with no expiry would refuse forever, so it is given one.
    pub async fn rate_ttl(&self, key: &str, window_secs: u64) -> Option<Duration> {
        let pool = self.l2.as_ref()?;
        let rkey = self.qualified(&format!("rl:{key}"));
        let ms: i64 = pool.pttl::<i64, _>(&rkey).await.ok()?;
        if ms == -1 {
            let _ = pool.expire::<(), _>(&rkey, window_secs as i64, None).await;
            return Some(Duration::from_secs(window_secs));
        }
        (ms > 0).then(|| Duration::from_millis(ms as u64))
    }

    /// Adds `by` to the window counter at `key` and returns the count after;
    /// the window opens in the same step as its first count, and `by` 0 only
    /// reads. `None` when Valkey is unreachable or slower than the L2 timeout.
    pub async fn window_add(&self, key: &str, by: u64, window: Duration) -> Option<u64> {
        let pool = self.l2.as_ref()?;
        let rkey = self.qualified(&format!("rl:{key}"));
        let op = async {
            if by == 0 {
                pool.get::<Option<i64>, _>(&rkey)
                    .await
                    .map(|n| n.unwrap_or(0))
            } else {
                window_incr(pool, &rkey, by, window).await
            }
        };
        match tokio::time::timeout(L2_OP_TIMEOUT, op).await {
            Ok(Ok(n)) => Some(n.max(0) as u64),
            Ok(Err(e)) => {
                metrics_inc("kbve_kv_window_error");
                static WARNED: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
                let now = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map_or(0, |d| d.as_secs());
                let last = WARNED.load(std::sync::atomic::Ordering::Relaxed);
                if now.saturating_sub(last) >= 60
                    && WARNED
                        .compare_exchange(
                            last,
                            now,
                            std::sync::atomic::Ordering::Relaxed,
                            std::sync::atomic::Ordering::Relaxed,
                        )
                        .is_ok()
                {
                    tracing::warn!(error = %e, "[KvCache] window count failed");
                }
                None
            }
            Err(_) => {
                metrics_inc("kbve_kv_l2_timeout");
                None
            }
        }
    }

    /// Time left in the window [`window_add`](Self::window_add) opened at `key`.
    pub async fn window_left(&self, key: &str, window: Duration) -> Option<Duration> {
        let pool = self.l2.as_ref()?;
        let rkey = self.qualified(&format!("rl:{key}"));
        let ms = tokio::time::timeout(L2_OP_TIMEOUT, pool.pttl::<i64, _>(&rkey))
            .await
            .ok()?
            .ok()?;
        if ms == -1 {
            let _ = tokio::time::timeout(
                L2_OP_TIMEOUT,
                pool.pexpire::<(), _>(&rkey, window.as_millis().max(1) as i64, None),
            )
            .await;
            return Some(window);
        }
        (ms > 0).then(|| Duration::from_millis(ms as u64))
    }

    /// Append `value` to a capped Valkey list and trim it to the newest
    /// `max_len` entries. Returns `None` when L2 (Valkey) is unavailable so the
    /// caller can fall back to in-process storage. Oldest-first ordering: read
    /// the list back with [`list_range`](Self::list_range).
    pub async fn list_push_capped(&self, key: &str, value: &str, max_len: usize) -> Option<()> {
        let pool = self.l2.as_ref()?;
        let lkey = self.qualified(key);
        let _: i64 = pool.rpush::<i64, _, _>(&lkey, value).await.ok()?;
        let _: () = pool.ltrim(&lkey, -(max_len as i64), -1).await.ok()?;
        Some(())
    }

    /// Read a Valkey list oldest-first. Returns `None` when L2 is unavailable.
    pub async fn list_range(&self, key: &str) -> Option<Vec<String>> {
        let pool = self.l2.as_ref()?;
        let lkey = self.qualified(key);
        pool.lrange::<Vec<String>, _>(&lkey, 0, -1).await.ok()
    }

    /// Authoritative write to L2 (Valkey) with no TTL — durable app/game state,
    /// not a cache entry. `None` when L2 is unavailable.
    pub async fn kv_set_str(&self, key: &str, value: &str) -> Option<()> {
        let pool = self.l2.as_ref()?;
        let qkey = self.qualified(key);
        let fut = pool.set::<(), _, _>(&qkey, value, None, None, false);
        match tokio::time::timeout(L2_OP_TIMEOUT, fut).await {
            Ok(Ok(())) => Some(()),
            _ => None,
        }
    }

    /// Read a persistent L2 string written by [`KvCache::kv_set_str`]. `None`
    /// when L2 is unavailable or the key is unset.
    pub async fn kv_get_str(&self, key: &str) -> Option<String> {
        let pool = self.l2.as_ref()?;
        let qkey = self.qualified(key);
        match tokio::time::timeout(L2_OP_TIMEOUT, pool.get::<Option<String>, _>(&qkey)).await {
            Ok(Ok(v)) => v,
            _ => None,
        }
    }

    /// Claim `key` for `ttl` if nothing holds it: `Some(None)` when this call
    /// took it, `Some(Some(value))` with whatever holds it otherwise. `None`
    /// when L2 is unavailable -- an in-process fallback could not see other
    /// pods' claims, so the caller decides what an unprotected write means.
    pub async fn kv_claim(&self, key: &str, value: &str, ttl: Duration) -> Option<Option<String>> {
        let pool = self.l2.as_ref()?;
        let qkey = self.qualified(key);
        let ttl_secs = ttl.as_secs().max(1) as i64;
        let fut = pool.set::<Option<String>, _, _>(
            &qkey,
            value,
            Some(Expiration::EX(ttl_secs)),
            Some(SetOptions::NX),
            false,
        );
        match tokio::time::timeout(L2_OP_TIMEOUT, fut).await {
            Ok(Ok(Some(_))) => Some(None),
            Ok(Ok(None)) => {
                let get = pool.get::<Option<String>, _>(&qkey);
                match tokio::time::timeout(L2_OP_TIMEOUT, get).await {
                    Ok(Ok(Some(held))) => Some(Some(held)),
                    // Expired between the two calls; reporting it as held
                    // makes the caller retry rather than write unclaimed.
                    Ok(Ok(None)) => Some(Some(String::new())),
                    _ => None,
                }
            }
            _ => None,
        }
    }

    /// Overwrite `key` for `ttl`, e.g. to replace a claim with its result.
    pub async fn kv_set_str_ttl(&self, key: &str, value: &str, ttl: Duration) -> Option<()> {
        let pool = self.l2.as_ref()?;
        let qkey = self.qualified(key);
        let ttl_secs = ttl.as_secs().max(1) as i64;
        let fut = pool.set::<(), _, _>(&qkey, value, Some(Expiration::EX(ttl_secs)), None, false);
        match tokio::time::timeout(L2_OP_TIMEOUT, fut).await {
            Ok(Ok(())) => Some(()),
            _ => None,
        }
    }

    /// Release a claim whose write failed, so a retry is not refused.
    pub async fn kv_delete(&self, key: &str) -> Option<()> {
        let pool = self.l2.as_ref()?;
        let qkey = self.qualified(key);
        match tokio::time::timeout(L2_OP_TIMEOUT, pool.del::<i64, _>(&qkey)).await {
            Ok(Ok(_)) => Some(()),
            _ => None,
        }
    }
}

type Inflight = DashMap<String, broadcast::Sender<Result<Arc<[u8]>, String>>>;

struct InflightGuard<'a> {
    map: &'a Inflight,
    key: &'a str,
    armed: bool,
}

impl Drop for InflightGuard<'_> {
    fn drop(&mut self) {
        if self.armed {
            self.map.remove(self.key);
        }
    }
}

/// `/health` detail: `null` with no L2 configured, else whether it is connected.
pub fn health_detail(kv: Option<&KvCache>) -> serde_json::Value {
    match kv {
        Some(kv) if kv.l2.is_some() => kv.l2_connected().into(),
        _ => serde_json::Value::Null,
    }
}

async fn window_incr(
    pool: &ValkeyPool,
    rkey: &str,
    by: u64,
    window: Duration,
) -> Result<i64, Error> {
    pool.eval(
        WINDOW_ADD,
        vec![rkey.to_string()],
        vec![by.to_string(), window.as_millis().max(1).to_string()],
    )
    .await
}

async fn watch_l2(cache: Weak<KvCache>, mut was: bool) {
    let mut tick = tokio::time::interval(L2_WATCH_EVERY);
    loop {
        tick.tick().await;
        let Some(cache) = cache.upgrade() else {
            return;
        };
        let now = cache.l2_connected();
        if now != was {
            if now {
                tracing::info!(namespace = %cache.cfg.namespace, "[KvCache] L2 reconnected");
            } else {
                tracing::warn!(namespace = %cache.cfg.namespace, "[KvCache] L2 disconnected; serving L1 only");
            }
            was = now;
        }
    }
}

async fn build_valkey_pool() -> Result<ValkeyPool, String> {
    let url = std::env::var("KBVE_KV_URL")
        .or_else(|_| std::env::var("REDIS_URL"))
        .map_err(|_| "KBVE_KV_URL / REDIS_URL not set".to_string())?;

    let pool_size: usize = std::env::var("KBVE_KV_POOL_SIZE")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(4);

    connect_valkey_pool(&url, pool_size).await
}

/// Keeps retrying in the background when the first connection fails.
pub async fn connect_valkey_pool(url: &str, pool_size: usize) -> Result<ValkeyPool, String> {
    let mut config = Config::from_url(url).map_err(|e| format!("invalid KV URL: {e}"))?;
    // fail_fast hands a refused first connection back as an error, and a pool
    // dropped at boot stayed dropped: a service that started before Valkey ran
    // L1-only until restarted. Off, the reconnect policy covers that attempt too.
    config.fail_fast = false;
    let pool = Builder::from_config(config)
        .set_policy(ReconnectPolicy::default())
        // Global ceiling on every command so a silently-broken connection
        // (e.g. after a CA rotation) can never hang a caller — fred fails the
        // command and the cache degrades to a miss. Belt to the per-op timeouts.
        .with_performance_config(|c| {
            c.default_command_timeout = Duration::from_millis(750);
        })
        .build_pool(pool_size)
        .map_err(|e| format!("KV pool build failed: {e}"))?;
    drop(pool.connect());
    match tokio::time::timeout(L2_CONNECT_WAIT, pool.wait_for_connect()).await {
        Ok(Ok(())) => {}
        Ok(Err(e)) => {
            tracing::warn!(error = %e, "[KvCache] Valkey connect failed; retrying in the background");
        }
        Err(_) => {
            tracing::warn!("[KvCache] Valkey not reachable yet; L2 attaches once it is");
        }
    }
    Ok(pool)
}

fn json_err(e: serde_json::Error) -> JediError {
    JediError::Internal(format!("kv json: {e}").into())
}

fn parse_env<T: std::str::FromStr>(key: &str) -> Option<T> {
    std::env::var(key).ok().and_then(|s| s.trim().parse().ok())
}

fn parse_bool_env(key: &str) -> Option<bool> {
    std::env::var(key).ok().map(|v| {
        matches!(
            v.trim().to_ascii_lowercase().as_str(),
            "1" | "true" | "yes" | "on"
        )
    })
}

#[cfg(feature = "prometheus")]
fn metrics_inc(name: &'static str) {
    metrics::counter!(name).increment(1);
}

#[cfg(not(feature = "prometheus"))]
fn metrics_inc(_: &'static str) {}

#[cfg(test)]
mod tests {
    use super::*;
    use serial_test::serial;

    fn cfg() -> KvCacheConfig {
        KvCacheConfig {
            namespace: "test".into(),
            l1_capacity: NonZeroUsize::new(8).unwrap(),
            l1_default_ttl: Duration::from_secs(60),
            l2_default_ttl: Duration::from_secs(60),
            l2_enabled: false,
        }
    }

    #[tokio::test]
    async fn invalidate_tag_purges_all_keys_carrying_tag() {
        let cache = KvCache::new(cfg(), None);
        let acc_a = uuid::Uuid::new_v4();
        let acc_b = uuid::Uuid::new_v4();

        let _: u32 = cache
            .get_or_fetch_json_tagged(
                "user-1:balance",
                None,
                || async { Ok::<u32, JediError>(100) },
                |_| vec![format!("wallet:account:{acc_a}")],
            )
            .await
            .unwrap();
        let _: u32 = cache
            .get_or_fetch_json_tagged(
                "user-1:coupons",
                None,
                || async { Ok::<u32, JediError>(7) },
                |_| vec![format!("wallet:account:{acc_a}")],
            )
            .await
            .unwrap();
        let _: u32 = cache
            .get_or_fetch_json_tagged(
                "user-2:balance",
                None,
                || async { Ok::<u32, JediError>(200) },
                |_| vec![format!("wallet:account:{acc_b}")],
            )
            .await
            .unwrap();

        let purged = cache
            .invalidate_tag(&format!("wallet:account:{acc_a}"))
            .await
            .unwrap();
        assert_eq!(purged, 2, "expected both acc_a keys purged");

        let v: u32 = cache
            .get_or_fetch_json_tagged(
                "user-1:balance",
                None,
                || async { Ok::<u32, JediError>(999) },
                |_| vec![format!("wallet:account:{acc_a}")],
            )
            .await
            .unwrap();
        assert_eq!(v, 999);

        let v: u32 = cache
            .get_or_fetch_json_tagged(
                "user-2:balance",
                None,
                || async { panic!("should be cached") },
                |_| vec![format!("wallet:account:{acc_b}")],
            )
            .await
            .unwrap();
        assert_eq!(v, 200);
    }

    /// The tag index follows L1: once the LRU has let a key go, no tag still
    /// lists it, however many distinct keys came and went.
    #[tokio::test]
    async fn the_tag_index_does_not_outlive_evicted_keys() {
        let cache = KvCache::new(cfg(), None);
        for i in 0..200u32 {
            let _: u32 = cache
                .get_or_fetch_json_tagged(
                    &format!("k{i}"),
                    None,
                    || async move { Ok::<u32, JediError>(i) },
                    move |_| vec![format!("user:{i}"), "all".into()],
                )
                .await
                .unwrap();
        }
        let indexed: usize = cache.tag_index.iter().map(|e| e.value().len()).sum();
        // Eight live keys, each under its own tag and "all".
        assert_eq!(indexed, 16);
        assert_eq!(cache.tag_index.len(), 9);

        assert_eq!(cache.invalidate_tag("all").await.unwrap(), 8);
        assert!(cache.tag_index.is_empty(), "{:?}", cache.tag_index.len());
    }

    /// A request dropped mid-fetch -- a client gone, a timeout -- must not
    /// leave the key waiting on a fetch that will never finish: the next
    /// caller, and any caller already waiting, fetches for itself.
    #[tokio::test]
    async fn a_cancelled_leader_does_not_strand_its_key() {
        let cache = KvCache::new(cfg(), None);
        let never = || std::future::pending::<Result<u32, JediError>>();

        let leader = tokio::time::timeout(
            Duration::from_millis(20),
            cache.get_or_fetch_json("stuck", None, never),
        );
        let follower = async {
            tokio::time::sleep(Duration::from_millis(5)).await;
            cache
                .get_or_fetch_json("stuck", None, || async { Ok::<u32, JediError>(7) })
                .await
        };
        let (cancelled, waited) = tokio::time::timeout(Duration::from_secs(1), async {
            tokio::join!(leader, follower)
        })
        .await
        .expect("a waiter hung on the cancelled leader");
        assert!(cancelled.is_err());
        assert_eq!(waited.unwrap(), 7);

        let after = tokio::time::timeout(
            Duration::from_secs(1),
            cache.get_or_fetch_json("stuck", None, || async { Ok::<u32, JediError>(9) }),
        )
        .await
        .expect("a later caller hung on the cancelled leader");
        assert_eq!(after.unwrap(), 7, "the follower's fetch was cached");
        assert!(cache.inflight.is_empty());
    }

    /// L1 is per pod, so a claim it held would not stop another pod's
    /// duplicate; without L2 the answer is "unprotected", never "claimed".
    #[tokio::test]
    async fn a_claim_without_valkey_is_refused_not_faked() {
        let cache = KvCache::new(cfg(), None);
        let ttl = Duration::from_secs(60);
        assert_eq!(cache.kv_claim("k", "v", ttl).await, None);
        assert_eq!(cache.kv_set_str_ttl("k", "v", ttl).await, None);
        assert_eq!(cache.kv_delete("k").await, None);
    }

    #[tokio::test]
    async fn a_valkey_that_refuses_at_boot_keeps_its_pool() {
        let port = std::net::TcpListener::bind("127.0.0.1:0")
            .and_then(|l| l.local_addr())
            .expect("free port")
            .port();
        let pool = connect_valkey_pool(&format!("redis://127.0.0.1:{port}"), 1)
            .await
            .expect("a refused connection is retried, not returned");
        let cache = KvCache::new(
            KvCacheConfig {
                l2_enabled: true,
                ..cfg()
            },
            Some(pool),
        );

        assert!(!cache.l2_connected());
        assert_eq!(health_detail(Some(&cache)), serde_json::Value::Bool(false));
        let started = Instant::now();
        assert_eq!(cache.check_rate("k", 10).await, None);
        assert!(started.elapsed() < Duration::from_secs(2));

        let watched = Arc::downgrade(&cache);
        drop(cache);
        assert!(
            watched.upgrade().is_none(),
            "the L2 watcher holds the cache"
        );
    }

    #[tokio::test]
    async fn health_detail_is_null_without_l2() {
        assert_eq!(health_detail(None), serde_json::Value::Null);
        let cache = KvCache::new(cfg(), None);
        assert_eq!(health_detail(Some(&cache)), serde_json::Value::Null);
    }

    #[tokio::test]
    async fn invalidate_tag_with_no_members_is_noop() {
        let cache = KvCache::new(cfg(), None);
        let purged = cache.invalidate_tag("never-registered").await.unwrap();
        assert_eq!(purged, 0);
    }

    #[tokio::test]
    async fn key_with_multiple_tags_purged_on_any_tag() {
        let cache = KvCache::new(cfg(), None);
        let _: u32 = cache
            .get_or_fetch_json_tagged(
                "shared",
                None,
                || async { Ok::<u32, JediError>(42) },
                |_| vec!["tag-a".into(), "tag-b".into()],
            )
            .await
            .unwrap();

        cache.invalidate_tag("tag-b").await.unwrap();

        let v: u32 = cache
            .get_or_fetch_json_tagged(
                "shared",
                None,
                || async { Ok::<u32, JediError>(99) },
                |_| vec!["tag-a".into(), "tag-b".into()],
            )
            .await
            .unwrap();
        assert_eq!(v, 99);
    }

    #[tokio::test]
    async fn populates_l1_on_first_fetch() {
        let cache = KvCache::new(cfg(), None);
        let val: u32 = cache
            .get_or_fetch_json("k", None, || async { Ok::<u32, JediError>(42) })
            .await
            .unwrap();
        assert_eq!(val, 42);
        let val2: u32 = cache
            .get_or_fetch_json("k", None, || async { panic!("should not be called") })
            .await
            .unwrap();
        assert_eq!(val2, 42);
    }

    #[tokio::test]
    async fn invalidate_removes_l1_entry() {
        let cache = KvCache::new(cfg(), None);
        let _: u32 = cache
            .get_or_fetch_json("k", None, || async { Ok::<u32, JediError>(1) })
            .await
            .unwrap();
        cache.invalidate("k").await.unwrap();
        let v: u32 = cache
            .get_or_fetch_json("k", None, || async { Ok::<u32, JediError>(2) })
            .await
            .unwrap();
        assert_eq!(v, 2);
    }

    #[tokio::test]
    async fn invalidate_prefix_clears_matching_l1() {
        let cache = KvCache::new(cfg(), None);
        for k in ["wallet:a", "wallet:b", "market:c"] {
            let _: u32 = cache
                .get_or_fetch_json(k, None, || async { Ok::<u32, JediError>(1) })
                .await
                .unwrap();
        }
        cache.invalidate_prefix("wallet").await.unwrap();
        let v: u32 = cache
            .get_or_fetch_json("wallet:a", None, || async { Ok::<u32, JediError>(99) })
            .await
            .unwrap();
        assert_eq!(v, 99);
        let v: u32 = cache
            .get_or_fetch_json("market:c", None, || async { panic!("should be cached") })
            .await
            .unwrap();
        assert_eq!(v, 1);
    }

    #[tokio::test]
    async fn fetch_error_propagates_and_does_not_cache() {
        let cache = KvCache::new(cfg(), None);
        let r: Result<u32, _> = cache
            .get_or_fetch_json("k", None, || async {
                Err(JediError::Internal("boom".into()))
            })
            .await;
        assert!(r.is_err());
        let v: u32 = cache
            .get_or_fetch_json("k", None, || async { Ok::<u32, JediError>(7) })
            .await
            .unwrap();
        assert_eq!(v, 7);
    }

    #[test]
    #[serial]
    fn from_env_defaults() {
        unsafe {
            std::env::remove_var("KBVE_KV_NAMESPACE");
            std::env::remove_var("KBVE_KV_L1_CAPACITY");
            std::env::remove_var("KBVE_KV_L1_TTL_MS");
            std::env::remove_var("KBVE_KV_L2_TTL_S");
            std::env::remove_var("KBVE_KV_L2_ENABLED");
        }
        let c = KvCacheConfig::from_env();
        assert_eq!(c.namespace, "kbve:cache");
        assert_eq!(c.l1_capacity.get(), 1024);
        assert_eq!(c.l1_default_ttl, Duration::from_millis(500));
        assert_eq!(c.l2_default_ttl, Duration::from_secs(5));
        assert!(c.l2_enabled);
    }

    #[test]
    #[serial]
    fn from_env_overrides_apply() {
        unsafe {
            std::env::set_var("KBVE_KV_NAMESPACE", "custom");
            std::env::set_var("KBVE_KV_L1_CAPACITY", "256");
            std::env::set_var("KBVE_KV_L1_TTL_MS", "1500");
            std::env::set_var("KBVE_KV_L2_TTL_S", "30");
            std::env::set_var("KBVE_KV_L2_ENABLED", "false");
        }
        let c = KvCacheConfig::from_env();
        assert_eq!(c.namespace, "custom");
        assert_eq!(c.l1_capacity.get(), 256);
        assert_eq!(c.l1_default_ttl, Duration::from_millis(1500));
        assert_eq!(c.l2_default_ttl, Duration::from_secs(30));
        assert!(!c.l2_enabled);
        unsafe {
            std::env::remove_var("KBVE_KV_NAMESPACE");
            std::env::remove_var("KBVE_KV_L1_CAPACITY");
            std::env::remove_var("KBVE_KV_L1_TTL_MS");
            std::env::remove_var("KBVE_KV_L2_TTL_S");
            std::env::remove_var("KBVE_KV_L2_ENABLED");
        }
    }

    #[derive(Default)]
    struct FakeValkey {
        /// key → (count, pttl)
        counters: std::collections::HashMap<String, (i64, Option<i64>)>,
        commands: Vec<String>,
    }

    impl FakeValkey {
        fn answer(&mut self, args: &[String]) -> String {
            let name = args[0].to_ascii_uppercase();
            if matches!(name.as_str(), "PING" | "CLIENT" | "INFO") {
                return match name.as_str() {
                    "PING" => "+PONG\r\n".into(),
                    "CLIENT" => ":1\r\n".into(),
                    _ => "$19\r\nredis_version:8.0.0\r\n".into(),
                };
            }
            self.commands.push(name.clone());
            match name.as_str() {
                "INCR" => {
                    let c = self.counters.entry(args[1].clone()).or_default();
                    c.0 += 1;
                    format!(":{}\r\n", c.0)
                }
                "EVAL" if args[1] == WINDOW_ADD && args[2] == "1" => {
                    let c = self.counters.entry(args[3].clone()).or_default();
                    c.0 += args[4].parse::<i64>().unwrap();
                    c.1 = c.1.or(Some(args[5].parse().unwrap()));
                    format!(":{}\r\n", c.0)
                }
                _ => "-ERR lost\r\n".into(),
            }
        }
    }

    async fn read_command<R: tokio::io::AsyncBufRead + Unpin>(r: &mut R) -> Option<Vec<String>> {
        use tokio::io::{AsyncBufReadExt, AsyncReadExt};
        let mut line = String::new();
        r.read_line(&mut line).await.ok().filter(|n| *n > 0)?;
        let parts: usize = line.trim().strip_prefix('*')?.parse().ok()?;
        let mut args = Vec::new();
        for _ in 0..parts {
            line.clear();
            r.read_line(&mut line).await.ok()?;
            let len: usize = line.trim().strip_prefix('$')?.parse().ok()?;
            let mut body = vec![0; len + 2];
            r.read_exact(&mut body).await.ok()?;
            body.truncate(len);
            args.push(String::from_utf8(body).ok()?);
        }
        Some(args)
    }

    async fn fake_valkey() -> (Arc<KvCache>, Arc<std::sync::Mutex<FakeValkey>>) {
        use tokio::io::{AsyncWriteExt, BufReader};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let state = Arc::new(std::sync::Mutex::new(FakeValkey::default()));
        let shared = Arc::clone(&state);
        tokio::spawn(async move {
            while let Ok((socket, _)) = listener.accept().await {
                let state = Arc::clone(&shared);
                tokio::spawn(async move {
                    let (r, mut w) = socket.into_split();
                    let mut r = BufReader::new(r);
                    while let Some(args) = read_command(&mut r).await {
                        let reply = state.lock().unwrap().answer(&args);
                        if w.write_all(reply.as_bytes()).await.is_err() {
                            return;
                        }
                    }
                });
            }
        });
        let pool = connect_valkey_pool(&format!("redis://127.0.0.1:{port}"), 1)
            .await
            .unwrap();
        let cache = KvCache::new(
            KvCacheConfig {
                l2_enabled: true,
                ..cfg()
            },
            Some(pool),
        );
        (cache, state)
    }

    #[tokio::test]
    async fn a_rate_count_and_its_expiry_are_one_command() {
        let (cache, fake) = fake_valkey().await;
        assert_eq!(cache.check_rate("k", 10).await, Some(1));
        assert_eq!(cache.check_rate("k", 10).await, Some(2));
        let fake = fake.lock().unwrap();
        assert_eq!(fake.commands, ["EVAL", "EVAL"]);
        assert_eq!(fake.counters["test:rl:k"], (2, Some(10_000)));
    }

    #[tokio::test]
    async fn a_rate_counter_without_an_expiry_is_given_one() {
        let (cache, fake) = fake_valkey().await;
        fake.lock()
            .unwrap()
            .counters
            .insert("test:rl:stuck".into(), (500, None));
        assert_eq!(cache.check_rate("stuck", 60).await, Some(501));
        let fake = fake.lock().unwrap();
        assert_eq!(fake.counters["test:rl:stuck"], (501, Some(60_000)));
    }

    /// Runs against a real Valkey only when `KBVE_KV_TEST_URL` names one.
    #[tokio::test]
    async fn a_window_counts_atomically_and_a_read_leaves_nothing() {
        let Ok(url) = std::env::var("KBVE_KV_TEST_URL") else {
            return;
        };
        let pool =
            fred::types::Builder::from_config(fred::types::config::Config::from_url(&url).unwrap())
                .build_pool(1)
                .unwrap();
        pool.init().await.unwrap();
        let mut c = cfg();
        c.l2_enabled = true;
        c.namespace = format!("jedi-test-{}", uuid::Uuid::new_v4());
        let cache = KvCache::new(c, Some(pool.clone()));
        let w = Duration::from_millis(400);
        assert_eq!(cache.window_add("k", 0, w).await, Some(0));
        let raw = cache.qualified("rl:k");
        assert_eq!(pool.exists::<i64, _>(&raw).await.unwrap(), 0);
        assert_eq!(cache.window_add("k", 1, w).await, Some(1));
        assert_eq!(cache.window_add("k", 2, w).await, Some(3));
        assert_eq!(cache.window_add("k", 0, w).await, Some(3));
        let left = cache.window_left("k", w).await.unwrap();
        assert!(left > Duration::ZERO && left <= w, "{left:?}");
        pool.persist::<(), _>(&raw).await.unwrap();
        assert_eq!(cache.window_add("k", 1, w).await, Some(4));
        assert!(
            pool.pttl::<i64, _>(&raw).await.unwrap() > 0,
            "a lost expiry is set again"
        );
        tokio::time::sleep(w + Duration::from_millis(100)).await;
        assert_eq!(cache.window_add("k", 1, w).await, Some(1));
        assert_eq!(cache.window_left("gone", w).await, None);

        let raw = cache.qualified("rl:r");
        assert_eq!(cache.check_rate("r", 60).await, Some(1));
        pool.persist::<(), _>(&raw).await.unwrap();
        assert_eq!(cache.check_rate("r", 60).await, Some(2));
        let ms: i64 = pool.pttl(&raw).await.unwrap();
        assert!(ms > 0 && ms <= 60_000, "{ms}");
    }
}
