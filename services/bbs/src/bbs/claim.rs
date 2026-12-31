use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, LazyLock, OnceLock};
use std::time::{Duration, Instant};

use dashmap::DashMap;
use jedi::state::kv::KvCache;
use sha2::{Digest, Sha256};
use tokio::sync::{Mutex, Notify};
use uuid::Uuid;

use super::limit::Limiter;

const ALPHABET: &[u8] = b"23456789ABCDEFGHJKLMNPQRSTUVWXYZ";
const CODE_LEN: usize = 8;
const MAX_LIVE_CLAIMS: usize = 512;

pub const CLAIM_TTL: Duration = Duration::from_secs(300);

const REDEEM_WINDOW_SECS: u64 = 60;
const REDEEM_MAX_PER_WINDOW: u64 = 10;

static REDEEM_LIMITER: LazyLock<Limiter> =
    LazyLock::new(|| Limiter::new("claim", REDEEM_WINDOW_SECS, REDEEM_MAX_PER_WINDOW));

pub async fn redeem_throttled(kv: Option<&KvCache>, user_id: &str) -> bool {
    REDEEM_LIMITER.throttled(kv, user_id).await
}

/// One pending terminal login, keyed in the store by the hash of its display code.
pub struct Slot {
    // Unread since the move out of axum-kbve, whose looser lint let it pass;
    // kept so a slot still says which caller minted it.
    #[allow(dead_code)]
    pub session: Uuid,
    pub code: String,
    /// The SSH key the terminal holds, shown to the browser so the account
    /// owner, not the terminal, decides whether it may sign in as them.
    pub ssh_key: Option<String>,
    key_saved: AtomicBool,
    key: String,
    expires_at: Instant,
    notify: Notify,
    user_id: Mutex<Option<String>>,
}

impl Slot {
    pub fn expired(&self) -> bool {
        Instant::now() >= self.expires_at
    }

    /// Block until the website redeems this code, the TTL lapses, or `timeout` elapses.
    pub async fn wait(&self, timeout: Duration) -> Option<String> {
        if let Some(user_id) = self.user_id.lock().await.clone() {
            return Some(user_id);
        }
        let deadline = self
            .expires_at
            .min(Instant::now() + timeout)
            .saturating_duration_since(Instant::now());
        let _ = tokio::time::timeout(deadline, self.notify.notified()).await;
        self.user_id.lock().await.clone()
    }

    pub fn key_saved(&self) -> bool {
        self.key_saved.load(Ordering::Relaxed)
    }

    /// Hand the session to `user_id` and wake the terminal waiting on it.
    pub async fn grant(&self, user_id: &str, key_saved: bool) {
        self.key_saved.store(key_saved, Ordering::Relaxed);
        *self.user_id.lock().await = Some(user_id.to_string());
        self.notify.notify_one();
    }
}

#[cfg(test)]
#[derive(Debug, PartialEq, Eq)]
pub enum Redeem {
    Ok,
    Unknown,
}

#[derive(Default)]
pub struct ClaimStore {
    slots: DashMap<String, Arc<Slot>>,
}

fn hash_code(code: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(code.to_ascii_uppercase().replace('-', "").as_bytes());
    hasher
        .finalize()
        .iter()
        .fold(String::with_capacity(64), |mut acc, b| {
            use std::fmt::Write;
            let _ = write!(acc, "{b:02x}");
            acc
        })
}

fn random_code() -> String {
    let mut out = String::with_capacity(CODE_LEN + 1);
    let mut bits = rand::random::<u64>();
    for i in 0..CODE_LEN {
        if i == CODE_LEN / 2 {
            out.push('-');
        }
        let idx = (bits & 0x1F) as usize;
        bits >>= 5;
        out.push(ALPHABET[idx] as char);
    }
    out
}

impl ClaimStore {
    /// Mint a one-shot login code for `session`, refusing once the live set is saturated.
    pub fn create(&self, session: Uuid, ssh_key: Option<String>) -> Option<Arc<Slot>> {
        self.sweep();
        if self.slots.len() >= MAX_LIVE_CLAIMS {
            return None;
        }
        let code = random_code();
        let key = hash_code(&code);
        let slot = Arc::new(Slot {
            session,
            code,
            ssh_key,
            key_saved: AtomicBool::new(false),
            key: key.clone(),
            expires_at: Instant::now() + CLAIM_TTL,
            notify: Notify::new(),
            user_id: Mutex::new(None),
        });
        self.slots.insert(key, slot.clone());
        Some(slot)
    }

    #[cfg(test)]
    pub async fn redeem(&self, code: &str, user_id: &str) -> Redeem {
        match self.take(code) {
            Some(slot) => {
                slot.grant(user_id, false).await;
                Redeem::Ok
            }
            None => Redeem::Unknown,
        }
    }

    /// A live slot, left in place, so the browser can show what it is about to link.
    pub fn peek(&self, code: &str) -> Option<Arc<Slot>> {
        self.sweep();
        self.slots
            .get(&hash_code(code))
            .map(|slot| slot.clone())
            .filter(|slot| !slot.expired())
    }

    /// Remove a live slot for redeeming; the caller must `grant` it.
    pub fn take(&self, code: &str) -> Option<Arc<Slot>> {
        self.sweep();
        let (_, slot) = self.slots.remove(&hash_code(code))?;
        (!slot.expired()).then_some(slot)
    }

    pub fn cancel(&self, slot: &Slot) {
        self.slots.remove(&slot.key);
    }

    #[cfg(test)]
    pub fn live(&self) -> usize {
        self.slots.len()
    }

    fn sweep(&self) {
        self.slots.retain(|_, slot| !slot.expired());
    }
}

static STORE: OnceLock<ClaimStore> = OnceLock::new();

pub fn claims() -> &'static ClaimStore {
    STORE.get_or_init(ClaimStore::default)
}
