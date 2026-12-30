//! Static-file router for the Astro build output.
//!
//! An Astro `static` build produces:
//!
//! - `dist/index.html`, and a per-route `index.html` under directories
//! - `dist/_astro/*` -- content-hashed Vite bundles, immutable
//! - `dist/assets/*` -- author-controlled assets
//! - `dist/chunks/*` -- Vite dynamic-import chunks
//! - `dist/pagefind/*` -- the Pagefind index, `pagefind.js` plus WASM
//! - `dist/images/*` -- optimized image output
//! - `dist/404.html`
//!
//! Each prefix is nested onto its own [`ServeDir`] with br/gzip fallbacks, and
//! the root serves pages with `404.html` as the not-found body at a 404 status.
//!
//! # Env
//!
//! - `STATIC_DIR` -- path to the Astro `dist/`. Default `dist`, which is where
//!   the Dockerfile puts it.
//! - `STATIC_PRECOMPRESSED` -- `0`/`false`/`no`/`off` turns off the br/gzip
//!   lookup. On by default, because the image ships the compressed pair.

use axum::{
    Router,
    http::{HeaderValue, StatusCode, header},
    middleware::Next,
    response::IntoResponse,
};
use std::convert::Infallible;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tower_http::services::ServeDir;

/// Prefixes that get `Cross-Origin-Resource-Policy: same-origin`. The Vite
/// bundle prefix additionally gets `COEP: require-corp`, via [`corp_static_assets`].
pub const ASSET_PREFIXES: &[&str] = &["/_astro", "/assets", "/chunks", "/pagefind", "/images"];

/// Where the wasm game is served from.
///
/// A subtree rather than the whole site, and that is the whole design of
/// [`cross_origin_isolation`]. Everything under here is served
/// cross-origin-isolated; nothing above it is.
pub const GAME_PREFIX: &str = "/play";

#[derive(Debug, Clone)]
pub struct StaticConfig {
    pub base_dir: PathBuf,
    pub precompressed: bool,
}

impl Default for StaticConfig {
    fn default() -> Self {
        Self {
            base_dir: PathBuf::from("dist"),
            precompressed: true,
        }
    }
}

impl StaticConfig {
    pub fn from_env() -> Self {
        let mut config = Self::default();
        if let Ok(dir) = std::env::var("STATIC_DIR")
            && !dir.trim().is_empty()
        {
            config.base_dir = PathBuf::from(dir);
        }
        if let Ok(v) = std::env::var("STATIC_PRECOMPRESSED") {
            config.precompressed = parse_env_bool(&v);
        }
        config
    }

    /// Called at boot. A missing dist/ is a container built wrong, and it
    /// should say so on the first line of its log rather than 404 every
    /// request for the rest of its life.
    pub fn validate(&self) -> std::io::Result<()> {
        if self.base_dir.is_dir() {
            Ok(())
        } else {
            Err(std::io::Error::new(
                std::io::ErrorKind::NotFound,
                format!(
                    "static base_dir does not exist: {}",
                    self.base_dir.display()
                ),
            ))
        }
    }
}

fn parse_env_bool(value: &str) -> bool {
    matches!(
        value.trim().to_ascii_lowercase().as_str(),
        "1" | "true" | "yes" | "on"
    )
}

fn make_serve_dir(path: PathBuf, precompressed: bool) -> ServeDir {
    let svc = ServeDir::new(path);
    if precompressed {
        svc.precompressed_br().precompressed_gzip()
    } else {
        svc
    }
}

fn load_404_html(base: &Path) -> Arc<String> {
    Arc::new(
        std::fs::read_to_string(base.join("404.html"))
            .unwrap_or_else(|_| "<html><body><h1>404 - Not Found</h1></body></html>".to_string()),
    )
}

