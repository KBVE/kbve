//! arpg-web: serves arpg.kbve.com, the arpg client's bundles and art, and
//! nothing else.

use std::{net::SocketAddr, path::PathBuf};

use anyhow::{Context, Result, bail};
use axum::{
    Router,
    extract::Request,
    http::{HeaderValue, StatusCode, header},
    middleware::Next,
    response::Response,
};
use tower_http::{
    services::{ServeDir, ServeFile},
    trace::TraceLayer,
};
use tracing::info;
use tracing_subscriber::{layer::SubscriberExt, util::SubscriberInitExt};

const IMMUTABLE: &str = "public, max-age=31536000, immutable";

#[tokio::main]
async fn main() -> Result<()> {
    tracing_subscriber::registry()
        .with(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "arpg_web=info,tower_http=info".into()),
        )
        .with(tracing_subscriber::fmt::layer())
        .init();

    let dir = PathBuf::from(std::env::var("STATIC_DIR").unwrap_or_else(|_| "dist".into()));
    if !dir.join("index.html").is_file() {
        bail!(
            "{} has no index.html; the image was built wrong",
            dir.display()
        );
    }
    let port: u16 = std::env::var("PORT")
        .ok()
        .and_then(|p| p.parse().ok())
        .unwrap_or(5402);
    let addr = SocketAddr::from(([0, 0, 0, 0], port));
    let listener = tokio::net::TcpListener::bind(addr)
        .await
        .with_context(|| format!("bind {addr}"))?;
    info!(
        "arpg-web v{} serving {} on {addr}",
        env!("CARGO_PKG_VERSION"),
        dir.display()
    );
    axum::serve(listener, router(&dir))
        .with_graceful_shutdown(async {
            let _ = tokio::signal::ctrl_c().await;
        })
        .await?;
    Ok(())
}

/// Any path without a file is the app's index.html, except under /assets/:
/// a missing sprite is a 404, not a page.
pub fn router(dir: &std::path::Path) -> Router {
    let index = ServeFile::new(dir.join("index.html"));
    let assets = ServeDir::new(dir.join("assets"))
        .precompressed_br()
        .precompressed_gzip();
    let app = ServeDir::new(dir)
        .precompressed_br()
        .precompressed_gzip()
        .fallback(index);
    Router::new()
        .nest_service("/assets", assets)
        .fallback_service(app)
        .layer(axum::middleware::from_fn(headers))
        .layer(TraceLayer::new_for_http())
}

/// The headers by path. The embed, the art and version.json are fetched
/// cross-origin by kbve.com and the Discord Activity; a hashed bundle may be
/// held forever; anything a deploy changes in place must be revalidated, or
/// a cached index.html keeps pointing at the last release.
fn policy(path: &str) -> (Option<&'static str>, bool) {
    if path.starts_with("/assets/") {
        (Some(IMMUTABLE), true)
    } else if path == "/arpg-embed.js" {
        (Some("public, max-age=300"), true)
    } else if path == "/version.json" || path == "/discord/arpg/version.json" {
        (Some("no-cache"), true)
    } else if path.starts_with("/discord/arpg/") && path.ends_with(".js") {
        (Some(IMMUTABLE), false)
    } else {
        (None, false)
    }
}

