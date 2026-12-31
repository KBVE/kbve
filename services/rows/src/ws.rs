use axum::{
    Router,
    extract::{
        State,
        ws::{Message, WebSocket, WebSocketUpgrade},
    },
    response::{IntoResponse, Response},
    routing::get,
};
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;
use tracing::{info, warn};
use uuid::Uuid;

use crate::service::OWSService;

/// WebSocket adapter — third transport alongside REST and gRPC.
/// Clients send JSON-RPC-style messages, server responds with JSON.
///
/// Protocol:
/// ```json
/// { "method": "login", "id": 1, "params": { "email": "...", "password": "..." } }
/// → { "id": 1, "result": { "authenticated": true, ... } }
/// → { "id": 1, "error": { "code": "NOT_FOUND", "message": "..." } }
/// ```
pub fn router(svc: Arc<OWSService>) -> Router {
    Router::new().route("/ws", get(ws_upgrade)).with_state(svc)
}

// `/ws` is public, so axum's defaults (64 MiB messages, no idle cutoff, unbounded sockets) would
// let one client pin a pod's memory; requests here are small JSON-RPC calls.
const MAX_MESSAGE_BYTES: usize = 64 * 1024;
const IDLE_TIMEOUT: Duration = Duration::from_secs(120);
const MAX_CONNECTIONS: usize = 2048;

static CONNECTIONS: AtomicUsize = AtomicUsize::new(0);

struct ConnectionSlot;

impl ConnectionSlot {
    fn acquire() -> Option<Self> {
        CONNECTIONS
            .try_update(Ordering::AcqRel, Ordering::Acquire, |n| {
                (n < MAX_CONNECTIONS).then_some(n + 1)
            })
            .ok()
            .map(|_| Self)
    }
}

impl Drop for ConnectionSlot {
    fn drop(&mut self) {
        CONNECTIONS.fetch_sub(1, Ordering::AcqRel);
    }
}

