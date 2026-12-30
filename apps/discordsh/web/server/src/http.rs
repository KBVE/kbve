//! The HTTP surface: the static router, /health and /version.

use anyhow::Result;
use std::{net::SocketAddr, time::Duration};

use axum::{
    Router,
    extract::Request,
    http::{HeaderName, HeaderValue, header},
    middleware::Next,
    response::{IntoResponse, Json, Response},
    routing::get,
};
use serde_json::json;
use tokio::net::TcpListener;
use tower_http::set_header::SetResponseHeaderLayer;
use tracing::info;

use crate::static_site::{StaticConfig, build_static_router, is_immutable};

pub async fn serve() -> Result<()> {
    let host = std::env::var("HTTP_HOST").unwrap_or_else(|_| "0.0.0.0".into());
    let port: u16 = std::env::var("HTTP_PORT")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(4321);
    let addr: SocketAddr = format!("{host}:{port}").parse()?;

    let config = StaticConfig::from_env();
    // Fail here rather than serve 404s: an image whose dist/ did not make it in
    // is broken in a way no request will ever fix.
    config.validate()?;

    let listener = TcpListener::bind(addr).await?;

    info!(
        static_dir = %config.base_dir.display(),
        "discordsh-web listening on http://{addr}"
    );

    axum::serve(listener, router(&config))
        .with_graceful_shutdown(shutdown_signal())
        .await?;

    Ok(())
}

pub fn router(config: &StaticConfig) -> Router {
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
        .timeout(Duration::from_secs(10))
        .layer(tower_http::limit::RequestBodyLimitLayer::new(1024 * 1024));

    // /version is separate from /health on purpose: the footer reads it from a
    // browser and a probe reads /health from the kubelet, and the two should
    // not be able to change each other's shape.
    let public_router = Router::new()
        .route("/health", get(health))
        // Plain text, for a probe that wants a body it can compare without a
        // JSON parser -- the e2e suite is written against both spellings.
        .route("/healthz", get(healthz))
        .route("/version", get(version))
        .merge(crate::legal::router());

    build_static_router(config)
        .merge(public_router)
        .layer(axum::middleware::from_fn(cache_headers))
        .layer(middleware)
}

async fn health() -> impl IntoResponse {
    Json(json!({
        "status": "ok",
        "service": "discordsh-web",
        "version": env!("CARGO_PKG_VERSION"),
    }))
}

async fn healthz() -> impl IntoResponse {
    "ok"
}

async fn version() -> impl IntoResponse {
    Json(json!({ "version": env!("CARGO_PKG_VERSION") }))
}

