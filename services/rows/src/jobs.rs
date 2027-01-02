use crate::repo::InstanceRepo;
use crate::service::OWSService;
use sqlx::Connection;
use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicI64, Ordering};
use std::time::Duration;
use tracing::{error, info, warn};

pub fn spawn_all(svc: Arc<OWSService>) {
    let reaper = &svc.state().config.reaper;
    if reaper.enabled {
        warn!(
            never_reported = reaper.never_reported,
            boot_grace_secs = reaper.boot_grace_secs,
            stale_secs = reaper.stale_secs,
            "Empty-server reaper ENABLED — it will deallocate empty GameServers"
        );
    }
    if reaper.never_reported {
        warn!(
            "ROWS_REAP_NEVER_REPORTED is ON — never-reported instances are reap-eligible past boot grace; \
             confirm UE heartbeats are live in this env or populated servers will be torn down"
        );
    }
    if reaper.stale_secs > 0 {
        warn!(
            stale_secs = reaper.stale_secs,
            "ROWS_EMPTY_REAP_STALE_SECS is ON — populated instances with a stale heartbeat are \
             reap-eligible; a global heartbeat outage would make live servers look stale"
        );
    }

    {
        let svc = svc.clone();
        tokio::spawn(async move {
            match InstanceRepo(&svc.state().db)
                .check_drainable_index_valid()
                .await
            {
                Ok(Some(false)) => warn!(
                    "idx_mapinstances_drainable is INVALID (failed CONCURRENTLY build) — \
                     drainable scans are seq-scanning; DROP INDEX and re-create CONCURRENTLY"
                ),
                Ok(_) => {}
                Err(e) => warn!(error = %e, "failed to check idx_mapinstances_drainable validity"),
            }
        });
    }

    tokio::spawn(zone_health_monitor(svc.clone()));
    tokio::spawn(stale_zone_cleanup(svc.clone()));
    tokio::spawn(empty_server_reaper(svc.clone()));
    tokio::spawn(fleet_restart_reconcile(svc.clone()));
    tokio::spawn(deploy_state_refresh(svc.clone()));
    tokio::spawn(spinup_lock_expiry(svc.clone()));
    tokio::spawn(session_cache_sweep(svc));
}

/// Keeps `AppState.deploy_state_cache` fresh so `/health` never touches the DB — `/health` is the
/// liveness-probe path (timeoutSeconds: 3, failureThreshold: 3): a synchronous read there would
/// turn any Postgres latency spike into a kubelet restart storm (this cluster has documented
/// storage-contention incidents). First refresh runs immediately so the snapshot is populated as
/// soon as the pod is up; a refresh error keeps the last-known snapshot (stale beats a probe kill).
async fn deploy_state_refresh(svc: Arc<OWSService>) {
    let mut interval = tokio::time::interval(Duration::from_secs(30));
    loop {
        interval.tick().await;
        let guid = svc.state().config.customer_guid;
        match InstanceRepo(&svc.state().db).get_deploy_state(guid).await {
            Ok(snapshot) => {
                *svc.state().deploy_state_cache.write().unwrap() = snapshot;
            }
            Err(e) => {
                warn!(error = %e, "deploy_state refresh failed — keeping last snapshot");
            }
        }
    }
}

async fn zone_health_monitor(svc: Arc<OWSService>) {
    let mut interval = tokio::time::interval(Duration::from_secs(30));
    interval.tick().await;

    loop {
        interval.tick().await;

        let tracked = svc.state().zone_servers.len();
        let sessions = svc.state().sessions.len();
        let locks = svc.state().zone_spinup_locks.len();

        let db_ok = sqlx::query("SELECT 1")
            .execute(&svc.state().db)
            .await
            .is_ok();

        if !db_ok {
            error!("Health monitor: database unreachable");
        }

        info!(
            zones_tracked = tracked,
            sessions_cached = sessions,
            spinup_locks = locks,
            db_ok,
            "Health monitor tick"
        );
    }
}

async fn stale_zone_cleanup(svc: Arc<OWSService>) {
    let mut interval = tokio::time::interval(Duration::from_secs(60));
    interval.tick().await;

    loop {
        interval.tick().await;

        let guid = svc.state().config.customer_guid;
        let repo = InstanceRepo(&svc.state().db);

        match repo.remove_characters_from_inactive_instances(guid).await {
            Ok(removed) if removed > 0 => {
                info!(removed, "Cleaned characters from inactive instances");
            }
            Err(e) => warn!(error = %e, "Failed to clean inactive instance characters"),
            _ => {}
        }

        match repo.get_all_inactive_map_instances(guid).await {
            Ok(instances) => {
                for inst in &instances {
                    if let Some((_, gs_name)) =
                        svc.state().zone_servers.remove(&inst.map_instance_id)
                    {
                        if let Some(ref agones) = svc.state().agones {
                            if let Err(e) = agones.deallocate(&gs_name).await {
                                warn!(
                                    gs = %gs_name,
                                    error = %e,
                                    "Failed to deallocate stale GameServer"
                                );
                            } else {
                                info!(gs = %gs_name, zone = inst.map_instance_id, "Deallocated stale GameServer");
                            }
                        }
                    }
                }
            }
            Err(e) => warn!(error = %e, "Failed to query inactive map instances"),
        }
    }
}

