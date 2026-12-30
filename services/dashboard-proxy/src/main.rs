//! dashboard-proxy -- kbve.com's `/dashboard/<svc>/proxy` routes and `/api/v1/reel/*`, moved out of
//! axum-kbve so each upstream gets only the credential it needs.

mod app;
mod auth;
mod cluster;
mod deployments;
mod forward;
mod gauges;
mod ghosts;
mod machines;
mod overlay;
mod policy;
mod reach;
mod reads;
mod reel;
mod runners;
mod schedules;
mod sessions;
#[cfg(test)]
mod tests;

mod health;

use std::collections::HashMap;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use anyhow::Context;
use jedi::jwks::JwtVerifier;
use jedi::jwt_cache::JwtCache;
use jedi::machine_access::SharedInventory;
use jedi::state::sidecar::ClickHouseConfig;
use serde::Deserialize;
use tracing::{info, warn};
use tracing_subscriber::{layer::SubscriberExt, util::SubscriberInitExt};

use crate::app::{Accounts, AppState};
use crate::forward::{ClientOpts, Cred, Upstream, client};
use crate::policy::Svc;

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

fn secs(connect: u64, total: u64) -> ClientOpts {
    ClientOpts {
        connect: Duration::from_secs(connect),
        total: Duration::from_secs(total),
        ca_pem: None,
    }
}

#[derive(Deserialize)]
struct Tenant {
    id: String,
    upstream: String,
    guid_env: Option<String>,
    docs: Option<String>,
}

fn upstreams(supabase_url: &str, anon_key: &str) -> anyhow::Result<HashMap<Svc, Upstream>> {
    let mut map = HashMap::new();

    map.insert(
        Svc::Edge,
        Upstream::new(
            env("EDGE_UPSTREAM_URL")
                .unwrap_or_else(|| format!("{}/functions/v1", supabase_url.trim_end_matches('/'))),
            Cred::Caller,
            client(secs(5, 15))?,
        )
        .with_header("apikey", anon_key)?,
    );
    for (svc, name, cred, opts) in [
        (
            Svc::Workflows,
            "WINDMILL_GATE_URL",
            Cred::Caller,
            secs(10, 60),
        ),
        (
            Svc::Firecracker,
            "FIRECRACKER_CTL_URL",
            Cred::None,
            secs(10, 30),
        ),
        (
            Svc::FirecrackerNet,
            "FIRECRACKER_CTL_NET_URL",
            Cred::None,
            secs(10, 30),
        ),
        (
            Svc::Grafana,
            "GRAFANA_UPSTREAM_URL",
            Cred::None,
            secs(5, 15),
        ),
    ] {
        match env(name) {
            Some(url) => {
                map.insert(svc, Upstream::new(url, cred, client(opts)?));
            }
            None => warn!("{name} unset; its proxy is off"),
        }
    }

    match env("ARGOCD_AUTH_TOKEN") {
        Some(token) => {
            let ca_pem = match env("ARGOCD_CA_CERT_PATH") {
                Some(p) => Some(std::fs::read(&p).with_context(|| format!("reading {p}"))?),
                None => None,
            };
            map.insert(
                Svc::Argo,
                Upstream::new(
                    need("ARGOCD_UPSTREAM_URL")?,
                    Cred::Bearer(token),
                    client(ClientOpts {
                        ca_pem,
                        ..secs(10, 120)
                    })?,
                ),
            );
        }
        None => warn!("ARGOCD_AUTH_TOKEN unset; argo proxy off"),
    }

    match env("FORGEJO_AUTH_TOKEN") {
        Some(token) => {
            map.insert(
                Svc::Forgejo,
                Upstream::new(
                    need("FORGEJO_UPSTREAM_URL")?,
                    Cred::Bearer(token),
                    client(secs(5, 15))?,
                ),
            );
        }
        None => warn!("FORGEJO_AUTH_TOKEN unset; forgejo proxy off"),
    }

    match env("CUBE_API_TOKEN") {
        Some(token) => {
            let base = need("CUBE_UPSTREAM_URL")?;
            map.insert(
                Svc::Cube,
                Upstream::new(
                    format!("{}/cubejs-api/v1", base.trim_end_matches('/')),
                    Cred::Bearer(token),
                    client(secs(5, 30))?,
                ),
            );
        }
        None => warn!("CUBE_API_TOKEN unset; cube proxy off"),
    }

    match env("AGENT_UPSTREAM_URL") {
        Some(url) => {
            map.insert(
                Svc::Agent,
                Upstream::new(url, Cred::Caller, client(secs(5, 15))?),
            );
        }
        None => warn!("AGENT_UPSTREAM_URL unset; agent proxy off"),
    }

    map.insert(
        Svc::Vibeshine,
        Upstream::new(
            need("VIBESHINE_UPSTREAM_URL")?,
            vibeshine_cred("VIBESHINE_API_TOKEN"),
            vibeshine_client(Some(Duration::from_secs(30)), VIBESHINE_IDLE)?,
        ),
    );

    let sa = PathBuf::from(env_or(
        "KUBE_SA_DIR",
        "/var/run/secrets/kubernetes.io/serviceaccount",
    ));
    match std::fs::read(sa.join("ca.crt")) {
        Ok(ca) => {
            map.insert(
                Svc::Vm,
                Upstream::new(
                    env_or("KUBE_API_URL", "https://kubernetes.default.svc"),
                    Cred::TokenFile(sa.join("token")),
                    client(ClientOpts {
                        ca_pem: Some(ca),
                        ..secs(10, 30)
                    })?,
                ),
            );
        }
        Err(e) => warn!(error = %e, "no service account; vm proxy off"),
    }

    Ok(map)
}

