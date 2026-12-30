//! herbmail-web -- the herbmail.com HTTP server.
//!
//! One half only: the Astro build output. `/mail` is answered by services/mail
//! and reaches the browser through the gateway's own route, so nothing here
//! holds a credential or talks to a database.

mod http;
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

    info!("herbmail-web v{}", env!("CARGO_PKG_VERSION"));

    http::serve().await
}
