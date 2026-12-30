use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::sync::Notify;

pub const DEFAULT_STATE_FLUSH_MS: u64 = 1000;

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum TorrentState {
    Leeching,
    Seeding,
    Reaped,
    Failed,
}

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Metadata {
    pub id: String,
    pub name: String,
    pub path: String,
    pub size: u64,
    pub completed_at: Option<u64>,
    pub last_access: u64,
    pub state: TorrentState,
    #[serde(default)]
    pub error: Option<String>,
    #[serde(default)]
    pub active_path: Option<String>,
    /// Part of the billing idempotency key: a re-add after a reap bills again, one of
    /// something still cached does not.
    #[serde(default)]
    pub added_at: u64,
    /// None means nobody is billable.
    #[serde(default)]
    pub account_id: Option<String>,
    #[serde(default)]
    pub billed_credits: Option<u64>,
    #[serde(default)]
    pub billed_at: Option<u64>,
    #[serde(default)]
    pub refunded_at: Option<u64>,
    #[serde(default)]
    pub billing_error: Option<String>,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Claim {
    Claimed,
    Active,
    RefundPending,
}

#[derive(Clone)]
pub struct StateStore {
    inner: Arc<Mutex<HashMap<String, Metadata>>>,
    /// Held from snapshot to rename, so an older snapshot never lands last.
    writer: Arc<Mutex<()>>,
    path: PathBuf,
    dirty: Arc<Notify>,
}

impl StateStore {
    pub fn load(path: PathBuf) -> anyhow::Result<Self> {
        let map = if path.exists() {
            let bytes = std::fs::read(&path)?;
            serde_json::from_slice(&bytes)?
        } else {
            HashMap::new()
        };
        Ok(Self {
            inner: Arc::new(Mutex::new(map)),
            writer: Arc::new(Mutex::new(())),
            path,
            dirty: Arc::new(Notify::new()),
        })
    }

    fn write_file(path: &std::path::Path, map: &HashMap<String, Metadata>) -> anyhow::Result<()> {
        use std::io::Write;
        let tmp = path.with_extension("json.tmp");
        let mut f = std::fs::File::create(&tmp)?;
        f.write_all(&serde_json::to_vec_pretty(map)?)?;
        f.sync_all()?;
        std::fs::rename(&tmp, path)?;
        Ok(())
    }

    fn snapshot(&self) -> HashMap<String, Metadata> {
        self.inner.lock().unwrap().clone()
    }

    fn persist_now(&self) -> anyhow::Result<()> {
        let _writer = self.writer.lock().unwrap();
        let snap = self.snapshot();
        Self::write_file(&self.path, &snap)
    }

    pub fn flush(&self) -> anyhow::Result<()> {
        self.persist_now()
    }

    pub fn upsert(&self, m: Metadata) -> anyhow::Result<()> {
        {
            let mut g = self.inner.lock().unwrap();
            g.insert(m.id.clone(), m);
        }
        self.persist_now()
    }

    /// Inserts a new fetch unless the entry is live, or is a failed one whose
    /// refund this would overwrite.
    pub fn claim(&self, m: Metadata) -> anyhow::Result<Claim> {
        let id = m.id.clone();
        let prior = {
            let mut g = self.inner.lock().unwrap();
            if let Some(prior) = g.get(&m.id) {
                if matches!(prior.state, TorrentState::Leeching | TorrentState::Seeding) {
                    return Ok(Claim::Active);
                }
                if crate::billing::pending_refund(prior).is_some() {
                    return Ok(Claim::RefundPending);
                }
            }
            g.insert(m.id.clone(), m)
        };
        if let Err(e) = self.persist_now() {
            let mut g = self.inner.lock().unwrap();
            match prior {
                Some(p) => g.insert(id, p),
                None => g.remove(&id),
            };
            return Err(e);
        }
        Ok(Claim::Claimed)
    }

    pub fn get(&self, id: &str) -> Option<Metadata> {
        self.inner.lock().unwrap().get(id).cloned()
    }

    pub fn list(&self) -> Vec<Metadata> {
        self.inner.lock().unwrap().values().cloned().collect()
    }

    pub fn touch(&self, id: &str, now: u64) -> anyhow::Result<bool> {
        let hit = {
            let mut g = self.inner.lock().unwrap();
            match g.get_mut(id) {
                Some(m) => {
                    m.last_access = now;
                    true
                }
                None => false,
            }
        };
        if hit {
            self.dirty.notify_one();
        }
        Ok(hit)
    }

    pub fn remove(&self, id: &str) -> anyhow::Result<Option<Metadata>> {
        let removed = {
            let mut g = self.inner.lock().unwrap();
            g.remove(id)
        };
        self.persist_now()?;
        Ok(removed)
    }

    pub fn update<F, R>(&self, id: &str, f: F) -> anyhow::Result<Option<R>>
    where
        F: FnOnce(&mut Metadata) -> (R, bool),
    {
        let (result, dirty) = {
            let mut g = self.inner.lock().unwrap();
            match g.get_mut(id) {
                Some(m) => {
                    let (r, dirty) = f(m);
                    (Some(r), dirty)
                }
                None => (None, false),
            }
        };
        if dirty {
            self.persist_now()?;
        }
        Ok(result)
    }
}

pub async fn persist_loop(store: StateStore, debounce_ms: u64) {
    loop {
        store.dirty.notified().await;
        if debounce_ms > 0 {
            tokio::time::sleep(Duration::from_millis(debounce_ms)).await;
        }
        let this = store.clone();
        match tokio::task::spawn_blocking(move || this.persist_now()).await {
            Ok(Ok(())) => {}
            Ok(Err(e)) => tracing::warn!(error = %e, "state flush failed"),
            Err(e) => tracing::warn!(error = %e, "state flush task panicked"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    fn meta(id: &str, last_access: u64) -> Metadata {
        Metadata {
            id: id.into(),
            name: format!("t-{id}"),
            path: format!("/lib/{id}"),
            size: 10,
            completed_at: Some(last_access),
            last_access,
            state: TorrentState::Seeding,
            error: None,
            active_path: None,
            added_at: 0,
            account_id: None,
            billed_credits: None,
            billed_at: None,
            refunded_at: None,
            billing_error: None,
        }
    }

    #[test]
    fn claim_refuses_a_running_fetch_and_one_owed_a_refund() {
        let dir = tempdir().unwrap();
        let s = StateStore::load(dir.path().join("s.json")).unwrap();
        let leech = Metadata {
            state: TorrentState::Leeching,
            ..meta("a", 1)
        };
        assert_eq!(s.claim(leech.clone()).unwrap(), Claim::Claimed);
        assert_eq!(s.claim(leech.clone()).unwrap(), Claim::Active);

        s.update("a", |m| {
            m.state = TorrentState::Failed;
            m.account_id = Some("acct-1".into());
            m.billed_credits = Some(4);
            m.billed_at = Some(2);
            ((), true)
        })
        .unwrap();
        assert_eq!(s.claim(leech.clone()).unwrap(), Claim::RefundPending);

        s.update("a", |m| {
            m.refunded_at = Some(3);
            ((), true)
        })
        .unwrap();
        assert_eq!(s.claim(leech).unwrap(), Claim::Claimed);
        assert_eq!(s.get("a").unwrap().billed_at, None);
    }

    #[test]
    fn concurrent_writes_leave_the_newest_state_on_disk() {
        let dir = tempdir().unwrap();
        let p = dir.path().join("s.json");
        let s = StateStore::load(p.clone()).unwrap();
        std::thread::scope(|scope| {
            for t in 0..8 {
                let s = s.clone();
                scope.spawn(move || {
                    for n in 0..10 {
                        s.upsert(meta(&format!("{t}-{n}"), 1)).unwrap();
                    }
                });
            }
        });
        assert_eq!(StateStore::load(p).unwrap().list().len(), 80);
    }

    #[test]
    fn upsert_get_list_roundtrip() {
        let dir = tempdir().unwrap();
        let p = dir.path().join("state.json");
        let s = StateStore::load(p.clone()).unwrap();
        s.upsert(meta("a", 100)).unwrap();
        s.upsert(meta("b", 200)).unwrap();
        assert_eq!(s.get("a").unwrap().last_access, 100);
        assert_eq!(s.list().len(), 2);
    }

    #[test]
    fn persists_and_reloads() {
        let dir = tempdir().unwrap();
        let p = dir.path().join("state.json");
        {
            let s = StateStore::load(p.clone()).unwrap();
            s.upsert(meta("a", 100)).unwrap();
        }
        let s2 = StateStore::load(p).unwrap();
        assert_eq!(s2.get("a").unwrap().name, "t-a");
    }

    #[test]
    fn touch_updates_last_access() {
        let dir = tempdir().unwrap();
        let s = StateStore::load(dir.path().join("state.json")).unwrap();
        s.upsert(meta("a", 100)).unwrap();
        assert!(s.touch("a", 999).unwrap());
        assert_eq!(s.get("a").unwrap().last_access, 999);
        assert!(!s.touch("missing", 1).unwrap());
    }

    #[test]
    fn touch_defers_disk_write_until_flush() {
        let dir = tempdir().unwrap();
        let p = dir.path().join("state.json");
        let s = StateStore::load(p.clone()).unwrap();
        s.upsert(meta("a", 100)).unwrap();
        s.touch("a", 999).unwrap();
        assert_eq!(s.get("a").unwrap().last_access, 999);
        assert_eq!(
            StateStore::load(p.clone())
                .unwrap()
                .get("a")
                .unwrap()
                .last_access,
            100,
            "touch must not hit disk inline"
        );
        s.flush().unwrap();
        assert_eq!(
            StateStore::load(p).unwrap().get("a").unwrap().last_access,
            999,
            "flush persists coalesced touches"
        );
    }

    #[test]
    fn upsert_and_remove_persist_synchronously() {
        let dir = tempdir().unwrap();
        let p = dir.path().join("state.json");
        let s = StateStore::load(p.clone()).unwrap();
        s.upsert(meta("a", 1)).unwrap();
        assert!(StateStore::load(p.clone()).unwrap().get("a").is_some());
        s.remove("a").unwrap();
        assert!(StateStore::load(p).unwrap().get("a").is_none());
    }

    #[test]
    fn remove_returns_and_deletes() {
        let dir = tempdir().unwrap();
        let s = StateStore::load(dir.path().join("state.json")).unwrap();
        s.upsert(meta("a", 100)).unwrap();
        assert_eq!(s.remove("a").unwrap().unwrap().id, "a");
        assert!(s.get("a").is_none());
    }

    #[test]
    fn update_mutates_in_place_and_preserves_other_fields() {
        let dir = tempdir().unwrap();
        let s = StateStore::load(dir.path().join("s.json")).unwrap();
        s.upsert(meta("a", 100)).unwrap();
        let got = s
            .update("a", |m| {
                m.size = 77;
                (m.last_access, true)
            })
            .unwrap();
        assert_eq!(got, Some(100));
        let m = s.get("a").unwrap();
        assert_eq!(m.size, 77);
        assert_eq!(m.last_access, 100);
        assert!(s.update("missing", |_m| ((), true)).unwrap().is_none());
    }

    #[test]
    fn a_state_file_from_an_older_release_loads() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("state.json");
        let old = r#"{"1":{"id":"1","name":"m","path":"/lib/m","size":3,"completed_at":10,"last_access":10,"state":"Seeding","transcode":"Ready","transcode_path":"/x","hls":"Live","hls_dir":null}}"#;
        std::fs::write(&p, old).unwrap();
        assert_eq!(StateStore::load(p).unwrap().get("1").unwrap().size, 3);
    }

    #[test]
    fn active_path_roundtrips_and_defaults_none_on_legacy() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("state.json");
        let legacy = r#"{"1":{"id":"1","name":"m","path":"/lib/m","size":3,"completed_at":10,"last_access":10,"state":"Seeding"}}"#;
        std::fs::write(&p, legacy).unwrap();
        assert!(
            StateStore::load(p.clone())
                .unwrap()
                .get("1")
                .unwrap()
                .active_path
                .is_none()
        );
        let s = StateStore::load(p.clone()).unwrap();
        s.update("1", |m| {
            m.active_path = Some("/data/active/abc".into());
            ((), true)
        })
        .unwrap();
        assert_eq!(
            StateStore::load(p)
                .unwrap()
                .get("1")
                .unwrap()
                .active_path
                .as_deref(),
            Some("/data/active/abc")
        );
    }
}
