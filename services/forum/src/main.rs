//! kbve-forum -- the kbve.com forum, moved out of axum-kbve: the `/forum`
//! pages and `/api/v1/forum/*`.

mod api;
#[allow(unused_imports)]
mod auth;
mod compose;
mod error_page;
mod forum;
mod http;
mod limits;
mod members;
mod page;
mod publish;
mod state;
mod templates;
mod visibility;

use std::net::SocketAddr;
use std::sync::Arc;

use tracing::{info, warn};
use tracing_subscriber::{layer::SubscriberExt, util::SubscriberInitExt};

use crate::state::AppState;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::registry()
        .with(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| {
                    format!("{}=info,tower_http=info", env!("CARGO_CRATE_NAME")).into()
                })
                .add_directive(jedi::jwks::HS256_LOG.parse().expect("a log directive")),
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

    let forum = supabase.as_ref().and_then(forum::ForumService::from_config);
    if forum.is_some() {
        info!("Forum service initialized - SSR forum routes enabled");
    } else {
        warn!("Forum service not configured - /forum routes will 503");
    }

    let members = supabase
        .as_ref()
        .and_then(members::MemberService::from_config);
    if members.is_none() {
        warn!("Member lookups not configured - authors will show as deleted-user");
    }

    // Always built: without KBVE_KV_URL it is the in-process tier alone.
    let kv = jedi::state::kv::KvCache::from_env().await;
    info!("KvCache initialized - L1 LRU + L2 Valkey read-through cache enabled");

    // GoTrue verifies user tokens; only the service routes need the JWT
    // secret, below.
    let jwt = match (
        std::env::var("SUPABASE_URL"),
        std::env::var("SUPABASE_ANON_KEY"),
    ) {
        (Ok(supabase_url), Ok(supabase_anon_key)) => {
            jedi::key_auth::init_api_keys_with_kv(
                supabase_url.clone(),
                supabase_anon_key.clone(),
                kv.clone(),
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

    let verifier = auth::JwtVerifier::from_env();
    if let Some(v) = &verifier {
        v.start(std::time::Duration::from_secs(300)).await;
        info!("JWT verifier initialized - service routes enabled");
    } else {
        warn!("JWT verifier not initialized - SUPABASE_JWT_SECRET or SUPABASE_URL not set");
    }

    let state = AppState {
        forum,
        members,
        limits: limits::WriteLimits::from_env().with_kv(kv.clone()),
        kv: Some(kv),
        jwt,
        feeds: publish::Feeds::from_env(),
        verifier,
    };

    let listener = tokio::net::TcpListener::bind(addr).await?;
    info!("kbve-forum v{} on http://{addr}", env!("CARGO_PKG_VERSION"));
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