fn vibeshine_cred(token_env: &str) -> Cred {
    env(token_env).map_or(Cred::None, Cred::Bearer)
}

/// The Vibeshine host by its machine slug. Until `MACHINE_READER_DB_URL` is set
/// and read, it is refused.
fn vibeshine_machine() -> anyhow::Result<machines::Vibeshine> {
    let inventory = Arc::new(SharedInventory::default());
    match env("MACHINE_READER_DB_URL") {
        Some(url) => drop(jedi::state::machines::spawn(
            url,
            inventory.clone(),
            jedi::state::machines::REFRESH,
        )),
        None => warn!("MACHINE_READER_DB_URL unset; the Vibeshine host is refused"),
    }
    Ok(machines::Vibeshine {
        inventory,
        slug: need("VIBESHINE_MACHINE")?,
        secret: env_or("VIBESHINE_SECRET", "vibeshine-config"),
    })
}

/// Off without `VIBESHINE_SERVERINFO_URL`.
fn vibeshine_hevc() -> anyhow::Result<Option<gauges::Hevc>> {
    let Some(url) = env("VIBESHINE_SERVERINFO_URL") else {
        warn!("VIBESHINE_SERVERINFO_URL unset; HEVC is not watched");
        return Ok(None);
    };
    let client = vibeshine_client(None, VIBESHINE_IDLE)?;
    Ok(Some(gauges::watch_hevc(client, url, health::EVERY)))
}

/// The host's ICE stream sends a keepalive every 2s, so this long a silence is
/// a host that has gone.
const VIBESHINE_IDLE: Duration = Duration::from_secs(60);

/// How long a late reply to an open is still listened for.
const VIBESHINE_SLOW: Duration = Duration::from_secs(300);

/// Vibeshine closes a connection idle for 5s, the player's own polling interval;
/// one reused as it closes fails the call.
const VIBESHINE_POOL_IDLE: Duration = Duration::from_secs(2);

/// Vibeshine serves a self-signed cert on the WireGuard tunnel, whose own
/// encryption is what the hop relies on.
fn vibeshine_client(total: Option<Duration>, idle: Duration) -> anyhow::Result<reqwest::Client> {
    let mut b = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .connect_timeout(Duration::from_secs(5))
        .read_timeout(idle)
        .pool_idle_timeout(VIBESHINE_POOL_IDLE)
        .danger_accept_invalid_certs(true)
        .http1_only();
    if let Some(t) = total {
        b = b.timeout(t);
    }
    Ok(b.build()?)
}

fn chuckrpg() -> anyhow::Result<HashMap<String, app::Tenant>> {
    let mut map = HashMap::new();
    let Some(raw) = env("CHUCKRPG_TENANTS") else {
        return Ok(map);
    };
    let tenants: Vec<Tenant> = serde_json::from_str(&raw).context("CHUCKRPG_TENANTS")?;
    for t in tenants {
        let mut up = Upstream::new(t.upstream, Cred::None, client(secs(5, 15))?);
        match t.guid_env.as_deref().and_then(env) {
            Some(guid) => up = up.with_header("x-customerguid", guid.trim())?,
            None => warn!(tenant = %t.id, "no customer guid; ROWS will refuse /api/System/*"),
        }
        let docs = t
            .docs
            .map(|base| anyhow::Ok(Upstream::new(base, Cred::None, client(secs(5, 15))?)))
            .transpose()?;
        map.insert(t.id, app::Tenant { api: up, docs });
    }
    Ok(map)
}

