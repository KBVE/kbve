use std::sync::Arc;
use std::time::{Duration, Instant};

use axum::{
    Json,
    body::Body,
    extract::{FromRequestParts, Path, Request, State, ws::WebSocketUpgrade},
    http::{HeaderValue, StatusCode, header},
    response::{IntoResponse, Response},
};
use base64::{Engine as _, engine::general_purpose::STANDARD as B64};
use serde_json::{Value, json};
use tokio::sync::RwLock;
use tokio_tungstenite::Connector;
use tracing::{info, warn};

use crate::app::{AppState, rest_after};
use crate::auth::KASM_COOKIE;
use crate::hub::{Recheck, Speaks, Upstream, scrub};
use crate::kube::{Kube, ws_scheme};
use crate::policy::{Route, clean, launch_target, valid_name, without_credentials};
use crate::relay::{MAX_BODY, Outbound, error, forward, is_websocket};
use crate::session::{Foreign, Sessions, foreign};

pub const NAMESPACE: &str = "kasm";
const SECRET: &str = "kasm-vnc-pw";
const PREFIX: &str = "/dashboard/kasm/proxy";
const SESSION_TTL: Duration = Duration::from_secs(14400);

pub struct Kasm {
    pub upstream: String,
    pub nav: String,
    pub client: reqwest::Client,
    pub tls: Connector,
    password: RwLock<Option<String>>,
    pub sessions: Sessions,
}

impl Kasm {
    pub fn new(upstream: String, nav: String, client: reqwest::Client, tls: Connector) -> Self {
        Self {
            upstream: upstream.trim_end_matches('/').to_string(),
            nav,
            client,
            tls,
            password: RwLock::new(None),
            sessions: Sessions::new(SESSION_TTL),
        }
    }

    /// The VNC password kasm-vpn rotates into its Secret on every pod start.
    pub async fn password(&self, kube: Option<&Kube>, refresh: bool) -> Result<String, String> {
        if !refresh && let Some(p) = self.password.read().await.clone() {
            return Ok(p);
        }
        let kube = kube.ok_or("K8s API not configured")?;
        let resp = kube
            .get(&format!("/api/v1/namespaces/{NAMESPACE}/secrets/{SECRET}"))
            .await?;
        if !resp.status().is_success() {
            return Err(format!("Secret fetch returned {}", resp.status()));
        }
        let body: Value = resp
            .json()
            .await
            .map_err(|e| format!("Invalid Secret response: {e}"))?;
        let b64 = body["data"]["password"]
            .as_str()
            .ok_or("kasm-vnc-pw missing `data.password`")?;
        let bytes = B64
            .decode(b64)
            .map_err(|e| format!("Failed to decode password: {e}"))?;
        let pw = String::from_utf8(bytes).map_err(|_| "Password not valid utf-8")?;
        // It lands in a redirect's query string and a Basic header unescaped.
        if pw.len() < 16 || !pw.chars().all(|c| c.is_ascii_alphanumeric()) {
            return Err("kasm-vnc-pw value outside expected charset".into());
        }
        *self.password.write().await = Some(pw.clone());
        Ok(pw)
    }
}

fn basic(password: &str) -> Option<HeaderValue> {
    HeaderValue::from_str(&format!(
        "Basic {}",
        B64.encode(format!("kasm_user:{password}"))
    ))
    .ok()
}

fn unavailable(e: String) -> Response {
    failed(StatusCode::BAD_GATEWAY, "KASM password unavailable", &e)
}

/// The browser gets `told`; what went wrong, which can name an in-cluster URL
/// or carry an upstream's words, only reaches the log, scrubbed.
fn failed(code: StatusCode, told: &str, detail: &str) -> Response {
    warn!(error = %scrub(detail), told, "kasm call failed");
    error(code, told)
}