pub fn build_static_router(config: &StaticConfig) -> Router {
    let base = &config.base_dir;
    let precompressed = config.precompressed;
    let not_found_html = load_404_html(base);

    let astro_service = make_serve_dir(base.join("_astro"), precompressed);
    let assets_service = make_serve_dir(base.join("assets"), precompressed);
    let chunks_service = make_serve_dir(base.join("chunks"), precompressed);
    let pagefind_service = make_serve_dir(base.join("pagefind"), precompressed);

    // Images are already compressed formats; a second pass buys nothing.
    let images_service = ServeDir::new(base.join("images"));

    let not_found_svc = {
        let html = Arc::clone(&not_found_html);
        tower::service_fn(move |_req: axum::extract::Request| {
            let html = Arc::clone(&html);
            async move {
                Ok::<_, Infallible>(
                    (
                        StatusCode::NOT_FOUND,
                        [(header::CONTENT_TYPE, "text/html; charset=utf-8")],
                        (*html).clone(),
                    )
                        .into_response(),
                )
            }
        })
    };

    // The root fallback is what serves pages: `/icons/sword/` is
    // `/icons/sword/index.html` on disk, and anything with no file behind it
    // gets Astro's own 404 page.
    let fallback_svc = {
        let svc = ServeDir::new(base)
            .append_index_html_on_directories(true)
            .fallback(not_found_svc);
        if precompressed {
            svc.precompressed_br().precompressed_gzip()
        } else {
            svc
        }
    };

    Router::new()
        .nest_service("/_astro", astro_service)
        .nest_service("/assets", assets_service)
        .nest_service("/chunks", chunks_service)
        .nest_service("/images", images_service)
        .nest_service("/pagefind", pagefind_service)
        .fallback_service(fallback_svc)
}

#[inline]
fn is_asset_path(path: &str) -> bool {
    ASSET_PREFIXES.iter().any(|p| path.starts_with(p))
}

#[inline]
fn is_astro_bundle(path: &str) -> bool {
    path.starts_with("/_astro")
}

/// Stamps `Cross-Origin-Resource-Policy: same-origin` on asset responses and
/// `Cross-Origin-Embedder-Policy: require-corp` on the Vite bundles, so a
/// cross-origin-isolated subsite on this origin can embed them. The isolation
/// headers for such a subsite are its own to set, not this middleware's.
pub async fn corp_static_assets(req: axum::extract::Request, next: Next) -> impl IntoResponse {
    let path = req.uri().path().to_owned();
    let mut resp = next.run(req).await;
    if is_asset_path(&path) {
        resp.headers_mut().insert(
            header::HeaderName::from_static("cross-origin-resource-policy"),
            HeaderValue::from_static("same-origin"),
        );
    }
    if is_astro_bundle(&path) {
        resp.headers_mut().insert(
            header::HeaderName::from_static("cross-origin-embedder-policy"),
            HeaderValue::from_static("require-corp"),
        );
    }
    resp
}

#[inline]
fn is_game_path(path: &str) -> bool {
    path == GAME_PREFIX || path.starts_with(&format!("{GAME_PREFIX}/"))
}

/// Makes the game subtree a cross-origin-isolated context.
///
/// # What the two headers buy
///
/// `crossOriginIsolated` is what gates `SharedArrayBuffer` in every current
/// browser, and `SharedArrayBuffer` is what a wasm module with threads uses for
/// its linear memory. No isolation, no shared memory, no threads -- and the
/// failure is not a thrown error the game could catch and report, it is
/// `SharedArrayBuffer` simply being absent from the global object, which a wasm
/// module discovers at instantiation. It also restores `performance.now()` to
/// microsecond resolution, which is what a frame-time graph needs to say
/// anything.
///
/// Browsers require *both*. `COOP: same-origin` cuts the page off from any
/// opener or popup on another origin, so nothing outside can reach into it;
/// `COEP: require-corp` makes every subresource the page loads declare that it
/// consents to being embedded here. One without the other leaves
/// `crossOriginIsolated` false, with nothing logged.
///
/// # Why only this subtree
///
/// `require-corp` is not a header that can be turned on site-wide and tidied up
/// later: it blocks every cross-origin subresource that does not opt in, which
/// on the marketing pages means anything third-party -- a font, an embed, an
/// image from a CDN -- and it blocks them silently as far as the page is
/// concerned. The game loads its own wasm, its own assets and nothing else, so
/// it can pay that price and the rest of the site does not have to.
///
/// # What it does not buy, yet
///
/// Not bevy's threads. bevy 0.20 compiles a single-threaded schedule on wasm32
/// unconditionally -- see the `web` feature in `apps/rareicon/game/Cargo.toml`.
/// These headers are the precondition rather than the payoff: they have to be
/// true of the origin before any threaded build can work, and getting them
/// wrong is discovered late and in a browser, so they are set and tested now.
pub async fn cross_origin_isolation(req: axum::extract::Request, next: Next) -> impl IntoResponse {
    let path = req.uri().path().to_owned();
    let mut resp = next.run(req).await;
    if is_game_path(&path) {
        let headers = resp.headers_mut();
        headers.insert(
            header::HeaderName::from_static("cross-origin-opener-policy"),
            HeaderValue::from_static("same-origin"),
        );
        headers.insert(
            header::HeaderName::from_static("cross-origin-embedder-policy"),
            HeaderValue::from_static("require-corp"),
        );
        // The subresources the isolated document then loads are all under this
        // same prefix, and `require-corp` means each of them has to say so.
        headers.insert(
            header::HeaderName::from_static("cross-origin-resource-policy"),
            HeaderValue::from_static("same-origin"),
        );
    }
    resp
}

