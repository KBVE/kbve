use crate::error::ApiError;
use crate::state::AppState;
use axum::body::Body;
use axum::extract::{Request, State};
use axum::http::{HeaderMap, HeaderName, header};
use axum::response::Response;
use std::sync::Arc;

// Reverse-proxy first-party-origin paths to KBVE upstreams so the SPA always
// talks to its own origin (no browser CORS, no Kong origin allow-list
// dependency). Same behaviour locally (:5400) and in prod (jobs.kbve.com).

pub async fn supabase(
    State(app): State<Arc<AppState>>,
    req: Request,
) -> Result<Response, ApiError> {
    forward(&app, &app.supabase_url, "/supabase", req).await
}

pub async fn kbve_api(
    State(app): State<Arc<AppState>>,
    req: Request,
) -> Result<Response, ApiError> {
    forward(&app, &app.kbve_api_url, "/kbveapi", req).await
}

async fn forward(
    app: &AppState,
    upstream: &str,
    prefix: &str,
    req: Request,
) -> Result<Response, ApiError> {
    let (parts, body) = req.into_parts();

    let rest = parts.uri.path().strip_prefix(prefix).unwrap_or_default();
    let query = parts
        .uri
        .query()
        .map(|q| format!("?{q}"))
        .unwrap_or_default();
    let url = format!("{upstream}{rest}{query}");

    let body_bytes = axum::body::to_bytes(body, 8 * 1024 * 1024)
        .await
        .map_err(|e| ApiError::BadRequest(format!("proxy body: {e}")))?;

    let resp = app
        .http
        .request(parts.method.clone(), &url)
        .headers(forward_request_headers(&parts.headers))
        .body(body_bytes.to_vec())
        .send()
        .await
        .map_err(|e| ApiError::Internal(format!("proxy {prefix}: {e}")))?;

    let status = resp.status();
    let resp_headers = resp.headers().clone();
    let bytes = resp
        .bytes()
        .await
        .map_err(|e| ApiError::Internal(format!("proxy read: {e}")))?;

    let mut out = Response::builder().status(status);
    for (name, value) in resp_headers.iter() {
        if is_hop_by_hop(name) {
            continue;
        }
        out = out.header(name, value);
    }
    out.body(Body::from(bytes))
        .map_err(|e| ApiError::Internal(format!("proxy response: {e}")))
}

fn forward_request_headers(src: &HeaderMap) -> HeaderMap {
    let mut out = HeaderMap::new();
    for (name, value) in src.iter() {
        if name == header::HOST || is_hop_by_hop(name) {
            continue;
        }
        out.insert(name.clone(), value.clone());
    }
    out
}

fn is_hop_by_hop(name: &HeaderName) -> bool {
    matches!(
        name.as_str(),
        "connection"
            | "keep-alive"
            | "proxy-authenticate"
            | "proxy-authorization"
            | "te"
            | "trailer"
            | "transfer-encoding"
            | "upgrade"
            | "content-length"
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::HeaderValue;

    fn headers(pairs: &[(&str, &str)]) -> HeaderMap {
        let mut out = HeaderMap::new();
        for (name, value) in pairs {
            out.insert(
                HeaderName::from_bytes(name.as_bytes()).unwrap(),
                HeaderValue::from_str(value).unwrap(),
            );
        }
        out
    }

    /// The bearer and the apikey are the point of the proxy: the SPA talks to
    /// its own origin and the upstream still sees who is calling.
    #[test]
    fn the_credentials_the_upstream_needs_are_forwarded() {
        let out = forward_request_headers(&headers(&[
            ("authorization", "Bearer abc.def.ghi"),
            ("apikey", "anon-key"),
            ("content-type", "application/json"),
            ("x-client-info", "supabase-js/2"),
        ]));

        assert_eq!(out.get("authorization").unwrap(), "Bearer abc.def.ghi");
        assert_eq!(out.get("apikey").unwrap(), "anon-key");
        assert_eq!(out.get("content-type").unwrap(), "application/json");
        assert_eq!(out.get("x-client-info").unwrap(), "supabase-js/2");
    }

    /// `Host` names this service, not the upstream. Forwarding it sends
    /// Supabase a request addressed to jobs.kbve.com, which its router answers
    /// with someone else's vhost or a certificate error.
    #[test]
    fn the_inbound_host_is_not_forwarded() {
        let out = forward_request_headers(&headers(&[
            ("host", "jobs.kbve.com"),
            ("authorization", "Bearer abc"),
        ]));

        assert!(out.get(header::HOST).is_none());
        assert!(out.get("authorization").is_some());
    }

    /// Hop-by-hop headers describe this connection. Passing them to reqwest,
    /// which sets its own, is how a proxy ends up with two Content-Lengths or
    /// an Upgrade it cannot honour.
    #[test]
    fn hop_by_hop_headers_do_not_cross_the_proxy() {
        let hops = [
            "connection",
            "keep-alive",
            "proxy-authenticate",
            "proxy-authorization",
            "te",
            "trailer",
            "transfer-encoding",
            "upgrade",
            "content-length",
        ];

        for hop in hops {
            assert!(
                is_hop_by_hop(&HeaderName::from_bytes(hop.as_bytes()).unwrap()),
                "{hop} should be hop-by-hop"
            );
            let out = forward_request_headers(&headers(&[(hop, "1"), ("accept", "*/*")]));
            assert!(out.get(hop).is_none(), "{hop} crossed the proxy");
            assert!(out.get("accept").is_some());
        }
    }

    #[test]
    fn ordinary_headers_are_not_mistaken_for_hop_by_hop() {
        for name in [
            "authorization",
            "apikey",
            "accept",
            "content-type",
            "cookie",
        ] {
            assert!(!is_hop_by_hop(
                &HeaderName::from_bytes(name.as_bytes()).unwrap()
            ));
        }
    }
}
