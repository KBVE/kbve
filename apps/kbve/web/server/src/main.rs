//! kbve-web -- the kbve.com HTTP server.
//!
//! The Astro build output and nothing else. The API, the forum, profiles and
//! the other dynamic routes reach the browser through the gateway's own rules,
//! to axum-kbve today and to services as they move, so nothing here holds a
//! credential or talks to a database.

mod http;
mod legacy;
mod redirects;
mod site;

use tracing::info;
use tracing_subscriber::{layer::SubscriberExt, util::SubscriberInitExt};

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

    info!("kbve-web v{}", env!("CARGO_PKG_VERSION"));

    http::serve().await
}