/// Max GameServers torn down concurrently per cycle. Each `deallocate` can take up to
/// retries × backoff × 10s; serial teardown of a large batch would overrun the 60s cadence, so
/// fan out with a bound (kept modest to avoid hammering the K8s API / Agones allocator).
///
/// CONNECTION-POOL BUDGET: each concurrent `reap_one` acquires one DB connection for its
/// `status=0` flip, and the cycle additionally holds `lock_conn` out of the pool for its whole
/// duration. So the reaper's peak draw is `1 (lock) + MAX_CONCURRENT_REAPS`. `rows` connects
/// *directly* to the CNPG RW primary (`supabase-cluster-rw:5432`) with a `DB_MAX_CONNECTIONS`-sized
/// sqlx pool (deployment: 20). Keep the invariant `1 + MAX_CONCURRENT_REAPS + hot-path headroom ≤
/// DB_MAX_CONNECTIONS` so a reap batch never starves the player hot path (heartbeats / joins) on
/// `acquire()`. With pool=20 and this value=2 the reaper draws ≤3, leaving ≥17 for the hot path —
/// so even a concurrent join spike can't push total demand past the pool and stall `acquire()`.
/// Raising the pool further to scale teardown belongs to the pooler migration (KBVE #7593) — but see
/// the advisory-lock note in `empty_server_reaper`: the lock MUST stay on a session-capable endpoint
/// (direct RW or the *session*-mode pooler), never the transaction-mode RW pooler.
const MAX_CONCURRENT_REAPS: usize = 2;

/// Rate-limit window (secs) for the stale-empty retention warn. The condition behind it
/// (`empty_fresh_secs < heartbeat_interval`) is a static misconfiguration that persists every
/// 60s cycle, so an unguarded warn would log once a minute indefinitely. Surface it at most
/// hourly. Epoch-seconds of the last emit; `0` = never warned.
const STALE_EMPTY_WARN_INTERVAL_SECS: i64 = 3600;
static LAST_STALE_EMPTY_WARN: AtomicI64 = AtomicI64::new(0);

/// RAII backstop for the session-level advisory lock held during a reap cycle.
///
/// The happy path releases the lock explicitly with `pg_advisory_unlock` and returns the pinned
/// connection to the pool (`disarm`); the unlock-failure path detaches+closes it (`take`). This
/// guard only fires when *neither* runs — e.g. a panic in the loop body between acquiring the lock
/// and reaching the unlock. On drop while still armed it closes the connection on a detached task,
/// ending the backend session so Postgres drops the session lock — instead of returning a
/// still-locked connection to the pool, which would make every later cycle's `pg_try_advisory_lock`
/// return false and silently wedge reaping for this tenant.
struct AdvisoryLockGuard {
    conn: Option<sqlx::pool::PoolConnection<sqlx::Postgres>>,
}

impl AdvisoryLockGuard {
    fn new(conn: sqlx::pool::PoolConnection<sqlx::Postgres>) -> Self {
        Self { conn: Some(conn) }
    }

    /// Borrow the held connection as a `&mut PgConnection` (what sqlx's `Executor` wants) for the
    /// explicit unlock query — `PoolConnection` derefs to the inner `PgConnection`.
    fn conn_mut(&mut self) -> &mut sqlx::PgConnection {
        self.conn
            .as_mut()
            .expect("advisory-lock connection already released")
    }

    /// Disarm after a successful explicit unlock: the lock is already released, so let the
    /// connection return to the pool normally.
    fn disarm(mut self) {
        let _ = self.conn.take();
    }

    /// Disarm and hand back the connection so the caller can detach+close it (unlock-failed path).
    fn take(mut self) -> sqlx::pool::PoolConnection<sqlx::Postgres> {
        self.conn
            .take()
            .expect("advisory-lock connection already released")
    }
}

impl Drop for AdvisoryLockGuard {
    fn drop(&mut self) {
        if let Some(conn) = self.conn.take() {
            warn!(
                "Reaper: advisory lock released via guard — closing connection (cycle did not unlock cleanly)"
            );
            tokio::spawn(async move {
                if let Err(e) = conn.detach().close().await {
                    warn!(error = %e, "Reaper: error closing advisory-lock connection in guard");
                }
            });
        }
    }
}

/// A candidate that `reap_decision` selected and whose GameServer name resolved — ready to tear down.
struct ReapTarget {
    instance_id: i32,
    gs: String,
    reason: crate::agones::reaper::ReapReason,
}

