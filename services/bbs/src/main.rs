//! kbve-bbs -- the kbve.com telnet board, moved out of axum-kbve: the PETSCII
//! and ANSI listeners with their doors, and `/api/v1/bbs/*`. The forum and the
//! wallet are reached over their own HTTP APIs, never through their code.

mod api;
mod bbs;
mod http;
mod state;
mod upstream;

use std::net::SocketAddr;
use std::sync::Arc;

use tracing::{info, warn};
use tracing_subscriber::{layer::SubscriberExt, util::SubscriberInitExt};

use crate::state::{
    AppState, UPSTREAM_CONNECT_TIMEOUT, UPSTREAM_TIMEOUT, non_empty_env, upstream_client,
};
use crate::upstream::{ForumApi, ProfileService, WalletApi};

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

    let supabase = jedi::supabase::SupabaseConfig::from_env()
        .inspect_err(|e| tracing::error!("Failed to load Supabase config: {}", e))
        .ok();

    let profiles = supabase.as_ref().and_then(ProfileService::from_config);
    if profiles.is_some() {
        info!("ProfileService initialized - callers sign in under their handle");
    } else {
        warn!("ProfileService not available - signed-in callers will show as anon");
    }

    let service_key = non_empty_env("SUPABASE_SERVICE_ROLE_KEY");
    let client = upstream_client(UPSTREAM_CONNECT_TIMEOUT, UPSTREAM_TIMEOUT);

    // Set but empty turns a dependency off, as an unset Supabase did in axum-kbve.
    let forum_url = std::env::var("BBS_FORUM_URL").unwrap_or_default();
    let forum = (!forum_url.is_empty())
        .then(|| ForumApi::new(client.clone(), forum_url.clone(), service_key.clone()));
    match &forum {
        Some(f) if f.can_write() => info!(%forum_url, "Forum API configured - boards enabled"),
        Some(_) => warn!(%forum_url, "Forum API read-only - SUPABASE_SERVICE_ROLE_KEY not set"),
        None => warn!("BBS_FORUM_URL empty - message boards will show as offline"),
    }

    let wallet_url = std::env::var("BBS_WALLET_URL").unwrap_or_default();
    let wallet = match (wallet_url.is_empty(), service_key) {
        (false, Some(key)) => Some(WalletApi::new(client, wallet_url.clone(), key)),
        _ => None,
    };
    if wallet.is_some() {
        info!(%wallet_url, "Wallet API configured - account balances enabled");
    } else {
        warn!("Wallet API not configured - account balances will show as unavailable");
    }

    // Always built: without KBVE_KV_URL it is the in-process tier alone.
    let kv = jedi::state::kv::KvCache::from_env().await;
    info!("KvCache initialized - L1 LRU + L2 Valkey read-through cache enabled");

    let jwt = match (
        std::env::var("SUPABASE_URL"),
        std::env::var("SUPABASE_ANON_KEY"),
    ) {
        (Ok(supabase_url), Ok(supabase_anon_key)) => {
            let jwt = jedi::jwt_cache::JwtCache::new(supabase_url, supabase_anon_key);
            tokio::spawn(jwt.clone().run_cleanup_task());
            info!("JWT cache initialized - /api/v1/bbs/claim enabled");
            Some(jwt)
        }
        _ => {
            warn!("JWT cache not initialized - SUPABASE_URL or SUPABASE_ANON_KEY not set");
            None
        }
    };

    let state = Arc::new(AppState {
        forum,
        wallet,
        profiles,
        kv: Some(kv),
        jwt,
        listeners: Default::default(),
    });

    if bbs::init_bbs(state.clone()) {
        info!("BBS initialized - telnet listeners on BBS_PETSCII_ADDR / BBS_ANSI_ADDR");
    } else {
        info!("BBS not listening (BBS_ENABLED off or no valid listen address)");
    }

    let listener = tokio::net::TcpListener::bind(addr).await?;
    info!("kbve-bbs v{} on http://{addr}", env!("CARGO_PKG_VERSION"));
    axum::serve(listener, http::router(state))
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
    Ok(())
}
