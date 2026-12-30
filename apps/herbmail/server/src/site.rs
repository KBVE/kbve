//! Static-file router for the Astro build output.
//!
//! An Astro `static` build produces `dist/index.html`, a per-route
//! `index.html` under directories, the content-hashed `_astro/` bundles, the
//! Pagefind index, and `404.html`.
//!
//! # Env
//!
//! - `STATIC_DIR` -- path to the Astro `dist/`. Default `dist`, which is where
//!   the Dockerfile puts it.
//! - `STATIC_PRECOMPRESSED` -- `0`/`false`/`no`/`off` turns off the br/gzip
//!   lookup. On by default, because the image ships the compressed pair.

use axum::{
    Router,
    http::{StatusCode, header},
    response::IntoResponse,
};
use std::convert::Infallible;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tower_http::services::ServeDir;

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

    let astro_service = make_serve_dir(base.join("_astro"), precompressed);
    let pagefind_service = make_serve_dir(base.join("pagefind"), precompressed);

    // Already compressed formats; a second pass buys nothing.
    let bimi_service = ServeDir::new(base.join("bimi"));

    // The site's own 404 page, with the status to match. Serving it at 200 --
    // which is what a `try_files` fallthrough does -- means a broken link looks
    // like a page to everything that is not a human reading it.
    let not_found_svc = {
        let html = load_404_html(base);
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

    // The root fallback is what serves pages: `/inbox/` is `/inbox/index.html`
    // on disk, and anything with no file behind it gets Astro's 404 page.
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
        .nest_service("/pagefind", pagefind_service)
        .nest_service("/bimi", bimi_service)
        .fallback_service(fallback_svc)
}
