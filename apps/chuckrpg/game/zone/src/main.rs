use std::path::PathBuf;

use psx_zone::account::Accounts;
use psx_zone::saves::Saves;
use tokio::net::TcpListener;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into()),
        )
        .init();
    let addr = std::env::var("ZONE_ADDR").unwrap_or_else(|_| "127.0.0.1:7211".into());
    let listener = TcpListener::bind(&addr).await?;
    let accounts = Accounts::from_env();
    match &accounts {
        Some(a) => a.start().await,
        None => tracing::warn!("no SUPABASE_URL: the zone takes joins without a sign-in"),
    }
    tracing::info!("psx-zone listening on {}", listener.local_addr()?);
    let pages = std::env::var_os("STATIC_DIR").map(Into::into);
    let copies: Option<PathBuf> = std::env::var_os("SAVES_COPIES").map(Into::into);
    let saves = match std::env::var_os("SAVES_DB") {
        Some(path) => Some(Saves::open_with(path.as_ref(), copies.as_deref())?),
        None => {
            tracing::warn!("no SAVES_DB: characters are kept by the page alone");
            None
        }
    };
    psx_zone::server::serve(listener, accounts, pages, saves, copies, stopped()).await
}

/// Ctrl-C, or the SIGTERM Kubernetes stops a pod with.
async fn stopped() {
    #[cfg(unix)]
    {
        use tokio::signal::unix::{SignalKind, signal};
        let mut term = signal(SignalKind::terminate()).expect("SIGTERM handler");
        tokio::select! {
            _ = tokio::signal::ctrl_c() => {}
            _ = term.recv() => {}
        }
    }
    #[cfg(not(unix))]
    let _ = tokio::signal::ctrl_c().await;
}
