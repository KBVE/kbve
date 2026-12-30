//! kbve-cdn -- cdn.kbve.com, and kbve.com/_kbve once the gateway sends it.
//!
//! The site's content-hashed bundles are kept here for good, pulled from the
//! live site rather than pushed by a build, so nothing upstream needs a
//! credential or a shared volume. The shared assets tree from services/cdn
//! rides in the image.

mod store;

use std::convert::Infallible;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::time::Duration;

use axum::Router;
use axum::extract::{Path, Request};
use axum::http::{HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use tower::ServiceExt;
use tower_http::services::ServeDir;
use tower_http::set_header::SetResponseHeaderLayer;
use tower_http::trace::TraceLayer;
use tracing::info;
use tracing_subscriber::{layer::SubscriberExt, util::SubscriberInitExt};

use store::{Store, valid_path};

const IMMUTABLE: &str = "public, max-age=31536000, immutable";
const SHARED_ASSETS: &str = "public, max-age=86400";

/// How long a request waits on a miss: under the gateway's 15 s route
/// timeout, so the answer is our 503 no-store rather than its 504.
const MISS_WAIT: Duration = Duration::from_secs(10);

#[cfg(test)]
const GATEWAY_ROUTE_TIMEOUT: Duration = Duration::from_secs(15);

fn env_or(key: &str, default: &str) -> String {
    std::env::var(key).unwrap_or_else(|_| default.to_string())
}

async fn bundle(
    Path(name): Path<String>,
    axum::extract::State((store, files, wait)): axum::extract::State<(Store, ServeDir, Duration)>,
    req: Request,
) -> Response {
    serve(&name, store, files, wait, req).await
}

async fn font(
    Path(name): Path<String>,
    axum::extract::State((store, files, wait)): axum::extract::State<(Store, ServeDir, Duration)>,
    req: Request,
) -> Response {
    serve(&format!("fonts/{name}"), store, files, wait, req).await
}

fn not_found() -> Response {
    (
        StatusCode::NOT_FOUND,
        [(header::CACHE_CONTROL, "no-store")],
        "not found",
    )
        .into_response()
}

async fn serve(
    name: &str,
    store: Store,
    files: ServeDir,
    wait: Duration,
    req: Request,
) -> Response {
    if !valid_path(name) {
        return not_found();
    }
    match tokio::time::timeout(wait, store.ask(name)).await {
        Ok(Some(true)) => {}
        Ok(Some(false)) => return not_found(),
        _ => {
            return (
                StatusCode::SERVICE_UNAVAILABLE,
                [(header::CACHE_CONTROL, "no-store")],
                "still fetching",
            )
                .into_response();
        }
    }
    let mut res = match files.oneshot(req).await {
        Ok(res) => res.into_response(),
        Err(e) => match e {},
    };
    if res.status().is_success() {
        res.headers_mut()
            .insert(header::CACHE_CONTROL, HeaderValue::from_static(IMMUTABLE));
    }
    res
}

fn router(store: Store, assets: PathBuf, wait: Duration) -> Router {
    // ServeDir resolves the request path below its root, so it is rooted one
    // level above the store and sees /_kbve/<name> as <store>/<name>.
    let files = ServeDir::new(store.dir().parent().unwrap_or(store.dir()))
        .precompressed_br()
        .precompressed_gzip();

    let shared = Router::new()
        .fallback_service(
            ServeDir::new(assets)
                .precompressed_br()
                .precompressed_gzip(),
        )
        .layer(SetResponseHeaderLayer::if_not_present(
            header::CACHE_CONTROL,
            HeaderValue::from_static(SHARED_ASSETS),
        ));

    Router::new()
        .route("/_kbve/{name}", get(bundle))
        .route("/_kbve/fonts/{name}", get(font))
        .with_state((store, files, wait))
        .nest("/assets", shared)
        .route("/health", get(|| async { "ok" }))
        .fallback(|| async {
            Ok::<_, Infallible>((
                StatusCode::NOT_FOUND,
                [(header::CACHE_CONTROL, "no-store")],
                "not found",
            ))
        })
        // The same three kbve-web sends, so a bundle answers alike from either.
        .layer(SetResponseHeaderLayer::overriding(
            header::X_CONTENT_TYPE_OPTIONS,
            HeaderValue::from_static("nosniff"),
        ))
        .layer(SetResponseHeaderLayer::overriding(
            header::X_FRAME_OPTIONS,
            HeaderValue::from_static("DENY"),
        ))
        .layer(SetResponseHeaderLayer::overriding(
            header::REFERRER_POLICY,
            HeaderValue::from_static("strict-origin-when-cross-origin"),
        ))
        .layer(TraceLayer::new_for_http())
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::registry()
        .with(
            tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| {
                format!("{}=info,tower_http=warn", env!("CARGO_CRATE_NAME")).into()
            }),
        )
        .with(tracing_subscriber::fmt::layer())
        .init();

    // The store's directory must be named _kbve: the bundle route serves it
    // through a ServeDir rooted at its parent.
    let root = PathBuf::from(env_or("CDN_DATA", "/data"));
    let store = Store::new(
        root.join("_kbve"),
        env_or(
            "CDN_ORIGIN",
            "http://kbve-web-service.kbve.svc.cluster.local:8080",
        ),
    )?;
    let every = Duration::from_secs(env_or("CDN_MIRROR_SECS", "60").parse().unwrap_or(60));
    store.clone().spawn_mirror(every);

    let assets = PathBuf::from(env_or("CDN_ASSETS", "/app/assets"));
    let addr: SocketAddr = format!(
        "{}:{}",
        env_or("HTTP_HOST", "0.0.0.0"),
        env_or("PORT", "8080")
    )
    .parse()?;

    info!("kbve-cdn v{} on {addr}", env!("CARGO_PKG_VERSION"));
    let listener = tokio::net::TcpListener::bind(addr).await?;
    axum::serve(listener, router(store, assets, MISS_WAIT))
        .with_graceful_shutdown(async {
            let _ = tokio::signal::ctrl_c().await;
        })
        .await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::body::Body;

    async fn get_path(app: Router, path: &str, accept: &str) -> Response {
        app.oneshot(
            Request::builder()
                .uri(path)
                .header(header::ACCEPT_ENCODING, accept)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap()
    }

    fn app() -> (tempfile::TempDir, Router) {
        let dir = tempfile::tempdir().unwrap();
        let bundles = dir.path().join("data/_kbve");
        std::fs::create_dir_all(&bundles).unwrap();
        std::fs::write(bundles.join("a.js"), "plain").unwrap();
        std::fs::write(bundles.join("a.js.br"), "brotli").unwrap();
        std::fs::create_dir_all(bundles.join("fonts")).unwrap();
        std::fs::write(bundles.join("fonts/f.woff2"), "font").unwrap();
        let assets = dir.path().join("assets/img");
        std::fs::create_dir_all(&assets).unwrap();
        std::fs::write(assets.join("logo.svg"), "<svg/>").unwrap();
        let store = Store::new(bundles, "http://127.0.0.1:9".into()).unwrap();
        let router = router(store, dir.path().join("assets"), MISS_WAIT);
        (dir, router)
    }

    #[tokio::test]
    async fn a_held_bundle_is_immutable_and_precompressed() {
        let (_dir, app) = app();
        let res = get_path(app, "/_kbve/a.js", "br").await;
        assert_eq!(res.status(), StatusCode::OK);
        assert_eq!(res.headers()[header::CACHE_CONTROL], IMMUTABLE);
        assert_eq!(res.headers()[header::CONTENT_ENCODING], "br");
        assert_eq!(res.headers()[header::X_CONTENT_TYPE_OPTIONS], "nosniff");
        assert_eq!(res.headers()[header::X_FRAME_OPTIONS], "DENY");
    }

    #[tokio::test]
    async fn a_held_font_is_served_from_its_directory() {
        let (_dir, app) = app();
        let res = get_path(app.clone(), "/_kbve/fonts/f.woff2", "").await;
        assert_eq!(res.status(), StatusCode::OK);
        assert_eq!(res.headers()[header::CACHE_CONTROL], IMMUTABLE);
        let res = get_path(app, "/_kbve/other/f.woff2", "").await;
        assert_eq!(res.status(), StatusCode::NOT_FOUND);
    }

    #[tokio::test]
    async fn a_missing_bundle_is_a_404_nobody_caches() {
        let (_dir, app) = app();
        let res = get_path(app, "/_kbve/missing.js", "").await;
        assert_eq!(res.status(), StatusCode::NOT_FOUND);
        assert_eq!(res.headers()[header::CACHE_CONTROL], "no-store");
    }

    #[tokio::test]
    async fn an_origin_error_is_a_404_nobody_caches() {
        let dir = tempfile::tempdir().unwrap();
        let origin = store::origin::spawn(
            &[("boom.js", 502, b"bad gateway"), ("ok.js", 200, b"ok")],
            Duration::ZERO,
        )
        .await;
        let bundles = dir.path().join("_kbve");
        let store = Store::new(bundles.clone(), origin.url.clone()).unwrap();
        let app = router(store, dir.path().join("assets"), MISS_WAIT);
        let res = get_path(app.clone(), "/_kbve/boom.js", "").await;
        assert_eq!(res.status(), StatusCode::NOT_FOUND);
        assert_eq!(res.headers()[header::CACHE_CONTROL], "no-store");
        assert!(!bundles.join("boom.js").exists());
        let res = get_path(app, "/_kbve/ok.js", "").await;
        assert_eq!(res.status(), StatusCode::OK);
        assert_eq!(res.headers()[header::CACHE_CONTROL], IMMUTABLE);
    }

    #[test]
    fn a_miss_gives_up_before_the_gateway_does() {
        assert!(MISS_WAIT < GATEWAY_ROUTE_TIMEOUT);
    }

    #[tokio::test]
    async fn a_slow_miss_answers_503_and_its_fetch_carries_on() {
        let dir = tempfile::tempdir().unwrap();
        let origin =
            store::origin::spawn(&[("slow.js", 200, b"slow")], Duration::from_millis(500)).await;
        let store = Store::new(dir.path().join("_kbve"), origin.url.clone()).unwrap();
        let app = router(store, dir.path().join("assets"), Duration::from_millis(100));
        let res = get_path(app.clone(), "/_kbve/slow.js", "").await;
        assert_eq!(res.status(), StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(res.headers()[header::CACHE_CONTROL], "no-store");
        tokio::time::sleep(Duration::from_millis(600)).await;
        let res = get_path(app, "/_kbve/slow.js", "").await;
        assert_eq!(res.status(), StatusCode::OK);
        assert_eq!(origin.hits("slow.js"), 1);
    }

    #[tokio::test]
    async fn the_shared_tree_is_served_under_assets() {
        let (_dir, app) = app();
        let res = get_path(app, "/assets/img/logo.svg", "").await;
        assert_eq!(res.status(), StatusCode::OK);
        assert_eq!(res.headers()[header::CACHE_CONTROL], SHARED_ASSETS);
    }
}
