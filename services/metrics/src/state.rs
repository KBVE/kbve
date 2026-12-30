use std::hash::{Hash, Hasher};
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::time::{Duration, Instant};

use ahash::AHashMap;
use jedi::entity::error::JediError;
use jedi::state::sidecar::ClickHouseConfig;
use parking_lot::Mutex;
use tokio::sync::{mpsc, oneshot};
use tokio::task::JoinHandle;
use tokio::time::MissedTickBehavior;

use crate::auth::StaffAuth;
use crate::config::Config;
use crate::queue::{Row, RowSender};

const LIMITER_SHARDS: usize = 32;
const WINDOW: Duration = Duration::from_secs(60);

/// A batch is inserted once it reaches this, however few rows it is: the insert copies it twice.
const FLUSH_BYTES: usize = 4 * 1024 * 1024;

/// ClickHouse error codes that pass by themselves: overload, a table read-only until Keeper is
/// back, a replica or server on its way down or up.
const TRANSIENT_CODES: [u32; 19] = [
    159, // TIMEOUT_EXCEEDED
    198, // DNS_ERROR
    202, // TOO_MANY_SIMULTANEOUS_QUERIES
    209, // SOCKET_TIMEOUT
    210, // NETWORK_ERROR
    225, // NO_ZOOKEEPER
    236, // ABORTED
    241, // MEMORY_LIMIT_EXCEEDED
    242, // TABLE_IS_READ_ONLY
    243, // NOT_ENOUGH_SPACE
    252, // TOO_MANY_PARTS
    279, // ALL_CONNECTION_TRIES_FAILED
    285, // TOO_FEW_LIVE_REPLICAS
    286, // UNSATISFIED_QUORUM_FOR_PREVIOUS_WRITE
    319, // UNKNOWN_STATUS_OF_INSERT
    394, // QUERY_WAS_CANCELLED
    439, // CANNOT_SCHEDULE_TASK
    745, // SERVER_OVERLOADED
    999, // KEEPER_EXCEPTION
];

/// One queue per destination table. A single shared queue would have worked
/// only until the first table-specific failure: a rejected insert takes its
/// whole batch with it, so mixing lenses in one buffer lets a broken perf
/// sample drop the errors queued beside it.
pub struct Sinks {
    pub errors: RowSender,
    pub perf: RowSender,
    pub events: RowSender,
}

pub struct AppState {
    pub cfg: Config,
    pub ch: ClickHouseConfig,
    pub sinks: Sinks,
    pub auth: Option<StaffAuth>,
    pub started_at: Instant,
    ip_limiter: Sharded,
    project_limiter: Sharded,
    global_count: AtomicU32,
    global_window_ms: AtomicU64,
    /// When the errors table was last seen, as millis since `started_at`; 0 means
    /// not since the last failure. Re-verified rather than latched: the schema
    /// CAN go away -- a dropped database, a restored-from-empty cluster -- and a
    /// latch turns that into the exact failure the check exists to catch, a
    /// service reporting ready while every row it accepts is discarded. The TTL
    /// keeps the steady state at one round trip per `SCHEMA_RECHECK`, not one per
    /// kubelet probe.
    schema_checked_ms: AtomicU64,
    /// Same clock, but kept through an unanswered check and cleared only by a refusal.
    schema_verified_ms: AtomicU64,
}

/// What ClickHouse said when asked about the telemetry tables.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Schema {
    Present,
    /// A table is missing, or this user may not read it.
    Refused,
    /// No usable answer: it is restarting, unreachable, stalled or overloaded.
    Unanswered,
}

/// How a ClickHouse call failed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Failure {
    /// The same request would be refused again.
    Refused,
    /// It, or a proxy in front of it, answered with an error that should pass.
    Transient,
    Unanswered,
}

/// jedi folds an error reply and no reply into one variant, so its wording is all that tells them
/// apart; the stub tests pin it. ClickHouse opens its own errors with `Code: N.`, a proxy does not.
fn failure(error: &JediError) -> Failure {
    let text = error.to_string();
    let Some((_, reply)) = text
        .split_once("ClickHouse query failed: ")
        .or_else(|| text.split_once("ClickHouse insert failed: "))
    else {
        return Failure::Unanswered;
    };
    let code = reply.trim_start().strip_prefix("Code: ").and_then(|rest| {
        let digits = rest.split(|c: char| !c.is_ascii_digit()).next()?;
        digits.parse::<u32>().ok()
    });
    match code {
        Some(code) if !TRANSIENT_CODES.contains(&code) => Failure::Refused,
        _ => Failure::Transient,
    }
}

