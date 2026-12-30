//! The HTTP surface: a tuned listener, the static router and /health.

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

use crate::site::{StaticConfig, build_static_router};

pub async fn serve() -> Result<()> {
    let host = std::env::var("HTTP_HOST").unwrap_or_else(|_| "0.0.0.0".into());
    // 8080 because that is the port the deployment and the service both name.
    let port: u16 = std::env::var("PORT")
        .or_else(|_| std::env::var("HTTP_PORT"))
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(8080);
    let addr: SocketAddr = format!("{host}:{port}").parse()?;

    let config = StaticConfig::from_env();
    // Fail here rather than serve 404s: an image whose dist/ did not make it in
    // is broken in a way no request will ever fix.
    config.validate()?;

    let listener = tuned_listener(addr)?;

    info!(
        static_dir = %config.base_dir.display(),
        "herbmail-web listening on http://{addr}"
    );

    axum::serve(listener, router(&config))
        .with_graceful_shutdown(shutdown_signal())
        .await?;

    Ok(())
}

/// The path without its query, which is the visitor's own business.
fn request_span(req: &Request) -> tracing::Span {
    tracing::info_span!("request", method = %req.method(), path = %req.uri().path())
}

pub fn router(config: &StaticConfig) -> Router {
    let max_inflight: usize = num_cpus::get().max(1) * 1024;

    let middleware = tower::ServiceBuilder::new()
        .layer(tower_http::trace::TraceLayer::new_for_http().make_span_with(request_span))
        // The gateway does not add these, and the site is a login surface.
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
        .timeout(Duration::from_secs(12))
        .layer(tower_http::limit::RequestBodyLimitLayer::new(64 * 1024));

    build_static_router(config)
        .route("/health", get(health))
        .layer(axum::middleware::from_fn(cache_headers))
        .layer(middleware)
}

/// Plain text, because the deployment's probe reads it as a string.
async fn health() -> impl IntoResponse {
    "OK"
}

/// Cache-Control by path. The content-hashed bundles may be held forever;
/// everything else must be revalidated, or a deploy is invisible until the
/// caches in front of it expire.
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
    } else if path == "/health" {
        "no-store"
    } else {
        "public, max-age=0, must-revalidate"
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
    use axum::http::{Request as HttpRequest, StatusCode};
    use std::path::PathBuf;
    use tower::ServiceExt;

    /// The parts of an Astro build this server makes promises about.
    fn dist() -> tempfile::TempDir {
        let dir = tempfile::tempdir().expect("tempdir");
        let base = dir.path();
        std::fs::write(base.join("index.html"), "<html>home</html>").unwrap();
        std::fs::write(base.join("404.html"), "<html>missing</html>").unwrap();
        std::fs::create_dir(base.join("inbox")).unwrap();
        std::fs::write(base.join("inbox/index.html"), "<html>inbox</html>").unwrap();
        std::fs::create_dir(base.join("_astro")).unwrap();
        std::fs::write(base.join("_astro/page.abc123.js"), "export{}").unwrap();
        dir
    }

    fn config(dir: &tempfile::TempDir) -> StaticConfig {
        StaticConfig {
            base_dir: dir.path().to_path_buf(),
            // The fixture ships no .br/.gz pair, and the lookup falling back is
            // not what these tests are about.
            precompressed: false,
        }
    }

    async fn get(dir: &tempfile::TempDir, path: &str) -> Response {
        router(&config(dir))
            .oneshot(
                HttpRequest::builder()
                    .uri(path)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap()
    }

    #[tokio::test]
    async fn a_directory_route_serves_its_index() {
        let dir = dist();
        assert_eq!(get(&dir, "/").await.status(), StatusCode::OK);
        assert_eq!(get(&dir, "/inbox/").await.status(), StatusCode::OK);
    }

    /// The Caddyfile this replaced answered 200 here, because `try_files`
    /// rewrites the request rather than failing it. A broken link that answers
    /// 200 is one nothing will ever report.
    #[tokio::test]
    async fn a_path_with_no_page_behind_it_is_a_404() {
        let dir = dist();
        let response = get(&dir, "/this-path-does-not-exist").await;
        assert_eq!(response.status(), StatusCode::NOT_FOUND);

        let body = axum::body::to_bytes(response.into_body(), 64 * 1024)
            .await
            .unwrap();
        assert_eq!(
            std::str::from_utf8(&body).unwrap(),
            "<html>missing</html>",
            "the site's own 404 page is not what was served"
        );
    }

    #[tokio::test]
    async fn only_the_hashed_bundles_are_cached_forever() {
        let dir = dist();
        let cache = |r: &Response| {
            r.headers()
                .get(header::CACHE_CONTROL)
                .unwrap()
                .to_str()
                .unwrap()
                .to_owned()
        };

        assert_eq!(
            cache(&get(&dir, "/_astro/page.abc123.js").await),
            "public, max-age=31536000, immutable"
        );
        assert_eq!(
            cache(&get(&dir, "/_astro/gone.abc123.js").await),
            "no-store",
            "a miss may be answered by the previous release; it must not be held"
        );
        assert_eq!(
            cache(&get(&dir, "/").await),
            "public, max-age=0, must-revalidate",
            "a page held by a cache makes a deploy invisible"
        );
    }

    #[tokio::test]
    async fn every_response_carries_the_headers_the_gateway_does_not_add() {
        let dir = dist();
        for path in ["/", "/this-path-does-not-exist"] {
            let response = get(&dir, path).await;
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

    #[tokio::test]
    async fn health_answers_without_touching_the_disk() {
        let dir = dist();
        let response = get(&dir, "/health").await;
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(response.headers()[header::CACHE_CONTROL], "no-store");
    }

    #[test]
    fn a_missing_dist_is_refused_at_boot() {
        let config = StaticConfig {
            base_dir: PathBuf::from("/nonexistent/dist"),
            precompressed: true,
        };
        assert!(config.validate().is_err());
    }

    #[derive(Clone, Default)]
    struct Log(std::sync::Arc<std::sync::Mutex<Vec<u8>>>);

    impl std::io::Write for Log {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            self.0.lock().unwrap().extend_from_slice(bytes);
            Ok(bytes.len())
        }

        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    #[test]
    fn the_request_log_names_the_path_without_its_query() {
        let log = Log::default();
        let writer = log.clone();
        let subscriber = tracing_subscriber::fmt()
            .with_writer(move || writer.clone())
            .finish();
        tracing::subscriber::with_default(subscriber, || {
            let req = HttpRequest::get("/login/?next=placeholder")
                .body(Body::empty())
                .unwrap();
            request_span(&req).in_scope(|| tracing::info!("seen"));
        });
        let text = String::from_utf8(log.0.lock().unwrap().clone()).unwrap();
        assert!(text.contains("/login/"), "{text}");
        assert!(!text.contains("placeholder"), "{text}");
    }
}
