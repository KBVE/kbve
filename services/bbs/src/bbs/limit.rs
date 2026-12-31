use std::collections::HashMap;
use std::net::IpAddr;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use jedi::state::kv::KvCache;

/// Fixed-window limiter shared with the rest of the fleet through Valkey, with
/// the same window kept in process whenever Valkey cannot answer. What it
/// guards leaves the process, so a missing counter must not read as headroom;
/// refusing everyone instead silenced the room for as long as L2 stayed down,
/// and a pool that fails at boot stays down for the life of the process.
pub struct Limiter {
    scope: &'static str,
    window_secs: u64,
    max_per_window: u64,
    local: Mutex<HashMap<String, (Instant, u64)>>,
    degraded: AtomicBool,
}

impl Limiter {
    pub fn new(scope: &'static str, window_secs: u64, max_per_window: u64) -> Self {
        Self {
            scope,
            window_secs,
            max_per_window,
            local: Mutex::new(HashMap::new()),
            degraded: AtomicBool::new(false),
        }
    }

    pub async fn throttled(&self, kv: Option<&KvCache>, user_id: &str) -> bool {
        let shared = match kv {
            Some(cache) => {
                cache
                    .check_rate(&format!("bbs:{}:{user_id}", self.scope), self.window_secs)
                    .await
            }
            None => None,
        };
        let hits = match shared {
            Some(hits) => {
                if self.degraded.swap(false, Ordering::Relaxed) {
                    tracing::info!(scope = self.scope, "[bbs] limiter back on valkey");
                }
                hits
            }
            None => {
                if !self.degraded.swap(true, Ordering::Relaxed) {
                    tracing::warn!(
                        scope = self.scope,
                        "[bbs] limiter falling back to in-process windows"
                    );
                }
                self.local_hits(user_id)
            }
        };
        hits > self.max_per_window
    }

    fn local_hits(&self, user_id: &str) -> u64 {
        let window = Duration::from_secs(self.window_secs);
        let Ok(mut windows) = self.local.lock() else {
            return u64::MAX;
        };
        let now = Instant::now();
        windows.retain(|_, (start, _)| now.duration_since(*start) < window);
        let (_, hits) = windows.entry(user_id.to_string()).or_insert((now, 0));
        *hits += 1;
        *hits
    }
}

/// Sessions held per caller address across every listener. The board's
/// permits are shared by telnet and SSH, and SSH holds one through its
/// handshake, so a single address opening sixty-odd sockets locked everyone
/// else out before they ever saw a prompt.
pub struct PerAddress {
    cap: usize,
    held: Mutex<HashMap<IpAddr, usize>>,
}

pub struct AddressSlot {
    owner: Arc<PerAddress>,
    ip: IpAddr,
}

impl PerAddress {
    pub fn new(cap: usize) -> Arc<Self> {
        Arc::new(Self {
            cap,
            held: Mutex::new(HashMap::new()),
        })
    }

    pub fn try_take(self: &Arc<Self>, ip: IpAddr) -> Option<AddressSlot> {
        let ip = ip.to_canonical();
        let mut held = self.held.lock().unwrap_or_else(|e| e.into_inner());
        let count = held.entry(ip).or_insert(0);
        if *count >= self.cap {
            return None;
        }
        *count += 1;
        Some(AddressSlot {
            owner: self.clone(),
            ip,
        })
    }
}

impl Drop for AddressSlot {
    fn drop(&mut self) {
        let mut held = self.owner.held.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(count) = held.get_mut(&self.ip) {
            *count -= 1;
            if *count == 0 {
                held.remove(&self.ip);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn without_valkey_the_window_still_refuses() {
        let limiter = Limiter::new("test", 60, 3);
        for _ in 0..3 {
            assert!(!limiter.throttled(None, "u1").await);
        }
        assert!(limiter.throttled(None, "u1").await);
        assert!(!limiter.throttled(None, "u2").await);
    }
}
