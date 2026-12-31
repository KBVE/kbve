//! kbve-mc -- kbve.com's Minecraft API, moved out of axum-kbve:
//! `/api/v1/mc/lots/*`, `/api/v1/mc/players` and `/api/v1/mc/textures/{hash}`.

mod auth;
mod http;
mod lots;
mod players;
mod state;

use std::net::SocketAddr;
use std::sync::Arc;

use tracing::{info, warn};
use tracing_subscriber::{layer::SubscriberExt, util::SubscriberInitExt};

use crate::state::AppState;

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

    let lots = match kbve::wallet::WalletClient::from_env().await {
        Ok(wallet) => {
            info!("Lot client initialized - /api/v1/mc/lots/* enabled");
            Some(kbve::lot::proxy::LotClient::new(wallet))
        }
        Err(e) => {
            warn!(error = %e, "Lot client not configured - /api/v1/mc/lots/* will 503");
            None
        }
    };

    let players = Arc::new(players::McService::from_env());
    if players.is_configured() {
        tokio::spawn(players.clone().run_refresh_loop());
        info!("RCON configured - /api/v1/mc/players enabled");
    } else {
        warn!("No MC_RCON_* endpoints set - /api/v1/mc/players will 503");
    }

    let jwt = match (
        std::env::var("SUPABASE_URL"),
        std::env::var("SUPABASE_ANON_KEY"),
    ) {
        (Ok(url), Ok(anon)) => {
            let jwt = auth::JwtCache::new(url, anon);
            tokio::spawn(jwt.clone().run_cleanup_task());
            info!("JWT cache initialized - authenticated endpoints enabled");
            Some(jwt)
        }
        _ => {
            warn!("JWT cache not initialized - SUPABASE_URL or SUPABASE_ANON_KEY not set");
            None
        }
    };

    let state = AppState { jwt, lots, players };

    let listener = tokio::net::TcpListener::bind(addr).await?;
    info!("kbve-mc v{} on http://{addr}", env!("CARGO_PKG_VERSION"));
    axum::serve(listener, http::router(Arc::new(state)))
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
