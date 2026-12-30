//! Static-file router for the Astro build output.
//!
//! An Astro `static` build produces `dist/index.html`, a per-route
//! `index.html` under directories, the content-hashed Vite bundles under
//! `_astro/`, the Pagefind index, and `404.html`. Each asset prefix is nested
//! onto its own [`ServeDir`] with br/gzip fallbacks; the root serves pages and
//! answers anything with no file behind it with Astro's 404 page at a 404.
//!
//! # Env
//!
//! - `STATIC_DIR` -- path to the Astro `dist/`. Default `dist`, which is where
//!   the Dockerfile puts it.
//! - `STATIC_PRECOMPRESSED` -- `0`/`false`/`no`/`off` turns off the br/gzip
//!   lookup. On by default, because the image ships the compressed pair.
//! - `BALLOT_URL` -- see [`crate::listing`].

use axum::{
    Router,
    http::{StatusCode, header},
    response::IntoResponse,
};
use std::convert::Infallible;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tower_http::services::ServeDir;

/// Prefixes served as assets rather than as pages. `data/` is in the list
/// because the servers page fetches `/data/servers.json` as its offline
/// fallback, and `i18n/` because the locale catalogs are fetched the same way.
const ASSET_DIRS: &[&str] = &["_astro", "data", "i18n", "pagefind"];

/// Already-compressed formats; a br/gzip pass over them buys nothing.
const OPAQUE_DIRS: &[&str] = &["images"];

#[derive(Debug, Clone)]
pub struct StaticConfig {
    pub base_dir: PathBuf,
    pub precompressed: bool,
    pub ballot_url: Option<String>,
}

impl Default for StaticConfig {
    fn default() -> Self {
        Self {
            base_dir: PathBuf::from("dist"),
            precompressed: true,
            ballot_url: None,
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
        config.ballot_url = std::env::var("BALLOT_URL")
            .ok()
            .filter(|u| !u.trim().is_empty());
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

    // Nothing on disk: a vanity name, or the 404 page.
    let vanity = Arc::new(crate::vanity::Vanity::new(config.ballot_url.as_deref()));
    let not_found_svc = {
        let html = Arc::clone(&not_found_html);
        tower::service_fn(move |req: axum::extract::Request| {
            let html = Arc::clone(&html);
            let vanity = Arc::clone(&vanity);
            async move {
                if let Some(redirect) = vanity.redirect(req.uri().path()).await {
                    return Ok::<_, Infallible>(redirect);
                }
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

    // The root fallback is what serves pages: `/guides/getting-started/` is
    // `/guides/getting-started/index.html` on disk.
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

    let mut router = crate::listing::router(
        base,
        Arc::clone(&not_found_html),
        config.ballot_url.as_deref(),
    )
    .merge(crate::category::router(
        base,
        Arc::clone(&not_found_html),
        config.ballot_url.as_deref(),
    ))
    .merge(crate::sitemap::router(config.ballot_url.as_deref()));
    for dir in ASSET_DIRS {
        router = router.nest_service(
            &format!("/{dir}"),
            make_serve_dir(base.join(dir), precompressed),
        );
    }
    for dir in OPAQUE_DIRS {
        router = router.nest_service(&format!("/{dir}"), ServeDir::new(base.join(dir)));
    }

    router.fallback_service(fallback_svc)
}

/// Whether a path is served immutably: the Vite bundles under `_astro/` name
/// their own contents, so a name identifies bytes and a client may hold it
/// forever. Everything else is a page or a pointer, and gets a day.
pub fn is_immutable(path: &str) -> bool {
    path.starts_with("/_astro/")
}
