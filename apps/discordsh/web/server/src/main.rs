//! discordsh-web -- the website's HTTP server.
//!
//! It serves the Astro build, answers /health and /version, and knows nothing
//! else. The site's /api calls belong to the axum that has not been migrated
//! into this workspace yet; the gateway routes that prefix to it, so this
//! process never sees them.

mod category;
mod http;
mod legal;
mod listing;
mod markdown;
mod page;
mod seo;
mod sitemap;
mod static_site;
mod vanity;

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

    info!("discord.sh web v{}", env!("CARGO_PKG_VERSION"));

    http::serve().await
}
