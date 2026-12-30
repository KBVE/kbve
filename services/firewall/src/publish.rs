//! Watches `firewall.state.version` and writes each new snapshot to Valkey.

use std::sync::Arc;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use jedi::state::kv::KvCache;
use jedi::state::pg::PgCluster;
use tracing::{info, warn};

use crate::snapshot;

const POLL: Duration = Duration::from_secs(5);
/// One attempt, so a hung connection cannot stall the loop.
const ATTEMPT: Duration = Duration::from_secs(30);
/// Written again this often unchanged, so a flushed Valkey is refilled.
const REASSERT: Duration = Duration::from_secs(60);
/// Not ready once the last write is older than this.
pub const STALE: Duration = Duration::from_secs(180);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stage {
    Db,
    Build,
    Valkey,
}

impl Stage {
    pub const ALL: [Stage; 3] = [Stage::Db, Stage::Build, Stage::Valkey];

    pub fn name(self) -> &'static str {
        match self {
            Stage::Db => "db",
            Stage::Build => "build",
            Stage::Valkey => "valkey",
        }
    }
}

#[derive(Default)]
pub struct Status {
    pub version: Option<u64>,
    pub written: Option<Instant>,
    pub words: usize,
    pub bans: usize,
    pub limits: usize,
    pub failures: [u64; 3],
    /// The last failure, logged once until it changes.
    pub error: Option<String>,
}

#[derive(Default)]
pub struct Publisher {
    pub status: Mutex<Status>,
}

impl Publisher {
    pub fn status(&self) -> std::sync::MutexGuard<'_, Status> {
        self.status.lock().unwrap_or_else(|p| p.into_inner())
    }

    pub fn ready(&self) -> bool {
        self.status().written.is_some_and(|t| t.elapsed() < STALE)
    }

    fn fail(&self, stage: Stage, error: String) {
        let mut s = self.status();
        s.failures[stage as usize] += 1;
        if s.error.as_deref() != Some(error.as_str()) {
            warn!(stage = stage.name(), %error, "firewall snapshot not published");
            s.error = Some(error);
        }
    }

    pub async fn run(self: Arc<Self>, db: Arc<PgCluster>, kv: Arc<KvCache>) {
        loop {
            if tokio::time::timeout(ATTEMPT, self.tick(&db, &kv))
                .await
                .is_err()
            {
                self.fail(Stage::Db, format!("attempt took over {ATTEMPT:?}"));
            }
            tokio::time::sleep(POLL).await;
        }
    }

    async fn tick(&self, db: &PgCluster, kv: &KvCache) {
        let mut conn = match db.write().await {
            Ok(c) => c,
            Err(e) => return self.fail(Stage::Db, e.to_string()),
        };
        let version = match snapshot::version(&conn).await {
            Ok(v) => u64::try_from(v).unwrap_or(0),
            Err(e) => return self.fail(Stage::Db, e.to_string()),
        };
        let due = {
            let s = self.status();
            if s.version.is_some_and(|v| version < v) {
                warn!(
                    version,
                    held = s.version,
                    "firewall version went back; readers keep the newer one until they restart"
                );
            }
            s.version != Some(version) || s.written.is_none_or(|t| t.elapsed() >= REASSERT)
        };
        if !due {
            return;
        }
        let rows = match snapshot::read(&mut conn).await {
            Ok(r) => r,
            Err(e) => return self.fail(Stage::Db, e.to_string()),
        };
        drop(conn);
        let snap = match snapshot::build(rows) {
            Ok(s) => s,
            Err(e) => return self.fail(Stage::Build, e.to_string()),
        };
        if kv
            .kv_set_str(shieldwall::SNAPSHOT_KEY, &shieldwall::encode(&snap))
            .await
            .is_none()
        {
            return self.fail(Stage::Valkey, "valkey unavailable".into());
        }
        let mut s = self.status();
        if s.version != Some(snap.version) || s.error.is_some() {
            info!(
                version = snap.version,
                words = snap.words.len(),
                bans = snap.bans.len(),
                limits = snap.limits.len(),
                "firewall snapshot published"
            );
        }
        s.version = Some(snap.version);
        s.written = Some(Instant::now());
        s.words = snap.words.len();
        s.bans = snap.bans.len();
        s.limits = snap.limits.len();
        s.error = None;
    }
}
