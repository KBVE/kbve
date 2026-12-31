//! kbve-wallet -- the kbve.com money surface, moved out of axum-kbve:
//! `/api/v1/wallet/*`, `/api/v1/store/*`, `/api/v1/market/*`,
//! `/api/v1/contracts/*`, `/api/v1/inventory/me/items` and the referral redirects and management API.

mod auth;
mod contracts;
mod deployments;
mod http;
mod ledger;
mod market;
mod pod;
mod proto_json;
mod reel_billing;
mod referral;
mod state;
mod store;
mod supabase;
mod time;
mod topup;
mod wallet;

use std::net::SocketAddr;
use std::sync::Arc;

use tracing::{info, warn};
use tracing_subscriber::{layer::SubscriberExt, util::SubscriberInitExt};

use crate::state::{AppState, PodConfig, StripeConfig, non_empty_env};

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

    let handles = supabase
        .as_ref()
        .and_then(supabase::HandleService::from_config);
    if handles.is_some() {
        info!("ProfileService initialized successfully");
    } else {
        warn!("ProfileService not available - referral redirects will return 503");
    }

    let staff = supabase
        .as_ref()
        .and_then(supabase::StaffService::from_config);
    if staff.is_some() {
        info!("Forum service initialized - staff store routes enabled");
    } else {
        info!("Forum service not configured - staff store routes will 503");
    }

    let pg = match jedi::state::pg::PgCluster::from_env().await {
        Ok(cluster) => {
            info!("PgCluster initialized - PgCluster-backed routes enabled");
            Some(cluster)
        }
        Err(e) => {
            warn!(error = %e, "PgCluster not configured - PgCluster-backed routes will 503");
            None
        }
    };

    let kv = jedi::state::kv::KvCache::from_env().await;
    info!("KvCache initialized - L1 LRU + L2 Valkey read-through cache enabled");

    let wallet = match kbve::wallet::WalletClient::from_env().await {
        Ok(client) => {
            info!("Wallet client initialized - /api/v1/wallet/me/* routes enabled");
            Some(client)
        }
        Err(e) => {
            warn!(error = %e, "Wallet client not configured - /api/v1/wallet routes will 503");
            None
        }
    };

    // No database config of its own: referral clicks credit the wallet in the
    // same transaction, so it shares the wallet's rw pool.
    let referral = wallet
        .as_ref()
        .map(|w| kbve::referral::ReferralClient::new(w.rw_pool().clone()));
    if referral.is_some() {
        info!("Referral client initialized - /api/v1/referral/* routes enabled");
    } else {
        warn!("Referral client not configured - /api/v1/referral/* routes will 503");
    }

    let referral_secret = non_empty_env("REFERRAL_HASH_SECRET").map(String::into_bytes);
    if referral_secret.is_none() {
        warn!("REFERRAL_HASH_SECRET unset — /api/v1/referral/* will 503");
    }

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
        wallet,
        referral,
        pg,
        kv: Some(kv),
        jwt,
        verifier,
        staff,
        handles,
        referral_secret,
        click_limits: crate::referral::ClickLimits::from_env(),
        stripe: StripeConfig::from_env(),
        pod: PodConfig::from_env(),
    };

    let state = Arc::new(state);
    match reel_billing::ReelBilling::from_env() {
        Ok(Some(billing)) => {
            let every = reel_billing::interval();
            info!(
                interval_secs = every.as_secs(),
                "reel fetch billing sweep started"
            );
            tokio::spawn(billing.run(state.clone(), every));
        }
        Ok(None) => info!("reel fetch billing off"),
        Err(e) => warn!(error = %e, "reel fetch billing could not start"),
    }

    let listener = tokio::net::TcpListener::bind(addr).await?;
    info!(
        "kbve-wallet v{} on http://{addr}",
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