pub async fn proxy(State(state): State<Arc<AppState>>, req: Request<Body>) -> Response {
    let (mut parts, body) = req.into_parts();
    let path = parts.uri.path().to_string();
    let Some(rest) = rest_after(&path, PREFIX) else {
        return error(StatusCode::NOT_FOUND, "Not found");
    };
    if !clean(rest) {
        return error(StatusCode::BAD_REQUEST, "Invalid path");
    }
    let query = parts.uri.query().map(str::to_string);
    let socket = is_websocket(&parts.headers);
    if socket && foreign(&parts.headers) {
        return Foreign.into_response();
    }
    let lent = state
        .lend(
            &state.kasm.sessions,
            &mut parts.headers,
            query.as_deref(),
            KASM_COOKIE,
            Route::KasmProxy,
        )
        .await;
    if let Err(r) = lent {
        return r.into_response();
    }
    let (user, staff) = match state
        .check(&parts.headers, &parts.uri, Route::KasmProxy)
        .await
    {
        Ok(p) => (p.user, p.staff),
        Err(d) => return d.into_response(),
    };
    let caps = match state.machine(&user, staff, crate::machines::KASM_VIEWER, Route::KasmProxy) {
        Ok(c) => c,
        Err(r) => return *r,
    };
    let kasm = &state.kasm;

    if socket {
        let ws = match WebSocketUpgrade::from_request_parts(&mut parts, &()).await {
            Ok(ws) => ws,
            Err(rej) => return rej.into_response(),
        };
        let password = match kasm.password(state.kube.as_ref(), false).await {
            Ok(p) => p,
            Err(e) => return unavailable(e),
        };
        let mut url = format!("{}/{rest}", ws_scheme(&kasm.upstream));
        if let Some(q) = without_credentials(query.as_deref()) {
            url.push('?');
            url.push_str(&q);
        }
        let (Some(auth), Ok(origin)) = (basic(&password), HeaderValue::from_str(&kasm.upstream))
        else {
            return error(StatusCode::INTERNAL_SERVER_ERROR, "bad upstream headers");
        };
        let key = format!("kasm::{url}");
        let up = Upstream {
            url,
            headers: vec![
                (header::AUTHORIZATION, auth),
                (header::ORIGIN, origin),
                (
                    header::SEC_WEBSOCKET_PROTOCOL,
                    HeaderValue::from_static("binary"),
                ),
            ],
            tls: Some(kasm.tls.clone()),
            speaks: Speaks::Kasm,
        };
        let hub = state.hub.clone();
        let held = state.clone();
        let recheck: Recheck = Box::new(move || held.still(staff, crate::machines::KASM_VIEWER));
        return crate::hub::limited(ws).protocols(["binary"]).on_upgrade(
            move |socket| async move {
                if let Err(e) = hub.join(key, up, None, &user, caps, recheck, socket).await {
                    warn!(error = %crate::hub::scrub(&e.to_string()), "kasm websocket failed");
                }
            },
        );
    }

    let password = match kasm.password(state.kube.as_ref(), false).await {
        Ok(p) => p,
        Err(e) => return unavailable(e),
    };
    let bytes = match axum::body::to_bytes(body, MAX_BODY).await {
        Ok(b) => b,
        Err(_) => return error(StatusCode::PAYLOAD_TOO_LARGE, "Request body too large"),
    };
    let send = |password: &str| {
        forward(
            "kasm",
            &kasm.client,
            Outbound {
                base: &kasm.upstream,
                rest,
                query: query.as_deref(),
                method: parts.method.clone(),
                headers: parts.headers.clone(),
                body: bytes.clone(),
                auth: basic(password),
                framable: true,
            },
        )
    };
    let resp = send(&password).await;
    if resp.status() != StatusCode::UNAUTHORIZED {
        return resp;
    }
    match kasm.password(state.kube.as_ref(), true).await {
        Ok(fresh) => send(&fresh).await,
        Err(e) => {
            warn!(error = %scrub(&e), "kasm password refresh after 401 failed");
            resp
        }
    }
}

fn no_kube() -> Response {
    error(StatusCode::SERVICE_UNAVAILABLE, "K8s API not configured")
}

fn truncate(s: &str, max: usize) -> &str {
    let mut end = s.len().min(max);
    while !s.is_char_boundary(end) {
        end -= 1;
    }
    &s[..end]
}