/// Backstop for the server's own `SDK.Shutdown()`. Gated OFF by default (see safety note):
/// the whole loop no-ops unless `reaper.enabled`, the time-based `NeverReported` path is
/// independently gated by `reaper.never_reported`, and the crashed-while-populated `Stale` path
/// by `reaper.stale_secs > 0`.
///
/// Teardown ordering is deallocate-FIRST: only on a successful `deallocate` do we drop the
/// in-memory tracking and flip `status=0`. On a deallocate *failure* we leave the row at
/// `status>0` and tracked, so the next 60s cycle re-evaluates and retries — a transient Agones
/// error can never strand a GameServer. The one exception is an instance with no resolvable
/// GameServer name (legacy/reconcile-miss): there's nothing to deallocate, so it's flipped
/// `status=0` (terminal) with a one-time warn rather than re-warned forever.
///
/// MULTI-REPLICA SAFETY: unlike the spin-up path (which holds a per-zone in-memory lock), the
/// reaper guards each cycle with a tenant-scoped Postgres advisory lock. If rows is ever scaled
/// past one replica, only the lock holder reaps that cycle, so two reapers can never concurrently
/// deallocate the same GameServer. The lock is keyed on the tenant guid so co-tenants sharing the
/// DB don't block each other; it's taken with `pg_try_advisory_lock` (non-blocking) and released
/// at the end of the cycle.
///
/// POOLER CONSTRAINT: the lock belongs to the session, so `DATABASE_URL` must reach Postgres
/// directly or through a session-mode pooler. Behind a transaction-mode one, lock and unlock land
/// on different backends and nothing is guarded. When the unlock fails the connection is closed, as
/// a pooled one would keep the lock.
async fn empty_server_reaper(svc: Arc<OWSService>) {
    let mut interval = tokio::time::interval(Duration::from_secs(60));
    interval.tick().await;

    loop {
        interval.tick().await;

        let env_reaper = svc.state().config.reaper.clone();
        let guid = svc.state().config.customer_guid;

        let reaper = match InstanceRepo(&svc.state().db)
            .get_reaper_config_override(guid)
            .await
        {
            Ok(ov) => env_reaper.merged_with(&ov),
            Err(e) => {
                warn!(error = %e, "Reaper: failed to read per-tenant config override — using env defaults");
                env_reaper
            }
        };
        if !reaper.enabled {
            continue;
        }

        let mut lock_conn = match svc.state().db.acquire().await {
            Ok(c) => c,
            Err(e) => {
                warn!(error = %e, "Reaper: failed to acquire DB connection for advisory lock — skipping cycle");
                continue;
            }
        };
        let locked = match sqlx::query_scalar::<_, bool>(
            "SELECT pg_try_advisory_lock(hashtext('rows-empty-reaper'), hashtext($1))",
        )
        .bind(guid.to_string())
        .fetch_one(&mut *lock_conn)
        .await
        {
            Ok(v) => v,
            Err(e) => {
                warn!(error = %e, "Reaper: advisory-lock query failed — skipping cycle");
                continue;
            }
        };
        if !locked {
            continue;
        }

        let mut lock_guard = AdvisoryLockGuard::new(lock_conn);

        if let Err(e) = tokio::spawn(run_reap_cycle(svc.clone(), guid, reaper.clone())).await {
            error!(error = %e, "Reaper: reap cycle panicked — releasing lock, loop continues");
        }

        match sqlx::query("SELECT pg_advisory_unlock(hashtext('rows-empty-reaper'), hashtext($1))")
            .bind(guid.to_string())
            .execute(lock_guard.conn_mut())
            .await
        {
            Ok(_) => lock_guard.disarm(),
            Err(e) => {
                warn!(error = %e, "Reaper: failed to release advisory lock — closing connection to drop the session lock");
                if let Err(e) = lock_guard.take().detach().close().await {
                    warn!(error = %e, "Reaper: error closing detached lock connection (lock still released on session end)");
                }
                continue;
            }
        }
    }
}

