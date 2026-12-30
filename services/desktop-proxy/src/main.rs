//! desktop-proxy -- kbve.com's remote-desktop routes (Kasm, KubeVirt VNC,
//! Guacamole), moved out of axum-kbve.

mod app;
mod auth;
mod guac;
mod hub;
mod kasm;
mod kube;
mod machines;
mod policy;
mod relay;
mod rfb;
mod session;
#[cfg(test)]
mod tests;
mod ticket;
mod vnc;

use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use anyhow::Context;
use jedi::jwks::JwtVerifier;
use jedi::jwt_cache::JwtCache;
use jedi::machine_access::SharedInventory;
use tracing::{info, warn};
use tracing_subscriber::{layer::SubscriberExt, util::SubscriberInitExt};

use crate::app::AppState;
use crate::guac::Guac;
use crate::kasm::Kasm;
use crate::kube::Kube;
use crate::ticket::Tickets;

fn env(name: &str) -> Option<String> {
    std::env::var(name).ok().filter(|v| !v.trim().is_empty())
}

fn env_or(name: &str, default: &str) -> String {
    env(name).unwrap_or_else(|| default.to_string())
}

/// Addresses inside the cluster are settings, never defaults.
fn need(name: &str) -> anyhow::Result<String> {
    env(name).with_context(|| format!("{name} is not set"))
}

fn kube() -> anyhow::Result<Option<Kube>> {
    let sa = PathBuf::from(env_or(
        "KUBE_SA_DIR",
        "/var/run/secrets/kubernetes.io/serviceaccount",
    ));
    let ca = match std::fs::read(sa.join("ca.crt")) {
        Ok(ca) => ca,
        Err(e) => {
            warn!(error = %e, "no service account; kasm password, workspaces, scale and vnc off");
            return Ok(None);
        }
    };
    let client = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .connect_timeout(Duration::from_secs(10))
        .timeout(Duration::from_secs(30))
        .add_root_certificate(reqwest::Certificate::from_pem(&ca)?)
        .build()?;
    Ok(Some(Kube {
        base: env_or("KUBE_API_URL", "https://kubernetes.default.svc")
            .trim_end_matches('/')
            .to_string(),
        token: sa.join("token"),
        client,
        tls: kube::cluster_tls(Some(&ca))?,
    }))
}

fn kasm() -> anyhow::Result<Kasm> {
    let client = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .connect_timeout(Duration::from_secs(10))
        // No total timeout: websockify answers stream for as long as a session.
        .tls_danger_accept_invalid_certs(true)
        .http1_only()
        .build()?;
    Ok(Kasm::new(
        need("KASM_UPSTREAM_URL")?,
        need("KASM_NAV_URL")?,
        client,
        kube::any_cert_tls()?,
    ))
}

fn guac() -> anyhow::Result<Guac> {
    let client = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .connect_timeout(Duration::from_secs(10))
        .timeout(Duration::from_secs(60))
        .build()?;
    Ok(Guac::new(
        need("GUACAMOLE_UPSTREAM_URL")?
            .trim_end_matches('/')
            .to_string(),
        client,
    ))
}

/// Until `MACHINE_READER_DB_URL` is set and read, every machine is refused.
fn machine_inventory() -> Arc<SharedInventory> {
    let shared = Arc::new(SharedInventory::default());
    match env("MACHINE_READER_DB_URL") {
        Some(url) => drop(jedi::state::machines::spawn(
            url,
            shared.clone(),
            jedi::state::machines::REFRESH,
        )),
        None => warn!("MACHINE_READER_DB_URL unset; every VM and Kasm workspace is refused"),
    }
    shared
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::registry()
        .with(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| format!("{}=info", env!("CARGO_CRATE_NAME")).into()),
        )
        .with(tracing_subscriber::fmt::layer())
        .init();

    let host = env_or("HTTP_HOST", "0.0.0.0");
    let port: u16 = env_or("PORT", "8080").parse()?;
    let addr: SocketAddr = format!("{host}:{port}").parse()?;

    let supabase_url = env("SUPABASE_URL").context("SUPABASE_URL")?;
    let anon_key = env("SUPABASE_ANON_KEY").context("SUPABASE_ANON_KEY")?;
    let jwks_uri = env("SUPABASE_JWKS_URI").unwrap_or_else(|| {
        format!(
            "{}/auth/v1/.well-known/jwks.json",
            supabase_url.trim_end_matches('/')
        )
    });

    // No HS256 secret: the signing secret stays in GoTrue.
    let verifier = JwtVerifier::new(
        jwks_uri,
        None,
        env("SUPABASE_JWT_ISSUER"),
        Some("authenticated".into()),
    );
    verifier.start(Duration::from_secs(300)).await;
    let sessions = JwtCache::new(supabase_url, anon_key);
    tokio::spawn(sessions.clone().run_cleanup_task());

    let state = Arc::new(AppState {
        gate: auth::Gate::new(verifier, sessions),
        tickets: Tickets::default(),
        kube: kube()?,
        machines: machine_inventory(),
        kasm: kasm()?,
        guac: guac()?,
        hub: Arc::default(),
    });

    let listener = tokio::net::TcpListener::bind(addr).await?;
    info!(%addr, "desktop-proxy listening");
    axum::serve(listener, app::router(state))
        .with_graceful_shutdown(shutdown())
        .await?;
    Ok(())
}

async fn shutdown() {
    use tokio::signal::unix::{SignalKind, signal};
    match signal(SignalKind::terminate()) {
        Ok(mut term) => {
            tokio::select! {
                _ = tokio::signal::ctrl_c() => {}
                _ = term.recv() => {}
            }
        }
        Err(_) => {
            let _ = tokio::signal::ctrl_c().await;
        }
    }
}
