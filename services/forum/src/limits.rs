//! Per-user write limits for signed-in members; an API key is held to its own
//! limits in `jedi::key_auth`. Counted in Valkey when it answers, here otherwise.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use jedi::state::kv::KvCache;

const WINDOW: Duration = Duration::from_secs(60);
const LOCAL_PRUNE_AT: usize = 4096;

#[derive(Clone, Copy)]
pub enum Write {
    Thread,
    Comment,
    Edit,
    Moderation,
}

pub struct WriteLimits {
    threads: u64,
    comments: u64,
    edits: u64,
    moderations: u64,
    local: Mutex<HashMap<String, (Instant, u64)>>,
    kv: Option<Arc<KvCache>>,
}

impl Default for WriteLimits {
    fn default() -> Self {
        Self::new(5, 20, 30).with_moderations(60)
    }
}

impl WriteLimits {
    pub fn new(threads: u64, comments: u64, edits: u64) -> Self {
        Self {
            threads,
            comments,
            edits,
            moderations: 60,
            local: Mutex::new(HashMap::new()),
            kv: None,
        }
    }

    /// `FORUM_THREADS_PER_MINUTE` (5), `FORUM_COMMENTS_PER_MINUTE` (20),
    /// `FORUM_EDITS_PER_MINUTE` (30), listings counted as edits, and
    /// `FORUM_MODERATIONS_PER_MINUTE` (60) for unlisting and relisting.
    pub fn from_env() -> Self {
        let per_minute = |name: &str, default: u64| {
            std::env::var(name)
                .ok()
                .and_then(|v| v.parse().ok())
                .filter(|v| *v > 0)
                .unwrap_or(default)
        };
        Self::new(
            per_minute("FORUM_THREADS_PER_MINUTE", 5),
            per_minute("FORUM_COMMENTS_PER_MINUTE", 20),
            per_minute("FORUM_EDITS_PER_MINUTE", 30),
        )
        .with_moderations(per_minute("FORUM_MODERATIONS_PER_MINUTE", 60))
    }

    pub fn with_moderations(mut self, per_minute: u64) -> Self {
        self.moderations = per_minute;
        self
    }

    pub fn with_kv(mut self, kv: Arc<KvCache>) -> Self {
        self.kv = Some(kv);
        self
    }

    /// Counts one write; `Err(retry_after)` once `user_id` is over for the window.
    pub async fn admit(&self, write: Write, user_id: &str) -> Result<(), Duration> {
        let (kind, max) = match write {
            Write::Thread => ("thread", self.threads),
            Write::Comment => ("comment", self.comments),
            Write::Edit => ("edit", self.edits),
            Write::Moderation => ("moderation", self.moderations),
        };
        let slot = format!("forum:write:{kind}:{user_id}");
        if let Some(kv) = &self.kv
            && let Some(n) = kv.check_rate(&slot, WINDOW.as_secs()).await
        {
            if n <= max {
                return Ok(());
            }
            return Err(kv.rate_ttl(&slot, WINDOW.as_secs()).await.unwrap_or(WINDOW));
        }
        self.count_here(&slot, max, Instant::now())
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

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn each_kind_and_user_has_its_own_window() {
        let l = WriteLimits::new(1, 2, 1);
        assert!(l.admit(Write::Thread, "u").await.is_ok());
        let wait = l.admit(Write::Thread, "u").await.unwrap_err();
        assert!(wait > Duration::ZERO && wait <= WINDOW);
        assert!(l.admit(Write::Thread, "v").await.is_ok());
        assert!(l.admit(Write::Comment, "u").await.is_ok());
        assert!(l.admit(Write::Comment, "u").await.is_ok());
        assert!(l.admit(Write::Comment, "u").await.is_err());
        assert!(l.admit(Write::Edit, "u").await.is_ok());
    }

    #[test]
    fn the_window_reopens() {
        let l = WriteLimits::new(1, 1, 1);
        let t0 = Instant::now();
        assert!(l.count_here("s", 1, t0).is_ok());
        assert!(l.count_here("s", 1, t0).is_err());
        assert!(l.count_here("s", 1, t0 + WINDOW).is_ok());
    }
}
