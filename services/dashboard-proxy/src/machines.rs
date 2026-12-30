//! The Vibeshine host this proxy holds credentials for, found by its machine
//! slug in the inventory, and the one MachineCap bit each of its routes needs.

use std::sync::Arc;
use std::time::Instant;

use axum::{
    Json,
    http::StatusCode,
    response::{IntoResponse, Response},
};
use jedi::machine_access::{Kind, SharedInventory, cap, decide};
use serde_json::json;
use tracing::{debug, warn};

use crate::auth::Caller;

pub struct Vibeshine {
    pub inventory: Arc<SharedInventory>,
    /// The machine's slug, `/dashboard/vm/{slug}/`.
    pub slug: String,
    /// The Secret the `VIBESHINE_*` credentials come from; the row must name it.
    pub secret: String,
}

/// A Vibeshine route, by what it reaches.
#[derive(Clone, Copy, Debug)]
pub enum Ask {
    /// `/api/v1/vibeshine/status`.
    Status,
    /// `/dashboard/vibeshine/proxy/...`, the host's own API.
    Api { write: bool },
    /// `/api/v1/vibeshine/webrtc/...`; `by_name` is another's stream, or every id.
    Webrtc { by_name: bool },
}

pub fn cap_of(ask: Ask) -> u32 {
    match ask {
        Ask::Status => cap::LIST,
        Ask::Api { write: false } => cap::VIEW,
        Ask::Api { write: true } => cap::POWER,
        Ask::Webrtc { by_name: true, .. } => cap::END_SESSIONS,
        Ask::Webrtc { by_name: false, .. } => cap::VIEW,
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum Refused {
    Unloaded,
    Unknown,
    Forbidden,
}

impl IntoResponse for Refused {
    fn into_response(self) -> Response {
        let (code, error) = match self {
            Refused::Unloaded => (
                StatusCode::SERVICE_UNAVAILABLE,
                "Machine inventory not loaded",
            ),
            Refused::Unknown => (StatusCode::NOT_FOUND, "Unknown machine"),
            Refused::Forbidden => (StatusCode::FORBIDDEN, "Not allowed on this machine"),
        };
        (code, Json(json!({"error": error}))).into_response()
    }
}

impl Vibeshine {
    /// The caller's bits on the host, if they include the bit `ask` needs.
    pub fn allow(&self, caller: &Caller, ask: Ask, svc: &str) -> Result<u32, Refused> {
        let need = cap_of(ask);
        let now = Instant::now();
        let user = caller.info.user_id.as_str();
        if !self.inventory.is_loaded(now) {
            warn!(svc, "machine inventory not loaded");
            return Err(Refused::Unloaded);
        }
        let Some(m) = self
            .inventory
            .by_slug(&self.slug, now)
            .filter(|m| m.kind == Kind::VibeshineHost && m.upstream_ref == self.secret)
        else {
            warn!(svc, slug = %self.slug, secret = %self.secret, "no vibeshine host in the inventory for this proxy's credentials");
            return Err(Refused::Unknown);
        };
        let caps = decide(caller.info.staff_permissions, &m);
        if caps & need == 0 {
            warn!(svc, user_id = user, machine = %m.slug, need, caps, "machine refused");
            return Err(Refused::Forbidden);
        }
        debug!(svc, user_id = user, machine = %m.slug, need, "machine allowed");
        Ok(caps)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_vibeshine_route_needs_exactly_one_bit() {
        assert_eq!(cap_of(Ask::Status), cap::LIST);
        assert_eq!(cap_of(Ask::Api { write: false }), cap::VIEW);
        assert_eq!(cap_of(Ask::Api { write: true }), cap::POWER);
        assert_eq!(cap_of(Ask::Webrtc { by_name: false }), cap::VIEW);
        assert_eq!(cap_of(Ask::Webrtc { by_name: true }), cap::END_SESSIONS);
    }
}
