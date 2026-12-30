//! The only writer of the firewall snapshot every service reads
//! (docs/plans/firewall). Run one replica: two could write versions out of order.

mod http;
mod publish;
mod snapshot;

use std::net::SocketAddr;
use std::sync::Arc;

use jedi::state::kv::KvCache;
use jedi::state::pg::PgCluster;
use tracing::info;
use tracing_subscriber::EnvFilter;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env().unwrap_or_else(|_| "kbve_firewall=info".into()),
        )
        .json()
        .init();

    let db = PgCluster::from_env().await?;
    let kv = KvCache::from_env().await;
    let publisher = Arc::new(publish::Publisher::default());
    tokio::spawn(publisher.clone().run(db, kv));

    let host = std::env::var("HTTP_HOST").unwrap_or_else(|_| "0.0.0.0".into());
    let port: u16 = std::env::var("PORT")
        .ok()
        .and_then(|p| p.parse().ok())
        .unwrap_or(8080);
    let addr: SocketAddr = format!("{host}:{port}").parse()?;
    let listener = tokio::net::TcpListener::bind(addr).await?;
    info!(
        "kbve-firewall v{} on http://{addr}",
        env!("CARGO_PKG_VERSION")
    );
    axum::serve(listener, http::router(publisher))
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
