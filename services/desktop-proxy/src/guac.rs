use std::sync::Arc;
use std::time::{Duration, Instant};

use axum::{
    body::Body,
    extract::{
        FromRequestParts, Request, State,
        ws::{Message as AxumMsg, WebSocket, WebSocketUpgrade},
    },
    http::{HeaderValue, StatusCode, header},
    response::{IntoResponse, Response},
};
use futures_util::{SinkExt, StreamExt};
use tokio_tungstenite::tungstenite::{Message as TungMsg, client::IntoClientRequest};
use tracing::warn;

use crate::app::{AppState, rest_after};
use crate::auth::{GUAC_COOKIE, bearer};
use crate::hub::scrub;
use crate::kube::ws_scheme;
use crate::policy::{Route, clean, query_param, without_credentials};
use crate::relay::{MAX_BODY, Outbound, error, forward};
use crate::session::{Foreign, Sessions, foreign};

const PREFIX: &str = "/dashboard/guac/proxy";
const TUNNEL: &str = "guacamole/websocket-tunnel";
/// The page's own requests outlive the ticket that opened it; the token behind
/// the cookie is checked again on each, so this only bounds a stolen id.
pub const SESSION_TTL: Duration = Duration::from_secs(900);

type UpstreamWs =
    tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>>;

pub struct Guac {
    pub upstream: String,
    pub client: reqwest::Client,
    pub sessions: Sessions,
}

impl Guac {
    pub fn new(upstream: String, client: reqwest::Client) -> Self {
        Self {
            upstream,
            client,
            sessions: Sessions::new(SESSION_TTL),
        }
    }
}

/// A ticket opens one URL, but Guacamole's page goes on to fetch its scripts and
/// API under the prefix, so redeeming one sets a cookie those requests carry.
pub async fn proxy(State(state): State<Arc<AppState>>, req: Request<Body>) -> Response {
    let (mut parts, body) = req.into_parts();
    let path = parts.uri.path().to_string();
    let Some(rest) = rest_after(&path, PREFIX) else {
        return error(StatusCode::NOT_FOUND, "Not found");
    };
    if !clean(rest) {
        return error(StatusCode::BAD_REQUEST, "Invalid path");
    }
    let ticketed =
        bearer(&parts.headers).is_none() && query_param(parts.uri.query(), "ticket").is_some();
    if let Err(r) = lend(&state, &mut parts).await {
        return r.into_response();
    }
    let pass = match state.check(&parts.headers, &parts.uri, Route::Guac).await {
        Ok(p) => p,
        Err(d) => return d.into_response(),
    };
    let cookie = if ticketed {
        let sessions = &state.guac.sessions;
        let Some(id) = sessions.open(&pass.user, pass.token, Instant::now()) else {
            return error(StatusCode::SERVICE_UNAVAILABLE, "Too many live sessions");
        };
        let cookie = sessions.cookie(GUAC_COOKIE, &format!("{PREFIX}/"), &id);
        match HeaderValue::from_str(&cookie) {
            Ok(v) => Some(v),
            Err(_) => return error(StatusCode::INTERNAL_SERVER_ERROR, "bad session cookie"),
        }
    } else {
        None
    };
    let bytes = match axum::body::to_bytes(body, MAX_BODY).await {
        Ok(b) => b,
        Err(_) => return error(StatusCode::PAYLOAD_TOO_LARGE, "Request body too large"),
    };
    let mut resp = forward(
        "guacamole",
        &state.guac.client,
        Outbound {
            base: &state.guac.upstream,
            rest,
            query: parts.uri.query(),
            method: parts.method,
            headers: parts.headers,
            body: bytes,
            auth: None,
            framable: false,
        },
    )
    .await;
    if let Some(v) = cookie {
        let h = resp.headers_mut();
        h.insert(header::SET_COOKIE, v);
        h.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    }
    resp
}

