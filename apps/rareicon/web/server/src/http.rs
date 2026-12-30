//! The HTTP surface: a tuned listener, the static router, and /health.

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

use crate::static_site::{
    GAME_PREFIX, StaticConfig, build_static_router, corp_static_assets, cross_origin_isolation,
};

pub async fn serve() -> Result<()> {
    let host = std::env::var("HTTP_HOST").unwrap_or_else(|_| "0.0.0.0".into());
    let port: u16 = std::env::var("HTTP_PORT")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(4323);
    let addr: SocketAddr = format!("{host}:{port}").parse()?;

    let config = StaticConfig::from_env();
    // Fail here rather than serve 404s: an image whose dist/ did not make it in
    // is broken in a way no request will ever fix.
    config.validate()?;

    let listener = tuned_listener(addr)?;

    info!(
        static_dir = %config.base_dir.display(),
        "rareicon-web listening on http://{addr}"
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
        .layer(tower_http::cors::CorsLayer::permissive())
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

    let public_router = Router::new()
        .route("/health", get(health))
        .route("/api/health", get(health));

    build_static_router(config)
        .merge(public_router)
        .layer(axum::middleware::from_fn(corp_static_assets))
        .layer(axum::middleware::from_fn(cross_origin_isolation))
        .layer(axum::middleware::from_fn(wasm_mime))
        .layer(axum::middleware::from_fn(fix_ts_mime))
        .layer(axum::middleware::from_fn(cache_headers))
        .layer(middleware)
}

async fn health() -> impl IntoResponse {
    Json(json!({
        "status": "ok",
        "service": "rareicon-web",
        "version": env!("CARGO_PKG_VERSION"),
    }))
}

/// Whether a path names its own contents.
///
/// True for `rareicon.1a2b3c4d5e6f7890.js` and the module and worker beside
/// it: a dot-delimited run of exactly sixteen hex characters, which is what
/// `hash_of` in game/wasm.sh writes and what nothing else here looks like.
/// Deliberately not "anything under the game that is not build.json" -- that
/// would hand `immutable` to any file a future build happens to drop in the
/// directory under a stable name, which is the bug this scheme exists to stop.
fn content_hashed(path: &str) -> bool {
    let name = path.rsplit('/').next().unwrap_or_default();
    name.split('.')
        .any(|part| part.len() == 16 && part.bytes().all(|b| b.is_ascii_hexdigit()))
}

/// Cache-Control by path. Everything the site serves is built, so the only
/// question is how long a client may hold it: forever for the content-hashed
/// bundles, revalidation for pages and other fixed names (a page names hashes
/// the next release drops), and five minutes for the catalog JSON, which is
/// what a consumer polls rather than what a reader opens.
///
/// The JSON endpoints ask for the short one themselves, in the Astro route --
/// but a `static` build writes files, and a file on disk carries no headers, so
/// what the route asked for survives only as far as `astro dev`. Stating it
/// here is what makes it true of the thing that ships.
///
/// Only an answer is held. A miss is said for this moment and no longer: a
/// hashed name 404s on a pod still running the previous release while the
/// new one's build.json already names it, and `immutable` on that 404 left
/// a browser unable to load the release for a year.
async fn cache_headers(request: Request, next: Next) -> Response {
    let path = request.uri().path().to_owned();
    let mut response = next.run(request).await;

    let status = response.status();
    let cache_value = if !(status.is_success() || status == axum::http::StatusCode::NOT_MODIFIED) {
        "no-store"
    } else if path.starts_with("/_astro/") {
        "public, max-age=31536000, immutable"
    } else if path.starts_with(GAME_PREFIX) && content_hashed(&path) {
        // The glue and the module now carry their own hash -- see the hashing
        // block in game/wasm.sh -- so a name identifies bytes and holding it
        // forever is safe. This used to be a revalidation, because
        // wasm-bindgen writes `rareicon_bg.wasm` whatever went into it and
        // `immutable` would have pinned a player to whichever build they first
        // loaded, for a year, with no way off it.
        "public, max-age=31536000, immutable"
    } else if path.starts_with(GAME_PREFIX) {
        // Everything else under the game, and `build.json` above all: it sits
        // at a name known in advance and names the hashed files, so it is the
        // one pointer in the scheme. A stale copy of it is the whole
        // mismatched-pair bug again, one level up.
        //
        // ServeDir answers a conditional request with a 304 and no body, so
        // the cost of being right is a round trip on a small file.
        "public, max-age=0, must-revalidate"
    } else if path.starts_with("/api/") {
        "public, max-age=300"
    } else {
        "public, max-age=0, must-revalidate"
    };

    response
        .headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static(cache_value));

    response
}

