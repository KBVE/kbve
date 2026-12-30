//! The HTTP surface: a tuned listener, the static router, /api/v1 and /health.

use anyhow::Result;
use std::{net::SocketAddr, time::Duration};

use axum::{
    Router,
    extract::Request,
    http::{HeaderName, HeaderValue, header},
    middleware::Next,
    response::{IntoResponse, Response},
    routing::get,
};
use tokio::net::TcpListener;
use tower_http::set_header::SetResponseHeaderLayer;
use tracing::info;

use crate::api::{self, ApiState};
use crate::static_site::{StaticConfig, build_static_router, corp_static_assets};

pub async fn serve() -> Result<()> {
    let host = std::env::var("HTTP_HOST").unwrap_or_else(|_| "0.0.0.0".into());
    // 4321 because that is the port the deployment, the service and the e2e
    // suite all name; it was Astro's dev port before it was anything else.
    let port: u16 = std::env::var("PORT")
        .or_else(|_| std::env::var("HTTP_PORT"))
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(4321);
    let addr: SocketAddr = format!("{host}:{port}").parse()?;

    let config = StaticConfig::from_env();
    // Fail here rather than serve 404s: an image whose dist/ did not make it in
    // is broken in a way no request will ever fix.
    config.validate()?;

    let api_state = ApiState::from_env();
    if api_state.is_none() {
        info!("no SUPABASE_URL/keys in the environment: /api/v1 will answer 503");
    }

    let listener = tuned_listener(addr)?;

    info!(
        static_dir = %config.base_dir.display(),
        "memesh-web listening on http://{addr}"
    );

    axum::serve(listener, router(&config, api_state))
        .with_graceful_shutdown(shutdown_signal())
        .await?;

    Ok(())
}

pub fn router(config: &StaticConfig, api_state: Option<std::sync::Arc<ApiState>>) -> Router {
    let max_inflight: usize = num_cpus::get().max(1) * 1024;

    let middleware = tower::ServiceBuilder::new()
        .layer(
            tower_http::trace::TraceLayer::new_for_http().make_span_with(
                tower_http::trace::DefaultMakeSpan::new().level(tracing::Level::INFO),
            ),
        )
        .layer(SetResponseHeaderLayer::overriding(
            header::X_CONTENT_TYPE_OPTIONS,
            HeaderValue::from_static("nosniff"),
        ))
        .layer(SetResponseHeaderLayer::overriding(
            header::X_FRAME_OPTIONS,
            HeaderValue::from_static("DENY"),
        ))
        .layer(SetResponseHeaderLayer::overriding(
            HeaderName::from_static("referrer-policy"),
            HeaderValue::from_static("strict-origin-when-cross-origin"),
        ))
        // A day, and this host only: a browser keeps a long pin for its full max-age.
        .layer(SetResponseHeaderLayer::overriding(
            header::STRICT_TRANSPORT_SECURITY,
            HeaderValue::from_static("max-age=86400"),
        ))
        .layer(axum::error_handling::HandleErrorLayer::new(
            |err: tower::BoxError| async move {
                if err.is::<tower::timeout::error::Elapsed>() {
                    (axum::http::StatusCode::REQUEST_TIMEOUT, "request timed out")
                } else if err.is::<tower::load_shed::error::Overloaded>() {
                    (
                        axum::http::StatusCode::SERVICE_UNAVAILABLE,
                        "service overloaded",
                    )
                } else {
                    tracing::warn!(error = %err, "middleware error");
                    (
                        axum::http::StatusCode::INTERNAL_SERVER_ERROR,
                        "internal server error",
                    )
                }
            },
        ))
        // Shed at the shared limit; the timeout counts only admitted work.
        .load_shed()
        .layer(tower::limit::GlobalConcurrencyLimitLayer::new(max_inflight))
        // Longer than the 8s reqwest timeout in front of the edge function, so
        // an upstream that is merely slow surfaces as its own 502 rather than
        // as this layer's timeout, which says nothing about which hop failed.
        .timeout(Duration::from_secs(12))
        .layer(tower_http::limit::RequestBodyLimitLayer::new(1024 * 1024));

    let public_router = Router::new()
        .route("/health", get(health))
        .route("/api/health", get(api_health));

    build_static_router(config)
        .merge(api::router(api_state))
        .merge(public_router)
        .layer(axum::middleware::from_fn(corp_static_assets))
        .layer(axum::middleware::from_fn(cache_headers))
        .layer(middleware)
}