async fn headers(request: Request, next: Next) -> Response {
    let path = request.uri().path().to_owned();
    let mut response = next.run(request).await;
    let (cache, cors) = policy(&path);
    let html = response
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| v.starts_with("text/html"));
    let value =
        if response.status() != StatusCode::OK && response.status() != StatusCode::NOT_MODIFIED {
            Some("no-store")
        } else if html {
            Some("no-cache")
        } else {
            cache
        };
    let h = response.headers_mut();
    if let Some(v) = value {
        h.insert(header::CACHE_CONTROL, HeaderValue::from_static(v));
    }
    if cors {
        h.insert(
            header::ACCESS_CONTROL_ALLOW_ORIGIN,
            HeaderValue::from_static("*"),
        );
    }
    h.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    response
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::body::Body;
    use http_body_util::BodyExt;
    use tower::ServiceExt;

    fn site() -> tempfile::TempDir {
        let d = tempfile::tempdir().unwrap();
        let w = |p: &str, b: &str| {
            let f = d.path().join(p);
            std::fs::create_dir_all(f.parent().unwrap()).unwrap();
            std::fs::write(f, b).unwrap();
        };
        w("index.html", "<html>app</html>");
        w("version.json", "{\"version\":\"1\"}");
        w("arpg-embed.js", "embed");
        w("assets/arcade/arpg/hero.png", "png");
        w("discord/arpg/index.html", "<html>discord</html>");
        w("discord/arpg/arpg.abc123.js", "bundle");
        w("discord/arpg/version.json", "{}");
        d
    }

    async fn get(dir: &std::path::Path, path: &str) -> Response {
        router(dir)
            .oneshot(Request::get(path).body(Body::empty()).unwrap())
            .await
            .unwrap()
    }

    fn header(r: &Response, name: header::HeaderName) -> Option<&str> {
        r.headers().get(name).map(|v| v.to_str().unwrap())
    }

    #[tokio::test]
    async fn art_is_immutable_and_cross_origin() {
        let d = site();
        let r = get(d.path(), "/assets/arcade/arpg/hero.png").await;
        assert_eq!(r.status(), StatusCode::OK);
        assert_eq!(header(&r, header::CACHE_CONTROL), Some(IMMUTABLE));
        assert_eq!(header(&r, header::ACCESS_CONTROL_ALLOW_ORIGIN), Some("*"));
    }

    #[tokio::test]
    async fn a_missing_asset_is_a_404_never_held() {
        let d = site();
        let r = get(d.path(), "/assets/arcade/arpg/gone.png").await;
        assert_eq!(r.status(), StatusCode::NOT_FOUND);
        assert_eq!(header(&r, header::CACHE_CONTROL), Some("no-store"));
    }

    #[tokio::test]
    async fn the_embed_is_short_lived_and_cross_origin() {
        let d = site();
        let r = get(d.path(), "/arpg-embed.js").await;
        assert_eq!(
            header(&r, header::CACHE_CONTROL),
            Some("public, max-age=300")
        );
        assert_eq!(header(&r, header::ACCESS_CONTROL_ALLOW_ORIGIN), Some("*"));
    }

    #[tokio::test]
    async fn version_json_is_always_revalidated() {
        let d = site();
        for p in ["/version.json", "/discord/arpg/version.json"] {
            let r = get(d.path(), p).await;
            assert_eq!(header(&r, header::CACHE_CONTROL), Some("no-cache"), "{p}");
            assert_eq!(
                header(&r, header::ACCESS_CONTROL_ALLOW_ORIGIN),
                Some("*"),
                "{p}"
            );
        }
    }

    #[tokio::test]
    async fn the_hashed_discord_bundle_is_immutable() {
        let d = site();
        let r = get(d.path(), "/discord/arpg/arpg.abc123.js").await;
        assert_eq!(header(&r, header::CACHE_CONTROL), Some(IMMUTABLE));
        assert_eq!(header(&r, header::ACCESS_CONTROL_ALLOW_ORIGIN), None);
    }

    #[tokio::test]
    async fn pages_revalidate_and_unknown_routes_are_the_app() {
        let d = site();
        for (p, body) in [
            ("/", "<html>app</html>"),
            ("/index.html", "<html>app</html>"),
            ("/play/somewhere", "<html>app</html>"),
            ("/discord/arpg/index.html", "<html>discord</html>"),
        ] {
            let r = get(d.path(), p).await;
            assert_eq!(r.status(), StatusCode::OK, "{p}");
            assert_eq!(header(&r, header::CACHE_CONTROL), Some("no-cache"), "{p}");
            let got = r.into_body().collect().await.unwrap().to_bytes();
            assert_eq!(got, body.as_bytes(), "{p}");
        }
    }

    #[tokio::test]
    async fn it_can_be_framed_by_the_discord_activity() {
        let d = site();
        let r = get(d.path(), "/discord/arpg/index.html").await;
        assert!(r.headers().get(header::X_FRAME_OPTIONS).is_none());
    }
}
