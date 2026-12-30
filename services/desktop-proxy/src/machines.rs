//! Which machine of the inventory a route reaches, and whether the caller holds
//! the one MachineCap bit that route needs on it.

use std::time::Instant;

use axum::{http::StatusCode, response::Response};
use jedi::machine_access::{Kind, Machine, cap, decide};
use tracing::{debug, warn};

use crate::app::AppState;
use crate::policy::Route;
use crate::relay::error;

/// The workspace the Kasm viewer's fixed upstream (`KASM_UPSTREAM_URL`) is.
pub const KASM_VIEWER: &str = "kasm/kasm-vpn";

/// The bit each machine route needs. None: the route names no machine.
pub fn cap_of(route: Route) -> Option<u32> {
    match route {
        Route::Vnc | Route::VncInfo | Route::KasmProxy | Route::KasmLaunch => Some(cap::VIEW),
        Route::VncControl | Route::KasmLaunchUrl => Some(cap::CONTROL),
        Route::KasmScale => Some(cap::POWER),
        Route::VncSessions | Route::KasmWorkspaces => Some(cap::LIST),
        Route::Guac => None,
    }
}

/// The machine a hub session is of: a Kasm session's key is its upstream URL,
/// which is always kasm-vpn's.
pub fn session_ref(key: &str) -> &str {
    if key.starts_with("kasm::") {
        KASM_VIEWER
    } else {
        key
    }
}

/// `<namespace>/<vm>` for a KubeVirt VM, `kasm/<deployment>` for a workspace.
pub fn kind_of(upstream_ref: &str) -> Kind {
    if upstream_ref.starts_with("kasm/") {
        Kind::KasmWorkspace
    } else {
        Kind::KubevirtVm
    }
}

impl AppState {
    /// The caller's bits on the machine at `upstream_ref`, if they include the
    /// route's. Refused when the inventory is not loaded or does not know it.
    pub fn machine(
        &self,
        user: &str,
        staff: i32,
        upstream_ref: &str,
        route: Route,
    ) -> Result<u32, Box<Response>> {
        let now = Instant::now();
        let Some(need) = cap_of(route) else {
            return Err(Box::new(error(
                StatusCode::FORBIDDEN,
                "Not a machine route",
            )));
        };
        if !self.machines.is_loaded(now) {
            warn!(
                svc = route.label(),
                upstream_ref, "machine inventory not loaded"
            );
            return Err(Box::new(error(
                StatusCode::SERVICE_UNAVAILABLE,
                "Machine inventory not loaded",
            )));
        }
        let Some(m) = self
            .machines
            .by_upstream(kind_of(upstream_ref), upstream_ref, now)
        else {
            warn!(
                svc = route.label(),
                user_id = user,
                upstream_ref,
                "unknown machine"
            );
            return Err(Box::new(error(StatusCode::NOT_FOUND, "Unknown machine")));
        };
        let caps = decide(staff, &m);
        if caps & need == 0 {
            warn!(svc = route.label(), user_id = user, machine = %m.slug, need, caps, "machine refused");
            return Err(Box::new(error(
                StatusCode::FORBIDDEN,
                "Not allowed on this machine",
            )));
        }
        debug!(svc = route.label(), user_id = user, machine = %m.slug, need, "machine allowed");
        Ok(caps)
    }

    /// The caller's bits on the machine now, 0 once it has left the inventory;
    /// None while the inventory is not loaded.
    pub fn still(&self, staff: i32, upstream_ref: &str) -> Option<u32> {
        let upstream_ref = session_ref(upstream_ref);
        let now = Instant::now();
        if !self.machines.is_loaded(now) {
            return None;
        }
        let m = self
            .machines
            .by_upstream(kind_of(upstream_ref), upstream_ref, now);
        Some(m.map_or(0, |m| decide(staff, &m)))
    }

    /// Whether the caller holds LIST on the machine at `upstream_ref`, or behind a hub key.
    pub fn listed(&self, staff: i32, upstream_ref: &str) -> bool {
        let upstream_ref = session_ref(upstream_ref);
        let now = Instant::now();
        self.machines
            .by_upstream(kind_of(upstream_ref), upstream_ref, now)
            .is_some_and(|m: std::sync::Arc<Machine>| decide(staff, &m) & cap::LIST != 0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_machine_route_needs_exactly_one_bit() {
        for r in [
            Route::KasmProxy,
            Route::KasmLaunch,
            Route::KasmLaunchUrl,
            Route::KasmScale,
            Route::KasmWorkspaces,
            Route::Vnc,
            Route::VncInfo,
            Route::VncControl,
            Route::VncSessions,
        ] {
            assert!(cap_of(r).is_some_and(u32::is_power_of_two), "{r:?}");
        }
        assert_eq!(cap_of(Route::Guac), None);
    }

    #[test]
    fn a_ref_names_its_kind() {
        assert_eq!(kind_of("kasm/kasm-vpn"), Kind::KasmWorkspace);
        assert_eq!(kind_of("angelscript/windows-builder"), Kind::KubevirtVm);
    }
}
