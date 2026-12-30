//! kbve-workflows -- runs the workflows in docs/workflowdb. Each step is a
//! Windmill script, an edge function or a firecracker microVM; the service
//! owns the order, the data passed between steps, retries and the record.

mod api;
mod connect;
mod cron;
mod def;
mod exec;
mod expr;
mod store;
mod webhooks;

use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use jiff::{Timestamp, tz::TimeZone};
use serde_json::Value;
use tracing::{error, info, warn};
use tracing_subscriber::{layer::SubscriberExt, util::SubscriberInitExt};

use crate::api::{AppState, Auth};
use crate::connect::Runtimes;
use crate::exec::Engine;
use crate::store::{MemoryStore, Store, SupabaseStore, TriggerKind};

const KEEP_DAYS: u32 = 30;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::registry()
        .with(
            tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| {
                format!("{}=info,tower_http=info", env!("CARGO_CRATE_NAME")).into()
            }),
        )
        .with(tracing_subscriber::fmt::layer())
        .init();

    let host = std::env::var("HTTP_HOST").unwrap_or_else(|_| "0.0.0.0".into());
    let port: u16 = std::env::var("PORT")
        .ok()
        .and_then(|p| p.parse().ok())
        .unwrap_or(8080);
    let addr: SocketAddr = format!("{host}:{port}").parse()?;

    let dir =
        PathBuf::from(std::env::var("WORKFLOWS_DIR").unwrap_or_else(|_| "/app/workflowdb".into()));
    let (defs, load_errors) = def::load_dir(&dir);
    for e in &load_errors {
        error!("definition skipped: {e}");
    }
    info!(count = defs.len(), dir = %dir.display(), "definitions loaded");

    let supabase = jedi::supabase::SupabaseConfig::from_env()
        .ok()
        .filter(|c| c.service_role_key.is_some())
        .and_then(|c| jedi::supabase::SupabaseClient::new(c).ok());
    // A second client for the webhook deliverer: the store owns the first.
    match jedi::supabase::SupabaseConfig::from_env()
        .ok()
        .filter(|c| c.service_role_key.is_some())
        .and_then(|c| jedi::supabase::SupabaseClient::new(c).ok())
    {
        Some(c) => {
            tokio::spawn(webhooks::run(Arc::new(c)));
        }
        None => warn!("no service key: webhooks are not delivered"),
    }

    let store: Arc<dyn Store> = match supabase {
        Some(c) => Arc::new(SupabaseStore::new(c)),
        None => {
            warn!("no service key: runs are kept in memory and lost on restart");
            Arc::new(MemoryStore::default())
        }
    };

    let auth = match (
        std::env::var("SUPABASE_URL"),
        std::env::var("SUPABASE_ANON_KEY"),
    ) {
        (Ok(url), Ok(anon)) => {
            let jwt = jedi::jwt_cache::JwtCache::new(url, anon);
            tokio::spawn(jwt.clone().run_cleanup_task());
            Some(Auth::Jwt(jwt))
        }
        _ => {
            warn!("no Supabase auth: every API route will 503");
            None
        }
    };

    let runtimes = Runtimes::from_env();
    let summary = runtimes.summary();
    info!(%summary, "runtimes");
    let engine = Engine::new(Arc::new(runtimes), store.clone());
    match engine.resume(&defs).await {
        Ok(0) => {}
        Ok(n) => info!(n, "resumed unfinished runs"),
        Err(e) => warn!("could not resume runs: {e}"),
    }

    let state = Arc::new(AppState {
        defs,
        load_errors,
        runtimes: summary,
        engine: engine.clone(),
        auth,
        hook_secret: std::env::var("WORKFLOWS_HOOK_SECRET")
            .ok()
            .filter(|s| s.len() >= 16),
        seen_hooks: Default::default(),
    });
    tokio::spawn(clock(state.clone()));

    let listener = tokio::net::TcpListener::bind(addr).await?;
    info!(
        "kbve-workflows v{} on http://{addr}",
        env!("CARGO_PKG_VERSION")
    );
    axum::serve(listener, api::router(state))
        .with_graceful_shutdown(async {
            let mut term =
                tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
                    .expect("SIGTERM handler");
            tokio::select! {
                _ = tokio::signal::ctrl_c() => {}
                _ = term.recv() => {}
            }
        })
        .await?;
    engine.shutdown(Duration::from_secs(5)).await;
    Ok(())
}

/// Wakes at the top of each minute for cron triggers, and once a day prunes
/// finished runs older than KEEP_DAYS. One replica, so nothing fires twice.
async fn clock(state: Arc<AppState>) {
    let schedules: Vec<_> = state
        .defs
        .iter()
        .filter_map(|d| {
            let spec = d.trigger.cron.as_deref()?;
            cron::Schedule::parse(spec).ok().map(|s| (d, s))
        })
        .collect();
    loop {
        let wait = 60 - Timestamp::now().as_second().rem_euclid(60) as u64;
        tokio::time::sleep(Duration::from_secs(wait.max(1))).await;
        let now = Timestamp::now();
        for (def, sched) in &schedules {
            if sched.matches(now) {
                match state
                    .engine
                    .start(def, &Value::Null, None, TriggerKind::Cron)
                    .await
                {
                    Ok(id) => info!(%id, slug = %def.slug, "cron run started"),
                    Err(e) => error!(slug = %def.slug, "cron run refused: {e}"),
                }
            }
        }
        let utc = TimeZone::UTC.to_datetime(now);
        if utc.hour() == 4 && utc.minute() == 0 {
            match state.engine.store().prune(KEEP_DAYS).await {
                Ok(n) => info!(n, "pruned old runs"),
                Err(e) => warn!("prune failed: {e}"),
            }
        }
    }
}
