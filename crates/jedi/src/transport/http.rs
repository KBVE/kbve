//! Security and cache headers for the static-site services.
//!
//! Three of the four axum services that serve an Astro build grew their own
//! `transport/https.rs` with the same three security headers and the same
//! path-based `Cache-Control`. axum-chuckrpg never grew one, which is why
//! chuckrpg.com answered with no `X-Content-Type-Options`, no
//! `X-Frame-Options` and no `Referrer-Policy` while its siblings set all
//! three.
//!
//! Both are plain `axum::middleware::from_fn` handlers rather than a tower
//! layer stack, so adopting them is one line each and needs no tower-http
//! feature the consumer does not already have.

use axum::{
    extract::Request,
    http::{HeaderName, HeaderValue, header},
    middleware::Next,
    response::Response,
};

const REFERRER_POLICY: HeaderName = HeaderName::from_static("referrer-policy");

/// Content-hashed bundles: the filename changes when the bytes do.
const IMMUTABLE: &str = "public, max-age=31536000, immutable";
/// Everything else the build emits, which changes only on deploy.
const DEPLOY_SCOPED: &str = "public, max-age=86400";
/// An error page must never be the cached answer for a URL.
const NO_STORE: &str = "no-store";

/// `nosniff`, `DENY`, `strict-origin-when-cross-origin` and a day of HSTS,
/// overriding whatever the handler set.
pub async fn security_headers(request: Request, next: Next) -> Response {
    let mut response = next.run(request).await;
    let headers = response.headers_mut();

    headers.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    headers.insert(header::X_FRAME_OPTIONS, HeaderValue::from_static("DENY"));
    headers.insert(
        REFERRER_POLICY,
        HeaderValue::from_static("strict-origin-when-cross-origin"),
    );
    // A day, and this host only: a browser keeps a long pin for its full max-age.
    headers.insert(
        header::STRICT_TRANSPORT_SECURITY,
        HeaderValue::from_static("max-age=86400"),
    );

    response
}

/// `Cache-Control` by path, with anything that is not a success left
/// uncacheable.
pub async fn cache_headers(request: Request, next: Next) -> Response {
    let path = request.uri().path().to_owned();
    let mut response = next.run(request).await;

    // A 404 cached for a day is a page that stays missing for a day after it
    // is added.
    if !response.status().is_success() {
        response
            .headers_mut()
            .insert(header::CACHE_CONTROL, HeaderValue::from_static(NO_STORE));
        return response;
    }

    // /api/downloads is refreshed from itch every 60s; a day-long cache in
    // front of it serves a build list that is a day stale.
    let value = if path.starts_with("/api/") || path == "/health" {
        NO_STORE
    } else if path.starts_with("/_astro/") {
        IMMUTABLE
    } else {
        DEPLOY_SCOPED
    };

    response
        .headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static(value));

    response
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{Router, body::Body, http::StatusCode, routing::get};
    use tower::ServiceExt;

    fn app() -> Router {
        Router::new()
            .route("/", get(|| async { "ok" }))
            .route("/_astro/app.js", get(|| async { "ok" }))
            .route(
                "/missing",
                get(|| async { (StatusCode::NOT_FOUND, "nope") }),
            )
            .route("/health", get(|| async { "ok" }))
            .route("/api/downloads", get(|| async { "[]" }))
            .layer(axum::middleware::from_fn(cache_headers))
            .layer(axum::middleware::from_fn(security_headers))
    }

    async fn headers_for(path: &str) -> axum::http::HeaderMap {
        let response = app()
            .oneshot(
                Request::builder()
                    .uri(path)
                    .body(Body::empty())
                    .expect("request builds"),
            )
            .await
            .expect("service responds");

        response.headers().clone()
    }

    #[tokio::test]
    async fn sets_every_security_header() {
        let headers = headers_for("/").await;

        assert_eq!(headers["x-content-type-options"], "nosniff");
        assert_eq!(headers["x-frame-options"], "DENY");
        assert_eq!(
            headers["referrer-policy"],
            "strict-origin-when-cross-origin"
        );
        assert_eq!(headers["strict-transport-security"], "max-age=86400");
    }

    #[tokio::test]
    async fn hashed_bundles_are_immutable() {
        assert_eq!(
            headers_for("/_astro/app.js").await["cache-control"],
            IMMUTABLE
        );
    }

    #[tokio::test]
    async fn pages_are_deploy_scoped() {
        assert_eq!(headers_for("/").await["cache-control"], DEPLOY_SCOPED);
    }

    #[tokio::test]
    async fn dynamic_endpoints_are_never_cached() {
        // The downloads JSON refreshes on a timer; caching it defeats that.
        assert_eq!(
            headers_for("/api/downloads").await["cache-control"],
            NO_STORE
        );
        assert_eq!(headers_for("/health").await["cache-control"], NO_STORE);
    }

    #[tokio::test]
    async fn failures_are_never_cached() {
        // The regression that matters: a 404 answered from the static
        // fallback must not be cached for a day.
        assert_eq!(headers_for("/missing").await["cache-control"], NO_STORE);
    }
}