/// One reap pass, run under the advisory lock held by the caller. Loads candidates, decides per
/// instance, resolves GameServer names (in-memory `zone_servers` first, with the DB fallback
/// BATCHED into one `ANY($)` query for all cache-misses so a post-restart cycle doesn't fan out to
/// hundreds of sequential lookups), then performs deallocate-first teardown with bounded concurrency.
///
/// A failed name lookup leaves the rows for the next cycle; only a row that has no name goes to
/// `status=0` without a teardown. Never-reported reaping waits until the tenant has sent a
/// heartbeat.
async fn run_reap_cycle(
    svc: Arc<OWSService>,
    guid: uuid::Uuid,
    reaper: crate::config::ReaperKnobs,
) {
    use crate::agones::reaper::reap_decision;
    let svc = &svc;
    let reaper = &reaper;
    use tokio::task::JoinSet;

    let now = chrono::Utc::now().naive_utc();
    let repo = InstanceRepo(&svc.state().db);

    let candidates = match repo.get_active_reap_candidates(guid).await {
        Ok(c) => c,
        Err(e) => {
            error!(error = %e, "Reaper: failed to load active instances — reaper cycle skipped");
            return;
        }
    };
    if candidates.len() >= 500 {
        warn!(
            count = candidates.len(),
            "Reaper: candidate query hit the 500-row cap — possible under-reaping"
        );
    }

    if svc.state().agones.is_none() {
        return;
    }

    let allow_never_reported = if reaper.never_reported {
        if reaper.require_heartbeat {
            match repo.tenant_has_observed_heartbeat(guid).await {
                Ok(true) => true,
                Ok(false) => {
                    warn!(
                        "Reaper: never_reported suppressed — no heartbeat ever observed for this tenant (UE heartbeat not configured?)"
                    );
                    false
                }
                Err(e) => {
                    warn!(error = %e, "Reaper: heartbeat-observed check failed — suppressing never_reported this cycle");
                    false
                }
            }
        } else {
            true
        }
    } else {
        false
    };

    let mut targets: Vec<ReapTarget> = Vec::new();
    let mut misses: Vec<(i32, crate::agones::reaper::ReapReason)> = Vec::new();
    let mut retained_stale_empty: u32 = 0;
    for inst in &candidates {
        let Some(reason) = reap_decision(&crate::agones::reaper::ReapInputs {
            player_count: inst.number_of_reported_players,
            last_update_from_server: inst.last_update_from_server,
            last_server_empty_date: inst.last_server_empty_date,
            create_date: inst.create_date,
            minutes_to_shutdown_after_empty: inst.minutes_to_shutdown_after_empty,
            boot_grace_secs: reaper.boot_grace_secs,
            empty_buffer_secs: reaper.buffer_secs,
            stale_secs: reaper.stale_secs,
            min_empty_secs: reaper.min_empty_secs,
            allow_never_reported,
            empty_fresh_secs: reaper.empty_fresh_secs,
            is_draining: inst.drain_state.is_some(),
            drain_deadline: inst.drain_deadline,
            now,
        }) else {
            if crate::agones::reaper::retained_due_to_stale_heartbeat(
                inst.number_of_reported_players,
                inst.last_update_from_server,
                inst.last_server_empty_date,
                reaper.empty_fresh_secs,
                now,
            ) {
                retained_stale_empty += 1;
            }
            continue;
        };

        match svc.state().zone_servers.get(&inst.map_instance_id) {
            Some(v) => targets.push(ReapTarget {
                instance_id: inst.map_instance_id,
                gs: v.value().clone(),
                reason,
            }),
            None => misses.push((inst.map_instance_id, reason)),
        }
    }
    if retained_stale_empty > 0 {
        let now_secs = now.and_utc().timestamp();
        let last = LAST_STALE_EMPTY_WARN.load(Ordering::Relaxed);
        if now_secs - last >= STALE_EMPTY_WARN_INTERVAL_SECS {
            LAST_STALE_EMPTY_WARN.store(now_secs, Ordering::Relaxed);
            warn!(
                count = retained_stale_empty,
                empty_fresh_secs = reaper.empty_fresh_secs,
                "Reaper: empty servers retained — heartbeat stale vs empty_fresh_secs (Empty reap suppressed; \
                 confirm heartbeat_interval < empty_fresh_secs)"
            );
        }
    }

    if !misses.is_empty() {
        let ids: Vec<i32> = misses.iter().map(|(id, _)| *id).collect();
        match repo.get_gameserver_names(guid, &ids).await {
            Ok(rows) => {
                let resolved: HashMap<i32, Option<String>> = rows.into_iter().collect();
                let (resolved_targets, unresolved) =
                    crate::agones::reaper::resolve_misses(misses, &resolved);
                for (id, gs, reason) in resolved_targets {
                    targets.push(ReapTarget {
                        instance_id: id,
                        gs,
                        reason,
                    });
                }
                for (id, reason) in unresolved {
                    match repo.shut_down_server_instance(guid, id).await {
                        Ok(()) => warn!(
                            instance_id = id,
                            ?reason,
                            "Reaper: no resolvable GameServer name — marked status=0; verify no orphaned pod (manual cleanup)"
                        ),
                        Err(e) => {
                            warn!(error = %e, instance_id = id, "Reaper: failed to set status=0 for unresolvable instance")
                        }
                    }
                }
            }
            Err(e) => {
                warn!(error = %e, "Reaper: failed to batch-resolve GameServer names — retrying next cycle")
            }
        }
    }

    let mut iter = targets.into_iter();
    let mut set: JoinSet<()> = JoinSet::new();
    loop {
        while set.len() < MAX_CONCURRENT_REAPS {
            let Some(target) = iter.next() else { break };
            set.spawn(reap_one(svc.clone(), guid, target));
        }
        match set.join_next().await {
            None => break,
            Some(Ok(())) => {}
            Some(Err(e)) => error!(error = %e, "Reaper: teardown task failed (panic/cancelled)"),
        }
    }
}

/// Tears down one resolved target: deallocate FIRST, then (only on success) drop tracking and
/// flip `status=0`. A deallocate failure leaves the row reap-eligible for the next cycle.
///
/// The worldserver row is deactivated too, unless another instance shares it.
async fn reap_one(svc: Arc<OWSService>, guid: uuid::Uuid, target: ReapTarget) {
    let ReapTarget {
        instance_id,
        gs,
        reason,
    } = target;

    let Some(ref agones) = svc.state().agones else {
        return;
    };

    info!(instance_id, ?reason, gs = %gs, "Reaping empty/abandoned zone server");

    match agones.deallocate(&gs).await {
        Ok(()) => {
            svc.state().zone_servers.remove(&instance_id);
            let repo = InstanceRepo(&svc.state().db);
            if let Err(e) = repo.shut_down_server_instance(guid, instance_id).await {
                warn!(error = %e, instance_id, "Reaper: deallocated but failed to set status=0");
            }
            match repo
                .deactivate_world_server_if_last_instance(guid, instance_id)
                .await
            {
                Ok(n) if n > 0 => info!(instance_id, "Reaper: deactivated now-empty worldserver"),
                Ok(_) => {}
                Err(e) => {
                    warn!(error = %e, instance_id, "Reaper: failed to deactivate worldserver (non-fatal)")
                }
            }
        }
        Err(e) => {
            warn!(error = %e, gs = %gs, instance_id, "Reaper: deallocate failed — will retry next cycle");
        }
    }
}