/// Whether ClickHouse said no in a way that waiting will not change.
pub fn refused(error: &JediError) -> bool {
    failure(error) == Failure::Refused
}

struct Bucket {
    count: u32,
    window_start: Instant,
}

/// Fixed-window rate limiter split across `LIMITER_SHARDS` independently-locked
/// maps. Under concurrent ingest, requests hash to different shards instead of
/// all serializing on one global mutex.
struct Sharded {
    shards: [Mutex<AHashMap<String, Bucket>>; LIMITER_SHARDS],
}

impl Sharded {
    fn new() -> Self {
        Self {
            shards: std::array::from_fn(|_| Mutex::new(AHashMap::new())),
        }
    }

    fn check(&self, key: &str, limit: u32) -> bool {
        if limit == 0 {
            return true;
        }
        let now = Instant::now();
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        key.hash(&mut hasher);
        let shard = &self.shards[(hasher.finish() as usize) % LIMITER_SHARDS];

        let mut map = shard.lock();
        if map.len() > 4096 {
            map.retain(|_, b| now.duration_since(b.window_start) < WINDOW);
        }
        // Fast path: existing key needs no allocation.
        if let Some(b) = map.get_mut(key) {
            if now.duration_since(b.window_start) >= WINDOW {
                b.count = 0;
                b.window_start = now;
            }
            b.count += 1;
            return b.count <= limit;
        }
        map.insert(
            key.to_string(),
            Bucket {
                count: 1,
                window_start: now,
            },
        );
        1 <= limit
    }
}

impl AppState {
    pub fn new(cfg: Config, ch: ClickHouseConfig, sinks: Sinks, auth: Option<StaffAuth>) -> Self {
        Self {
            cfg,
            ch,
            sinks,
            auth,
            started_at: Instant::now(),
            ip_limiter: Sharded::new(),
            project_limiter: Sharded::new(),
            global_count: AtomicU32::new(0),
            global_window_ms: AtomicU64::new(0),
            schema_checked_ms: AtomicU64::new(0),
            schema_verified_ms: AtomicU64::new(0),
        }
    }

    /// Whether every table ingest writes to actually exists.
    ///
    /// `SELECT 1` passes against a ClickHouse with no telemetry schema at all,
    /// which is how a wedged setup job stayed invisible: ingest answered 202,
    /// the flusher failed asynchronously and dropped every row, and the only
    /// complaint was a 502 on a dashboard nobody had open. This asks the
    /// question the probe was supposed to be asking.
    ///
    /// The answer is cached for `METRICS_SCHEMA_RECHECK_MS` and then asked again, so a
    /// cluster that loses its schema after this service started is noticed
    /// within that window instead of never.
    pub async fn schema(&self) -> Schema {
        let now_ms = self.started_at.elapsed().as_millis() as u64 + 1;
        let last = self.schema_checked_ms.load(Ordering::Relaxed);
        if last != 0 && now_ms.saturating_sub(last) < self.cfg.schema_recheck_ms {
            return Schema::Present;
        }
        // LIMIT 0 so this stays a metadata check rather than reading rows. All
        // three lenses are checked: a half-applied schema is the case where the
        // service accepts one kind of event and silently discards another.
        for table in [
            &self.cfg.errors_table,
            &self.cfg.perf_table,
            &self.cfg.events_table,
        ] {
            let sql = format!("SELECT 1 FROM {table} LIMIT 0");
            if let Err(error) = self.ch.execute_select(&sql).await {
                self.schema_checked_ms.store(0, Ordering::Relaxed);
                if refused(&error) {
                    self.schema_verified_ms.store(0, Ordering::Relaxed);
                    return Schema::Refused;
                }
                return Schema::Unanswered;
            }
        }
        self.schema_checked_ms.store(now_ms, Ordering::Relaxed);
        self.schema_verified_ms.store(now_ms, Ordering::Relaxed);
        Schema::Present
    }

    /// Whether the schema was seen recently enough to keep taking rows while ClickHouse is silent;
    /// the flushers hold them meanwhile.
    pub fn within_outage_grace(&self) -> bool {
        let last = self.schema_verified_ms.load(Ordering::Relaxed);
        let now_ms = self.started_at.elapsed().as_millis() as u64 + 1;
        last != 0 && now_ms.saturating_sub(last) < self.cfg.outage_grace_ms
    }

