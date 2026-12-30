//! Fixed-window limits, counted in a shared store or, without one, per process.

use std::collections::HashMap;
use std::future::Future;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use kbve_proto::kbve::platform::v1::{
    FirewallLimitAction, FirewallLimitKind, FirewallLimitRule, FirewallSubjectKind, FirewallSurface,
};

use crate::subject::{kind_name, surface_name};

#[derive(Debug, thiserror::Error)]
#[error("limit {surface}/{name}/{key}: {why}")]
pub struct Error {
    pub surface: &'static str,
    pub name: String,
    pub key: &'static str,
    pub why: &'static str,
}

/// A window counter shared by every replica, such as Valkey through `KvCache`.
pub trait Counter: Send + Sync {
    /// Adds `by` to the count at `key`, opening a window of `window` on its
    /// first count; the count after, or `None` when the store is unreachable.
    fn add(&self, key: &str, by: u64, window: Duration)
    -> impl Future<Output = Option<u64>> + Send;

    /// Time left in the window at `key`.
    fn left(&self, key: &str, window: Duration) -> impl Future<Output = Option<Duration>> + Send;
}

/// The counter of one process, used when the shared one cannot answer.
pub struct Local {
    map: Mutex<LocalMap>,
    cap: usize,
}

struct LocalMap {
    windows: HashMap<String, (Instant, Duration, u64)>,
    prune_at: usize,
    pruned: Option<Instant>,
}

/// Keys past the cap share this many counters, so they are over-counted
/// rather than let through.
const OVERFLOW: u64 = 4096;

impl Default for Local {
    fn default() -> Self {
        Self::with_capacity(200_000)
    }
}

impl Local {
    /// At most `cap` keys of their own, plus the shared overflow counters.
    pub fn with_capacity(cap: usize) -> Self {
        Self {
            map: Mutex::new(LocalMap {
                windows: HashMap::new(),
                prune_at: 1024.min(cap),
                pruned: None,
            }),
            cap,
        }
    }

    pub fn len(&self) -> usize {
        self.lock().windows.len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, LocalMap> {
        self.map.lock().unwrap_or_else(|p| p.into_inner())
    }

    fn slot(&self, m: &LocalMap, key: &str) -> String {
        if m.windows.contains_key(key) || m.windows.len() < self.cap {
            return key.to_owned();
        }
        let mut h = std::hash::DefaultHasher::new();
        std::hash::Hash::hash(key, &mut h);
        format!("~{}", std::hash::Hasher::finish(&h) % OVERFLOW)
    }

    pub fn add_at(&self, key: &str, by: u64, window: Duration, now: Instant) -> u64 {
        let mut m = self.lock();
        let due = m
            .pruned
            .is_none_or(|p| now.saturating_duration_since(p) >= Duration::from_secs(1));
        if m.windows.len() >= m.prune_at && due {
            m.windows
                .retain(|_, (start, w, _)| now.saturating_duration_since(*start) < *w);
            m.prune_at = (m.windows.len() * 2).clamp(1024.min(self.cap), self.cap.max(1));
            m.pruned = Some(now);
        }
        let key = self.slot(&m, key);
        match m.windows.get_mut(&key) {
            Some((start, w, n)) if now.saturating_duration_since(*start) < *w => {
                *n = n.saturating_add(by);
                *n
            }
            _ if by == 0 => 0,
            _ => {
                m.windows.insert(key, (now, window, by));
                by
            }
        }
    }

    pub fn left_at(&self, key: &str, window: Duration, now: Instant) -> Duration {
        let m = self.lock();
        m.windows
            .get(&self.slot(&m, key))
            .map(|(start, w, _)| w.saturating_sub(now.saturating_duration_since(*start)))
            .filter(|d| !d.is_zero())
            .unwrap_or(window)
    }
}

impl Counter for Local {
    async fn add(&self, key: &str, by: u64, window: Duration) -> Option<u64> {
        Some(self.add_at(key, by, window, Instant::now()))
    }

    async fn left(&self, key: &str, window: Duration) -> Option<Duration> {
        Some(self.left_at(key, window, Instant::now()))
    }
}

/// No shared store: every count is the process's own.
pub struct NoStore;

impl Counter for NoStore {
    async fn add(&self, _: &str, _: u64, _: Duration) -> Option<u64> {
        None
    }

