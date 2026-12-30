mod transport;

use tracing::info;
use tracing_subscriber::EnvFilter;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let _ = dotenvy::dotenv();
    transport::mail::install_crypto_provider();

    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| EnvFilter::new("mail=info,tower_http=info"))
                .add_directive(jedi::jwks::HS256_LOG.parse().expect("a log directive")),
        )
        .json()
        .init();

    info!("Mail v{}", env!("CARGO_PKG_VERSION"));

    match (
        std::env::var("SUPABASE_URL"),
        std::env::var("SUPABASE_ANON_KEY"),
    ) {
        (Ok(url), Ok(anon)) => {
            let kv = jedi::state::kv::KvCache::from_env().await;
            jedi::key_auth::init_api_keys_with_kv(url.clone(), anon.clone(), kv);
            let jwt_cache = jedi::jwt_cache::init_jwt_cache(url, anon);
            tokio::spawn(jwt_cache.run_cleanup_task());
        }
        _ => tracing::warn!("SUPABASE_URL / SUPABASE_ANON_KEY unset; every /mail route will 401"),
    }

    if transport::mail::relay_target().is_none() {
        tracing::warn!("STALWART_RELAY_HOST unset; mail to other domains cannot be sent");
    }

    match transport::supa::init_verifier() {
        Some(verifier) => verifier.start(std::time::Duration::from_secs(300)).await,
        None => tracing::warn!("no SUPABASE_JWT_SECRET or JWKS; signatures are left to GoTrue"),
    }

    transport::https::serve().await
}
