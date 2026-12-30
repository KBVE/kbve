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

use crate::site::{self, StaticConfig, build_static_router};

// Report-only until the console stays quiet on every page; the third-party
// hosts are the ones the site's own pages load (ads, hcaptcha, social embeds,
// ruffle), so a report means something new, not something known.
const CSP_REPORT_ONLY: &str = concat!(
    "default-src 'self'; ",
    "script-src 'self' 'unsafe-inline' ",
    "https://pagead2.googlesyndication.com https://*.googlesyndication.com ",
    "https://*.doubleclick.net https://*.adtrafficquality.google ",
    "https://js.hcaptcha.com https://*.hcaptcha.com ",
    "https://platform.twitter.com https://www.tiktok.com ",
    "https://unpkg.com https://cdn.jsdelivr.net https://arpg.kbve.com; ",
    "style-src 'self' 'unsafe-inline' https://*.hcaptcha.com; ",
    "connect-src 'self' https://*.kbve.com wss://*.kbve.com https://*.hcaptcha.com; ",
    "img-src 'self' data: https:; ",
    "font-src 'self' data:; ",
    "frame-src 'self' https:; ",
    "object-src 'none'; ",
    "base-uri 'self'; ",
    "frame-ancestors 'none'",
);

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
        "kbve-web listening on http://{addr}"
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
        // A day and this host only, until every *.kbve.com host is known to
        // serve https: HSTS has no report-only mode, and a browser keeps a long
        // includeSubDomains pin for its full max-age.
        .layer(SetResponseHeaderLayer::overriding(
            header::STRICT_TRANSPORT_SECURITY,
            HeaderValue::from_static("max-age=86400"),
        ))
        .layer(SetResponseHeaderLayer::overriding(
            header::CONTENT_SECURITY_POLICY_REPORT_ONLY,
            HeaderValue::from_static(CSP_REPORT_ONLY),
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
        .layer(axum::middleware::from_fn(crate::redirects::redirect))
        .layer(axum::middleware::from_fn(cache_headers))
        .layer(axum::middleware::from_fn(source_as_text))
        .layer(middleware)
}

/// Source files the site publishes for reading. A static build drops the
/// endpoint's own Content-Type, and the guess from `.proto` or a bare
/// `LICENSE` is octet-stream, which a browser downloads instead of showing.
async fn source_as_text(request: Request, next: Next) -> Response {
    let path = request.uri().path();
    let text = (path.starts_with("/api/proto/") && path.ends_with(".proto"))
        || path
            .strip_prefix("/git/")
            .is_some_and(|rest| rest.contains("/-/raw/"));
    let mut response = next.run(request).await;
    if text && response.status().is_success() {
        response.headers_mut().insert(
            header::CONTENT_TYPE,
            HeaderValue::from_static("text/plain; charset=utf-8"),
        );
    }
    response
}

/// Plain text, because the deployment's probe reads it as a string.
async fn health() -> impl IntoResponse {
    "OK"
}

/// Cache-Control by path. The content-hashed bundles may be held forever.
/// A page is revalidated by every browser, but the edge may hold it five
/// minutes and answer from the last copy while it fetches the next: every
/// page load used to cross to the one origin, and a deploy still reaches the
/// edge within five minutes. A held page cannot break, since kbve-cdn keeps
/// every release's bundles.
/// A miss is never held: a hashed name 404s on a pod still running the last
/// release, and `immutable` on that answer breaks the page for a year.
async fn cache_headers(request: Request, next: Next) -> Response {
    let path = request.uri().path().to_owned();
    let mut response = next.run(request).await;

    let status = response.status();
    let cache_value = if status.is_client_error() || status.is_server_error() {
        "no-store"
    } else if path.starts_with(&format!("/{}/", site::ASSETS)) || is_git_pack(&path) {
        "public, max-age=31536000, immutable"
    } else if is_static_media(&path) {
        "public, max-age=2592000, s-maxage=300, stale-while-revalidate=86400"
    } else if path == "/health" {
        "no-store"
    } else {
        "public, max-age=0, s-maxage=300, stale-while-revalidate=86400"
    };

    response
        .headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static(cache_value));

    response
}

