//! Static-file router for the Astro build output.
//!
//! An Astro `static` build produces `dist/index.html`, a per-route
//! `index.html` under directories, the content-hashed `_kbve/` bundles, the
//! Pagefind index, and `404.html`.
//!
//! # Env
//!
//! - `STATIC_DIR` -- path to the Astro `dist/`. Default `dist`, which is where
//!   the Dockerfile puts it.
//! - `STATIC_PRECOMPRESSED` -- `0`/`false`/`no`/`off` turns off the br/gzip
//!   lookup. On by default; the image needs it on, because it ships its pages
//!   as the compressed pair alone.

use axum::{
    Router,
    body::Body,
    extract::Request,
    http::{HeaderMap, HeaderValue, StatusCode, header},
    response::{IntoResponse, Response},
};
use std::convert::Infallible;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tower::ServiceExt;
use tower_http::{decompression::Decompression, services::ServeDir};

/// Astro's `build.assets`; the gateway sends this prefix to kbve-cdn.
pub const ASSETS: &str = "_kbve";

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

fn in_bare_repo(path: &str) -> bool {
    path.strip_prefix("/git/")
        .is_some_and(|rest| rest.contains(".git/"))
}

/// The compressed copies a client takes, in its own order and without
/// `identity`; br leads a tie, as in ServeDir.
fn compressed_only(headers: &HeaderMap) -> Option<HeaderValue> {
    let (mut br, mut gzip, mut any) = (None, None, 0.0);
    for coding in headers
        .get_all(header::ACCEPT_ENCODING)
        .iter()
        .filter_map(|value| value.to_str().ok())
        .flat_map(|value| value.split(','))
    {
        let (name, params) = coding.split_once(';').unwrap_or((coding, "q=1"));
        let rank = params
            .trim()
            .strip_prefix(['q', 'Q'])
            .and_then(|q| q.trim().strip_prefix('='))
            .and_then(|q| q.trim().parse::<f32>().ok())
            .filter(|q| (0.0..=1.0).contains(q))
            .unwrap_or(0.0);
        match name.trim().to_ascii_lowercase().as_str() {
            "br" => br = Some(rank),
            "gzip" | "x-gzip" => gzip = Some(rank),
            "*" => any = rank,
            _ => {}
        }
    }
    let (br, gzip) = (br.unwrap_or(any), gzip.unwrap_or(any));
    let order = match (br > 0.0, gzip > 0.0) {
        (true, true) if br >= gzip => "br, gzip;q=0.5",
        (true, true) => "gzip, br;q=0.5",
        (true, false) => "br",
        (false, true) => "gzip",
        (false, false) => return None,
    };
    Some(HeaderValue::from_static(order))
}

pub fn build_static_router(config: &StaticConfig) -> Router {
    let base = &config.base_dir;
    let precompressed = config.precompressed;

    let assets_service = make_serve_dir(base.join(ASSETS), precompressed);
    let pagefind_service = make_serve_dir(base.join("pagefind"), precompressed);

    // Already compressed formats; a second pass buys nothing.
    let bimi_service = ServeDir::new(base.join("bimi"));

    // The site's own 404 page, with the status to match. Serving it at 200 --
    // which is what a `try_files` fallthrough does -- means a broken link looks
    // like a page to everything that is not a human reading it.
    let not_found_svc = {
        let html = load_404_html(base);
        tower::service_fn(move |req: Request| {
            let html = Arc::clone(&html);
            let in_bare_repo = in_bare_repo(req.uri().path());
            async move {
                // A dumb-HTTP clone asks for loose objects a packed repo never
                // has. git's curl fails on the 404 status; over HTTP/2 a body
                // still arriving after that wedges the reused connection and
                // the clone hangs, so the miss carries no body at all.
                if in_bare_repo {
                    return Ok::<_, Infallible>(StatusCode::NOT_FOUND.into_response());
                }
                Ok((
                    StatusCode::NOT_FOUND,
                    [(header::CONTENT_TYPE, "text/html; charset=utf-8")],
                    (*html).clone(),
                )
                    .into_response())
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

    // ServeDir answers by its own rules first. A miss may be a page the client
    // wanted plain, and those exist compressed only, so it is asked once more.
    let pages_svc = tower::service_fn(move |req: Request| {
        let files = fallback_svc.clone();
        async move {
            let mut again = Request::new(Body::empty());
            *again.method_mut() = req.method().clone();
            *again.uri_mut() = req.uri().clone();
            *again.headers_mut() = req.headers().clone();

            let res = files.clone().oneshot(req).await?.map(Body::new);
            if !precompressed || res.status() != StatusCode::NOT_FOUND {
                return Ok::<Response, Infallible>(res);
            }
            let headers = again.headers_mut();
            if let Some(order) = compressed_only(headers) {
                headers.insert(header::ACCEPT_ENCODING, order);
                return Ok(files.oneshot(again).await?.map(Body::new));
            }
            headers.insert(header::ACCEPT_ENCODING, HeaderValue::from_static("gzip"));
            // A range or a tag would be of the gzip file, not of the page sent. The
            // date goes with a tag, which outranks it; `*` matches any page.
            headers.remove(header::RANGE);
            if headers
                .get(header::IF_NONE_MATCH)
                .is_some_and(|tag| tag.as_bytes().trim_ascii() != b"*")
            {
                headers.remove(header::IF_NONE_MATCH);
                headers.remove(header::IF_MODIFIED_SINCE);
            }
            let mut res = Decompression::new(files)
                .oneshot(again)
                .await?
                .map(Body::new);
            res.headers_mut().remove(header::ETAG);
            res.headers_mut().remove(header::ACCEPT_RANGES);
            Ok(res)
        }
    });

    Router::new()
        .nest_service(&format!("/{ASSETS}"), assets_service)
        .nest_service("/pagefind", pagefind_service)
        .nest_service("/bimi", bimi_service)
        .fallback_service(pages_svc)
}