async fn ws_upgrade(State(svc): State<Arc<OWSService>>, ws: WebSocketUpgrade) -> Response {
    let Some(slot) = ConnectionSlot::acquire() else {
        return axum::http::StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    ws.max_message_size(MAX_MESSAGE_BYTES)
        .max_frame_size(MAX_MESSAGE_BYTES)
        .on_upgrade(move |socket| async move {
            let _slot = slot;
            handle_ws(socket, svc).await
        })
}

#[derive(Deserialize)]
struct WsRequest {
    method: String,
    id: Option<u64>,
    #[serde(default)]
    params: serde_json::Value,
}

#[derive(Serialize)]
struct WsResponse {
    id: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    result: Option<serde_json::Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    error: Option<WsError>,
}

#[derive(Serialize)]
struct WsError {
    code: String,
    message: String,
}

impl WsResponse {
    fn ok(id: Option<u64>, result: impl Serialize) -> Self {
        Self {
            id,
            result: serde_json::to_value(result).ok(),
            error: None,
        }
    }

    fn err(id: Option<u64>, code: &str, message: impl Into<String>) -> Self {
        Self {
            id,
            result: None,
            error: Some(WsError {
                code: code.to_string(),
                message: message.into(),
            }),
        }
    }
}

async fn handle_ws(mut socket: WebSocket, svc: Arc<OWSService>) {
    info!("WebSocket client connected");

    loop {
        let msg = match tokio::time::timeout(IDLE_TIMEOUT, socket.recv()).await {
            Ok(Some(msg)) => msg,
            Ok(None) => break,
            Err(_) => {
                info!("WebSocket client idle, closing");
                break;
            }
        };
        let msg = match msg {
            Ok(Message::Text(text)) => text,
            Ok(Message::Close(_)) => break,
            Ok(_) => continue,
            Err(e) => {
                warn!(error = %e, "WebSocket receive error");
                break;
            }
        };

        let req: WsRequest = match serde_json::from_str(&msg) {
            Ok(r) => r,
            Err(e) => {
                let resp = WsResponse::err(None, "PARSE_ERROR", format!("Invalid JSON: {e}"));
                if let Ok(json) = serde_json::to_string(&resp) {
                    let _ = socket.send(Message::Text(json.into())).await;
                }
                continue;
            }
        };

        let resp = dispatch(&svc, &req).await;
        let json = match serde_json::to_string(&resp) {
            Ok(j) => j,
            Err(e) => {
                tracing::error!(error = %e, "WS response serialization failed");
                let fallback = WsResponse::err(resp.id, "INTERNAL_ERROR", "Serialization failed");
                serde_json::to_string(&fallback).unwrap_or_default()
            }
        };
        if socket.send(Message::Text(json.into())).await.is_err() {
            break;
        }
    }

    info!("WebSocket client disconnected");
}

/// Validates a `service_key` param for trusted server-to-server WS methods — the WS equivalent of
/// the REST `require_service_key` gate. Player reads stay gated by their session GUID.
async fn ws_service_key_ok(svc: &OWSService, req: &WsRequest) -> bool {
    let cfg = &svc.state().supabase;
    if !cfg.service_key_enabled() {
        return false;
    }
    match req.params.get("service_key").and_then(|v| v.as_str()) {
        Some(k) if !k.is_empty() => crate::supabase::validate_service_key(k, cfg).await.is_ok(),
        _ => false,
    }
}

async fn ws_caller(
    svc: &OWSService,
    req: &WsRequest,
) -> Result<crate::service::AuthIdentity, crate::error::RowsError> {
    let session_guid = req
        .params
        .get("session_guid")
        .and_then(|v| v.as_str())
        .and_then(|s| Uuid::parse_str(s).ok());
    let service_key = req
        .params
        .get("service_key")
        .and_then(|v| v.as_str())
        .filter(|k| !k.is_empty())
        .map(str::to_string);
    svc.confirm_login_parts(None, session_guid, service_key)
        .await
}

// A missing axis used to default to 0.0 and drop the character at the origin.
fn position_params(params: &serde_json::Value) -> Option<[f64; 6]> {
    let axis = |k: &str| params.get(k)?.as_f64().filter(|v| v.is_finite());
    Some([
        axis("x")?,
        axis("y")?,
        axis("z")?,
        axis("rx")?,
        axis("ry")?,
        axis("rz")?,
    ])
}

async fn dispatch(svc: &OWSService, req: &WsRequest) -> WsResponse {
    let id = req.id;
    let guid = svc.state().config.customer_guid;

    match req.method.as_str() {
        "login" => {
            let email = req
                .params
                .get("email")
                .and_then(|v| v.as_str())
                .unwrap_or("");
            let password = req
                .params
                .get("password")
                .and_then(|v| v.as_str())
                .unwrap_or("");
            match svc.login(email, password).await {
                Ok(result) => WsResponse::ok(id, result),
                Err(e) => WsResponse::err(id, e.code(), e.to_string()),
            }
        }

        "get_session" => {
            let session_str = req
                .params
                .get("session_guid")
                .and_then(|v| v.as_str())
                .unwrap_or("");
            let session_guid = match Uuid::parse_str(session_str) {
                Ok(g) => g,
                Err(_) => return WsResponse::err(id, "BAD_REQUEST", "Invalid session_guid"),
            };
            match svc.get_session(session_guid).await {
                Ok(session) => WsResponse::ok(id, session),
                Err(e) => WsResponse::err(id, e.code(), e.to_string()),
            }
        }

        "get_all_characters" => {
            let session_str = req
                .params
                .get("session_guid")
                .and_then(|v| v.as_str())
                .unwrap_or("");
            let session_guid = match Uuid::parse_str(session_str) {
                Ok(g) => g,
                Err(_) => return WsResponse::err(id, "BAD_REQUEST", "Invalid session_guid"),
            };
            match svc.get_all_characters(session_guid, guid).await {
                Ok(chars) => WsResponse::ok(id, chars),
                Err(e) => WsResponse::err(id, e.code(), e.to_string()),
            }
        }

        "get_character" => {
            let name = req
                .params
                .get("name")
                .and_then(|v| v.as_str())
                .unwrap_or("");
            let caller = match ws_caller(svc, req).await {
                Ok(c) => c,
                Err(e) => return WsResponse::err(id, e.code(), e.to_string()),
            };
            match svc.get_character_for(caller, name).await {
                Ok(ch) => WsResponse::ok(id, ch),
                Err(e) => WsResponse::err(id, e.code(), e.to_string()),
            }
        }

        "update_position" => {
            if !ws_service_key_ok(svc, req).await {
                return WsResponse::err(id, "UNAUTHENTICATED", "service key required");
            }
            let name = req
                .params
                .get("name")
                .and_then(|v| v.as_str())
                .unwrap_or("");
            let Some([x, y, z, rx, ry, rz]) = position_params(&req.params) else {
                return WsResponse::err(
                    id,
                    "BAD_REQUEST",
                    "x, y, z, rx, ry and rz must all be finite numbers",
                );
            };
            match svc.update_position(guid, name, x, y, z, rx, ry, rz).await {
                Ok(()) => WsResponse::ok(id, serde_json::json!({"success": true})),
                Err(e) => WsResponse::err(id, e.code(), e.to_string()),
            }
        }

        "get_global_data" => {
            if let Err(e) = ws_caller(svc, req).await {
                return WsResponse::err(id, e.code(), e.to_string());
            }
            let key = req.params.get("key").and_then(|v| v.as_str()).unwrap_or("");
            match svc.get_global_data(guid, key).await {
                Ok(data) => WsResponse::ok(id, data),
                Err(e) => WsResponse::err(id, e.code(), e.to_string()),
            }
        }

        "set_global_data" => {
            if !ws_service_key_ok(svc, req).await {
                return WsResponse::err(id, "UNAUTHENTICATED", "service key required");
            }
            let key = req.params.get("key").and_then(|v| v.as_str()).unwrap_or("");
            let value = req
                .params
                .get("value")
                .and_then(|v| v.as_str())
                .unwrap_or("");
            match svc.set_global_data(guid, key, value).await {
                Ok(()) => WsResponse::ok(id, serde_json::json!({"success": true})),
                Err(e) => WsResponse::err(id, e.code(), e.to_string()),
            }
        }

        _ => WsResponse::err(
            id,
            "METHOD_NOT_FOUND",
            format!("Unknown method: {}", req.method),
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn legacy_login_is_refused_when_off() {
        let state = crate::state::AppState::builder()
            .db(crate::db::connect_lazy("postgres://u:p@127.0.0.1:1/none").expect("lazy pool"))
            .tenant(crate::config::TenantConfig {
                customer_guid: Uuid::new_v4(),
                slug: "test".into(),
                environment: crate::config::Environment::Dev,
            })
            .build()
            .expect("state");
        let svc = OWSService::new(state);
        let req = WsRequest {
            method: "login".into(),
            id: Some(1),
            params: serde_json::json!({"email": "a@b.c", "password": "pw"}),
        };
        let resp = dispatch(&svc, &req).await;
        let error = resp.error.expect("login refused");
        assert_eq!(error.code, "FORBIDDEN");
        assert!(resp.result.is_none());
    }

    #[test]
    fn position_params_need_every_finite_axis() {
        let full = serde_json::json!({"x": 1.0, "y": 2, "z": 3.5, "rx": 0, "ry": 0, "rz": 90});
        assert_eq!(
            position_params(&full),
            Some([1.0, 2.0, 3.5, 0.0, 0.0, 90.0])
        );
        let partial = serde_json::json!({"x": 1.0, "y": 2.0, "z": 3.0});
        assert_eq!(position_params(&partial), None);
        let text = serde_json::json!({"x": "1", "y": 2, "z": 3, "rx": 0, "ry": 0, "rz": 0});
        assert_eq!(position_params(&text), None);
    }
}
