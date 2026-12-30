use std::sync::Arc;

use axum::{
    Json,
    body::Body,
    extract::{FromRequestParts, Path, Request, State, ws::WebSocketUpgrade},
    http::{HeaderValue, StatusCode, header, request::Parts},
    response::{IntoResponse, Response},
};
use kbve_proto::kbve::vm::v1::{VncAction, VncControlRequest, VncControlResponse, VncSessions};
use tracing::warn;

use crate::app::AppState;
use crate::hub::{Recheck, Speaks, Upstream};
use crate::kube::ws_scheme;
use crate::policy::{Route, query_param, valid_name};
use crate::relay::error;
use crate::rfb::MAX_FRAME;

pub const NAMESPACE: &str = "angelscript";

pub fn key(name: &str) -> String {
    format!("{NAMESPACE}/{name}")
}

/// The caller's user id, staff grants and MachineCap bits on the VM.
async fn admit(
    state: &AppState,
    parts: &Parts,
    route: Route,
    name: &str,
) -> Result<(String, i32, u32), Box<Response>> {
    let pass = state
        .check(&parts.headers, &parts.uri, route)
        .await
        .map_err(|d| Box::new(d.into_response()))?;
    if !valid_name(name) {
        return Err(Box::new(error(StatusCode::BAD_REQUEST, "Invalid VM name")));
    }
    let caps = state.machine(&pass.user, pass.staff, &key(name), route)?;
    Ok((pass.user, pass.staff, caps))
}

pub async fn vnc(
    State(state): State<Arc<AppState>>,
    Path(name): Path<String>,
    req: Request<Body>,
) -> Response {
    let (mut parts, _) = req.into_parts();
    let (user, staff, caps) = match admit(&state, &parts, Route::Vnc, &name).await {
        Ok(a) => a,
        Err(r) => return *r,
    };
    let Some(kube) = state.kube.as_ref() else {
        return error(
            StatusCode::SERVICE_UNAVAILABLE,
            "KubeVirt proxy not configured",
        );
    };
    let viewer_id = query_param(parts.uri.query(), "viewer_id");
    let ws = match WebSocketUpgrade::from_request_parts(&mut parts, &()).await {
        Ok(ws) => ws,
        Err(rej) => return rej.into_response(),
    };
    let token = match kube.bearer().await {
        Ok(t) => t,
        Err(e) => {
            warn!(error = %crate::hub::scrub(&e), "service account token unreadable");
            return error(
                StatusCode::SERVICE_UNAVAILABLE,
                "service account token unreadable",
            );
        }
    };
    let Ok(auth) = HeaderValue::from_str(&format!("Bearer {token}")) else {
        return error(
            StatusCode::SERVICE_UNAVAILABLE,
            "service account token unusable",
        );
    };
    let up = Upstream {
        url: ws_scheme(&kube.url(&format!(
            "/apis/subresources.kubevirt.io/v1/namespaces/{NAMESPACE}/virtualmachineinstances/{name}/vnc"
        ))),
        headers: vec![(header::AUTHORIZATION, auth)],
        tls: Some(kube.tls.clone()),
        speaks: Speaks::Rfb,
    };
    let hub = state.hub.clone();
    let held = state.clone();
    let vm = key(&name);
    let recheck: Recheck = Box::new(move || held.still(staff, &vm));
    ws.max_message_size(MAX_FRAME)
        .max_frame_size(MAX_FRAME)
        .protocols(["binary.k8s.io", "base64.binary.k8s.io"])
        .on_upgrade(move |socket| async move {
            if let Err(e) = hub
                .join(key(&name), up, viewer_id, &user, caps, recheck, socket)
                .await
            {
                warn!(vm = %name, error = %crate::hub::scrub(&e.to_string()), "vnc hub failed");
            }
        })
}

pub async fn info(
    State(state): State<Arc<AppState>>,
    Path(name): Path<String>,
    req: Request<Body>,
) -> Response {
    let (parts, _) = req.into_parts();
    if let Err(r) = admit(&state, &parts, Route::VncInfo, &name).await {
        return *r;
    }
    Json(state.hub.info(&key(&name))).into_response()
}

pub async fn sessions(State(state): State<Arc<AppState>>, req: Request<Body>) -> Response {
    let staff = match state
        .check(req.headers(), req.uri(), Route::VncSessions)
        .await
    {
        Ok(p) => p.staff,
        Err(d) => return d.into_response(),
    };
    if !state.machines.is_loaded(std::time::Instant::now()) {
        return error(
            StatusCode::SERVICE_UNAVAILABLE,
            "Machine inventory not loaded",
        );
    }
    let sessions = state
        .hub
        .list()
        .into_iter()
        .filter(|s| state.listed(staff, &s.vm_key))
        .collect();
    Json(VncSessions { sessions }).into_response()
}

pub async fn control(
    State(state): State<Arc<AppState>>,
    Path(name): Path<String>,
    req: Request<Body>,
) -> Response {
    let (parts, body) = req.into_parts();
    let user = match admit(&state, &parts, Route::VncControl, &name).await {
        Ok((u, _, _)) => u,
        Err(r) => return *r,
    };
    let Ok(bytes) = axum::body::to_bytes(body, 4096).await else {
        return error(StatusCode::BAD_REQUEST, "invalid body");
    };
    let Ok(payload) = serde_json::from_slice::<serde_json::Value>(&bytes) else {
        return error(StatusCode::BAD_REQUEST, "invalid JSON");
    };
    let Ok(req) = serde_json::from_value::<VncControlRequest>(payload) else {
        return error(StatusCode::BAD_REQUEST, "unknown action");
    };
    let viewer_id = req.viewer_id.as_str();
    if viewer_id.is_empty() {
        return error(StatusCode::BAD_REQUEST, "missing viewer_id");
    }
    let key = key(&name);
    let ok = match VncAction::try_from(req.action) {
        Ok(VncAction::Take) => state.hub.request_control(&key, viewer_id, &user),
        Ok(VncAction::Release) => state.hub.release_control(&key, viewer_id, &user),
        Ok(VncAction::Deny) => state.hub.deny_control(&key, viewer_id, &user),
        _ => return error(StatusCode::BAD_REQUEST, "unknown action"),
    };
    Json(VncControlResponse { ok }).into_response()
}