    async fn left(&self, _: &str, _: Duration) -> Option<Duration> {
        None
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verdict {
    Allow,
    /// Refused; the caller may try again after this long.
    Throttle(Duration),
    /// Refused for the rest of the window, which ends after this long.
    Refuse(Duration),
    /// The connection is dropped.
    Kick,
}

/// A `FirewallLimitRule` of kind WINDOW, checked.
#[derive(Clone, Debug)]
pub struct Limit {
    pub surface: FirewallSurface,
    pub name: String,
    pub key: FirewallSubjectKind,
    pub window: Duration,
    steps: Vec<(u32, FirewallLimitAction)>,
    pub refused_only: bool,
}

impl Limit {
    /// `None` for a CONCURRENT rule, which [`Limiter`] does not count.
    pub fn new(r: &FirewallLimitRule) -> Result<Option<Self>, Error> {
        let surface = FirewallSurface::try_from(r.surface).unwrap_or_default();
        let key = FirewallSubjectKind::try_from(r.key).unwrap_or_default();
        let bad = |why| Error {
            surface: surface_name(surface),
            name: r.name.clone(),
            key: kind_name(key),
            why,
        };
        if matches!(
            surface,
            FirewallSurface::Unspecified | FirewallSurface::Global
        ) {
            return Err(bad("surface must be a named one"));
        }
        if key == FirewallSubjectKind::Unspecified {
            return Err(bad("unknown key"));
        }
        if r.name.is_empty()
            || r.name.len() > 32
            || !r
                .name
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
        {
            return Err(bad("name is not [a-z0-9_]{1,32}"));
        }
        let mut steps = Vec::with_capacity(r.steps.len());
        for s in &r.steps {
            let action = FirewallLimitAction::try_from(s.action)
                .ok()
                .filter(|a| *a != FirewallLimitAction::Unspecified)
                .ok_or_else(|| bad("unknown step action"))?;
            if steps.last().is_some_and(|&(max, _)| max >= s.max) {
                return Err(bad("steps are not in ascending max"));
            }
            steps.push((s.max, action));
        }
        if steps.is_empty() {
            return Err(bad("no steps"));
        }
        match FirewallLimitKind::try_from(r.kind) {
            Ok(FirewallLimitKind::Window) => {}
            Ok(FirewallLimitKind::Concurrent) => return Ok(None),
            _ => return Err(bad("unknown kind")),
        }
        if r.window_secs == 0 {
            return Err(bad("a window of 0 s"));
        }
        Ok(Some(Self {
            surface,
            name: r.name.clone(),
            key,
            window: Duration::from_secs(r.window_secs.into()),
            steps,
            refused_only: r.count_refused_only,
        }))
    }

    /// The highest step `count` has passed.
    pub fn action(&self, count: u64) -> Option<FirewallLimitAction> {
        self.steps
            .iter()
            .rev()
            .find(|&&(max, _)| count > u64::from(max))
            .map(|&(_, a)| a)
    }

    fn store_key(&self, subject: &str) -> String {
        format!(
            "fw:rl:{}:{}:{}:{subject}",
            surface_name(self.surface),
            self.name,
            kind_name(self.key)
        )
    }
}

/// Counts in `C` and falls back to [`Local`] whenever `C` cannot answer, so a
/// store outage keeps every limit, per process.
pub struct Limiter<C> {
    shared: C,
    local: Local,
}

impl<C: Counter> Limiter<C> {
    pub fn new(shared: C) -> Self {
        Self {
            shared,
            local: Local::default(),
        }
    }

    /// Counts one event of `subject` (a canonical subject) and decides it. A
    /// `refused_only` limit is only read here; [`Self::refused`] counts it.
    pub async fn hit(&self, limit: &Limit, subject: &str) -> Verdict {
        let by = if limit.refused_only { 0 } else { 1 };
        self.count(limit, subject, by).await
    }

    /// Counts one refused event for a `refused_only` limit.
    pub async fn refused(&self, limit: &Limit, subject: &str) -> Verdict {
        self.count(limit, subject, 1).await
    }

    async fn count(&self, limit: &Limit, subject: &str, by: u64) -> Verdict {
        let key = limit.store_key(subject);
        let (count, shared) = match self.shared.add(&key, by, limit.window).await {
            Some(n) => (n, true),
            None => (
                self.local.add_at(&key, by, limit.window, Instant::now()),
                false,
            ),
        };
        let Some(action) = limit.action(count) else {
            return Verdict::Allow;
        };
        let left = if shared {
            self.shared.left(&key, limit.window).await
        } else {
            None
        }
        .unwrap_or_else(|| self.local.left_at(&key, limit.window, Instant::now()));
        match action {
            FirewallLimitAction::Throttle => Verdict::Throttle(left),
            FirewallLimitAction::Kick => Verdict::Kick,
            _ => Verdict::Refuse(left),
        }
    }
}