    /// Per-client-IP request cap.
    pub fn allow_ip(&self, ip: &str) -> bool {
        self.ip_limiter.check(ip, self.cfg.rate_limit_per_min)
    }

    /// Per-project event cap (separate shard map; no key allocation on hits).
    pub fn allow_project(&self, project: &str) -> bool {
        self.project_limiter
            .check(project, self.cfg.project_rate_limit_per_min)
    }

    /// Global ingest ceiling — a single lock-free fixed-window counter so the
    /// hottest check on every request never takes a lock.
    pub fn allow_global(&self) -> bool {
        let limit = self.cfg.global_rate_limit_per_min;
        if limit == 0 {
            return true;
        }
        let now_ms = self.started_at.elapsed().as_millis() as u64;
        let start = self.global_window_ms.load(Ordering::Relaxed);
        if now_ms.saturating_sub(start) >= WINDOW.as_millis() as u64
            && self
                .global_window_ms
                .compare_exchange(start, now_ms, Ordering::Relaxed, Ordering::Relaxed)
                .is_ok()
        {
            self.global_count.store(0, Ordering::Relaxed);
        }
        // fetch_add returns the prior value; prior + 1 <= limit  ==  prior < limit.
        self.global_count.fetch_add(1, Ordering::Relaxed) < limit
    }
}

/// One flusher per table. `table` is passed rather than read off the config so
/// the three instances differ only in the queue they drain and the table they
/// write, with no branch inside the loop.
pub fn spawn_flusher(
    state: Arc<AppState>,
    mut rx: mpsc::Receiver<Row>,
    table: String,
    mut shutdown: oneshot::Receiver<()>,
) -> JoinHandle<()> {
    let mut batch = Batch::new(state.clone(), table);
    let interval = Duration::from_millis(state.cfg.flush_interval_ms);
    tokio::spawn(async move {
        let mut tick = tokio::time::interval(interval);
        // The default replays every tick missed during a stall, one tiny insert each.
        tick.set_missed_tick_behavior(MissedTickBehavior::Delay);
        loop {
            tokio::select! {
                biased;
                _ = &mut shutdown => break,
                // A full batch is one ClickHouse has not taken yet: rows wait in the bounded queue.
                msg = rx.recv(), if !batch.is_full() => {
                    let Some(row) = msg else { break };
                    batch.push(row);
                    if batch.is_full() {
                        batch.flush().await;
                    }
                }
                _ = tick.tick() => batch.flush().await,
            }
        }
        batch.finish(rx).await;
    })
}

/// The rows a flusher has taken off its queue and ClickHouse has not taken yet.
struct Batch {
    state: Arc<AppState>,
    table: String,
    max_rows: usize,
    timeout: Duration,
    max_retries: u32,
    /// How long one batch may be answered with transient errors before it is dropped.
    max_stuck: Duration,
    final_flush: Duration,
    stuck_since: Option<Instant>,
    rows: Vec<Row>,
    bytes: usize,
}

impl Batch {
    fn new(state: Arc<AppState>, table: String) -> Self {
        let cfg = &state.cfg;
        Self {
            table,
            max_rows: cfg.flush_rows,
            timeout: Duration::from_millis(cfg.insert_timeout_ms),
            max_retries: cfg.insert_max_retries,
            max_stuck: Duration::from_millis(cfg.outage_grace_ms),
            final_flush: Duration::from_millis(cfg.final_flush_ms),
            stuck_since: None,
            rows: Vec::with_capacity(cfg.flush_rows),
            bytes: 0,
            state,
        }
    }

    fn is_full(&self) -> bool {
        self.rows.len() >= self.max_rows || self.bytes >= FLUSH_BYTES
    }

    fn push(&mut self, row: Row) {
        self.bytes += row.len() + 1;
        self.rows.push(row);
    }

    fn clear(&mut self) {
        self.rows.clear();
        self.bytes = 0;
        self.stuck_since = None;
    }