/// Whole-fleet (`!stagger`) batch cap for the fleet-restart drain fan-out.
const FLEET_DRAIN_CAP: i64 = 4096;

/// DB-backed coordinated fleet restart: reconciles the tenant's `fleet_restart` control row every
/// 30s. While a restart is `active` it fans `set_drain_state` across active instances (whole-fleet
/// or staggered batches), holds the admission lockout (when `lockout`), and enforces the aggressive
/// deadline / non-aggressive stall backstop. When the row is absent or `active=false` it lifts the
/// lockout ONCE iff it owns it (`lockoutapplied`), then no-ops — the feature ships dark.
///
/// Lock/unlock pattern mirrors `empty_server_reaper` EXACTLY. The advisory lock is SESSION-level,
/// so it MUST be taken and released on the same pinned connection — taking it on the pool would
/// unlock on a different pooled connection (a no-op), leak the lock, and wedge the reconcile for
/// this tenant until restart. The POOLER CONSTRAINT documented in `empty_server_reaper` applies
/// verbatim: this must stay on the session-pinned direct RW endpoint, never the transaction-mode
/// pooler. Single-flight per tenant, so >1 ROWS replica never double-fans `set_drain_state`.
async fn fleet_restart_reconcile(svc: Arc<OWSService>) {
    if !svc.state().config.reaper.enabled {
        info!(
            "fleet-restart: empty_server_reaper is DISABLED in the env baseline — a fleet restart \
             cannot converge unless a per-tenant reaperconfig override enables it (stall backstop \
             will surface this)"
        );
    }
    warn!(
        "fleet-restart reconcile active — before relying on it in prod, run ROWS with replicas >= 2 \
         (rows-pdb is maxUnavailable:1; a single replica pauses orchestration on every node drain)"
    );

    loop {
        match verify_session_pinned_locks(&svc.state().db).await {
            Ok(true) => break,
            Ok(false) => {
                error!(
                    "fleet-restart: advisory locks are NOT session-pinned (transaction-mode \
                     pooler?) — reconcile DISABLED for this process. Point DATABASE_URL at the \
                     direct RW endpoint (or a session-mode pooler) and restart. The reaper's \
                     advisory lock has the same requirement."
                );
                return;
            }
            Err(e) => {
                warn!(error = %e, "fleet-restart: session-pinning probe failed — retrying in 60s");
                tokio::time::sleep(Duration::from_secs(60)).await;
            }
        }
    }

    let mut interval = tokio::time::interval(Duration::from_secs(30));
    interval.tick().await;
    loop {
        interval.tick().await;
        let guid = svc.state().config.customer_guid;

        let mut lock_conn = match svc.state().db.acquire().await {
            Ok(c) => c,
            Err(e) => {
                warn!(error = %e, "fleet-restart: failed to acquire lock connection — skipping tick");
                continue;
            }
        };
        let locked = match sqlx::query_scalar::<_, bool>(
            "SELECT pg_try_advisory_lock(hashtext('rows-fleet-restart'), hashtext($1))",
        )
        .bind(guid.to_string())
        .fetch_one(&mut *lock_conn)
        .await
        {
            Ok(v) => v,
            Err(e) => {
                warn!(error = %e, "fleet-restart: advisory-lock query failed — skipping tick");
                continue;
            }
        };
        if !locked {
            continue;
        }

        let mut lock_guard = AdvisoryLockGuard::new(lock_conn);

        if let Err(e) = tokio::spawn(run_fleet_restart_cycle(svc.clone(), guid)).await {
            error!(error = %e, "fleet-restart: cycle panicked — releasing lock, loop continues");
        }

        match sqlx::query("SELECT pg_advisory_unlock(hashtext('rows-fleet-restart'), hashtext($1))")
            .bind(guid.to_string())
            .execute(lock_guard.conn_mut())
            .await
        {
            Ok(_) => lock_guard.disarm(),
            Err(e) => {
                warn!(error = %e, "fleet-restart: failed to release advisory lock — closing connection");
                if let Err(e) = lock_guard.take().detach().close().await {
                    warn!(error = %e, "fleet-restart: error closing detached lock connection");
                }
            }
        }
    }
}

