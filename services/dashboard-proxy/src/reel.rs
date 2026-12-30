//! kbve.com's `/api/v1/reel/*`: reel behind DASHBOARD_VIEW, plus the
//! short-lived media tokens that playback and downloads carry where a header
//! cannot go.

use std::sync::Arc;

use axum::{
    Json,
    body::Body,
    extract::{Request, State},
    http::{HeaderMap, Method, StatusCode, header},
    response::{IntoResponse, Response},
};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use hmac::{Hmac, KeyInit, Mac};
use serde_json::json;
use sha2::Sha256;

use crate::app::AppState;
use crate::auth::bearer;
use crate::forward::{Upstream, forward};
use crate::policy::{Need, clean};

const SVC: &str = "reel";
const PREFIX: &str = "/api/v1/reel/";
const MAX_ADD_BODY: usize = 64 * 1024;
pub const MEDIA_TTL_SECS: i64 = 300;

pub struct Reel {
    pub up: Upstream,
    secret: Vec<u8>,
}

impl Reel {
    pub fn new(up: Upstream, secret: impl Into<Vec<u8>>) -> Self {
        Self {
            up,
            secret: secret.into(),
        }
    }
}

type HmacSha256 = Hmac<Sha256>;

fn sign(secret: &[u8], exp: i64, uid: &str) -> Vec<u8> {
    let mut mac = HmacSha256::new_from_slice(secret).expect("hmac takes any key length");
    mac.update(format!("reel:{exp}:{uid}").as_bytes());
    mac.finalize().into_bytes().to_vec()
}

/// `rmt.<exp>.<uid>.<sig>`, the format axum-kbve minted, so tokens it handed
/// out stay valid across the cutover.
pub fn mint(secret: &[u8], exp: i64, uid: &str) -> String {
    format!(
        "rmt.{exp}.{uid}.{}",
        URL_SAFE_NO_PAD.encode(sign(secret, exp, uid))
    )
}

pub fn verify(secret: &[u8], token: &str, now: i64) -> Option<String> {
    let mut parts = token.split('.');
    if parts.next()? != "rmt" {
        return None;
    }
    let exp: i64 = parts.next()?.parse().ok()?;
    let uid = parts.next()?;
    let sig = URL_SAFE_NO_PAD.decode(parts.next()?).ok()?;
    if parts.next().is_some() || exp <= now {
        return None;
    }
    let mut mac = HmacSha256::new_from_slice(secret).expect("hmac takes any key length");
    mac.update(format!("reel:{exp}:{uid}").as_bytes());
    mac.verify_slice(&sig).ok()?;
    Some(uid.to_string())
}

fn is_media(token: &str) -> bool {
    token.starts_with("rmt.")
}

fn now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64)
}

/// Native HLS and downloads cannot send a header, so a media token may also
/// ride in `access_token` or the `reel_media_token` cookie.
fn media_token<'a>(headers: &'a HeaderMap, query: Option<&'a str>) -> Option<&'a str> {
    let from_header = bearer(headers).filter(|t| is_media(t));
    let from_query = query.and_then(|q| {
        q.split('&')
            .find_map(|kv| kv.strip_prefix("access_token="))
            .filter(|t| is_media(t))
    });
    let from_cookie = || {
        headers
            .get_all(header::COOKIE)
            .iter()
            .filter_map(|v| v.to_str().ok())
            .flat_map(|raw| raw.split(';'))
            .find_map(|pair| pair.trim().strip_prefix("reel_media_token="))
            .filter(|v| !v.is_empty())
    };
    from_header.or(from_query).or_else(from_cookie)
}

/// Reel's `/billing/*` is the settlement channel; from the edge it would let a
/// caller mark their own fetch paid.
pub fn gateway_only(rest: &str) -> bool {
    rest.split('/').any(|seg| seg == "billing")
}

/// Every add goes through [`add`], which stamps the payer.
pub fn unbilled_add(rest: &str, method: &Method) -> bool {
    method == Method::POST && rest.trim_end_matches('/') == "torrents"
}

/// A media token is exposed in URLs, so it may only read.
pub fn media_may(method: &Method) -> bool {
    matches!(*method, Method::GET | Method::HEAD)
}

fn status(code: StatusCode, error: &str) -> Response {
    (code, Json(json!({"error": error}))).into_response()
}

fn unconfigured() -> Response {
    status(StatusCode::SERVICE_UNAVAILABLE, "Reel proxy not configured")
}

pub async fn issue_media_token(State(state): State<Arc<AppState>>, headers: HeaderMap) -> Response {
    let Some(reel) = state.reel.as_ref() else {
        return unconfigured();
    };
    let caller = match state.gate.check(&headers, Need::View, SVC).await {
        Ok(c) => c,
        Err(denied) => return denied.into_response(),
    };
    let token = mint(&reel.secret, now() + MEDIA_TTL_SECS, &caller.info.user_id);
    Json(json!({"token": token, "exp": MEDIA_TTL_SECS})).into_response()
}

