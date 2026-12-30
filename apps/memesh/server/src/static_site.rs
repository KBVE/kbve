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
    extract::State,
    http::{HeaderValue, StatusCode, header},
    middleware::{self, Next},
    response::{IntoResponse, Response},
};
use std::convert::Infallible;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tower_http::services::ServeDir;

/// Prefixes that get `Cross-Origin-Resource-Policy: same-origin`.
pub const ASSET_PREFIXES: &[&str] = &["/_astro", "/assets", "/chunks", "/pagefind", "/images"];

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

    // The root fallback is what serves pages: `/feed/` is `/feed/index.html` on
    // disk, and anything with no file behind it gets Astro's own 404 page.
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
        .layer(middleware::from_fn_with_state(
            not_found_html,
            refuse_overlong_names,
        ))
}

const NAME_MAX: usize = 255;

/// ServeDir answers ENAMETOOLONG with a 500 and an error log, as if the disk
/// had failed; no file can have such a name, so it is a 404 like any other.
async fn refuse_overlong_names(
    State(not_found_html): State<Arc<String>>,
    req: axum::extract::Request,
    next: Next,
) -> Response {
    if req
        .uri()
        .path()
        .split('/')
        .any(|segment| decoded_len(segment) > NAME_MAX)
    {
        return (
            StatusCode::NOT_FOUND,
            [(header::CONTENT_TYPE, "text/html; charset=utf-8")],
            (*not_found_html).clone(),
        )
            .into_response();
    }
    next.run(req).await
}

fn decoded_len(segment: &str) -> usize {
    let bytes = segment.as_bytes();
    let escapes = bytes
        .windows(3)
        .filter(|w| w[0] == b'%' && w[1].is_ascii_hexdigit() && w[2].is_ascii_hexdigit())
        .count();
    bytes.len() - 2 * escapes
}

#[inline]
fn is_asset_path(path: &str) -> bool {
    ASSET_PREFIXES.iter().any(|p| path.starts_with(p))
}

/// Stamps `Cross-Origin-Resource-Policy: same-origin` on asset responses.
pub async fn corp_static_assets(req: axum::extract::Request, next: Next) -> impl IntoResponse {
    let path = req.uri().path().to_owned();
    let mut resp = next.run(req).await;
    if is_asset_path(&path) {
        resp.headers_mut().insert(
            header::HeaderName::from_static("cross-origin-resource-policy"),
            HeaderValue::from_static("same-origin"),
        );
    }
    resp
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::body::Body;
    use tower::ServiceExt;

    fn site() -> Router {
        let base = std::env::temp_dir().join(format!("memesh-static-{}", std::process::id()));
        std::fs::create_dir_all(base.join("_astro")).unwrap();
        std::fs::write(base.join("404.html"), "gone").unwrap();
        build_static_router(&StaticConfig {
            base_dir: base,
            precompressed: false,
        })
    }

    async fn status(uri: &str) -> StatusCode {
        site()
            .oneshot(
                axum::extract::Request::get(uri)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap()
            .status()
    }

    #[tokio::test]
    async fn a_name_no_file_can_have_is_not_found() {
        let long = "a.".repeat(200);
        assert_eq!(
            status(&format!("/_astro/{long}")).await,
            StatusCode::NOT_FOUND
        );
        assert_eq!(status(&format!("/{long}")).await, StatusCode::NOT_FOUND);
    }

    #[test]
    fn escapes_count_as_the_byte_they_stand_for() {
        assert_eq!(decoded_len("a%7Cb"), 3);
        assert_eq!(decoded_len("%zz"), 3);
        assert_eq!(decoded_len(&"%41".repeat(100)), 100);
    }
}
