//! One value from a slow or rate-limited upstream, fetched only when asked for.

use std::future::Future;
use std::sync::{Arc, PoisonError, RwLock};
use std::time::{Duration, Instant};

use tokio::sync::Mutex;

use crate::entity::error::JediError;

/// Callers that arrive during a fetch wait for it and share its outcome.
pub struct Fresh<T> {
    keep: Duration,
    retry: Duration,
    or_stale: bool,
    /// Apart from `due`, so that `last` never waits for a fetch.
    value: RwLock<Option<Arc<T>>>,
    due: Mutex<Due>,
}

#[derive(Default)]
struct Due {
    expires: Option<Instant>,
    paused: Option<Instant>,
}

impl<T> Fresh<T> {
    /// A value is good for `keep`; a failed fetch is not repeated for `retry`.
    pub fn new(keep: Duration, retry: Duration) -> Self {
        Self {
            keep,
            retry,
            or_stale: false,
            value: RwLock::new(None),
            due: Mutex::default(),
        }
    }

    /// Answers with the last value, however old, when a fetch fails.
    pub fn or_stale(mut self) -> Self {
        self.or_stale = true;
        self
    }

    pub async fn get<F, Fut>(&self, fetch: F) -> Result<Arc<T>, JediError>
    where
        F: FnOnce() -> Fut,
        Fut: Future<Output = Result<T, JediError>>,
    {
        let ahead = |at: Option<Instant>| at.is_some_and(|at| Instant::now() < at);
        // Held across the fetch: this is what makes the others wait.
        let mut due = self.due.lock().await;
        let last = self.last();
        if let Some(value) = last.as_ref().filter(|_| ahead(due.expires)) {
            return Ok(value.clone());
        }
        let error = if ahead(due.paused) {
            JediError::Internal("upstream failed a moment ago".into())
        } else {
            match fetch().await {
                Ok(value) => {
                    let value = Arc::new(value);
                    *self.value.write().unwrap_or_else(PoisonError::into_inner) =
                        Some(value.clone());
                    due.expires = Some(Instant::now() + self.keep);
                    due.paused = None;
                    return Ok(value);
                }
                Err(error) => {
                    tracing::warn!("fetch failed: {error}");
                    due.paused = Some(Instant::now() + self.retry);
                    error
                }
            }
        };
        match last {
            Some(value) if self.or_stale => Ok(value),
            _ => Err(error),
        }
    }

    /// The last value, however old, without fetching or waiting.
    pub fn last(&self) -> Option<Arc<T>> {
        self.value
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU32, Ordering};

    const LONG: Duration = Duration::from_secs(600);

    async fn count(calls: &AtomicU32) -> Result<u32, JediError> {
        tokio::time::sleep(Duration::from_millis(20)).await;
        Ok(calls.fetch_add(1, Ordering::SeqCst))
    }

    async fn fail(calls: &AtomicU32) -> Result<u32, JediError> {
        tokio::time::sleep(Duration::from_millis(20)).await;
        calls.fetch_add(1, Ordering::SeqCst);
        Err(JediError::Timeout)
    }

    #[tokio::test]
    async fn a_hundred_callers_share_one_fetch() {
        let (fresh, calls) = (Fresh::new(LONG, LONG), AtomicU32::new(0));
        let all = (0..100).map(|_| fresh.get(|| count(&calls)));
        for got in futures_util::future::join_all(all).await {
            assert_eq!(*got.unwrap(), 0);
        }
        assert_eq!(calls.load(Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn a_hundred_callers_share_one_failure() {
        let (fresh, calls) = (Fresh::new(LONG, LONG), AtomicU32::new(0));
        let all = (0..100).map(|_| fresh.get(|| fail(&calls)));
        for got in futures_util::future::join_all(all).await {
            assert!(got.is_err());
        }
        assert_eq!(calls.load(Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn the_last_value_is_told_while_a_fetch_runs() {
        let fresh = Fresh::new(Duration::ZERO, LONG);
        fresh.get(|| async { Ok(1) }).await.unwrap();
        fresh
            .get(|| async {
                assert_eq!(fresh.last().as_deref(), Some(&1));
                Ok(2)
            })
            .await
            .unwrap();
        assert_eq!(fresh.last().as_deref(), Some(&2));
    }

    #[tokio::test]
    async fn an_expired_value_is_fetched_again() {
        let (fresh, calls) = (Fresh::new(Duration::ZERO, LONG), AtomicU32::new(0));
        assert_eq!(*fresh.get(|| count(&calls)).await.unwrap(), 0);
        assert_eq!(*fresh.get(|| count(&calls)).await.unwrap(), 1);
    }

    #[tokio::test]
    async fn an_old_value_covers_a_failure_only_when_asked_to() {
        for or_stale in [true, false] {
            let mut fresh = Fresh::new(Duration::ZERO, Duration::ZERO);
            fresh.or_stale = or_stale;
            let calls = AtomicU32::new(0);
            fresh.get(|| count(&calls)).await.unwrap();
            assert_eq!(fresh.get(|| fail(&calls)).await.is_ok(), or_stale);
            assert_eq!(fresh.last().as_deref(), Some(&0));
        }
    }
}