pub async fn workspaces(State(state): State<Arc<AppState>>, req: Request<Body>) -> Response {
    let staff = match state.gate.check(req.headers(), Route::KasmWorkspaces).await {
        Ok(p) => p.staff,
        Err(d) => return d.into_response(),
    };
    if !state.machines.is_loaded(Instant::now()) {
        return error(
            StatusCode::SERVICE_UNAVAILABLE,
            "Machine inventory not loaded",
        );
    }
    let Some(kube) = state.kube.as_ref() else {
        return no_kube();
    };
    let resp = match kube
        .get(&format!("/apis/apps/v1/namespaces/{NAMESPACE}/deployments"))
        .await
    {
        Ok(r) => r,
        Err(e) => return failed(StatusCode::BAD_GATEWAY, "K8s API unreachable", &e),
    };
    let status = resp.status();
    let body = resp.bytes().await.unwrap_or_default();
    if !status.is_success() {
        let text = String::from_utf8_lossy(&body);
        return failed(
            StatusCode::BAD_GATEWAY,
            &format!("K8s API returned {}", status.as_u16()),
            truncate(&text, 200),
        );
    }
    let Ok(mut list) = serde_json::from_slice::<Value>(&body) else {
        return error(StatusCode::BAD_GATEWAY, "K8s API reply unreadable");
    };
    let Some(items) = list.get_mut("items").and_then(Value::as_array_mut) else {
        return error(StatusCode::BAD_GATEWAY, "K8s API reply unreadable");
    };
    items.retain(|d| {
        d.pointer("/metadata/name")
            .and_then(Value::as_str)
            .is_some_and(|name| state.listed(staff, &format!("{NAMESPACE}/{name}")))
    });
    Json(list).into_response()
}

pub async fn scale(
    State(state): State<Arc<AppState>>,
    Path(name): Path<String>,
    req: Request<Body>,
) -> Response {
    let (user, staff) = match state.gate.check(req.headers(), Route::KasmScale).await {
        Ok(p) => (p.user, p.staff),
        Err(d) => return d.into_response(),
    };
    if !valid_name(&name) {
        return error(StatusCode::BAD_REQUEST, "Invalid deployment name");
    }
    if let Err(r) = state.machine(
        &user,
        staff,
        &format!("{NAMESPACE}/{name}"),
        Route::KasmScale,
    ) {
        return *r;
    }
    let Some(kube) = state.kube.as_ref() else {
        return no_kube();
    };
    let Ok(bytes) = axum::body::to_bytes(req.into_body(), 1024).await else {
        return error(StatusCode::BAD_REQUEST, "Invalid request body");
    };
    let replicas = serde_json::from_slice::<Value>(&bytes)
        .ok()
        .and_then(|v| v.get("replicas")?.as_i64());
    let Some(replicas @ (0 | 1)) = replicas else {
        return error(StatusCode::BAD_REQUEST, "replicas must be 0 or 1");
    };
    let scale = json!({
        "apiVersion": "autoscaling/v1",
        "kind": "Scale",
        "metadata": {"name": name, "namespace": NAMESPACE},
        "spec": {"replicas": replicas},
    });
    let path = format!("/apis/apps/v1/namespaces/{NAMESPACE}/deployments/{name}/scale");
    info!(user, deployment = %name, replicas, "kasm scale asked");
    match kube.put(&path, &scale).await {
        Ok(r) if r.status().is_success() => {
            Json(json!({"success": true, "deployment": name, "replicas": replicas})).into_response()
        }
        Ok(r) => {
            let status = r.status();
            let text = r.text().await.unwrap_or_default();
            failed(
                StatusCode::BAD_GATEWAY,
                &format!("Scale failed {}", status.as_u16()),
                truncate(&text, 200),
            )
        }
        Err(e) => failed(StatusCode::BAD_GATEWAY, "K8s API unreachable", &e),
    }
}

/// A 302 into the noVNC page with the current password, and the session
/// cookie its own requests authenticate with afterwards.
pub async fn launch(State(state): State<Arc<AppState>>, req: Request<Body>) -> Response {
    let pass = match state
        .check(req.headers(), req.uri(), Route::KasmLaunch)
        .await
    {
        Ok(p) => p,
        Err(d) => return d.into_response(),
    };
    if let Err(r) = state.machine(
        &pass.user,
        pass.staff,
        crate::machines::KASM_VIEWER,
        Route::KasmLaunch,
    ) {
        return *r;
    }
    let password = match state.kasm.password(state.kube.as_ref(), true).await {
        Ok(p) => p,
        Err(e) => return unavailable(e),
    };
    let sessions = &state.kasm.sessions;
    let Some(session) = sessions.open(&pass.user, pass.token, Instant::now()) else {
        return error(StatusCode::SERVICE_UNAVAILABLE, "Too many live sessions");
    };
    let location = format!(
        "{PREFIX}/?password={password}&autoconnect=1&resize=remote&path=dashboard/kasm/proxy/websockify"
    );
    let cookie = sessions.cookie(KASM_COOKIE, &format!("{PREFIX}/"), &session);
    Response::builder()
        .status(StatusCode::FOUND)
        .header(header::LOCATION, location)
        .header(header::CACHE_CONTROL, "no-store")
        .header(header::REFERRER_POLICY, "no-referrer")
        .header(header::SET_COOKIE, cookie)
        .body(Body::empty())
        .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response())
}

