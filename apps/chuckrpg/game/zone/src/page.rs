//! The game's page, which is in the image beside the zone it plays with.

use std::path::PathBuf;

use axum::Router;
use axum::extract::Request;
use axum::http::{HeaderValue, header};
use axum::middleware::{Next, from_fn};
use axum::response::Response;
use jedi::transport::security_headers;
use tower_http::services::ServeDir;

/// Vite names what is under assets/ by its content. All else is asked for anew:
/// an old page with a new zone would be turned away for its valley.
async fn cached(request: Request, next: Next) -> Response {
    let hashed = request.uri().path().starts_with("/play/assets/");
    let mut response = next.run(request).await;
    let how = match (response.status().is_success(), hashed) {
        (true, true) => "public, max-age=31536000, immutable",
        (true, false) => "no-cache",
        _ => "no-store",
    };
    response
        .headers_mut()
        .entry(header::CACHE_CONTROL)
        .or_insert(HeaderValue::from_static(how));
    response
}

/// Serves what is built under `root`, where the page is play/.
pub fn pages<S: Clone + Send + Sync + 'static>(app: Router<S>, root: PathBuf) -> Router<S> {
    let files = ServeDir::new(root).precompressed_br().precompressed_gzip();
    app.fallback_service(files)
        .layer(from_fn(cached))
        .layer(from_fn(security_headers))
}
