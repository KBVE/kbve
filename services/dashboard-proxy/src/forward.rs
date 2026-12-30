use std::path::PathBuf;
use std::time::Duration;

use axum::{
    Json,
    body::Body,
    http::{HeaderMap, HeaderName, HeaderValue, Method, StatusCode, header},
    response::{IntoResponse, Response},
};
use serde_json::json;
use tracing::warn;

use crate::auth::Caller;

/// Cube closes a connection idle for 5s, the soonest of the upstreams; one
/// reused as it closes fails the call.
pub const POOL_IDLE: Duration = Duration::from_secs(2);

const MAX_BODY: usize = 10 * 1024 * 1024;

pub enum Cred {
    None,
    Bearer(String),
    /// Re-read per request: a projected service-account token rotates.
    TokenFile(PathBuf),
    /// The caller's own session, for upstreams that check it themselves.
    Caller,
}

pub struct Upstream {
    pub base: String,
    pub cred: Cred,
    pub set: Vec<(HeaderName, HeaderValue)>,
    pub client: reqwest::Client,
}

pub struct ClientOpts {
    pub connect: Duration,
    pub total: Duration,
    pub ca_pem: Option<Vec<u8>>,
}

impl Default for ClientOpts {
    fn default() -> Self {
        Self {
            connect: Duration::from_secs(10),
            total: Duration::from_secs(60),
            ca_pem: None,
        }
    }
}

pub fn client(opts: ClientOpts) -> anyhow::Result<reqwest::Client> {
    let mut b = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .connect_timeout(opts.connect)
        .timeout(opts.total)
        .pool_idle_timeout(POOL_IDLE);
    if let Some(pem) = opts.ca_pem {
        b = b.add_root_certificate(reqwest::Certificate::from_pem(&pem)?);
    }
    Ok(b.build()?)
}

impl Upstream {
    pub fn new(base: impl Into<String>, cred: Cred, client: reqwest::Client) -> Self {
        Self {
            base: base.into().trim_end_matches('/').to_string(),
            cred,
            set: Vec::new(),
            client,
        }
    }

    pub fn with_header(mut self, name: &'static str, value: &str) -> anyhow::Result<Self> {
        self.set
            .push((HeaderName::from_static(name), HeaderValue::from_str(value)?));
        Ok(self)
    }
}

const HOP_BY_HOP: [&str; 8] = [
    "connection",
    "keep-alive",
    "proxy-connection",
    "te",
    "trailer",
    "trailers",
    "transfer-encoding",
    "upgrade",
];

const CLIENT_ONLY: [&str; 12] = [
    "host",
    "authorization",
    "cookie",
    "apikey",
    "origin",
    "referer",
    "accept-encoding",
    "forwarded",
    "x-real-ip",
    "x-webauth-user",
    "x-customerguid",
    "content-length",
];

/// What reaches an upstream is only what the proxy decides to send: the
/// client's credentials, identity claims and routing hints all go.
pub fn scrub(headers: &mut HeaderMap) {
    for name in HOP_BY_HOP.iter().chain(CLIENT_ONLY.iter()) {
        headers.remove(*name);
    }
    let named: Vec<HeaderName> = headers
        .keys()
        .filter(|k| {
            let k = k.as_str();
            k.starts_with("x-kbve-") || k.starts_with("x-forwarded-")
        })
        .cloned()
        .collect();
    for k in named {
        headers.remove(k);
    }
}

pub fn without_access_token(query: Option<&str>) -> Option<String> {
    let kept: Vec<&str> = query?
        .split('&')
        .filter(|kv| !kv.is_empty() && *kv != "access_token" && !kv.starts_with("access_token="))
        .collect();
    (!kept.is_empty()).then(|| kept.join("&"))
}

fn upstream_error(svc: &str, status: StatusCode, error: &str) -> Response {
    (status, Json(json!({"error": format!("{svc} {error}")}))).into_response()
}