/// `WebAssembly.instantiateStreaming` refuses anything that is not served as
/// `application/wasm`, and it refuses it by rejecting the promise rather than
/// by falling back -- so a wrong type here is a game that does not start.
///
/// Stated rather than left to `mime_guess`, and not because that table is
/// wrong: the precompressed lookup means the file on disk is `.wasm.br`, and
/// what a type is guessed from after that is a detail of ServeDir rather than
/// something this crate controls.
async fn wasm_mime(request: Request, next: Next) -> Response {
    let is_wasm = request.uri().path().ends_with(".wasm");
    let mut response = next.run(request).await;
    if is_wasm && response.status().is_success() {
        response.headers_mut().insert(
            header::CONTENT_TYPE,
            HeaderValue::from_static("application/wasm"),
        );
    }
    response
}

/// Vite emits worker files with a `.ts` extension, and `mime_guess` maps `.ts`
/// to `video/mp2t`, which browsers refuse to run as a Web Worker.
async fn fix_ts_mime(request: Request, next: Next) -> Response {
    let is_ts = request.uri().path().ends_with(".ts");
    let mut response = next.run(request).await;
    if is_ts {
        response.headers_mut().insert(
            header::CONTENT_TYPE,
            HeaderValue::from_static("application/javascript; charset=utf-8"),
        );
    }
    response
}

/// A plain `TcpListener::bind` gives a backlog of 128 and no keepalive. Both
/// matter for a site fronted by a gateway that holds connections open.
fn tuned_listener(addr: SocketAddr) -> Result<TcpListener> {
    use socket2::{Domain, Protocol, Socket, Type};

    let domain = match addr {
        SocketAddr::V4(_) => Domain::IPV4,
        SocketAddr::V6(_) => Domain::IPV6,
    };
    let socket = Socket::new(domain, Type::STREAM, Some(Protocol::TCP))?;

    socket.set_reuse_address(true)?;
    socket.set_keepalive(true)?;

    #[cfg(any(target_os = "linux", target_os = "android"))]
    {
        use socket2::TcpKeepalive;
        let ka = TcpKeepalive::new()
            .with_time(Duration::from_secs(30))
            .with_interval(Duration::from_secs(10));
        let _ = socket.set_tcp_keepalive(&ka);
    }

    socket.bind(&addr.into())?;
    socket.listen(1024)?;

    let std_listener = std::net::TcpListener::from(socket);
    std_listener.set_nonblocking(true)?;
    Ok(TcpListener::from_std(std_listener)?)
}

