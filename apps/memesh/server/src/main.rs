//! memesh-web -- the meme.sh HTTP server.
//!
//! Two halves: the Astro build output, and `/api/v1`, which is the gateway the
//! meme edge function is written to expect. That function refuses anything but
//! a service_role caller and reads `user_id` out of the body, so the end user's
//! token is verified here and never reaches it.

mod api;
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

    info!("memesh-web v{}", env!("CARGO_PKG_VERSION"));

    http::serve().await
}