/// Probes whether statements on one pooled connection reach ONE backend session — the invariant
/// every session-level advisory lock here depends on. Takes a probe advisory lock, then asks
/// `pg_locks` whether the *current backend* holds an advisory lock: behind a transaction-mode
/// pooler the two statements can land on different backends, so the lock is invisible to the
/// second (`false`). Always releases via `pg_advisory_unlock_all()` on the same pinned connection.
///
/// The probe key is `pg_backend_pid()`, NOT a shared constant: with a shared key, two replicas
/// probing at the same instant collide — the loser's try-lock returns false, its `pg_locks` check
/// finds nothing, and a correctly-pinned process would be misdiagnosed as "behind a pooler" and
/// permanently disable its reconcile. Keying by backend pid makes cross-process collision
/// impossible on a direct connection. The try-lock result is still checked as a belt-and-braces
/// (a leaked probe lock on a pooled backend could shadow the key): a failed acquire is
/// INCONCLUSIVE (`Err` → caller retries), never a "not pinned" verdict.
async fn verify_session_pinned_locks(db: &crate::db::DbPool) -> Result<bool, sqlx::Error> {
    let mut conn = db.acquire().await?;
    let locked: bool = sqlx::query_scalar(
        "SELECT pg_try_advisory_lock(hashtext('rows-pooler-probe'), pg_backend_pid())",
    )
    .fetch_one(&mut *conn)
    .await?;
    if !locked {
        return Err(sqlx::Error::Protocol(
            "pooler probe lock contended — inconclusive, retry".into(),
        ));
    }
    let pinned: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM pg_locks
         WHERE locktype = 'advisory' AND pid = pg_backend_pid())",
    )
    .fetch_one(&mut *conn)
    .await?;
    sqlx::query("SELECT pg_advisory_unlock_all()")
        .execute(&mut *conn)
        .await?;
    Ok(pinned)
}

/// The `deadline` stamped on each `set_drain_state`: aggressive restarts carry the row's
/// `draindeadline` (UTC-naive per the column contract); non-aggressive ⇒ `None` (never forces).
fn fr_deadline(fr: &crate::config::FleetRestart) -> Option<chrono::NaiveDateTime> {
    fr.drain_deadline.map(|d| d.naive_utc())
}

/// Patches `ows.kbve.com/draining=true` onto each instance's GameServer — the UE-facing half of
/// the drain (contract obligation #4; UE watches the label via the Agones SDK and starts its
/// graceful drain/save). Name resolution mirrors the reaper: in-memory `zone_servers` first, one
/// batched DB fallback for misses. No-op when Agones is unavailable (local dev).
async fn mark_gameservers_draining(
    svc: &Arc<OWSService>,
    repo: &InstanceRepo<'_>,
    guid: uuid::Uuid,
    instance_ids: &[i32],
) {
    if instance_ids.is_empty() {
        return;
    }
    let Some(ref agones) = svc.state().agones else {
        return;
    };
    let mut named: Vec<(i32, String)> = Vec::new();
    let mut misses: Vec<i32> = Vec::new();
    for id in instance_ids {
        match svc.state().zone_servers.get(id) {
            Some(v) => named.push((*id, v.value().clone())),
            None => misses.push(*id),
        }
    }
    if !misses.is_empty() {
        match repo.get_gameserver_names(guid, &misses).await {
            Ok(rows) => {
                for (id, gs) in rows {
                    match gs {
                        Some(gs) => named.push((id, gs)),
                        None => warn!(
                            instance_id = id,
                            "fleet-restart: no GameServer name to signal draining (legacy row?)"
                        ),
                    }
                }
            }
            Err(e) => {
                warn!(error = %e, "fleet-restart: failed to resolve GameServer names for drain signal")
            }
        }
    }
    for (id, gs) in named {
        if let Err(e) = agones.mark_draining(&gs).await {
            warn!(error = %e, gs = %gs, instance_id = id,
                  "fleet-restart: failed to set draining label — retrying next tick");
        }
    }
}