async fn lend(state: &AppState, parts: &mut axum::http::request::Parts) -> Result<(), Foreign> {
    let query = parts.uri.query();
    state
        .lend(
            &state.guac.sessions,
            &mut parts.headers,
            query,
            GUAC_COOKIE,
            Route::Guac,
        )
        .await
}

/// Guacamole's own subprotocol is asked of the servlet before the browser's
/// upgrade is answered, so the browser is offered exactly what was granted.
pub async fn tunnel(State(state): State<Arc<AppState>>, req: Request<Body>) -> Response {
    let (mut parts, _) = req.into_parts();
    let query = parts.uri.query().map(str::to_string);
    if foreign(&parts.headers) {
        return Foreign.into_response();
    }
    if let Err(r) = lend(&state, &mut parts).await {
        return r.into_response();
    }
    if let Err(d) = state.check(&parts.headers, &parts.uri, Route::Guac).await {
        return d.into_response();
    }
    let ws = match WebSocketUpgrade::from_request_parts(&mut parts, &()).await {
        Ok(ws) => ws,
        Err(rej) => return rej.into_response(),
    };

    let mut url = format!("{}/{TUNNEL}", ws_scheme(&state.guac.upstream));
    if let Some(q) = without_credentials(query.as_deref()) {
        url.push('?');
        url.push_str(&q);
    }
    let mut request = match url.as_str().into_client_request() {
        Ok(r) => r,
        Err(_) => return error(StatusCode::INTERNAL_SERVER_ERROR, "bad upstream url"),
    };
    if let Some(p) = parts.headers.get(header::SEC_WEBSOCKET_PROTOCOL) {
        request
            .headers_mut()
            .insert(header::SEC_WEBSOCKET_PROTOCOL, p.clone());
    }
    let connected = tokio::time::timeout(
        Duration::from_secs(15),
        tokio_tungstenite::connect_async(request),
    )
    .await;
    let (upstream, resp) = match connected {
        Ok(Ok(pair)) => pair,
        Ok(Err(e)) => {
            warn!(error = %scrub(&e.to_string()), "guacamole tunnel refused");
            return error(StatusCode::BAD_GATEWAY, "Guacamole tunnel unreachable");
        }
        Err(_) => return error(StatusCode::GATEWAY_TIMEOUT, "Guacamole tunnel timed out"),
    };
    let granted = resp
        .headers()
        .get(header::SEC_WEBSOCKET_PROTOCOL)
        .and_then(|v| v.to_str().ok())
        .map(str::to_string);
    let ws = match granted {
        Some(p) => ws.protocols([p]),
        None => ws,
    };
    ws.on_upgrade(move |browser| bridge(browser, upstream))
}

async fn bridge(browser: WebSocket, upstream: UpstreamWs) {
    let (mut browser_tx, mut browser_rx) = browser.split();
    let (mut upstream_tx, mut upstream_rx) = upstream.split();

    let up = async {
        while let Some(Ok(msg)) = browser_rx.next().await {
            let out = match msg {
                AxumMsg::Text(t) => TungMsg::Text(t.as_str().to_owned().into()),
                AxumMsg::Binary(b) => TungMsg::Binary(b),
                AxumMsg::Close(_) => break,
                _ => continue,
            };
            if upstream_tx.send(out).await.is_err() {
                break;
            }
        }
        let _ = upstream_tx.close().await;
    };
    let down = async {
        while let Some(Ok(msg)) = upstream_rx.next().await {
            let out = match msg {
                TungMsg::Text(t) => AxumMsg::Text(t.as_str().to_owned().into()),
                TungMsg::Binary(b) => AxumMsg::Binary(b),
                TungMsg::Close(_) => break,
                _ => continue,
            };
            if browser_tx.send(out).await.is_err() {
                break;
            }
        }
        let _ = browser_tx.close().await;
    };
    tokio::select! {
        _ = up => {}
        _ = down => {}
    }
}
