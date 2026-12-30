//! rareicon-web -- the website's HTTP server.
//!
//! It serves the Astro build and answers /health. There is no database, no
//! session and no API: the dynamic half of rareicon is the game server, and
//! this process knows nothing about it.

mod http;
mod static_site;

use tracing::info;
use tracing_subscriber::{layer::SubscriberExt, util::SubscriberInitExt};

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::registry()
        .with(
            tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| {
                format!("{}=info,tower_http=debug", env!("CARGO_CRATE_NAME")).into()
            }),
        )
        .with(tracing_subscriber::fmt::layer())
        .init();

    info!("RareIcon web v{}", env!("CARGO_PKG_VERSION"));

    http::serve().await
}
