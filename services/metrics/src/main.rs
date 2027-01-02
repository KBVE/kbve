mod advisor;
mod auth;
mod backups;
mod config;
mod error;
mod joblog;
mod mask;
mod public;
mod queue;
mod redact;
mod rest;
mod schedules;
mod standing;
mod state;
mod telemetry;
mod triage;

use std::sync::Arc;

use axum::http::{HeaderValue, Method, header};
use tokio::sync::oneshot;
use tower_http::cors::{AllowOrigin, CorsLayer};
use tower_http::limit::RequestBodyLimitLayer;
use tower_http::trace::TraceLayer;
use tracing_subscriber::EnvFilter;

use crate::auth::StaffAuth;
use crate::config::Config;
use crate::queue::queue;
use crate::state::{AppState, Sinks, spawn_flusher};

fn origin_allowed(allowed: &[String], origin: &str) -> bool {
    allowed.iter().any(|entry| {
        if let Some((scheme, host_pat)) = entry.split_once("://") {
            if let Some(suffix) = host_pat.strip_prefix("*.") {
                return origin
                    .strip_prefix(scheme)
                    .and_then(|rest| rest.strip_prefix("://"))
                    .is_some_and(|host| {
                        host.strip_suffix(suffix)
                            .is_some_and(|lead| lead.ends_with('.') && lead.len() > 1)
                    });
            }
        }
        entry == origin
    })
}

fn cors_layer(cfg: &Config) -> CorsLayer {
    let allow = if cfg.allowed_origins.is_empty() {
        tracing::warn!(
            "METRICS_ALLOWED_ORIGINS unset — CORS allows any origin; set it in production"
        );
        AllowOrigin::any()
    } else {
        let allowed = cfg.allowed_origins.clone();
        AllowOrigin::predicate(move |origin: &HeaderValue, _| {
            origin.to_str().is_ok_and(|o| origin_allowed(&allowed, o))
        })
    };
    CorsLayer::new()
        .allow_origin(allow)
        .allow_methods([Method::GET, Method::POST])
        .allow_headers([header::CONTENT_TYPE, header::AUTHORIZATION])
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let _ = dotenvy::dotenv();
    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| EnvFilter::new("met=info"))
                .add_directive(jedi::jwks::HS256_LOG.parse().expect("a log directive")),
        )
        .json()
        .init();

    let cfg = Config::from_env();
    let ch = jedi::state::sidecar::ClickHouseConfig::from_env();
    tracing::info!(database = %ch.database, url = %ch.url, "clickhouse configured");

    match std::env::args().nth(1).as_deref() {
        None => {}
        Some("triage") => return triage::run(&cfg, &ch).await,
        Some("advisor") => return advisor::run(&ch).await,
        Some(other) => {
            anyhow::bail!("unknown subcommand {other:?}; expected none, `triage` or `advisor`")
        }
    }

    let auth = StaffAuth::from_env();
    tracing::info!(read_api = auth.is_some(), "staff read api");

    // One queue and one flusher per lens; see Sinks.
    let (errors_tx, errors_rx) = queue(cfg.channel_capacity, cfg.queue_max_bytes);
    let (perf_tx, perf_rx) = queue(cfg.channel_capacity, cfg.queue_max_bytes);
    let (events_tx, events_rx) = queue(cfg.channel_capacity, cfg.queue_max_bytes);
    let max_body = cfg.max_body_bytes;
    let metrics_port = cfg.metrics_port;
    let cors = cors_layer(&cfg);
    let addr = format!("{}:{}", cfg.host, cfg.port);

    // Prometheus: install the recorder, expose /metrics on a side port, and
    // wrap the ingest router so HTTP request metrics are captured too.
    let (metric_layer, metric_handle) =
        jedi::entity::pipe_prometheus::build_metrics_layer("metrics");
    tokio::spawn(jedi::entity::pipe_prometheus::serve_metrics(
        jedi::entity::pipe_prometheus::MetricsConfig {
            service_name: "metrics",
            port: metrics_port,
        },
        metric_handle,
    ));

    let (errors_shutdown_tx, errors_shutdown_rx) = oneshot::channel();
    let (perf_shutdown_tx, perf_shutdown_rx) = oneshot::channel();
    let (events_shutdown_tx, events_shutdown_rx) = oneshot::channel();
    let state = Arc::new(AppState::new(
        cfg,
        ch,
        Sinks {
            errors: errors_tx,
            perf: perf_tx,
            events: events_tx,
        },
        auth,
    ));
    let flushers = vec![
        spawn_flusher(
            state.clone(),
            errors_rx,
            state.cfg.errors_table.clone(),
            errors_shutdown_rx,
        ),
        spawn_flusher(
            state.clone(),
            perf_rx,
            state.cfg.perf_table.clone(),
            perf_shutdown_rx,
        ),
        spawn_flusher(
            state.clone(),
            events_rx,
            state.cfg.events_table.clone(),
            events_shutdown_rx,
        ),
    ];

    let app = rest::router(state)
        .layer(cors)
        .layer(RequestBodyLimitLayer::new(max_body))
        .layer(metric_layer)
        .layer(TraceLayer::new_for_http());

    let listener = tokio::net::TcpListener::bind(&addr).await?;
    tracing::info!(%addr, "metrics ingest listening");
    axum::serve(listener, app)
        .with_graceful_shutdown(shutdown_signal())
        .await?;

    // Drain buffered telemetry before exit.
    tracing::info!("shutdown signal received; draining telemetry buffers");
    let _ = errors_shutdown_tx.send(());
    let _ = perf_shutdown_tx.send(());
    let _ = events_shutdown_tx.send(());
    for flusher in flushers {
        let _ = flusher.await;
    }
    Ok(())
}

async fn shutdown_signal() {
    let ctrl_c = async {
        let _ = tokio::signal::ctrl_c().await;
    };

    #[cfg(unix)]
    let terminate = async {
        match tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()) {
            Ok(mut sig) => {
                sig.recv().await;
            }
            Err(_) => std::future::pending::<()>().await,
        }
    };

    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();

    tokio::select! {
        _ = ctrl_c => {}
        _ = terminate => {}
    }
}

#[cfg(test)]
mod tests {
    use super::origin_allowed;

    #[test]
    fn exact_match() {
        let allowed = vec!["https://arpg.kbve.com".to_string()];
        assert!(origin_allowed(&allowed, "https://arpg.kbve.com"));
        assert!(!origin_allowed(&allowed, "https://evil.kbve.com"));
    }

    #[test]
    fn wildcard_subdomain() {
        let allowed = vec!["https://*.discordsays.com".to_string()];
        assert!(origin_allowed(&allowed, "https://12345.discordsays.com"));
        assert!(!origin_allowed(&allowed, "https://evildiscordsays.com"));
        assert!(!origin_allowed(&allowed, "http://12345.discordsays.com"));
        assert!(!origin_allowed(&allowed, "https://discordsays.com"));
    }

    #[test]
    fn mixed_list() {
        let allowed = vec![
            "https://kbve.com".to_string(),
            "https://*.discordsays.com".to_string(),
        ];
        assert!(origin_allowed(&allowed, "https://kbve.com"));
        assert!(origin_allowed(&allowed, "https://x.discordsays.com"));
        assert!(!origin_allowed(&allowed, "https://jobs.kbve.com"));
    }
}
