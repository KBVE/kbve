mod api;
mod server;

use anyhow::Context;
use tracing::info;
use tracing_subscriber::EnvFilter;

/// Where another service is belongs to whoever deploys this one.
fn required(name: &str) -> anyhow::Result<String> {
    std::env::var(name).with_context(|| format!("{name} is not set"))
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env().unwrap_or_else(|_| "mcp=info,rmcp=warn".into()),
        )
        .json()
        .init();

    let mail_url = required("MAIL_URL")?;
    let dashboard_url = required("DASHBOARD_URL")?;
    let metrics_url = required("METRICS_URL")?;
    let hosts: Vec<String> = std::env::var("MCP_ALLOWED_HOSTS")
        .unwrap_or_else(|_| "herbmail.com,kbve.com,localhost,127.0.0.1".into())
        .split(',')
        .map(|h| h.trim().to_string())
        .filter(|h| !h.is_empty())
        .collect();
    let port: u16 = std::env::var("PORT")
        .ok()
        .and_then(|p| p.parse().ok())
        .unwrap_or(5700);

    let app = server::router(
        api::Api::new("mail", mail_url),
        api::Api::new("dashboard", dashboard_url),
        api::Api::new("metrics", metrics_url),
        hosts,
    );
    let listener = tokio::net::TcpListener::bind(("0.0.0.0", port)).await?;
    info!("MCP v{} on :{port}", env!("CARGO_PKG_VERSION"));
    axum::serve(listener, app).await?;
    Ok(())
}