#[allow(clippy::too_many_arguments)]
pub async fn forward(
    svc: &str,
    up: &Upstream,
    caller: Option<&Caller>,
    method: Method,
    rest: &str,
    query: Option<&str>,
    mut headers: HeaderMap,
    body: Body,
    extra: Vec<(HeaderName, HeaderValue)>,
) -> Response {
    scrub(&mut headers);

    let bearer = match &up.cred {
        Cred::None => None,
        Cred::Bearer(t) => Some(t.clone()),
        Cred::Caller => match caller {
            Some(c) => Some(c.token.clone()),
            None => {
                return upstream_error(svc, StatusCode::UNAUTHORIZED, "needs a session");
            }
        },
        Cred::TokenFile(path) => match tokio::fs::read_to_string(path).await {
            Ok(t) => Some(t.trim().to_string()),
            Err(e) => {
                warn!(svc, error = %e, "upstream token unreadable");
                return upstream_error(
                    svc,
                    StatusCode::SERVICE_UNAVAILABLE,
                    "proxy not configured",
                );
            }
        },
    };
    if let Some(v) = bearer.and_then(|t| HeaderValue::from_str(&format!("Bearer {t}")).ok()) {
        headers.insert(header::AUTHORIZATION, v);
    }
    for (k, v) in up.set.iter().cloned().chain(extra) {
        headers.insert(k, v);
    }

    let mut url = format!("{}/{}", up.base, rest);
    if let Some(q) = without_access_token(query) {
        url.push('?');
        url.push_str(&q);
    }

    let bytes = match axum::body::to_bytes(body, MAX_BODY).await {
        Ok(b) => b,
        Err(_) => {
            return (
                StatusCode::PAYLOAD_TOO_LARGE,
                Json(json!({"error": "Request body too large"})),
            )
                .into_response();
        }
    };

    let resp = match up
        .client
        .request(method, &url)
        .headers(headers)
        .body(bytes)
        .send()
        .await
    {
        Ok(r) => r,
        Err(e) => {
            warn!(svc, error = %e, "upstream unreachable");
            if e.is_timeout() && !e.is_connect() {
                return upstream_error(svc, StatusCode::GATEWAY_TIMEOUT, "upstream timed out");
            }
            return upstream_error(svc, StatusCode::BAD_GATEWAY, "upstream unreachable");
        }
    };

    let status = resp.status();
    let mut out = resp.headers().clone();
    for name in HOP_BY_HOP {
        out.remove(name);
    }
    // Upstream and guest responses are served on kbve.com's origin: they must
    // not set its cookies or run as it.
    out.remove(header::SET_COOKIE);
    out.insert(
        header::CONTENT_SECURITY_POLICY,
        HeaderValue::from_static("sandbox"),
    );
    out.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );

    let mut response = Response::new(Body::from_stream(resp.bytes_stream()));
    *response.status_mut() = status;
    *response.headers_mut() = out;
    response
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scrub_drops_credentials_and_kbve_headers() {
        let mut h = HeaderMap::new();
        for (k, v) in [
            ("authorization", "Bearer x"),
            ("cookie", "sb-access-token=x"),
            ("apikey", "k"),
            ("x-kbve-account-id", "a"),
            ("x-kbve-anything", "a"),
            ("x-forwarded-for", "1.2.3.4"),
            ("x-webauth-user", "admin"),
            ("x-customerguid", "g"),
            ("connection", "close"),
            ("x-keep", "1"),
            ("content-type", "application/json"),
        ] {
            h.insert(HeaderName::from_static(k), HeaderValue::from_static(v));
        }
        scrub(&mut h);
        let left: Vec<&str> = h.keys().map(|k| k.as_str()).collect();
        assert_eq!(left.len(), 2, "{left:?}");
        assert!(h.contains_key("x-keep"));
        assert!(h.contains_key("content-type"));
    }

    #[test]
    fn access_token_never_leaves_in_the_query() {
        assert_eq!(without_access_token(None), None);
        assert_eq!(without_access_token(Some("access_token=t")), None);
        assert_eq!(
            without_access_token(Some("a=1&access_token=t&b=2")).as_deref(),
            Some("a=1&b=2")
        );
        assert_eq!(
            without_access_token(Some("access_token_x=1")).as_deref(),
            Some("access_token_x=1")
        );
    }
}