/// Reel has no identity of its own: the caller's wallet account is written
/// into the body here, over anything the client sent.
pub async fn add(State(state): State<Arc<AppState>>, req: Request<Body>) -> Response {
    let Some(reel) = state.reel.as_ref() else {
        return unconfigured();
    };
    let (parts, body) = req.into_parts();
    let caller = match state.gate.check(&parts.headers, Need::View, SVC).await {
        Ok(c) => c,
        Err(denied) => return denied.into_response(),
    };
    let Some(account) = state.accounts.of(&caller).await else {
        return status(
            StatusCode::SERVICE_UNAVAILABLE,
            "Could not resolve a wallet account for this session",
        );
    };
    let Ok(bytes) = axum::body::to_bytes(body, MAX_ADD_BODY).await else {
        return status(StatusCode::BAD_REQUEST, "Unreadable request body");
    };
    let Ok(mut payload) = serde_json::from_slice::<serde_json::Value>(&bytes) else {
        return status(StatusCode::BAD_REQUEST, "Body must be JSON");
    };
    let Some(obj) = payload.as_object_mut() else {
        return status(StatusCode::BAD_REQUEST, "Body must be a JSON object");
    };
    obj.insert("account_id".into(), account.to_string().into());
    let Ok(stamped) = serde_json::to_vec(&payload) else {
        return StatusCode::INTERNAL_SERVER_ERROR.into_response();
    };
    forward(
        SVC,
        &reel.up,
        Some(&caller),
        Method::POST,
        "torrents",
        parts.uri.query(),
        parts.headers,
        Body::from(stamped),
        Vec::new(),
    )
    .await
}

pub async fn pass(State(state): State<Arc<AppState>>, req: Request<Body>) -> Response {
    let Some(reel) = state.reel.as_ref() else {
        return unconfigured();
    };
    let (parts, body) = req.into_parts();
    let rest = parts.uri.path().strip_prefix(PREFIX).unwrap_or_default();
    if !clean(rest) {
        return status(StatusCode::BAD_REQUEST, "Invalid path");
    }
    if gateway_only(rest) || unbilled_add(rest, &parts.method) {
        return StatusCode::NOT_FOUND.into_response();
    }
    let query = parts.uri.query();
    let media = media_token(&parts.headers, query).filter(|_| media_may(&parts.method));
    let caller = match media {
        Some(tok) if verify(&reel.secret, tok, now()).is_some() => None,
        Some(_) if bearer(&parts.headers).is_none_or(is_media) => {
            return status(StatusCode::UNAUTHORIZED, "Invalid or expired media token");
        }
        _ => match state.gate.check(&parts.headers, Need::View, SVC).await {
            Ok(c) => Some(c),
            Err(denied) => return denied.into_response(),
        },
    };
    forward(
        SVC,
        &reel.up,
        caller.as_ref(),
        parts.method,
        rest,
        query,
        parts.headers,
        body,
        Vec::new(),
    )
    .await
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::HeaderValue;

    const KEY: &[u8] = b"test-secret-key";

    #[test]
    fn tokens_axum_minted_still_verify() {
        let tok = mint(KEY, 1_000, "user-abc");
        assert_eq!(
            tok, "rmt.1000.user-abc.3t-HFtPsgz7HHNdLXGcAUb3ZE7blwIAGDOPFSXA4WaQ",
            "byte for byte what axum-kbve's reel_token minted"
        );
        assert_eq!(verify(KEY, &tok, 999).as_deref(), Some("user-abc"));
    }

    #[test]
    fn expired_forged_and_malformed_tokens_fail() {
        let tok = mint(KEY, 1_000, "user-abc");
        assert_eq!(verify(KEY, &tok, 1_000), None);
        assert_eq!(verify(b"other", &tok, 500), None);
        assert_eq!(verify(KEY, &tok.replace("user-abc", "user-xyz"), 500), None);
        for bad in [
            "rmt.notanumber.u.sig",
            "jwt.1000.u.sig",
            "rmt.1000.u.sig.extra",
            "rmt.1000.u",
        ] {
            assert_eq!(verify(KEY, bad, 0), None, "{bad}");
        }
    }

    #[test]
    fn billing_is_never_reachable_from_the_edge() {
        assert!(gateway_only("billing/queue"));
        assert!(gateway_only("torrents/abc/billing/settle"));
        assert!(!gateway_only("torrents/abc/files/0/billing-statement.pdf"));
        for p in [
            "torrents",
            "torrents/abc/play/k/master.m3u8",
            "status",
            "search",
        ] {
            assert!(!gateway_only(p), "{p}");
        }
    }

    #[test]
    fn no_unbilled_spelling_of_add() {
        assert!(unbilled_add("torrents/", &Method::POST));
        assert!(unbilled_add("torrents", &Method::POST));
        assert!(!unbilled_add("torrents", &Method::GET));
        assert!(!unbilled_add("torrents/abc/touch", &Method::POST));
    }

    #[test]
    fn media_tokens_only_read() {
        assert!(media_may(&Method::GET));
        assert!(media_may(&Method::HEAD));
        for m in [Method::POST, Method::DELETE, Method::PUT, Method::PATCH] {
            assert!(!media_may(&m), "{m}");
        }
    }

    #[test]
    fn media_token_found_in_header_query_or_cookie() {
        let mut h = HeaderMap::new();
        assert_eq!(
            media_token(&h, Some("a=1&access_token=rmt.1.u.s")),
            Some("rmt.1.u.s")
        );
        assert_eq!(media_token(&h, Some("access_token=eyJjwt")), None);
        h.insert(
            header::COOKIE,
            HeaderValue::from_static("dashboard_session=x; reel_media_token=rmt.2.u.s"),
        );
        assert_eq!(media_token(&h, None), Some("rmt.2.u.s"));
        h.insert(
            header::AUTHORIZATION,
            HeaderValue::from_static("Bearer rmt.3.u.s"),
        );
        assert_eq!(media_token(&h, None), Some("rmt.3.u.s"));
        let mut empty = HeaderMap::new();
        empty.insert(
            header::COOKIE,
            HeaderValue::from_static("reel_media_token="),
        );
        assert_eq!(media_token(&empty, None), None);
    }
}
