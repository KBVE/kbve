//! kbve-profile -- kbve.com member profiles, moved out of axum-kbve: the
//! `/@username` page, `/api/v1/profile/*` and the `/api/v1/me` identity probe.

mod appearance;
mod auth;
mod cache;
mod card;
mod discord;
mod discord_session;
mod forum;
mod http;
mod page;
mod profile;
mod rentearth;
mod sitemap;
mod state;
mod templates;
mod twitch;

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

    let supabase = jedi::supabase::SupabaseConfig::from_env()
        .inspect_err(|e| tracing::error!("Failed to load Supabase config: {}", e))
        .ok();
    let profiles = supabase
        .as_ref()
        .and_then(profile::ProfileService::from_config);
    if profiles.is_some() {
        info!("ProfileService initialized successfully");
    } else {
        warn!("ProfileService not available - profile routes will return 503");
    }

    let cache = cache::ProfileCache::default();
    tokio::spawn(cache.clone().run_cleanup_task());
    info!("Profile cache initialized");

    let discord = discord::DiscordClient::init(supabase.as_ref()).await;
    if discord.is_some() {
        info!("Discord client initialized - profile enrichment enabled");
    } else {
        info!("Discord client not configured - profile enrichment disabled");
    }

    let twitch = twitch::TwitchClient::init().await;
    if twitch.is_some() {
        info!("Twitch client initialized - live status enrichment enabled");
    } else {
        info!("Twitch client not configured - live status enrichment disabled");
    }

    let rentearth = supabase
        .as_ref()
        .and_then(rentearth::RentEarthService::from_config);
    if rentearth.is_some() {
        info!("RentEarth service initialized - character data enrichment enabled");
    } else {
        info!("RentEarth service not configured - character data enrichment disabled");
    }

    let forum = supabase.as_ref().and_then(forum::ForumService::from_config);
    if forum.is_some() {
        info!("Forum service initialized - profile forum stats enabled");
    } else {
        info!("Forum service not configured - /api/v1/me/staff will 503");
    }

    // GoTrue verifies the token, so no JWT secret is needed here.
    let jwt = match (
        std::env::var("SUPABASE_URL"),
        std::env::var("SUPABASE_ANON_KEY"),
    ) {
        (Ok(supabase_url), Ok(supabase_anon_key)) => {
            let kv = jedi::state::kv::KvCache::from_env().await;
            jedi::key_auth::init_api_keys_with_kv(
                supabase_url.clone(),
                supabase_anon_key.clone(),
                kv,
            );
            let jwt = auth::JwtCache::new(supabase_url, supabase_anon_key);
            tokio::spawn(jwt.clone().run_cleanup_task());
            info!("JWT cache initialized - authenticated endpoints enabled");
            Some(jwt)
        }
        _ => {
            warn!("JWT cache not initialized - SUPABASE_URL or SUPABASE_ANON_KEY not set");
            None
        }
    };

    let discord_session = discord_session::SessionBridge::from_env();
    if discord_session.is_none() {
        warn!("Discord session bridge not configured - /api/v1/discord/session will 500");
    }

    let state = AppState {
        profiles,
        cache,
        discord,
        twitch,
        rentearth,
        forum,
        jwt,
        discord_session,
        sitemap: Default::default(),
        cards: Default::default(),
    };

    let listener = tokio::net::TcpListener::bind(addr).await?;
    info!(
        "kbve-profile v{} on http://{addr}",
        env!("CARGO_PKG_VERSION")
    );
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