    /// Insert with a per-attempt timeout and bounded retries. Rows ClickHouse refuses are dropped,
    /// since they would be refused again; otherwise they stay for the next flush.
    async fn flush(&mut self) {
        if self.rows.is_empty() {
            return;
        }
        let n = self.rows.len();
        // Rows arrive pre-serialized; the flusher only concatenates the
        // JSONEachRow body (single allocation), never re-walks a Value.
        let mut body = String::with_capacity(self.bytes);
        for row in &self.rows {
            if !body.is_empty() {
                body.push('\n');
            }
            body.push_str(row);
        }
        let mut attempt = 0u32;
        let result = loop {
            let insert = self.state.ch.execute_insert_raw(&self.table, &body);
            let result = tokio::time::timeout(self.timeout, insert).await;
            if let Ok(Ok(())) = result {
                tracing::debug!(rows = n, "flushed telemetry rows");
                metrics::counter!("metrics_flush_rows_total").increment(n as u64);
                self.clear();
                return;
            }
            if attempt >= self.max_retries {
                break result;
            }
            attempt += 1;
            tokio::time::sleep(Duration::from_millis(250 * attempt as u64)).await;
        };
        metrics::counter!("metrics_flush_failures_total").increment(1);
        let (kind, error) = match result {
            Ok(Err(error)) => (failure(&error), error.to_string()),
            _ => (
                Failure::Unanswered,
                format!("no answer in {}ms", self.timeout.as_millis()),
            ),
        };
        let stuck = match kind {
            Failure::Refused => true,
            Failure::Transient => {
                self.stuck_since.get_or_insert_with(Instant::now).elapsed() >= self.max_stuck
            }
            // An outage says nothing about this batch, so it gets its full time once it is over.
            Failure::Unanswered => {
                self.stuck_since = None;
                false
            }
        };
        if stuck {
            metrics::counter!("metrics_flush_dropped_rows_total").increment(n as u64);
            tracing::error!(%error, ?kind, rows = n, attempts = attempt + 1, "clickhouse will not take the insert; dropping rows");
            self.clear();
        } else {
            tracing::warn!(%error, ?kind, rows = n, attempts = attempt + 1, "clickhouse insert failed; holding rows");
        }
    }