/// An image or font under a fixed name: a changed file takes a new name, so a
/// browser may hold one for a month while the edge still refreshes in minutes.
fn is_static_media(path: &str) -> bool {
    !path.starts_with("/git/")
        && path.rsplit_once('.').is_some_and(|(_, ext)| {
            matches!(
                ext,
                "avif" | "webp" | "png" | "jpg" | "jpeg" | "gif" | "svg" | "ico" | "woff2"
            )
        })
}

/// A pack in a published repo, named by its content like a hashed bundle.
fn is_git_pack(path: &str) -> bool {
    path.strip_prefix("/git/").is_some_and(|rest| {
        rest.contains(".git/objects/pack/pack-")
            && (rest.ends_with(".pack") || rest.ends_with(".idx"))
    })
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
        std::fs::create_dir(base.join(site::ASSETS)).unwrap();
        std::fs::write(base.join(site::ASSETS).join("page.abc123.js"), "export{}").unwrap();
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

    /// `<html>inbox</html>`, by `gzip -9 -n`.
    const INBOX_GZ: &[u8] = &[
        31, 139, 8, 0, 0, 0, 0, 0, 2, 255, 179, 201, 40, 201, 205, 177, 203, 204, 75, 202, 175,
        176, 209, 7, 179, 1, 94, 148, 6, 113, 18, 0, 0, 0,
    ];

    /// A build as the image holds it: a page is its compressed pair, no plain file.
    fn packed() -> tempfile::TempDir {
        let dir = dist();
        let inbox = dir.path().join("inbox");
        std::fs::remove_file(inbox.join("index.html")).unwrap();
        std::fs::write(inbox.join("index.html.gz"), INBOX_GZ).unwrap();
        std::fs::write(inbox.join("index.html.br"), "br copy").unwrap();
        dir
    }

    async fn ask(
        dir: &tempfile::TempDir,
        method: &str,
        path: &str,
        headers: &[(HeaderName, &str)],
    ) -> (StatusCode, axum::http::HeaderMap, Vec<u8>) {
        let mut request = HttpRequest::builder().method(method).uri(path);
        for (name, value) in headers {
            request = request.header(name, *value);
        }
        let config = StaticConfig {
            base_dir: dir.path().to_path_buf(),
            precompressed: true,
        };
        let response = router(&config)
            .oneshot(request.body(Body::empty()).unwrap())
            .await
            .unwrap();
        let (parts, body) = response.into_parts();
        let body = axum::body::to_bytes(body, 64 * 1024).await.unwrap();
        (parts.status, parts.headers, body.to_vec())
    }

    #[tokio::test]
    async fn a_page_with_no_plain_file_reaches_every_client() {
        let dir = packed();
        let plain: &[u8] = b"<html>inbox</html>";
        for (accept, encoding, body) in [
            (Some("gzip, deflate, br, zstd"), Some("br"), &b"br copy"[..]),
            (Some("br;q=1.0, gzip;q=0.5"), Some("br"), b"br copy"),
            (Some("*"), Some("br"), b"br copy"),
            (Some("identity;q=1, *;q=0.5"), Some("br"), b"br copy"),
            (Some("gzip"), Some("gzip"), INBOX_GZ),
            (Some("identity, gzip;q=0.5"), Some("gzip"), INBOX_GZ),
            (Some("br;q=0, *"), Some("gzip"), INBOX_GZ),
            (Some("gzip;q=1, br;q=0.1"), Some("gzip"), INBOX_GZ),
            // ServeDir reads `*` only when it finds nothing named.
            (Some("br;q=0.1, *;q=0.9"), Some("br"), b"br copy"),
            (Some("gzip;q=0.5, br;q=0.5"), Some("br"), b"br copy"),
            (
                Some("identity, gzip;q=0.5, br;q=0.1"),
                Some("gzip"),
                INBOX_GZ,
            ),
            (
                Some("identity, gzip;q=0.5, br;q=0.5"),
                Some("br"),
                b"br copy",
            ),
            (Some("identity, *;q=0.2, br;q=0.1"), Some("gzip"), INBOX_GZ),
            (None, None, plain),
            (Some(""), None, plain),
            (Some("identity"), None, plain),
            (Some("zstd, deflate"), None, plain),
            (Some("gzip;q=0, br;q=0"), None, plain),
        ] {
            for path in [
                "/inbox/",
                "/inbox/index.html",
                "/inbox/index%2Ehtml",
                "/%69nbox/",
                "/inbox/index.htm%6C",
                "/inbox%2Findex.html",
            ] {
                let headers: Vec<_> = accept
                    .map(|value| (header::ACCEPT_ENCODING, value))
                    .into_iter()
                    .collect();
                let (status, got, sent) = ask(&dir, "GET", path, &headers).await;
                assert_eq!(status, StatusCode::OK, "{path} {accept:?}");
                assert_eq!(
                    got.get(header::CONTENT_ENCODING)
                        .map(|v| v.to_str().unwrap()),
                    encoding,
                    "{path} {accept:?}"
                );
                assert_eq!(sent, body, "{path} {accept:?}");
                assert_eq!(got[header::CONTENT_TYPE], "text/html", "{path} {accept:?}");
                assert_eq!(got[header::VARY], "accept-encoding", "{path} {accept:?}");
            }
        }
    }

    #[tokio::test]
    async fn an_unpacked_page_makes_no_claim_about_the_gzip_file() {
        let dir = packed();
        let (status, headers, body) =
            ask(&dir, "GET", "/inbox/", &[(header::RANGE, "bytes=0-3")]).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body, b"<html>inbox</html>");
        for name in [header::CONTENT_LENGTH, header::ETAG, header::ACCEPT_RANGES] {
            assert!(headers.get(&name).is_none(), "{name}");
        }

        let (status, headers, body) = ask(&dir, "HEAD", "/inbox/", &[]).await;
        assert_eq!(status, StatusCode::OK);
        assert!(body.is_empty());
        assert!(headers.get(header::CONTENT_ENCODING).is_none());
        assert!(headers.get(header::CONTENT_LENGTH).is_none());
    }

    #[tokio::test]
    async fn an_unpacked_page_is_revalidated_by_date_or_star_alone() {
        let dir = packed();
        let (_, first, _) = ask(&dir, "GET", "/inbox/", &[]).await;
        let date = first[header::LAST_MODIFIED].to_str().unwrap();
        let (_, gzip, _) = ask(&dir, "GET", "/inbox/", &[(header::ACCEPT_ENCODING, "gzip")]).await;
        let gzip_tag = gzip[header::ETAG].to_str().unwrap();
        let (tag, since) = (header::IF_NONE_MATCH, header::IF_MODIFIED_SINCE);

        for (asked, status) in [
            (vec![(tag.clone(), "*")], StatusCode::NOT_MODIFIED),
            (
                vec![
                    (tag.clone(), "*"),
                    (since.clone(), "Thu, 01 Jan 1970 00:00:00 GMT"),
                ],
                StatusCode::NOT_MODIFIED,
            ),
            (vec![(since.clone(), date)], StatusCode::NOT_MODIFIED),
            (
                vec![(since.clone(), "Thu, 01 Jan 1970 00:00:00 GMT")],
                StatusCode::OK,
            ),
            (vec![(tag.clone(), "\"stale\"")], StatusCode::OK),
            (
                vec![(tag.clone(), "\"stale\""), (since.clone(), date)],
                StatusCode::OK,
            ),
            (
                vec![(tag.clone(), gzip_tag), (since.clone(), date)],
                StatusCode::OK,
            ),
        ] {
            for method in ["GET", "HEAD"] {
                let (got, headers, body) = ask(&dir, method, "/inbox/", &asked).await;
                assert_eq!(got, status, "{method} {asked:?}");
                assert!(headers.get(header::ETAG).is_none(), "{method} {asked:?}");
                assert!(headers.get(header::CONTENT_ENCODING).is_none());
                let whole = method == "GET" && status == StatusCode::OK;
                let page: &[u8] = if whole { b"<html>inbox</html>" } else { b"" };
                assert_eq!(body, page, "{method} {asked:?}");
            }
        }
        let (missing, _, _) = ask(&dir, "GET", "/gone/", &[(tag, "*")]).await;
        assert_eq!(missing, StatusCode::NOT_FOUND);
    }

    #[tokio::test]
    async fn a_packed_site_still_redirects_misses_and_serves_plain_files() {
        let dir = packed();
        let (status, headers, _) = ask(&dir, "GET", "/inbox", &[]).await;
        assert_eq!(status, StatusCode::TEMPORARY_REDIRECT);
        assert_eq!(headers[header::LOCATION], "/inbox/");

        // An encoded slash is part of the name, so it redirects like none.
        for accept in ["br", "identity"] {
            let accept = [(header::ACCEPT_ENCODING, accept)];
            let (status, headers, _) = ask(&dir, "GET", "/inbox%2F", &accept).await;
            assert_eq!(status, StatusCode::TEMPORARY_REDIRECT);
            assert_eq!(headers[header::LOCATION], "/inbox%2F/");
        }

        for accept in ["br, gzip", "identity"] {
            let accept = [(header::ACCEPT_ENCODING, accept)];
            let (status, _, body) = ask(&dir, "GET", "/gone/", &accept).await;
            assert_eq!(status, StatusCode::NOT_FOUND);
            assert_eq!(body, b"<html>missing</html>");
            let (status, _, body) = ask(&dir, "GET", "/", &accept).await;
            assert_eq!(status, StatusCode::OK);
            assert_eq!(body, b"<html>home</html>");
        }

        let ranged = [(header::RANGE, "bytes=0-5")];
        let bundle = format!("/{}/page.abc123.js", site::ASSETS);
        let (status, _, body) = ask(&dir, "GET", &bundle, &ranged).await;
        assert_eq!(status, StatusCode::PARTIAL_CONTENT);
        assert_eq!(body, b"export");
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
    async fn a_missing_object_in_a_published_repo_is_a_bare_404() {
        let dir = dist();
        let bare = dir.path().join("git/kbve/proto.git");
        std::fs::create_dir_all(&bare).unwrap();
        std::fs::write(bare.join("HEAD"), "ref: refs/heads/main\n").unwrap();

        assert_eq!(
            get(&dir, "/git/kbve/proto.git/HEAD").await.status(),
            StatusCode::OK
        );
        for path in [
            "/git/kbve/proto.git/objects/6f/24be75be8441fade18ef2825b42d49bebe36f1",
            "/git/kbve/proto.git/objects/info/http-alternates",
        ] {
            let response = get(&dir, path).await;
            assert_eq!(response.status(), StatusCode::NOT_FOUND);
            let body = axum::body::to_bytes(response.into_body(), 64 * 1024)
                .await
                .unwrap();
            assert!(body.is_empty(), "{path} carried a body git cannot drain");
        }

        let page =
            axum::body::to_bytes(get(&dir, "/git/kbve/missing/").await.into_body(), 64 * 1024)
                .await
                .unwrap();
        assert_eq!(&page[..], b"<html>missing</html>");
    }

    #[tokio::test]
    async fn published_source_reads_as_text() {
        let dir = dist();
        let raw = dir.path().join("git/kbve/proto/-/raw");
        std::fs::create_dir_all(raw.join("kbve")).unwrap();
        std::fs::write(raw.join("LICENSE"), "MIT").unwrap();
        std::fs::write(raw.join("kbve/a.proto"), "syntax = \"proto3\";").unwrap();
        std::fs::create_dir_all(dir.path().join("api/proto/kbve")).unwrap();
        std::fs::write(dir.path().join("api/proto/kbve/a.proto"), "syntax").unwrap();

        for path in [
            "/git/kbve/proto/-/raw/LICENSE",
            "/git/kbve/proto/-/raw/kbve/a.proto",
            "/api/proto/kbve/a.proto",
        ] {
            let response = get(&dir, path).await;
            assert_eq!(response.status(), StatusCode::OK, "{path}");
            assert_eq!(
                response.headers()[header::CONTENT_TYPE],
                "text/plain; charset=utf-8",
                "{path}"
            );
        }
        assert_eq!(
            get(&dir, "/git/kbve/proto/-/raw/missing").await.headers()[header::CONTENT_TYPE],
            "text/html; charset=utf-8",
            "a miss keeps the 404 page's type"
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
            cache(&get(&dir, &format!("/{}/page.abc123.js", site::ASSETS)).await),
            "public, max-age=31536000, immutable"
        );
        assert_eq!(
            cache(&get(&dir, &format!("/{}/gone.abc123.js", site::ASSETS)).await),
            "no-store",
            "a miss may be answered by the previous release; it must not be held"
        );
        assert_eq!(
            cache(&get(&dir, "/").await),
            "public, max-age=0, s-maxage=300, stale-while-revalidate=86400",
            "a browser revalidates a page; the edge holds it five minutes at most before it does"
        );
    }

    #[tokio::test]
    async fn a_fixed_name_image_is_held_a_month_in_the_browser() {
        let dir = dist();
        std::fs::create_dir_all(dir.path().join("assets/images")).unwrap();
        std::fs::write(dir.path().join("assets/images/wave.avif"), "avif").unwrap();
        let res = get(&dir, "/assets/images/wave.avif").await;
        assert_eq!(
            res.headers()[header::CACHE_CONTROL],
            "public, max-age=2592000, s-maxage=300, stale-while-revalidate=86400"
        );
        assert_eq!(
            get(&dir, "/assets/images/gone.avif").await.headers()[header::CACHE_CONTROL],
            "no-store"
        );
    }

    #[tokio::test]
    async fn a_published_pack_is_cached_forever_and_its_refs_are_not() {
        let dir = dist();
        let bare = dir.path().join("git/kbve/proto.git");
        std::fs::create_dir_all(bare.join("objects/pack")).unwrap();
        std::fs::create_dir_all(bare.join("objects/info")).unwrap();
        std::fs::write(bare.join("HEAD"), "ref: refs/heads/main\n").unwrap();
        std::fs::write(bare.join("objects/info/packs"), "P pack-abc.pack\n").unwrap();
        std::fs::write(bare.join("objects/pack/pack-abc.pack"), "PACK").unwrap();
        std::fs::write(bare.join("objects/pack/pack-abc.idx"), "idx").unwrap();
        let cache = |r: Response| {
            r.headers()[header::CACHE_CONTROL]
                .to_str()
                .unwrap()
                .to_owned()
        };

        for path in [
            "/git/kbve/proto.git/objects/pack/pack-abc.pack",
            "/git/kbve/proto.git/objects/pack/pack-abc.idx",
        ] {
            assert_eq!(
                cache(get(&dir, path).await),
                "public, max-age=31536000, immutable",
                "{path}"
            );
        }
        for path in [
            "/git/kbve/proto.git/HEAD",
            "/git/kbve/proto.git/objects/info/packs",
        ] {
            assert_eq!(
                cache(get(&dir, path).await),
                "public, max-age=0, s-maxage=300, stale-while-revalidate=86400",
                "{path} moves with every release"
            );
        }
        assert_eq!(
            cache(get(&dir, "/git/kbve/proto.git/objects/pack/pack-gone.pack").await),
            "no-store"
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
            let csp = headers[header::CONTENT_SECURITY_POLICY_REPORT_ONLY]
                .to_str()
                .unwrap();
            for directive in [
                "default-src 'self'",
                "object-src 'none'",
                "base-uri 'self'",
                "frame-ancestors 'none'",
            ] {
                assert!(csp.contains(directive), "{directive} missing from {csp}");
            }
            assert!(
                headers.get(header::CONTENT_SECURITY_POLICY).is_none(),
                "the policy is report-only until its reports are quiet"
            );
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
}
