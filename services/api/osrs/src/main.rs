//! kbve-osrs -- `/api/v1/osrs/{item}` for kbve.com, the first route moved out of
//! axum-kbve. No credential and no database: the OSRS Wiki is its only upstream.

mod http;
mod prices;

use std::net::SocketAddr;
use std::sync::Arc;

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

    let host = std::env::var("HTTP_HOST").unwrap_or_else(|_| "0.0.0.0".into());
    let port: u16 = std::env::var("PORT")
        .ok()
        .and_then(|p| p.parse().ok())
        .unwrap_or(8080);
    let addr: SocketAddr = format!("{host}:{port}").parse()?;

    let prices = Arc::new(prices::Prices::default());
    prices::spawn_refresh(Arc::clone(&prices))?;

    let listener = tokio::net::TcpListener::bind(addr).await?;
    tracing::info!("kbve-osrs v{} on http://{addr}", env!("CARGO_PKG_VERSION"));
    axum::serve(listener, http::router(prices))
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
