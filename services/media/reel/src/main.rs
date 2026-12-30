use reel::{api, config, engine, reaper, state};

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let log_json = std::env::var("REEL_LOG_JSON")
        .map(|v| !(v.eq_ignore_ascii_case("false") || v == "0"))
        .unwrap_or(true);
    let filter = tracing_subscriber::EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info,reel=debug"));
    if log_json {
        tracing_subscriber::fmt()
            .with_env_filter(filter)
            .json()
            .flatten_event(true)
            .init();
    } else {
        tracing_subscriber::fmt().with_env_filter(filter).init();
    }

    let cfg = config::load_from_env()?;
    let store = state::StateStore::load(cfg.state_file.clone())?;
    let eng = engine::Engine::start(&cfg, store.clone()).await?;
    let player = reel::play::Player::start(&cfg, eng.clone(), store.clone()).await?;

    tokio::spawn(reaper::reap_loop(
        eng.clone(),
        player.clone(),
        cfg.ttl_secs,
        cfg.reap_interval_secs,
    ));

    tokio::spawn(engine::vpn_watchdog_loop(
        eng.clone(),
        cfg.vpn_watchdog_secs,
    ));

    if !cfg.trackers_urls.is_empty() {
        tokio::spawn(engine::tracker_refresh_loop(
            eng.clone(),
            cfg.trackers_urls.clone(),
            cfg.trackers_cache.clone(),
            cfg.extra_trackers.clone(),
            cfg.trackers_refresh_secs,
        ));
    }

    tokio::spawn(state::persist_loop(store.clone(), cfg.state_flush_ms));

    let restart = std::sync::Arc::new(tokio::sync::Notify::new());
    tokio::spawn(engine::forwarded_port_watch_loop(
        eng.clone(),
        cfg.bt_port_watch_secs,
        restart.clone(),
        cfg.bt_port_watch_restart,
    ));

    let store_for_flush = store.clone();
    let player_for_shutdown = player.clone();
    let app = api::router(api::AppState {
        engine: eng,
        store,
        token: cfg.api_token.clone(),
        player,
        search: reel::search::Search::new(reel::search::sources(), &cfg.search_sources)
            .counting(reel::search::swarm::counters()),
        stream_enabled: cfg.stream_enabled,
        download_enabled: cfg.download_enabled,
        ttl_secs: cfg.ttl_secs,
    });
    let listener = tokio::net::TcpListener::bind(&cfg.api_addr).await?;
    tracing::info!(addr = %cfg.api_addr, "reel listening");
    let (stopping, stopped) = tokio::sync::oneshot::channel();
    let server = axum::serve(listener, app).with_graceful_shutdown(async move {
        shutdown_signal(restart).await;
        let _ = stopping.send(());
    });
    // A viewer mid-stream would hold the drain open past the pod's grace period.
    tokio::select! {
        r = server.into_future() => r?,
        _ = async {
            let _ = stopped.await;
            tokio::time::sleep(std::time::Duration::from_secs(10)).await;
        } => tracing::warn!("open streams outlasted the drain; closing them"),
    }
    tracing::info!("shutdown signal received; killing ffmpeg children and flushing state");
    player_for_shutdown.stop_all();
    if let Err(e) = store_for_flush.flush() {
        tracing::warn!(error = %e, "state flush on shutdown failed");
    }
    Ok(())
}

async fn shutdown_signal(restart: std::sync::Arc<tokio::sync::Notify>) {
    let ctrl_c = async {
        let _ = tokio::signal::ctrl_c().await;
    };
    #[cfg(unix)]
    let terminate = async {
        match tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()) {
            Ok(mut sig) => {
                sig.recv().await;
            }
            Err(e) => tracing::warn!(error = %e, "failed to install SIGTERM handler"),
        }
    };
    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();

    tokio::select! {
        _ = ctrl_c => {}
        _ = terminate => {}
        _ = restart.notified() => {
            tracing::warn!("restart requested by forwarded-port watcher");
        }
    }
}
