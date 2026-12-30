use axum::{
    Json,
    body::{Body, Bytes},
    http::{HeaderMap, HeaderName, HeaderValue, Method, StatusCode, header},
    response::{IntoResponse, Response},
};
use serde_json::json;
use tracing::warn;

use crate::policy::without_credentials;

pub const MAX_BODY: usize = 10 * 1024 * 1024;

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

const CLIENT_ONLY: [&str; 11] = [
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
    "content-length",
];

/// What reaches an upstream is only what the proxy decides to send.
pub fn scrub(headers: &mut HeaderMap) {
    for name in HOP_BY_HOP.iter().chain(CLIENT_ONLY.iter()) {
        headers.remove(*name);
    }
    let named: Vec<HeaderName> = headers
        .keys()
        .filter(|k| {
            let k = k.as_str();
            k.starts_with("x-kbve-")
                || k.starts_with("x-forwarded-")
                || k.starts_with("sec-websocket-")
        })
        .cloned()
        .collect();
    for k in named {
        headers.remove(k);
    }
}

pub fn error(status: StatusCode, message: impl Into<String>) -> Response {
    (status, Json(json!({"error": message.into()}))).into_response()
}

pub struct Outbound<'a> {
    pub base: &'a str,
    pub rest: &'a str,
    pub query: Option<&'a str>,
    pub method: Method,
    pub headers: HeaderMap,
    pub body: Bytes,
    pub auth: Option<HeaderValue>,
    /// Kasm's viewer runs in the dashboard's iframe.
    pub framable: bool,
}

pub async fn forward(svc: &str, client: &reqwest::Client, out: Outbound<'_>) -> Response {
    let mut headers = out.headers;
    scrub(&mut headers);
    if let Some(v) = out.auth {
        headers.insert(header::AUTHORIZATION, v);
    }
    let mut url = format!("{}/{}", out.base, out.rest);
    if let Some(q) = without_credentials(out.query) {
        url.push('?');
        url.push_str(&q);
    }

    let resp = match client
        .request(out.method, &url)
        .headers(headers)
        .body(out.body)
        .send()
        .await
    {
        Ok(r) => r,
        Err(e) => {
            warn!(svc, error = %crate::hub::scrub(&e.to_string()), "upstream unreachable");
            return error(
                StatusCode::BAD_GATEWAY,
                format!("{svc} upstream unreachable"),
            );
        }
    };

    let status = resp.status();
    let mut back = resp.headers().clone();
    for name in HOP_BY_HOP {
        back.remove(name);
    }
    // Served on kbve.com's origin: an upstream must not set its cookies.
    back.remove(header::SET_COOKIE);
    back.insert(
        header::REFERRER_POLICY,
        HeaderValue::from_static("no-referrer"),
    );
    if out.framable {
        let csp = back
            .get(header::CONTENT_SECURITY_POLICY)
            .and_then(|v| v.to_str().ok());
        if let Ok(v) = HeaderValue::from_str(&framed_by_self(csp)) {
            back.insert(header::CONTENT_SECURITY_POLICY, v);
        } else {
            back.remove(header::CONTENT_SECURITY_POLICY);
        }
        back.remove(header::CONTENT_SECURITY_POLICY_REPORT_ONLY);
        back.insert(
            header::X_FRAME_OPTIONS,
            HeaderValue::from_static("SAMEORIGIN"),
        );
    }
    let mut response = Response::new(Body::from_stream(resp.bytes_stream()));
    *response.status_mut() = status;
    *response.headers_mut() = back;
    response
}

/// The upstream's policy, but framed only by the dashboard on our own origin.
pub fn framed_by_self(csp: Option<&str>) -> String {
    let mut kept: Vec<&str> = csp
        .unwrap_or_default()
        .split(';')
        .map(str::trim)
        .filter(|d| {
            let name = d.split_ascii_whitespace().next().unwrap_or_default();
            !name.is_empty() && !name.eq_ignore_ascii_case("frame-ancestors")
        })
        .collect();
    kept.push("frame-ancestors 'self'");
    kept.join("; ")
}

pub fn is_websocket(headers: &HeaderMap) -> bool {
    fn has(headers: &HeaderMap, name: header::HeaderName, token: &str) -> bool {
        headers
            .get_all(name)
            .iter()
            .filter_map(|v| v.to_str().ok())
            .flat_map(|v| v.split(','))
            .any(|t| t.trim().eq_ignore_ascii_case(token))
    }
    has(headers, header::CONNECTION, "upgrade") && has(headers, header::UPGRADE, "websocket")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scrub_drops_credentials_and_routing_hints() {
        let mut h = HeaderMap::new();
        for (k, v) in [
            ("authorization", "Bearer x"),
            ("cookie", "kasm_session=x"),
            ("x-kbve-account-id", "a"),
            ("x-forwarded-for", "1.2.3.4"),
            ("x-webauth-user", "admin"),
            ("connection", "upgrade"),
            ("sec-websocket-key", "k"),
            ("x-keep", "1"),
            ("content-type", "application/json"),
        ] {
            h.insert(HeaderName::from_static(k), HeaderValue::from_static(v));
        }
        scrub(&mut h);
        let mut left: Vec<&str> = h.keys().map(|k| k.as_str()).collect();
        left.sort_unstable();
        assert_eq!(left, ["content-type", "x-keep"]);
    }

    #[test]
    fn a_framed_page_keeps_its_policy_but_only_we_frame_it() {
        assert_eq!(framed_by_self(None), "frame-ancestors 'self'");
        assert_eq!(
            framed_by_self(Some(
                "default-src 'self'; FRAME-ANCESTORS 'none';; img-src data:"
            )),
            "default-src 'self'; img-src data:; frame-ancestors 'self'"
        );
    }

    #[test]
    fn websocket_upgrades_are_recognised() {
        let mut h = HeaderMap::new();
        assert!(!is_websocket(&h));
        h.insert(
            header::CONNECTION,
            HeaderValue::from_static("keep-alive, Upgrade"),
        );
        h.insert(header::UPGRADE, HeaderValue::from_static("WebSocket"));
        assert!(is_websocket(&h));
    }
}