/// One reconcile pass, run under the advisory lock held by the caller (mirrors `run_reap_cycle`).
///
/// Lifts an admission lockout only when this restart owns it (`lockoutapplied`), since other flows
/// write the same row. Ownership is claimed before the write, so a crash between the two is
/// repaired on the next tick.
///
/// Once everything has drained, the latch stops further draining; without it the new fleet would be
/// drained too. The draining label is sent again every tick, because a server that missed it never
/// starts to drain.
async fn run_fleet_restart_cycle(svc: Arc<OWSService>, guid: uuid::Uuid) {
    let repo = InstanceRepo(&svc.state().db);

    let fr = match repo.get_fleet_restart(guid).await {
        Ok(Some(fr)) if fr.active => fr,
        Ok(Some(fr)) => {
            if fr.lockout_applied {
                if let Err(e) = repo.set_admission(guid, None).await {
                    warn!(error = %e, "fleet-restart: failed to lift lockout");
                    return;
                }
                if let Err(e) = repo.set_fleet_lockout_applied(guid, false).await {
                    warn!(error = %e, "fleet-restart: failed to clear lockout-applied flag");
                }
                info!("fleet-restart: restart cleared — admission lockout lifted");
            }
            return;
        }
        Ok(None) => return,
        Err(e) => {
            warn!(error = %e, "fleet-restart: read failed");
            return;
        }
    };

    if fr.lockout {
        if fr.lockout_applied {
            if let Err(e) = repo.set_admission(guid, Some(false)).await {
                warn!(error = %e, "fleet-restart: failed to re-assert lockout");
            }
        } else {
            if let Err(e) = repo.set_fleet_lockout_applied(guid, true).await {
                warn!(error = %e, "fleet-restart: lockout ownership claim failed — retrying next tick");
            } else {
                match repo.try_set_admission_lockout(guid).await {
                    Ok(true) => {}
                    Ok(false) => {
                        if let Err(e) = repo.set_fleet_lockout_applied(guid, false).await {
                            warn!(error = %e, "fleet-restart: failed to un-claim after piggyback detection");
                        }
                    }
                    Err(e) => {
                        warn!(error = %e, "fleet-restart: failed to set lockout (owned; re-asserted next tick)");
                    }
                }
            }
        }
    }

    if fr.drained_at.is_some() {
        info!(
            "fleet-restart: converged (drained_at latched) — holding lockout, awaiting operator clear"
        );
        return;
    }

    let limit = if fr.stagger {
        i64::from(fr.batch_size.max(1))
    } else {
        FLEET_DRAIN_CAP
    };
    let batch = match repo.list_drainable_instances(guid, limit).await {
        Ok(b) => b,
        Err(e) => {
            warn!(error = %e, "fleet-restart: list failed");
            return;
        }
    };

    for id in &batch {
        match repo
            .set_drain_state(
                guid,
                *id,
                1,
                fr.urgency,
                fr.drop_players,
                &fr.reason,
                fr.request_id,
                fr_deadline(&fr),
            )
            .await
        {
            Ok(_) => {}
            Err(e) => {
                warn!(error = %e, instance_id = id, "fleet-restart: set_drain_state failed")
            }
        }
    }

    match repo.list_draining_instances(guid, FLEET_DRAIN_CAP).await {
        Ok(draining_ids) => {
            mark_gameservers_draining(&svc, &repo, guid, &draining_ids).await;
        }
        Err(e) => {
            warn!(error = %e, "fleet-restart: draining-instance list failed — labels retry next tick")
        }
    }

    if fr.drain_deadline.is_some() {
        match repo
            .list_deadline_restampable_instances(guid, FLEET_DRAIN_CAP)
            .await
        {
            Ok(restamp) => {
                if !restamp.is_empty() {
                    info!(
                        count = restamp.len(),
                        "fleet-restart: escalating already-draining instances to the aggressive deadline"
                    );
                }
                for id in &restamp {
                    if let Err(e) = repo
                        .set_drain_state(
                            guid,
                            *id,
                            1,
                            fr.urgency,
                            fr.drop_players,
                            &fr.reason,
                            fr.request_id,
                            fr_deadline(&fr),
                        )
                        .await
                    {
                        warn!(error = %e, instance_id = id, "fleet-restart: escalation re-stamp failed");
                    }
                }
            }
            Err(e) => warn!(error = %e, "fleet-restart: escalation re-stamp list failed"),
        }
    }

    enforce_drain_deadline(&svc, &repo, guid, &fr).await;

    let remaining = repo.count_active_instances(guid).await.unwrap_or(-1);
    info!(
        active = remaining,
        staggered = fr.stagger,
        batch = batch.len(),
        "fleet-restart: reconcile tick"
    );

    if remaining == 0 {
        if let Some(ref agones) = svc.state().agones {
            match agones.count_gameservers().await {
                Ok(0) => {
                    if let Err(e) = repo.set_fleet_drained_at(guid).await {
                        warn!(error = %e, "fleet-restart: failed to latch drained_at — retrying next tick");
                    } else {
                        info!(
                            "fleet-restart: fully converged (0 instances, 0 gameservers) — \
                             drained_at latched; fan-out stopped, safe to begin the cutover"
                        );
                    }
                }
                Ok(_) => {}
                Err(e) => {
                    warn!(error = %e, "fleet-restart: gameserver count failed — latch deferred")
                }
            }
        }
    }
}