    /// Delivers what it can before exit, and counts the rest.
    async fn finish(mut self, mut rx: mpsc::Receiver<Row>) {
        rx.close();
        let _ = tokio::time::timeout(self.final_flush, async {
            loop {
                while !self.is_full() {
                    let Ok(row) = rx.try_recv() else { break };
                    self.push(row);
                }
                self.flush().await;
                if !self.rows.is_empty() || rx.is_empty() {
                    break;
                }
            }
        })
        .await;
        let unsent = self.rows.len() + rx.len();
        if unsent > 0 {
            metrics::counter!("metrics_flush_dropped_rows_total").increment(unsent as u64);
            tracing::error!(
                table = self.table,
                rows = unsent,
                "rows undelivered at shutdown; dropping them"
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::queue::queue;

    /// A ClickHouse that cannot be reached, so a query can only fail. Port 1 is
    /// unroutable rather than merely closed, which keeps the test off the network
    /// stack's slow path.
    fn unreachable_state() -> AppState {
        let (errors, _e) = queue(8, 1024);
        let (perf, _p) = queue(8, 1024);
        let (events, _v) = queue(8, 1024);
        AppState::new(
            Config::from_env(),
            ClickHouseConfig {
                url: "http://127.0.0.1:1".to_string(),
                user: "test".to_string(),
                password: String::new(),
                database: "telemetry".to_string(),
            },
            Sinks {
                errors,
                perf,
                events,
            },
            None,
        )
    }

    #[tokio::test]
    async fn a_missing_errors_table_is_not_ready() {
        let app = unreachable_state();
        assert!(
            app.schema().await != Schema::Present,
            "a database the service cannot even query must not read as ready"
        );
        assert!(
            app.schema_checked_ms.load(Ordering::Relaxed) == 0,
            "a failed check must not record a success, or it would be trusted for the whole TTL"
        );
    }

    #[tokio::test]
    async fn a_recent_success_is_reused_without_a_round_trip() {
        // Standing in for a successful probe a moment ago. Within the TTL the
        // answer is returned without touching ClickHouse — the server here is
        // unreachable, so a re-query could only answer false.
        let app = unreachable_state();
        app.schema_checked_ms.store(
            app.started_at.elapsed().as_millis() as u64 + 1,
            Ordering::Relaxed,
        );
        assert_eq!(app.schema().await, Schema::Present);
    }

    #[tokio::test]
    async fn a_stale_success_is_checked_again() {
        // The case a latch got wrong: the table was there when the service
        // started and is not there now (dropped database, cluster restored from
        // empty). Past the TTL the check has to ask again and get the new answer,
        // or the service reports ready while discarding every row it accepts.
        let mut app = unreachable_state();
        // A zero window makes every stored success immediately stale, which is
        // the same code path a real 30s-old success takes without the test
        // having to wait 30 seconds for it.
        app.cfg.schema_recheck_ms = 0;
        app.schema_checked_ms.store(
            app.started_at.elapsed().as_millis() as u64 + 1,
            Ordering::Relaxed,
        );
        assert!(
            app.schema().await != Schema::Present,
            "a success older than the TTL must be re-verified, not trusted forever"
        );
    }

    /// Answers every request with `status`, and keeps the bodies it accepted.
    async fn clickhouse_answering(
        listener: tokio::net::TcpListener,
        status: axum::http::StatusCode,
        reply: &'static str,
    ) -> Arc<Mutex<Vec<String>>> {
        let taken = Arc::new(Mutex::new(Vec::new()));
        let kept = taken.clone();
        let app = axum::Router::new().fallback(move |body: String| {
            let kept = kept.clone();
            async move {
                if status.is_success() {
                    kept.lock().push(body);
                }
                (status, reply)
            }
        });
        tokio::spawn(async move {
            let _ = axum::serve(listener, app).await;
        });
        taken
    }

    fn clickhouse_at(addr: std::net::SocketAddr) -> ClickHouseConfig {
        ClickHouseConfig {
            url: format!("http://{addr}"),
            user: "test".to_string(),
            password: String::new(),
            database: "telemetry".to_string(),
        }
    }

    #[tokio::test]
    async fn rows_sent_while_clickhouse_restarts_arrive_once_it_is_back() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        drop(listener);
        let (tx, rx) = queue(8, 1024);
        let mut app = unreachable_state();
        app.ch = clickhouse_at(addr);
        app.cfg.flush_rows = 2;
        app.cfg.flush_interval_ms = 20;
        app.cfg.insert_max_retries = 0;
        let (_stop, stopped) = oneshot::channel();
        let flusher = spawn_flusher(Arc::new(app), rx, "errors".to_string(), stopped);
        for row in ["a", "b", "c", "d", "e"] {
            assert!(tx.try_send(row.to_string()));
        }
        tokio::time::sleep(Duration::from_millis(200)).await;

        let listener = tokio::net::TcpListener::bind(addr).await.unwrap();
        let taken = clickhouse_answering(listener, axum::http::StatusCode::OK, "").await;
        drop(tx);
        tokio::time::timeout(Duration::from_secs(10), flusher)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(taken.lock().join("\n"), "a\nb\nc\nd\ne");
    }

    /// One row in a batch bound for a ClickHouse that always answers with this error.
    async fn batch_against(
        status: axum::http::StatusCode,
        reply: &'static str,
        max_stuck_ms: u64,
    ) -> Batch {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let ch = clickhouse_at(listener.local_addr().unwrap());
        clickhouse_answering(listener, status, reply).await;
        let mut app = unreachable_state();
        app.ch = ch;
        app.cfg.insert_max_retries = 0;
        app.cfg.outage_grace_ms = max_stuck_ms;
        let mut batch = Batch::new(Arc::new(app), "errors".to_string());
        batch.push(row("row"));
        batch
    }

    fn row(line: &str) -> Row {
        let (tx, mut rx) = queue(1, 1024);
        assert!(tx.try_send(line.to_string()));
        rx.try_recv().unwrap()
    }

    #[tokio::test]
    async fn rows_clickhouse_refuses_are_not_held() {
        for (status, reply) in [
            (400, "Code: 27. DB::Exception: Cannot parse input"),
            (404, "Code: 60. DB::Exception: Unknown table"),
            (404, "Code: 81. DB::Exception: Database does not exist"),
            (403, "Code: 516. DB::Exception: Authentication failed"),
        ] {
            let status = axum::http::StatusCode::from_u16(status).unwrap();
            let mut batch = batch_against(status, reply, 60_000).await;
            batch.flush().await;
            assert!(
                batch.rows.is_empty(),
                "a refused row would block every row behind it: {reply}"
            );
        }
    }

    #[tokio::test]
    async fn rows_met_with_a_passing_error_are_held() {
        for (status, reply) in [
            (502, "<html>502 Bad Gateway</html>"),
            (503, "no healthy upstream"),
            (504, ""),
            (500, "Code: 241. DB::Exception: Memory limit exceeded"),
            (500, "Code: 242. DB::Exception: Table is in readonly mode"),
            (500, "Code: 252. DB::Exception: Too many parts"),
        ] {
            let status = axum::http::StatusCode::from_u16(status).unwrap();
            let mut batch = batch_against(status, reply, 60_000).await;
            batch.flush().await;
            assert_eq!(batch.rows.len(), 1, "{status} {reply}");
        }
    }

    #[tokio::test]
    async fn a_batch_that_only_ever_meets_passing_errors_is_dropped_in_the_end() {
        let status = axum::http::StatusCode::INTERNAL_SERVER_ERROR;
        let reply = "Code: 241. DB::Exception: Memory limit exceeded";
        let mut batch = batch_against(status, reply, 200).await;
        batch.flush().await;
        assert_eq!(batch.rows.len(), 1);

        // An outage in between starts its time again.
        tokio::time::sleep(Duration::from_millis(250)).await;
        let answering = std::mem::replace(&mut batch.state, Arc::new(unreachable_state()));
        batch.flush().await;
        batch.state = answering;
        batch.flush().await;
        assert_eq!(batch.rows.len(), 1);

        tokio::time::sleep(Duration::from_millis(250)).await;
        batch.flush().await;
        assert!(batch.rows.is_empty(), "it would block the queue forever");
    }

    #[test]
    fn a_batch_is_full_by_bytes_as_well_as_by_rows() {
        let mut batch = Batch::new(Arc::new(unreachable_state()), "errors".to_string());
        let (tx, mut rx) = queue(1, FLUSH_BYTES);
        assert!(tx.try_send("x".repeat(FLUSH_BYTES)));
        batch.push(rx.try_recv().unwrap());
        assert!(batch.is_full());
        batch.clear();
        assert!(!batch.is_full());
    }

    /// Takes requests and never answers.
    async fn silent_clickhouse() -> ClickHouseConfig {
        let app = axum::Router::new().fallback(|| async {
            std::future::pending::<()>().await;
        });
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let ch = clickhouse_at(listener.local_addr().unwrap());
        tokio::spawn(async move {
            let _ = axum::serve(listener, app).await;
        });
        ch
    }

    #[tokio::test]
    async fn exit_does_not_wait_out_a_silent_clickhouse() {
        let (tx, rx) = queue(8, 1024);
        assert!(tx.try_send("a".to_string()));
        let mut app = unreachable_state();
        app.ch = silent_clickhouse().await;
        app.cfg.insert_timeout_ms = 60_000;
        app.cfg.flush_interval_ms = 60_000;
        app.cfg.final_flush_ms = 200;
        let (stop, stopped) = oneshot::channel();
        // Sent first, so only a flusher that looks at shutdown first skips the insert that hangs.
        stop.send(()).unwrap();
        let flusher = spawn_flusher(Arc::new(app), rx, "errors".to_string(), stopped);
        tokio::time::timeout(Duration::from_secs(5), flusher)
            .await
            .expect("the pod is killed at 30s, before the rows are counted")
            .unwrap();
    }

    #[tokio::test]
    async fn a_stall_is_not_followed_by_a_burst_of_tiny_inserts() {
        const STALL: Duration = Duration::from_millis(1_500);
        let inserts = Arc::new(AtomicU32::new(0));
        let count = inserts.clone();
        let app = axum::Router::new().fallback(move || {
            let first = count.fetch_add(1, Ordering::Relaxed) == 0;
            tokio::time::sleep(if first {
                STALL
            } else {
                Duration::from_millis(20)
            })
        });
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let mut state = unreachable_state();
        state.ch = clickhouse_at(listener.local_addr().unwrap());
        state.cfg.flush_interval_ms = 300;
        state.cfg.flush_rows = 100_000;
        tokio::spawn(async move {
            let _ = axum::serve(listener, app).await;
        });
        let (tx, rx) = queue(8192, 1 << 20);
        let (_stop, stopped) = oneshot::channel();
        let _flusher = spawn_flusher(Arc::new(state), rx, "errors".to_string(), stopped);
        // Rows have to keep coming: a missed tick that finds nothing to send costs nothing.
        let started = Instant::now();
        while started.elapsed() < STALL + Duration::from_millis(200) {
            assert!(tx.try_send("row".to_string()));
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        let inserts = inserts.load(Ordering::Relaxed);
        assert!((2..=3).contains(&inserts), "{inserts} inserts");
    }

    #[test]
    fn sharded_limiter_enforces_and_isolates_keys() {
        let s = Sharded::new();
        assert!(s.check("k", 2));
        assert!(s.check("k", 2));
        assert!(!s.check("k", 2)); // third over a limit of 2
        assert!(s.check("other", 2)); // independent key unaffected
        assert!(s.check("k", 0)); // limit 0 disables the check
    }
}