/// Opens a page in the workspace's browser through its nav shim, which takes
/// the VNC password as its bearer. The shim is kasm-vpn's, so no other name.
pub async fn launch_url(
    State(state): State<Arc<AppState>>,
    Path(name): Path<String>,
    req: Request<Body>,
) -> Response {
    let (user, staff) = match state.gate.check(req.headers(), Route::KasmLaunchUrl).await {
        Ok(p) => (p.user, p.staff),
        Err(d) => return d.into_response(),
    };
    if !valid_name(&name) {
        return error(StatusCode::BAD_REQUEST, "Invalid deployment name");
    }
    if format!("{NAMESPACE}/{name}") != crate::machines::KASM_VIEWER {
        return error(StatusCode::NOT_FOUND, "Unknown machine");
    }
    if let Err(r) = state.machine(
        &user,
        staff,
        crate::machines::KASM_VIEWER,
        Route::KasmLaunchUrl,
    ) {
        return *r;
    }
    let Ok(bytes) = axum::body::to_bytes(req.into_body(), 4096).await else {
        return error(StatusCode::BAD_REQUEST, "Invalid request body");
    };
    let Ok(payload) = serde_json::from_slice::<Value>(&bytes) else {
        return error(StatusCode::BAD_REQUEST, "Body is not valid JSON");
    };
    let Some(url) = payload.get("url").and_then(Value::as_str).map(str::trim) else {
        return error(StatusCode::BAD_REQUEST, "Missing `url` field");
    };
    if let Err(reason) = launch_target(url) {
        return error(StatusCode::BAD_REQUEST, reason);
    }
    let kasm = &state.kasm;
    let body = json!({"url": url});
    let attempt = |bearer: String| {
        kasm.client
            .post(&kasm.nav)
            .timeout(Duration::from_secs(10))
            .bearer_auth(bearer)
            .json(&body)
            .send()
    };

    let token = match kasm.password(state.kube.as_ref(), false).await {
        Ok(p) => p,
        Err(e) => return unavailable(e),
    };
    let resp = match attempt(token).await {
        Ok(r) => r,
        Err(e) => {
            return failed(
                StatusCode::BAD_GATEWAY,
                "Nav shim unreachable",
                &e.to_string(),
            );
        }
    };
    if resp.status() != reqwest::StatusCode::UNAUTHORIZED {
        return relay_nav(&name, resp).await;
    }
    let fresh = match kasm.password(state.kube.as_ref(), true).await {
        Ok(p) => p,
        Err(e) => return unavailable(e),
    };
    match attempt(fresh).await {
        Ok(r) => relay_nav(&name, r).await,
        Err(e) => failed(
            StatusCode::BAD_GATEWAY,
            "Nav shim unreachable",
            &e.to_string(),
        ),
    }
}

async fn relay_nav(workspace: &str, resp: reqwest::Response) -> Response {
    let status = resp.status();
    let text = resp.text().await.unwrap_or_default();
    let text = truncate(&text, 512);
    if status.is_success() {
        return Json(json!({"success": true, "workspace": workspace, "upstream": text}))
            .into_response();
    }
    let mapped = if status == reqwest::StatusCode::BAD_REQUEST {
        StatusCode::BAD_REQUEST
    } else {
        StatusCode::BAD_GATEWAY
    };
    failed(
        mapped,
        &format!("Nav shim refused {}", status.as_u16()),
        text,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn basic_auth_is_kasm_user() {
        let v = basic("abc").unwrap();
        let raw = B64
            .decode(v.to_str().unwrap().strip_prefix("Basic ").unwrap())
            .unwrap();
        assert_eq!(raw, b"kasm_user:abc");
    }

    #[test]
    fn truncate_keeps_char_boundaries() {
        assert_eq!(truncate("abc", 2), "ab");
        assert_eq!(truncate("aé", 2), "a");
        assert_eq!(truncate("abc", 10), "abc");
    }
}