#[cfg(test)]
mod tests {
    use super::*;
    use serial_test::serial;

    // Edition 2024 made these unsafe: mutating the environment is
    // process-global and unsound while another thread reads it. Every test
    // below that touches the environment is #[serial], so nothing else in this
    // binary runs alongside them, and the ones that are not serial do not read
    // the environment at all.
    fn set_var(key: &str, value: &str) {
        unsafe { std::env::set_var(key, value) };
    }

    fn remove_var(key: &str) {
        unsafe { std::env::remove_var(key) };
    }

    #[test]
    #[serial]
    fn static_config_defaults() {
        remove_var("STATIC_DIR");
        remove_var("STATIC_PRECOMPRESSED");

        let config = StaticConfig::from_env();
        assert_eq!(config.base_dir, PathBuf::from("dist"));
        assert!(config.precompressed);
    }

    #[test]
    #[serial]
    fn static_config_custom_dir() {
        set_var("STATIC_DIR", "/tmp/my-static");
        remove_var("STATIC_PRECOMPRESSED");

        let config = StaticConfig::from_env();
        assert_eq!(config.base_dir, PathBuf::from("/tmp/my-static"));
        assert!(config.precompressed);

        remove_var("STATIC_DIR");
    }

    #[test]
    #[serial]
    fn static_config_precompressed_false_variants() {
        remove_var("STATIC_DIR");
        for v in ["false", "0", "off", "no"] {
            set_var("STATIC_PRECOMPRESSED", v);
            assert!(!StaticConfig::from_env().precompressed, "value={v}");
        }
        remove_var("STATIC_PRECOMPRESSED");
    }

    #[test]
    #[serial]
    fn static_config_precompressed_true_variants() {
        for v in ["true", "1", "yes", "on"] {
            set_var("STATIC_PRECOMPRESSED", v);
            assert!(StaticConfig::from_env().precompressed, "value={v}");
        }
        remove_var("STATIC_PRECOMPRESSED");
    }

    #[test]
    #[serial]
    fn validate_rejects_a_missing_dir() {
        let config = StaticConfig {
            base_dir: PathBuf::from("/nonexistent/dist"),
            precompressed: true,
        };
        assert!(config.validate().is_err());
    }

    #[test]
    fn asset_path_detection() {
        assert!(is_asset_path("/_astro/foo.js"));
        assert!(is_asset_path("/assets/logo.png"));
        assert!(is_asset_path("/chunks/0.js"));
        assert!(is_asset_path("/pagefind/pagefind.js"));
        assert!(is_asset_path("/images/hero.webp"));
        assert!(!is_asset_path("/icons/sword/"));
        assert!(!is_asset_path("/"));
    }

    #[test]
    fn astro_bundle_detection() {
        assert!(is_astro_bundle("/_astro/foo.js"));
        assert!(!is_astro_bundle("/assets/logo.png"));
        assert!(!is_astro_bundle("/"));
    }
}
