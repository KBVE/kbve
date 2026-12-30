//! graph-web: serves the graph build `current` points at under /graphify/.
//! Every response is a file on the volume, so it holds no state.

use std::{net::SocketAddr, path::PathBuf};

use anyhow::{Context, Result};
use axum::{
    Router,
    extract::Request,
    http::{HeaderValue, StatusCode, header},
    middleware::Next,
    response::{IntoResponse, Response},
    routing::get,
};
use tower_http::{
    compression::{
        CompressionLayer,
        predicate::{NotForContentType, Predicate, SizeAbove},
    },
    services::ServeDir,
    trace::TraceLayer,
};
use tracing::info;
use tracing_subscriber::{layer::SubscriberExt, util::SubscriberInitExt};

#[tokio::main]
async fn main() -> Result<()> {
    tracing_subscriber::registry()
        .with(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "graph_web=info,tower_http=info".into()),
        )
        .with(tracing_subscriber::fmt::layer())
        .init();

    let data = PathBuf::from(std::env::var("GRAPH_DATA").unwrap_or_else(|_| "/data".into()));
    let port: u16 = std::env::var("PORT")
        .ok()
        .and_then(|p| p.parse().ok())
        .unwrap_or(8080);
    let addr = SocketAddr::from(([0, 0, 0, 0], port));
    let listener = tokio::net::TcpListener::bind(addr)
        .await
        .with_context(|| format!("bind {addr}"))?;
    info!(
        "graph-web v{} serving {} on {addr}",
        env!("CARGO_PKG_VERSION"),
        data.display()
    );
    axum::serve(listener, router(data.join("current")))
        .with_graceful_shutdown(async {
            let _ = tokio::signal::ctrl_c().await;
        })
        .await?;
    Ok(())
}

/// `current` is a symlink the builder swaps whole, so it is resolved per
/// request and a reader never sees a half-written build.
pub fn router(current: PathBuf) -> Router {
    // graph.json.gz is fetched as the archive it is and decompressed by
    // kbve-graph-mcp, so it is never encoded a second time on the way.
    let compress = CompressionLayer::new()
        .gzip(true)
        .no_br()
        .no_deflate()
        .no_zstd()
        .compress_when(SizeAbove::new(1024).and(NotForContentType::new("application/gzip")));
    Router::new()
        .route("/healthz", get(|| async { "ok\n" }))
        .nest_service(
            "/graphify",
            ServeDir::new(current).append_index_html_on_directories(false),
        )
        .fallback(|| async { StatusCode::NOT_FOUND })
        .layer(axum::middleware::from_fn(headers))
        .layer(compress)
        .layer(TraceLayer::new_for_http())
}

async fn headers(request: Request, next: Next) -> Response {
    let path = request.uri().path().to_owned();
    // A reader who trims a URL to the data goes to the page that renders it.
    if path == "/graphify/" || path == "/graphify" {
        return (StatusCode::FOUND, [(header::LOCATION, "/graph/")]).into_response();
    }
    if path.starts_with("/graphify/") && path.ends_with('/') && path != "/graphify/" {
        return StatusCode::NOT_FOUND.into_response();
    }
    let mut response = next.run(request).await;
    if path.starts_with("/graphify/") && response.status() == StatusCode::OK {
        let h = response.headers_mut();
        if h.get(header::CONTENT_TYPE)
            .is_some_and(|v| v.as_bytes() == b"application/octet-stream")
        {
            h.insert(
                header::CONTENT_TYPE,
                HeaderValue::from_static("application/json"),
            );
        }
        h.insert(
            header::CACHE_CONTROL,
            HeaderValue::from_static("public, max-age=3600"),
        );
    }
    response
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::body::Body;
    use http_body_util::BodyExt;
    use tower::ServiceExt;

    fn data() -> tempfile::TempDir {
        let d = tempfile::tempdir().unwrap();
        let build = d.path().join("builds/abc");
        std::fs::create_dir_all(build.join("sub")).unwrap();
        std::fs::write(build.join("report.json"), "{\"ok\":true}").unwrap();
        std::fs::write(build.join("graph.json.gz"), vec![0x1f; 4096]).unwrap();
        std::fs::write(
            build.join("big.json"),
            "[".to_string() + &"1,".repeat(2000) + "1]",
        )
        .unwrap();
        std::fs::write(build.join("sub/index.html"), "x").unwrap();
        std::fs::write(build.join("manifest"), "{}").unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink("builds/abc", d.path().join("current")).unwrap();
        d
    }

    async fn get(d: &tempfile::TempDir, path: &str, gzip: bool) -> Response {
        let mut req = Request::get(path);
        if gzip {
            req = req.header(header::ACCEPT_ENCODING, "gzip");
        }
        router(d.path().join("current"))
            .oneshot(req.body(Body::empty()).unwrap())
            .await
            .unwrap()
    }

    fn h(r: &Response, n: header::HeaderName) -> Option<&str> {
        r.headers().get(n).map(|v| v.to_str().unwrap())
    }

    #[tokio::test]
    async fn healthz_is_ok() {
        let d = data();
        let r = get(&d, "/healthz", false).await;
        assert_eq!(r.status(), StatusCode::OK);
        assert_eq!(
            &r.into_body().collect().await.unwrap().to_bytes()[..],
            b"ok\n"
        );
    }

    #[tokio::test]
    async fn the_data_root_sends_a_reader_to_the_page() {
        let d = data();
        let r = get(&d, "/graphify/", false).await;
        assert_eq!(r.status(), StatusCode::FOUND);
        assert_eq!(h(&r, header::LOCATION), Some("/graph/"));
    }

    #[tokio::test]
    async fn a_file_is_served_with_an_hour_of_cache() {
        let d = data();
        let r = get(&d, "/graphify/report.json", false).await;
        assert_eq!(r.status(), StatusCode::OK);
        assert_eq!(h(&r, header::CACHE_CONTROL), Some("public, max-age=3600"));
        assert_eq!(h(&r, header::CONTENT_TYPE), Some("application/json"));
    }

    #[tokio::test]
    async fn the_archive_is_never_encoded_again() {
        let d = data();
        let r = get(&d, "/graphify/graph.json.gz", true).await;
        assert_eq!(r.status(), StatusCode::OK);
        assert_eq!(h(&r, header::CONTENT_TYPE), Some("application/gzip"));
        assert_eq!(h(&r, header::CONTENT_ENCODING), None);
    }

    #[tokio::test]
    async fn json_is_gzipped_when_asked() {
        let d = data();
        let r = get(&d, "/graphify/big.json", true).await;
        assert_eq!(h(&r, header::CONTENT_ENCODING), Some("gzip"));
    }

    #[tokio::test]
    async fn a_file_without_an_extension_is_json() {
        let d = data();
        let r = get(&d, "/graphify/manifest", false).await;
        assert_eq!(h(&r, header::CONTENT_TYPE), Some("application/json"));
    }

    #[tokio::test]
    async fn folders_and_everything_else_are_plain_404s() {
        let d = data();
        for p in ["/graphify/sub/", "/graphify/missing.json", "/", "/graph/"] {
            assert_eq!(
                get(&d, p, false).await.status(),
                StatusCode::NOT_FOUND,
                "{p}"
            );
        }
    }
}