/// Two paths, two behaviours (safe-by-default is a hard invariant):
///
/// **Aggressive** (`drain_deadline` set and passed): force-deallocate the overdue instances
/// per-GameServer — never a whole-Fleet scale-to-0, which would also kill instances still draining
/// cleanly. Aggressive explicitly opts into save-then-disconnect at the deadline.
///
/// **Non-aggressive** (no deadline): never disconnect anyone, but bound the join outage in two
/// escalating stages off `started_at`:
///   1. past `fleet_restart_stall_secs`: loud warn + `stalled` surfaces on /fleet-restart/status.
///   2. past 2×: auto-lift the join lockout while leaving the restart active (new players land on
///      old-version instances — safe within a version line; the roll just takes longer).
///
/// The aggressive path gets stall *surfacing* (an `error!` past the stall SLA when overdue
/// instances aren't converging) but deliberately NO stage-2 auto-lift: lifting joins mid-aggressive
/// routes players onto instances (or fresh old-version spin-ups) that the deadline backstop
/// force-deallocates on the next tick — a join-and-drop churn loop, strictly worse than the
/// lockout. The recovery is operator action: restore Agones / clear the restart.
///
/// Stage 2 clears `lockout`, then admission, then ownership, so a failure part-way is retried and
/// the lockout is not applied again.
async fn enforce_drain_deadline(
    svc: &Arc<OWSService>,
    repo: &InstanceRepo<'_>,
    guid: uuid::Uuid,
    fr: &crate::config::FleetRestart,
) {
    if let Some(deadline) = fr.drain_deadline {
        if chrono::Utc::now() < deadline {
            return;
        }
        let overdue = match repo
            .list_overdue_draining_instances(guid, chrono::Utc::now().naive_utc())
            .await
        {
            Ok(v) => v,
            Err(e) => {
                warn!(error = %e, "fleet-restart: overdue-instance query failed");
                return;
            }
        };
        if overdue.is_empty() {
            return;
        }
        let stalled_secs = (chrono::Utc::now() - fr.started_at).num_seconds();
        if stalled_secs > svc.state().config.fleet_restart_stall_secs {
            error!(
                stalled_secs,
                overdue = overdue.len(),
                "fleet-restart: AGGRESSIVE restart stalled — force-deallocation not converging; \
                 lockout stays held (no auto-lift: joins would land on doomed instances). \
                 Restore Agones / resolve GameServer names, or clear the restart (active=false)"
            );
        }
        let Some(ref agones) = svc.state().agones else {
            warn!(
                overdue = overdue.len(),
                "fleet-restart: deadline passed but Agones unavailable — cannot force-deallocate"
            );
            return;
        };
        info!(
            overdue = overdue.len(),
            "fleet-restart: drain deadline passed — force-deallocating overdue instances"
        );
        let mut named: Vec<(i32, String)> = Vec::new();
        let mut misses: Vec<i32> = Vec::new();
        for id in &overdue {
            match svc.state().zone_servers.get(id) {
                Some(v) => named.push((*id, v.value().clone())),
                None => misses.push(*id),
            }
        }
        if !misses.is_empty() {
            match repo.get_gameserver_names(guid, &misses).await {
                Ok(rows) => {
                    for (id, gs) in rows {
                        match gs {
                            Some(gs) => named.push((id, gs)),
                            None => warn!(
                                instance_id = id,
                                "fleet-restart: overdue instance has no resolvable GameServer name"
                            ),
                        }
                    }
                }
                Err(e) => {
                    warn!(error = %e, "fleet-restart: failed to resolve GameServer names — retrying next tick")
                }
            }
        }
        for (id, gs) in named {
            match agones.deallocate(&gs).await {
                Ok(()) => {
                    svc.state().zone_servers.remove(&id);
                    if let Err(e) = repo.shut_down_server_instance(guid, id).await {
                        warn!(error = %e, instance_id = id, "fleet-restart: deallocated but failed to set status=0");
                    }
                }
                Err(e) => {
                    warn!(error = %e, gs = %gs, instance_id = id, "fleet-restart: deallocate failed — will retry next tick");
                }
            }
        }
        return;
    }

    let stall_secs = svc.state().config.fleet_restart_stall_secs;
    let stalled_secs = (chrono::Utc::now() - fr.started_at).num_seconds();
    if stalled_secs <= stall_secs {
        return;
    }
    let draining = match repo.count_active_instances(guid).await {
        Ok(n) => n,
        Err(e) => {
            warn!(error = %e, "fleet-restart: active-count read failed during stall check");
            return;
        }
    };
    if draining == 0 {
        return;
    }
    if stalled_secs > 2 * stall_secs {
        if fr.lockout || fr.lockout_applied {
            if let Err(e) = repo.set_fleet_lockout(guid, false).await {
                warn!(error = %e, "fleet-restart: stall auto-lift failed to clear lockout flag");
                return;
            }
            if let Err(e) = repo.set_admission(guid, None).await {
                warn!(error = %e, "fleet-restart: stall auto-lift failed to lift admission");
                return;
            }
            if let Err(e) = repo.set_fleet_lockout_applied(guid, false).await {
                warn!(error = %e, "fleet-restart: stall auto-lift failed to clear ownership flag");
            }
            error!(
                stalled_secs,
                draining,
                "fleet-restart: join-outage cap hit — lockout auto-lifted, drain still pending; \
                 escalate to aggressive (deadline) or clear the restart"
            );
        }
    } else {
        warn!(
            stalled_secs,
            draining,
            "fleet-restart: drain stalled — check empty_server_reaper is enabled and healthy"
        );
    }
}

async fn spinup_lock_expiry(svc: Arc<OWSService>) {
    let mut interval = tokio::time::interval(Duration::from_secs(30));
    interval.tick().await;

    loop {
        interval.tick().await;

        let max_age = Duration::from_secs(90);
        let mut expired = 0u32;

        let stale_keys: Vec<String> = svc
            .state()
            .zone_spinup_locks
            .iter()
            .filter(|entry| entry.value().elapsed() > max_age)
            .map(|entry| entry.key().clone())
            .collect();

        for key in stale_keys {
            svc.state().zone_spinup_locks.remove(&key);
            expired += 1;
            warn!(lock_key = %key, "Expired stale spin-up lock");
        }

        if expired > 0 {
            warn!(expired, "Expired stale spin-up locks");
        }
    }
}

/// Prevents unbounded growth from sessions that never call PlayerLogout.
async fn session_cache_sweep(svc: Arc<OWSService>) {
    let mut interval = tokio::time::interval(Duration::from_secs(300));
    interval.tick().await;

    loop {
        interval.tick().await;

        let max_age = Duration::from_secs(24 * 60 * 60);
        let before = svc.state().sessions.len();

        let stale_keys: Vec<uuid::Uuid> = svc
            .state()
            .sessions
            .iter()
            .filter(|entry| entry.value().created_at.elapsed() > max_age)
            .map(|entry| *entry.key())
            .collect();

        for key in &stale_keys {
            svc.state().sessions.remove(key);
        }

        let evicted = stale_keys.len();
        if evicted > 0 {
            info!(
                evicted,
                before,
                after = svc.state().sessions.len(),
                "Session cache sweep"
            );
        }
    }
}