/// Off without `REEL_API_TOKEN`. The media key falls back to it, as in
/// axum-kbve, so tokens minted there verify here.
fn reel() -> anyhow::Result<Option<reel::Reel>> {
    let Some(token) = env("REEL_API_TOKEN") else {
        warn!("REEL_API_TOKEN unset; reel proxy off");
        return Ok(None);
    };
    let secret = env("REEL_MEDIA_TOKEN_SECRET").unwrap_or_else(|| token.clone());
    // No total timeout: a stream or an archive runs as long as the viewer.
    let http = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .connect_timeout(Duration::from_secs(5))
        .http1_only()
        .build()?;
    let up = Upstream::new(need("REEL_UPSTREAM_URL")?, Cred::Bearer(token), http);
    Ok(Some(reel::Reel::new(up, secret)))
}

/// Off without `GITLAB_SCHEDULES_TOKEN`.
fn schedules() -> anyhow::Result<Option<schedules::Schedules>> {
    let Some(token) = env("GITLAB_SCHEDULES_TOKEN") else {
        warn!("GITLAB_SCHEDULES_TOKEN unset; pipeline schedules off");
        return Ok(None);
    };
    Ok(Some(schedules::Schedules::new(
        &env_or("GITLAB_API_URL", "https://gitlab.com/api/v4"),
        &need("GITLAB_PROJECT_ID")?,
        &need("GITLAB_PROJECT_URL")?,
        token,
        client(secs(5, 15))?,
    )))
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
    let sessions = JwtCache::new(supabase_url.clone(), anon_key.clone());
    tokio::spawn(sessions.clone().run_cleanup_task());

    let (clickhouse, explicit) = ClickHouseConfig::from_env_resolved();
    let clickhouse = explicit.then_some(clickhouse);
    if clickhouse.is_none() {
        warn!("CLICKHOUSE_ENDPOINT unset; clickhouse reads off");
    }

    let prometheus = match env("PROMETHEUS_URL") {
        Some(url) => Some(cluster::Prometheus::new(url, client(secs(5, 15))?)),
        None => {
            warn!("PROMETHEUS_URL unset; cluster gauges off");
            None
        }
    };

    let vibeshine_url = need("VIBESHINE_UPSTREAM_URL")?;
    let state = Arc::new(AppState {
        gate: auth::Gate::new(verifier, sessions).with_keys(jedi::api_key::init_api_key_resolver(
            supabase_url.clone(),
            anon_key.clone(),
        )),
        upstreams: upstreams(&supabase_url, &anon_key)?,
        chuckrpg: chuckrpg()?,
        clickhouse,
        prometheus,
        accounts: Accounts::new(&supabase_url, anon_key, client(secs(5, 10))?),
        vibeshine_health: health::Health::start(
            vibeshine_client(None, VIBESHINE_IDLE)?,
            &vibeshine_url,
            vibeshine_cred("VIBESHINE_WEBRTC_TOKEN"),
            vibeshine_cred("VIBESHINE_API_TOKEN"),
            health::EVERY,
        )
        .with_hevc(vibeshine_hevc()?),
        vibeshine_webrtc: Upstream::new(
            vibeshine_url.clone(),
            vibeshine_cred("VIBESHINE_WEBRTC_TOKEN"),
            vibeshine_client(None, VIBESHINE_IDLE)?,
        ),
        vibeshine_open: Upstream::new(
            vibeshine_url.clone(),
            vibeshine_cred("VIBESHINE_WEBRTC_TOKEN"),
            vibeshine_client(None, VIBESHINE_SLOW)?,
        ),
        vibeshine_open_wait: VIBESHINE_IDLE,
        vibeshine_open_deadline: VIBESHINE_SLOW,
        vibeshine_reach: reach::Reach::new(env("VIBESHINE_PUBLIC_HOST")),
        vibeshine_sessions: sessions::Sessions::default(),
        vibeshine_ghosts: ghosts::Ghosts::new(ghosts::WINDOW),
        vibeshine_machine: vibeshine_machine()?,
        reel: reel()?,
        schedules: schedules()?,
    });

    let ghosts = state.vibeshine_ghosts.clone();
    let listener = tokio::net::TcpListener::bind(addr).await?;
    info!(%addr, "dashboard-proxy listening");
    axum::serve(listener, app::router(state))
        .with_graceful_shutdown(async move {
            shutdown().await;
            ghosts.stop();
        })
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