/// Plain text, because the deployment's probe and the e2e suite both read it as
/// a string. The version lives on /api/health, which is where something that
/// wants to know what is running asks.
async fn health() -> impl IntoResponse {
    "OK"
}

async fn api_health() -> impl IntoResponse {
    axum::Json(serde_json::json!({
        "status": "ok",
        "service": "memesh-web",
        "version": env!("CARGO_PKG_VERSION"),
    }))
}

/// Cache-Control by path. Everything the site serves is built, so the only
/// question is how long a client may hold it: forever for the content-hashed
/// bundles, a day for pages, and nothing at all for the API, whose answers are
/// counters that change under it.
/// A miss is never held: a hashed name 404s on a pod still running the last
/// release, and `immutable` on that answer breaks the page for a year.
async fn cache_headers(request: Request, next: Next) -> Response {
    let path = request.uri().path().to_owned();
    let mut response = next.run(request).await;

    let status = response.status();
    let cache_value = if status.is_client_error() || status.is_server_error() {
        "no-store"
    } else if path.starts_with("/_astro/") {
        "public, max-age=31536000, immutable"
    } else if path.starts_with("/api/") || path == "/health" {
        "no-store"
    } else {
        "public, max-age=86400"
    };

    response
        .headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static(cache_value));

    response
}

/// A listener with a deeper accept queue than the default, and TCP_NODELAY set
/// before the first accept rather than per connection.
fn tuned_listener(addr: SocketAddr) -> Result<TcpListener> {
    let socket = socket2::Socket::new(
        socket2::Domain::for_address(addr),
        socket2::Type::STREAM,
        Some(socket2::Protocol::TCP),
    )?;
    socket.set_reuse_address(true)?;
    socket.set_tcp_nodelay(true)?;
    socket.set_nonblocking(true)?;
    socket.bind(&addr.into())?;
    socket.listen(1024)?;

    Ok(TcpListener::from_std(std::net::TcpListener::from(socket))?)
}

async fn shutdown_signal() {
    let ctrl_c = async {
        tokio::signal::ctrl_c()
            .await
            .expect("failed to install Ctrl+C handler");
    };

    #[cfg(unix)]
    let terminate = async {
        tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
            .expect("failed to install SIGTERM handler")
            .recv()
            .await;
    };

    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();

    tokio::select! {
        _ = ctrl_c => {},
        _ = terminate => {},
    }

    info!("shutting down");
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::body::Body;
    use axum::http::StatusCode;
    use std::path::PathBuf;
    use tower::ServiceExt;

    #[tokio::test]
    async fn every_response_carries_the_security_headers() {
        let config = StaticConfig {
            base_dir: PathBuf::from("/nonexistent/dist"),
            precompressed: false,
        };
        for (path, status) in [
            ("/health", StatusCode::OK),
            ("/this-path-does-not-exist", StatusCode::NOT_FOUND),
        ] {
            let request = Request::builder().uri(path).body(Body::empty()).unwrap();
            let response = router(&config, None).oneshot(request).await.unwrap();
            assert_eq!(response.status(), status, "{path}");
            let headers = response.headers();
            assert_eq!(headers[header::X_CONTENT_TYPE_OPTIONS], "nosniff");
            assert_eq!(headers[header::X_FRAME_OPTIONS], "DENY");
            assert_eq!(
                headers["referrer-policy"],
                "strict-origin-when-cross-origin"
            );
            assert_eq!(headers[header::STRICT_TRANSPORT_SECURITY], "max-age=86400");
        }
    }
}