/// A miss is never held: a hashed name 404s on a pod still running the last
/// release, and `immutable` on that answer breaks the page for a year.
async fn cache_headers(request: Request, next: Next) -> Response {
    let path = request.uri().path().to_owned();
    let mut response = next.run(request).await;

    let status = response.status();
    let cache_value = if status.is_client_error() || status.is_server_error() {
        "no-store"
    } else if status.is_redirection() {
        // A name can be pointed elsewhere or sold.
        "public, max-age=60"
    } else if is_immutable(&path) {
        "public, max-age=31536000, immutable"
    } else if path == "/health" || path == "/healthz" || path == "/version" {
        "no-store"
    } else if path == "/sw.js" {
        // no-store, not no-cache: Cloudflare caches no-cache .js at the edge and
        // rewrites its browser lifetime; a held worker would hold every fix to it.
        "no-store"
    } else if path.starts_with("/s/") || path.starts_with("/c/") || path.starts_with("/v/") {
        // Written from ballot per request; a day would pin a rename.
        "public, max-age=300"
    } else if path == "/sitemap-listings.xml" {
        "public, max-age=3600"
    } else {
        "public, max-age=86400"
    };

    response
        .headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static(cache_value));

    response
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

    info!("shutdown signal received");
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::body::Body;
    use axum::http::{Request as HttpRequest, StatusCode};
    use http_body_util::BodyExt;
    use std::path::PathBuf;
    use tower::ServiceExt;

    const VOTE_SHELL: &str = concat!(
        r#"<html><head><link rel="canonical" href="https://discord.sh/s/">"#,
        r#"<title>Listing | Discord.sh</title></head><body>vote shell"#,
        r#"<div class="dsv-ssr" data-vote-ssr></div></body></html>"#,
    );
    const LISTING_SHELL: &str = concat!(
        r#"<html><head><link rel="canonical" href="https://discord.sh/s/">"#,
        r#"<title>Listing | Discord.sh</title></head><body>listing shell"#,
        r#"<div class="dsl-ssr" data-listing-ssr></div></body></html>"#,
    );

    /// A dist/ shaped like the one the Dockerfile lays down. Written to a real
    /// directory rather than mocked: ServeDir is the thing under test, and it
    /// reads the filesystem.
    struct Dist(PathBuf);

    impl Dist {
        fn new(name: &str) -> Self {
            let dir = std::env::temp_dir().join(format!("discordsh-web-{name}"));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(dir.join("_astro")).unwrap();
            std::fs::write(dir.join("index.html"), "<html>home</html>").unwrap();
            std::fs::write(dir.join("404.html"), "<html>missing</html>").unwrap();
            std::fs::create_dir_all(dir.join("guides/getting-started")).unwrap();
            std::fs::write(
                dir.join("guides/getting-started/index.html"),
                "<html>guide</html>",
            )
            .unwrap();
            std::fs::write(dir.join("_astro/app.1234.css"), "body{}").unwrap();
            std::fs::write(
                dir.join("sw.js"),
                "self.addEventListener('fetch', () => {});",
            )
            .unwrap();
            std::fs::create_dir_all(dir.join("s")).unwrap();
            std::fs::write(dir.join("s/index.html"), LISTING_SHELL).unwrap();
            std::fs::create_dir_all(dir.join("v")).unwrap();
            std::fs::write(dir.join("v/index.html"), VOTE_SHELL).unwrap();
            std::fs::create_dir_all(dir.join("c/tech")).unwrap();
            std::fs::write(
                dir.join("c/tech/index.html"),
                "<html><head></head><body>tech<div data-category-ssr></div></body></html>",
            )
            .unwrap();
            Self(dir)
        }

        fn config(&self) -> StaticConfig {
            StaticConfig {
                base_dir: self.0.clone(),
                precompressed: false,
                ballot_url: None,
            }
        }
    }

    impl Drop for Dist {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    async fn get_path(config: &StaticConfig, path: &str) -> (StatusCode, Option<String>, String) {
        let response = router(config)
            .oneshot(
                HttpRequest::builder()
                    .uri(path)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        let status = response.status();
        let cache = response
            .headers()
            .get(header::CACHE_CONTROL)
            .map(|v| v.to_str().unwrap().to_owned());
        let body = response.into_body().collect().await.unwrap().to_bytes();
        (status, cache, String::from_utf8_lossy(&body).into_owned())
    }

    #[tokio::test]
    async fn a_page_is_its_index_html() {
        let dist = Dist::new("page");
        let config = dist.config();

        let (status, _, body) = get_path(&config, "/").await;
        assert_eq!(status, StatusCode::OK);
        assert!(body.contains("home"));

        let (status, _, body) = get_path(&config, "/guides/getting-started/").await;
        assert_eq!(status, StatusCode::OK);
        assert!(body.contains("guide"));
    }

    /// A path with no file behind it gets Astro's own 404 page, at a 404 --
    /// not an empty body, which is what a bare ServeDir answers with.
    #[tokio::test]
    async fn a_missing_page_is_the_404_page() {
        let dist = Dist::new("missing");
        let (status, _, body) = get_path(&dist.config(), "/nothing/here/").await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        assert!(body.contains("missing"));
    }

    #[tokio::test]
    async fn every_response_carries_the_security_headers() {
        let dist = Dist::new("security");
        for path in ["/", "/nothing/here/", "/tos"] {
            let response = router(&dist.config())
                .oneshot(
                    HttpRequest::builder()
                        .uri(path)
                        .body(Body::empty())
                        .unwrap(),
                )
                .await
                .unwrap();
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

    /// A policy path is answered here, never handed to the vanity lookup.
    #[tokio::test]
    async fn a_policy_path_redirects_to_kbve() {
        let dist = Dist::new("legal");
        let config = dist.config();
        for (path, to) in [
            ("/eula", "https://kbve.com/legal/eula/"),
            ("/tos/", "https://kbve.com/legal/tos/"),
            ("/terms", "https://kbve.com/legal/tos/"),
            ("/privacy", "https://kbve.com/legal/privacy/"),
            ("/legal", "https://kbve.com/legal/"),
        ] {
            let response = router(&config)
                .oneshot(
                    HttpRequest::builder()
                        .uri(path)
                        .body(Body::empty())
                        .unwrap(),
                )
                .await
                .unwrap();
            assert_eq!(response.status(), StatusCode::PERMANENT_REDIRECT, "{path}");
            assert_eq!(
                response.headers().get(header::LOCATION).unwrap(),
                to,
                "{path}"
            );
        }
    }

    #[tokio::test]
    async fn health_and_version_say_the_crate_version() {
        let dist = Dist::new("health");
        let config = dist.config();

        let (status, cache, body) = get_path(&config, "/health").await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(cache.as_deref(), Some("no-store"));
        assert!(body.contains(env!("CARGO_PKG_VERSION")));

        let (status, cache, body) = get_path(&config, "/healthz").await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(cache.as_deref(), Some("no-store"));
        assert_eq!(body, "ok");

        let (status, _, body) = get_path(&config, "/version").await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(
            body,
            format!(r#"{{"version":"{}"}}"#, env!("CARGO_PKG_VERSION"))
        );
    }

    /// The bundles name their own contents and the pages do not, so only one of
    /// the two may be held forever.
    #[tokio::test]
    async fn only_the_hashed_bundles_are_immutable() {
        let dist = Dist::new("cache");
        let config = dist.config();

        let (_, cache, _) = get_path(&config, "/_astro/app.1234.css").await;
        assert_eq!(
            cache.as_deref(),
            Some("public, max-age=31536000, immutable")
        );

        let (_, cache, _) = get_path(&config, "/").await;
        assert_eq!(cache.as_deref(), Some("public, max-age=86400"));

        let (status, cache, _) = get_path(&config, "/sw.js").await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(cache.as_deref(), Some("no-store"));
    }

    /// Every listing is the one shell, reached by any key the database could
    /// hold and by nothing else.
    #[tokio::test]
    async fn a_listing_page_is_the_shell() {
        let dist = Dist::new("listing");
        let config = dist.config();

        for path in ["/s/anime-lounge", "/s/900000000000000001/"] {
            let (status, cache, body) = get_path(&config, path).await;
            assert_eq!(status, StatusCode::OK, "{path}");
            assert_eq!(cache.as_deref(), Some("public, max-age=300"));
            assert!(body.contains("listing shell"));
        }
        let (_, _, body) = get_path(&config, "/s/anime-lounge").await;
        assert!(body.contains(r#"href="https://discord.sh/s/anime-lounge""#));

        for path in ["/s/Anime", "/s/a_b", "/s/anime/extra", "/s/%2e%2e"] {
            let (status, _, body) = get_path(&config, path).await;
            assert_eq!(status, StatusCode::NOT_FOUND, "{path}");
            assert!(body.contains("missing"), "{path}");
        }
    }

    /// A ballot on a loopback port, answering one listing, a 404, and one
    /// that takes longer than the page will wait.
    async fn fake_ballot() -> String {
        use axum::extract::Path;
        let app = Router::new()
            .route(
                "/api/v1/ballot/listings/900000000000000001/reviews",
                get(|| async {
                    Json(json!({
                        "reviews": [{ "username": "kim", "rating": 5, "body": "Great fun" }],
                        "total": 1,
                    }))
                }),
            )
            .route(
                "/api/v1/ballot/listings/{key}",
                get(|Path(key): Path<String>| async move {
                    match key.as_str() {
                        "anime-lounge" => Json(json!({
                            "listing_id": "900000000000000001",
                            "slug": "anime-lounge",
                            "name": "Anime <Lounge>",
                            "summary": "Chill",
                            "icon_url": "https://cdn.discordapp.com/icons/1/a.png",
                            "status": 1,
                            "kind": "server",
                            "member_count": 5400,
                            "rating_avg": 4.5,
                            "rating_count": 1,
                        }))
                        .into_response(),
                        "slow" => {
                            tokio::time::sleep(Duration::from_secs(5)).await;
                            Json(json!({ "name": "Too late", "listing_id": "1" })).into_response()
                        }
                        _ => (
                            axum::http::StatusCode::NOT_FOUND,
                            Json(json!({ "error": "Listing not found" })),
                        )
                            .into_response(),
                    }
                }),
            );
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        format!("http://{addr}")
    }

    #[tokio::test]
    async fn with_ballot_the_head_names_the_listing() {
        let dist = Dist::new("listing-ballot");
        let mut config = dist.config();
        config.ballot_url = Some(fake_ballot().await);

        let (status, _, body) = get_path(&config, "/s/anime-lounge").await;
        assert_eq!(status, StatusCode::OK);
        assert!(body.contains("<title>Anime &lt;Lounge&gt; | Discord.sh</title>"));
        assert!(body.contains("listing shell"));
        assert!(
            body.contains(r#"data-listing-ssr><script type="application/json" data-listing-json>"#)
        );
        assert!(body.contains(r#"<article class="dsl-page" data-listing="900000000000000001">"#));
        assert!(body.contains("<h1>Anime &lt;Lounge&gt;</h1>"));
        assert!(body.contains("<dd>5,400</dd>"));
        assert!(body.contains(r#"<div data-slot="reviews"><section class="dsl-reviews""#));
        assert!(body.contains("Great fun"));
        assert!(body.contains(r#"<script type="application/ld+json">"#));
        assert!(body.contains(r#""@type":"Organization""#));

        // Nothing under the key is a page of its own, written here.
        let (status, _, body) = get_path(&config, "/s/nobody").await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        assert!(body.contains("<title>Listing | Discord.sh</title>"));
        assert!(body.contains("<h1>Nothing listed here</h1>"));
        assert!(body.contains(r#"<meta name="robots" content="noindex">"#));
        assert!(!body.contains("application/ld+json"));

        // Too slow: the shell as built, and the island asks for itself.
        let started = std::time::Instant::now();
        let (status, _, body) = get_path(&config, "/s/slow").await;
        assert_eq!(status, StatusCode::OK);
        assert!(body.contains("<title>Listing | Discord.sh</title>"));
        assert!(body.contains("data-listing-ssr></div>"));
        assert!(started.elapsed() < Duration::from_secs(3));
    }

    /// Ballot up but refusing: the page says it cannot show the listing, and
    /// offers to try again.
    #[tokio::test]
    async fn a_ballot_error_is_the_cannot_be_shown_page() {
        let app = Router::new().route(
            "/api/v1/ballot/listings/{key}",
            get(|| async {
                (
                    axum::http::StatusCode::SERVICE_UNAVAILABLE,
                    Json(json!({ "error": "Not available yet" })),
                )
            }),
        );
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });

        let dist = Dist::new("listing-refused");
        let mut config = dist.config();
        config.ballot_url = Some(format!("http://{addr}"));
        let (status, _, body) = get_path(&config, "/s/anime-lounge").await;
        assert_eq!(status, StatusCode::OK);
        assert!(body.contains("<h1>This listing cannot be shown right now</h1>"));
        assert!(body.contains("data-retry"));
    }

    #[tokio::test]
    async fn a_vote_link_names_the_listing_and_points_at_its_page() {
        let dist = Dist::new("vote-page");
        let mut config = dist.config();
        config.ballot_url = Some(fake_ballot().await);

        let (status, cache, body) = get_path(&config, "/v/anime-lounge").await;
        assert_eq!(status, StatusCode::OK);
        assert!(body.contains("<title>Vote for Anime &lt;Lounge&gt; | Discord.sh</title>"));
        assert!(body.contains(r#"href="https://discord.sh/s/anime-lounge""#));
        // The card is in the page, so nothing moves when the island loads.
        assert!(body.contains(r#"data-vote-ssr><script type="application/json" data-vote-json>"#));
        assert!(body.contains(r#"<h1 class="dsv-name">Anime &lt;Lounge&gt;</h1>"#));
        assert!(body.contains(r#"<div data-slot="vote">"#));
        assert_eq!(cache.as_deref(), Some("public, max-age=300"));

        let (status, _, body) = get_path(&config, "/v/nobody/").await;
        assert_eq!(status, StatusCode::OK);
        assert!(body.contains("<title>Listing | Discord.sh</title>"));
        assert!(body.contains("Nothing to vote for here"));

        let (status, _, _) = get_path(&config, "/v/a_b").await;
        assert_eq!(status, StatusCode::NOT_FOUND);
    }

    /// Nothing listening at BALLOT_URL is a page served, not an error.
    #[tokio::test]
    async fn an_unreachable_ballot_is_the_plain_shell() {
        let dist = Dist::new("listing-down");
        let mut config = dist.config();
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        config.ballot_url = Some(format!("http://{}", listener.local_addr().unwrap()));
        drop(listener);

        let (status, _, body) = get_path(&config, "/s/anime-lounge").await;
        assert_eq!(status, StatusCode::OK);
        assert!(body.contains("<title>Listing | Discord.sh</title>"));
    }

    /// 60 servers over two pages and one bot, as ballot's directory pages them.
    async fn paging_ballot() -> String {
        use axum::extract::Query;
        use std::collections::HashMap;
        let app = Router::new().route(
            "/api/v1/ballot/listings",
            get(|Query(q): Query<HashMap<String, String>>| async move {
                let page: usize = q["page"].parse().unwrap();
                let rows: Vec<_> = match (q["kind"].as_str(), page) {
                    ("server", 1) => (0..50)
                        .map(|i| json!({ "listing_id": format!("{i}"), "slug": null }))
                        .collect(),
                    ("server", 2) => (50..60)
                        .map(|i| json!({ "listing_id": format!("{i}"), "slug": null }))
                        .collect(),
                    ("bot", 1) => vec![json!({ "listing_id": "7", "slug": "helper-bot" })],
                    _ => vec![],
                };
                Json(json!({ "listings": rows, "total": rows.len() }))
            }),
        );
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        format!("http://{addr}")
    }

    #[tokio::test]
    async fn the_listings_sitemap_names_every_live_listing() {
        let dist = Dist::new("sitemap");
        let mut config = dist.config();
        config.ballot_url = Some(paging_ballot().await);

        let (status, cache, body) = get_path(&config, "/sitemap-listings.xml").await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(cache.as_deref(), Some("public, max-age=3600"));
        assert_eq!(body.matches("<url>").count(), 61);
        assert!(body.contains("<loc>https://discord.sh/s/59</loc>"));
        assert!(body.contains("<loc>https://discord.sh/s/helper-bot</loc>"));
    }

    #[tokio::test]
    async fn without_ballot_the_listings_sitemap_is_unavailable() {
        let dist = Dist::new("sitemap-none");
        let (status, _, _) = get_path(&dist.config(), "/sitemap-listings.xml").await;
        assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
    }

    #[tokio::test]
    async fn a_category_page_lists_its_top_servers() {
        use axum::extract::Query;
        use std::collections::HashMap;
        let app = Router::new().route(
            "/api/v1/ballot/listings",
            get(|Query(q): Query<HashMap<String, String>>| async move {
                assert_eq!(q.get("category").map(String::as_str), Some("4"));
                Json(json!({
                    "listings": [{ "listing_id": "1", "slug": "kbve", "name": "KBVE" }],
                    "total": 1,
                }))
            }),
        );
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });

        let dist = Dist::new("category");
        let mut config = dist.config();
        config.ballot_url = Some(format!("http://{addr}"));

        for path in ["/c/tech/", "/c/tech"] {
            let (status, cache, body) = get_path(&config, path).await;
            assert_eq!(status, StatusCode::OK, "{path}");
            assert_eq!(cache.as_deref(), Some("public, max-age=300"));
            assert!(body.contains("data-category-ssr><section"), "{path}");
            assert!(body.contains(r#"<a href="/s/kbve">KBVE</a>"#), "{path}");
            assert!(body.contains(r#""@type":"CollectionPage""#), "{path}");
        }
        // Only a category Astro built a page for.
        for path in ["/c/nsfw/", "/c/music/", "/c/..%2Fs/"] {
            let (status, _, _) = get_path(&config, path).await;
            assert_eq!(status, StatusCode::NOT_FOUND, "{path}");
        }
    }

    #[tokio::test]
    async fn without_ballot_a_category_page_is_as_built() {
        let dist = Dist::new("category-plain");
        let (status, _, body) = get_path(&dist.config(), "/c/tech/").await;
        assert_eq!(status, StatusCode::OK);
        assert!(body.contains("<div data-category-ssr></div>"));
    }

    #[tokio::test]
    async fn a_name_redirects_to_its_listing_and_a_file_wins_over_it() {
        use axum::extract::Path;
        let app = Router::new().route(
            "/api/v1/ballot/vanities/{name}/resolve",
            get(|Path(name): Path<String>| async move {
                match name.as_str() {
                    "mc" => Json(json!({
                        "listing_id": "342732838598082562",
                        "slug": "kbve",
                        "invite_code": "z6cmz9rmy2",
                    }))
                    .into_response(),
                    _ => (axum::http::StatusCode::NOT_FOUND, Json(json!({}))).into_response(),
                }
            }),
        );
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });

        let dist = Dist::new("vanity");
        let mut config = dist.config();
        config.ballot_url = Some(format!("http://{addr}"));

        let response = router(&config)
            .oneshot(
                HttpRequest::builder()
                    .uri("/MC")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::FOUND);
        assert_eq!(response.headers()[header::LOCATION], "/s/kbve");
        assert_eq!(
            response.headers()[header::CACHE_CONTROL],
            "public, max-age=60"
        );

        let response = router(&config)
            .oneshot(
                HttpRequest::builder()
                    .uri("/mc/join")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(
            response.headers()[header::LOCATION],
            "https://discord.gg/z6cmz9rmy2"
        );

        // Not a name anyone holds, and a page that exists: neither asks twice.
        let (status, _, body) = get_path(&config, "/nobody").await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        assert!(body.contains("missing"));
        let (status, _, body) = get_path(&config, "/guides/getting-started/").await;
        assert_eq!(status, StatusCode::OK);
        assert!(body.contains("guide"));
    }
}
