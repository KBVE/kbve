//! kbve-ballot -- votes for discord.sh listings, kept apart from the page
//! renderer so the service_role key and the captcha secret live only here.

mod bots;
mod captcha;
mod discord;
mod guilds;
mod hook;
mod http;
mod jobs;
mod limit;
mod listing;
mod staff;
mod state;
#[cfg(test)]
mod testkit;
mod vanity;
mod vote;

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

    let ballot = jedi::supabase::SupabaseConfig::from_env()
        .inspect_err(|e| tracing::error!("Failed to load Supabase config: {}", e))
        .ok()
        .as_ref()
        .and_then(vote::Ballot::from_config);

    let jwt = match (
        std::env::var("SUPABASE_URL"),
        std::env::var("SUPABASE_ANON_KEY"),
    ) {
        (Ok(supabase_url), Ok(supabase_anon_key)) => {
            let jwt = jedi::jwt_cache::JwtCache::new(supabase_url, supabase_anon_key);
            tokio::spawn(jwt.clone().run_cleanup_task());
            Some(jwt)
        }
        _ => None,
    };

    let captcha = captcha::Captcha::from_env();
    let discord = discord::Discord::from_env(ballot.as_ref().map(|b| b.client().clone()));

    if ballot.is_none() || jwt.is_none() || captcha.is_none() || discord.is_none() {
        warn!(
            ballot = ballot.is_some(),
            jwt = jwt.is_some(),
            captcha = captcha.is_some(),
            discord = discord.is_some(),
            "ballot not fully configured - its routes will 503"
        );
    }

    let state = Arc::new(AppState {
        jwt,
        captcha,
        ballot,
        discord,
        ..AppState::default()
    });
    if state.ballot.is_some() && state.discord.is_some() {
        jobs::spawn(state.clone());
    }

    let listener = tokio::net::TcpListener::bind(addr).await?;
    info!(
        "kbve-ballot v{} on http://{addr}",
        env!("CARGO_PKG_VERSION")
    );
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