async fn shutdown_signal() {
    let _ = tokio::signal::ctrl_c().await;
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::static_site::StaticConfig;
    use axum::body::Body;
    use axum::http::Request as HttpRequest;
    use std::path::PathBuf;
    use tower::ServiceExt;

    /// A dist/ of the shape the Astro build produces, so the router under test
    /// is the real one rather than a health-only stand-in. The KBVE tree's
    /// suite built its own two-route Router and asserted on that, which passes
    /// whatever the static half does.
    fn fixture_dist(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("rareicon-web-test-{name}"));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("_astro")).unwrap();
        std::fs::create_dir_all(dir.join("icons/sword")).unwrap();
        std::fs::create_dir_all(dir.join("api")).unwrap();
        std::fs::write(dir.join("api/icons.json"), "{}").unwrap();
        std::fs::write(dir.join("index.html"), "<h1>RareIcon</h1>").unwrap();
        std::fs::write(dir.join("404.html"), "<h1>astro 404</h1>").unwrap();
        std::fs::write(dir.join("_astro/app.abc123.js"), "export{}").unwrap();
        std::fs::write(dir.join("icons/sword/index.html"), "<h1>Sword</h1>").unwrap();
        std::fs::create_dir_all(dir.join("pagefind")).unwrap();
        std::fs::write(dir.join("pagefind/pagefind.js"), "export{}").unwrap();
        std::fs::create_dir_all(dir.join("play/build")).unwrap();
        std::fs::write(dir.join("play/index.html"), "<canvas></canvas>").unwrap();
        std::fs::write(dir.join("play/build/rareicon_bg.wasm"), b"\0asm\x01\0\0\0").unwrap();
        // What a real build writes: the pointer at a known name, and the pair
        // it names carrying their own hashes. See game/wasm.sh.
        std::fs::write(
            dir.join("play/build/build.json"),
            r#"{"glue":"rareicon.0123456789abcdef.js","wasm":"rareicon_bg.fedcba9876543210.wasm","worker":""}"#,
        )
        .unwrap();
        std::fs::write(
            dir.join("play/build/rareicon_bg.fedcba9876543210.wasm"),
            b"\0asm\x01\0\0\0",
        )
        .unwrap();
        std::fs::write(
            dir.join("play/build/rareicon.0123456789abcdef.js"),
            "export{}",
        )
        .unwrap();
        dir
    }

    fn app(dist: PathBuf) -> Router {
        router(&StaticConfig {
            base_dir: dist,
            precompressed: false,
        })
    }

    async fn get_path(dist: PathBuf, uri: &str) -> Response {
        app(dist)
            .oneshot(HttpRequest::builder().uri(uri).body(Body::empty()).unwrap())
            .await
            .unwrap()
    }

    async fn body_string(response: Response) -> String {
        let bytes = axum::body::to_bytes(response.into_body(), usize::MAX)
            .await
            .unwrap();
        String::from_utf8(bytes.to_vec()).unwrap()
    }

    #[tokio::test]
    async fn health_returns_ok_json() {
        let response = get_path(fixture_dist("health"), "/health").await;
        assert_eq!(response.status(), axum::http::StatusCode::OK);

        let body: serde_json::Value = serde_json::from_str(&body_string(response).await).unwrap();
        assert_eq!(body["status"], "ok");
        assert_eq!(body["service"], "rareicon-web");
        assert!(body["version"].is_string(), "version must be a string");
    }

    #[tokio::test]
    async fn api_health_mirrors_health() {
        let response = get_path(fixture_dist("api-health"), "/api/health").await;
        assert_eq!(response.status(), axum::http::StatusCode::OK);
    }

    #[tokio::test]
    async fn every_response_carries_the_security_headers() {
        let dist = fixture_dist("security");
        for path in ["/", "/nonexistent-route-12345"] {
            let response = get_path(dist.clone(), path).await;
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

    /// The directory-to-index rewrite is the whole reason this is not a bare
    /// ServeDir: every page of the site but the root is a directory on disk.
    #[tokio::test]
    async fn a_page_directory_serves_its_index() {
        let response = get_path(fixture_dist("page"), "/icons/sword/").await;
        assert_eq!(response.status(), axum::http::StatusCode::OK);
        assert!(body_string(response).await.contains("Sword"));
    }

    /// Astro's own 404 page, at a 404 status. A 200 here would have search
    /// engines index every typo'd URL on the site.
    #[tokio::test]
    async fn unknown_route_serves_the_astro_404_page() {
        let response = get_path(fixture_dist("404"), "/nonexistent-route-12345").await;
        assert_eq!(response.status(), axum::http::StatusCode::NOT_FOUND);
        assert!(body_string(response).await.contains("astro 404"));
    }

    #[tokio::test]
    async fn hashed_bundles_are_immutable_and_pages_are_not() {
        let dist = fixture_dist("cache");

        let bundle = get_path(dist.clone(), "/_astro/app.abc123.js").await;
        assert_eq!(
            bundle.headers()[header::CACHE_CONTROL],
            "public, max-age=31536000, immutable"
        );

        for uri in ["/", "/icons/sword/", "/pagefind/pagefind.js"] {
            let page = get_path(dist.clone(), uri).await;
            assert_eq!(page.status(), axum::http::StatusCode::OK, "{uri}");
            assert_eq!(
                page.headers()[header::CACHE_CONTROL],
                "public, max-age=0, must-revalidate",
                "{uri}"
            );
        }

        let catalog = get_path(dist, "/api/icons.json").await;
        assert_eq!(
            catalog.headers()[header::CACHE_CONTROL],
            "public, max-age=300"
        );
    }

    /// Cross-origin isolation for a WASM subsite on this origin needs the
    /// bundles to carry COEP, and every asset to carry CORP.
    #[tokio::test]
    async fn bundles_carry_the_embedding_headers() {
        let response = get_path(fixture_dist("corp"), "/_astro/app.abc123.js").await;
        assert_eq!(
            response.headers()["cross-origin-resource-policy"],
            "same-origin"
        );
        assert_eq!(
            response.headers()["cross-origin-embedder-policy"],
            "require-corp"
        );
    }

    /// The game document is a cross-origin-isolated context.
    ///
    /// Both headers or neither: a browser reports `crossOriginIsolated` false
    /// when one is missing and logs nothing about why, so a half-configured
    /// origin looks exactly like one that was never configured. Asserting the
    /// pair is the only place that distinction gets made cheaply.
    #[tokio::test]
    async fn the_game_page_is_cross_origin_isolated() {
        let response = get_path(fixture_dist("isolated"), "/play/").await;
        assert_eq!(response.status(), axum::http::StatusCode::OK);
        assert_eq!(
            response.headers()["cross-origin-opener-policy"],
            "same-origin"
        );
        assert_eq!(
            response.headers()["cross-origin-embedder-policy"],
            "require-corp"
        );
    }

    /// And so is everything it loads. Under `require-corp` a subresource
    /// without CORP is blocked, so the module the isolated page exists to
    /// fetch has to carry it too.
    #[tokio::test]
    async fn the_module_carries_corp_and_its_own_type() {
        let response = get_path(fixture_dist("wasm"), "/play/build/rareicon_bg.wasm").await;
        assert_eq!(response.status(), axum::http::StatusCode::OK);
        assert_eq!(
            response.headers()["cross-origin-resource-policy"],
            "same-origin"
        );
        // instantiateStreaming checks this exactly, and rejects on anything
        // else rather than falling back to a non-streaming compile.
        assert_eq!(response.headers()[header::CONTENT_TYPE], "application/wasm");
        assert_eq!(
            response.headers()[header::CACHE_CONTROL],
            "public, max-age=0, must-revalidate"
        );
    }

    /// A hashed name is a promise about bytes, so it may be held forever.
    ///
    /// The pair used to sit at fixed names and change together every build,
    /// and a cache that mixed one build's glue with another's module threw
    /// `wasm.__wasm_bindgen_func_elem_NNNNN is not a function` at a player.
    /// Hashing is what makes `immutable` honest here.
    #[tokio::test]
    async fn a_hashed_module_may_be_kept_forever() {
        let dist = fixture_dist("hashed");
        for path in [
            "/play/build/rareicon_bg.fedcba9876543210.wasm",
            "/play/build/rareicon.0123456789abcdef.js",
        ] {
            let response = get_path(dist.clone(), path).await;
            assert_eq!(response.status(), axum::http::StatusCode::OK, "{path}");
            assert_eq!(
                response.headers()[header::CACHE_CONTROL],
                "public, max-age=31536000, immutable",
                "{path}"
            );
        }
    }

    /// And the one file that names the others may not be.
    ///
    /// `build.json` sits at a name known in advance, which is what makes it
    /// findable and what makes holding it the same bug one level up: a stale
    /// pointer names a build that is no longer there.
    #[tokio::test]
    async fn the_manifest_is_never_held() {
        let response = get_path(fixture_dist("manifest"), "/play/build/build.json").await;
        assert_eq!(response.status(), axum::http::StatusCode::OK);
        assert_eq!(
            response.headers()[header::CACHE_CONTROL],
            "public, max-age=0, must-revalidate"
        );
    }

    /// A hashed name that is not there yet is not held. Mid-rollout the new
    /// manifest can name a module the answering pod does not have, and a 404
    /// kept `immutable` was a release that browser could never load.
    #[tokio::test]
    async fn a_missing_hashed_file_is_not_held() {
        let dist = fixture_dist("missing-hashed");
        for path in [
            "/play/build/rareicon_bg.0000000000000000.wasm",
            "/_astro/gone.abc123.js",
        ] {
            let response = get_path(dist.clone(), path).await;
            assert_eq!(
                response.status(),
                axum::http::StatusCode::NOT_FOUND,
                "{path}"
            );
            assert_eq!(
                response.headers()[header::CACHE_CONTROL],
                "no-store",
                "{path}"
            );
            assert_ne!(
                response.headers().get(header::CONTENT_TYPE),
                Some(&HeaderValue::from_static("application/wasm")),
                "{path}"
            );
        }
    }

    /// The rest of the site is *not* isolated, and that is deliberate:
    /// `require-corp` blocks every third-party subresource a marketing page
    /// might carry, silently.
    #[tokio::test]
    async fn the_marketing_pages_are_left_alone() {
        let response = get_path(fixture_dist("not-isolated"), "/icons/sword/").await;
        assert_eq!(response.status(), axum::http::StatusCode::OK);
        assert!(
            !response
                .headers()
                .contains_key("cross-origin-opener-policy")
        );
        assert!(
            !response
                .headers()
                .contains_key("cross-origin-embedder-policy")
        );
    }
}
