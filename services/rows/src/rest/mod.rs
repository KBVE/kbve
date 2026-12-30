pub(crate) mod abilities;
pub(crate) mod auth;
pub(crate) mod characters;
pub(crate) mod global_data;
pub(crate) mod instances;
pub(crate) mod management;
pub mod system;
pub(crate) mod zones;

#[cfg(test)]
mod authz_tests;

use crate::models::HealthResponse;
use crate::service::OWSService;
use crate::state::AppState;
use axum::{
    Json, Router,
    extract::{MatchedPath, Request, State},
    http::{HeaderMap, StatusCode},
    middleware::Next,
    response::{IntoResponse, Response},
    routing::get,
};
use std::sync::Arc;

/// Bundles `AppState` (for middleware) and `OWSService` (for handlers) into one extractor.
#[derive(Clone)]
pub struct HandlerState {
    pub app: Arc<AppState>,
    pub svc: Arc<OWSService>,
}

/// Gates server-to-server write routes: requires a valid `x-service-key` (validated against
/// `SUPABASE_SERVICE_KEY_HASH`). Player JWTs and session GUIDs do NOT pass here — these endpoints
/// mutate world/character state and are only for trusted callers like the UE dedicated server.
pub async fn require_service_key(
    State(hs): State<HandlerState>,
    req: Request,
    next: Next,
) -> Response {
    match service_key_refusal(&hs, req.headers()).await {
        None => next.run(req).await,
        Some(_) => unauthorized("Valid service key required for this endpoint"),
    }
}

/// [`require_service_key`] for a route new to the gate: log-only until `ROWS_AUTHZ_ENFORCE`.
pub async fn service_key_or_log(
    State(hs): State<HandlerState>,
    req: Request,
    next: Next,
) -> Response {
    match service_key_refusal(&hs, req.headers()).await {
        None => next.run(req).await,
        Some(reason) => {
            let refusal = unauthorized("Valid service key required for this endpoint");
            enforce_or_log(hs.app.config.authz_enforce, reason, refusal, req, next).await
        }
    }
}

async fn service_key_refusal(hs: &HandlerState, headers: &HeaderMap) -> Option<&'static str> {
    if !hs.app.supabase.service_key_enabled() {
        return Some("SUPABASE_SERVICE_KEY_HASH is not set");
    }
    let Some(key) = crate::middleware::extract_service_key(headers) else {
        return Some("no x-service-key header");
    };
    crate::supabase::validate_service_key(&key, &hs.app.supabase)
        .await
        .err()
        .map(|_| "x-service-key does not verify")
}

/// Gates operator-only routes on the gateway-held `ROWS_FLEET_RESTART_TOKEN` bearer, which
/// GameServers never receive. Fails closed when the token is unset.
pub async fn require_operator_token(req: Request, next: Next) -> Response {
    match system::operator_refusal(req.headers()) {
        None => next.run(req).await,
        Some(_) => unauthorized("Operator token required for this endpoint"),
    }
}

/// [`require_operator_token`] for a route new to the gate: log-only until `ROWS_AUTHZ_ENFORCE`.
pub async fn operator_token_or_log(
    State(hs): State<HandlerState>,
    req: Request,
    next: Next,
) -> Response {
    match system::operator_refusal(req.headers()) {
        None => next.run(req).await,
        Some(reason) => {
            let refusal = unauthorized("Operator token required for this endpoint");
            enforce_or_log(hs.app.config.authz_enforce, reason, refusal, req, next).await
        }
    }
}

fn unauthorized(message: &str) -> Response {
    (
        StatusCode::UNAUTHORIZED,
        Json(serde_json::json!({ "success": false, "errorMessage": message })),
    )
        .into_response()
}

/// `reason` is a fixed string so a presented key or token cannot reach the log.
async fn enforce_or_log(
    enforce: bool,
    reason: &'static str,
    refusal: Response,
    req: Request,
    next: Next,
) -> Response {
    let route = req
        .extensions()
        .get::<MatchedPath>()
        .map_or("unmatched", MatchedPath::as_str);
    let method = req.method();
    if enforce {
        tracing::warn!(%method, route, reason, "authz: refused");
        return refusal;
    }
    tracing::warn!(%method, route, reason, "authz: would refuse (log-only)");
    next.run(req).await
}

pub fn router(app: Arc<AppState>, svc: Arc<OWSService>) -> Router {
    let hs = HandlerState { app, svc };
    let public = auth::public_api_routes(hs.clone());
    let instance = instances::instance_mgmt_routes(hs.clone());
    let character = characters::character_persistence_routes(hs.clone());
    let global = global_data::global_data_routes(hs.clone());
    let abilities = abilities::abilities_routes(hs.clone());
    let zones = zones::zones_routes(hs.clone());
    let management = management::management_routes(hs.clone());
    let system = system::system_routes(hs.clone());
    let fleet_restart = system::fleet_restart_routes(hs.clone());

    Router::new()
        .route("/", get(root))
        .route("/health", get(health).with_state(hs.clone()))
        .route("/ready", get(readiness).with_state(hs.clone()))
        .merge(public)
        .merge(instance)
        .merge(character)
        .merge(global)
        .merge(abilities)
        .merge(zones)
        .merge(management)
        .merge(system)
        .merge(fleet_restart)
}

#[utoipa::path(get, path = "/", tag = "health",
    responses((status = 200, description = "Service info"))
)]
pub async fn root() -> Json<serde_json::Value> {
    Json(serde_json::json!({
        "service": "rows",
        "status": "ok"
    }))
}

#[utoipa::path(get, path = "/health", tag = "health",
    responses((status = 200, description = "Health check", body = HealthResponse))
)]
pub async fn health(State(hs): State<HandlerState>) -> Json<HealthResponse> {
    // Authoritative version from the deploy_state SNAPSHOT (refreshed by jobs::deploy_state_refresh
    // every 30s). /health is the liveness-probe path (timeoutSeconds: 3) and MUST stay DB-free —
    // a synchronous read here would turn a Postgres latency spike into a kubelet restart storm.
    // Degrades to the in-memory ReportBuild value when the snapshot is empty (table dark / no row);
    // `deploy_healthy:true` is the degrade default.
    let deploy = hs.app.deploy_state_cache.read().unwrap().clone();
    let (unreal_version, pending_version, deploy_healthy, failing_version) = match deploy {
        Some(ds) => {
            let healthy = ds.health != "unhealthy";
            let failing = (!healthy).then(|| ds.target_version.clone());
            if ds.rolled {
                (Some(ds.target_version), None, healthy, failing)
            } else {
                // Update pending: the served version isn't in deploy_state (single row), so fall
                // back to the in-memory GameServer-reported value for the served build.
                let served = hs.app.server_build_version.read().unwrap().clone();
                (served, Some(ds.target_version), healthy, failing)
            }
        }
        None => (
            hs.app.server_build_version.read().unwrap().clone(),
            None,
            true,
            None,
        ),
    };

    Json(HealthResponse {
        status: "healthy",
        service: "rows",
        version: env!("CARGO_PKG_VERSION"),
        uptime_seconds: hs.app.started_at.elapsed().as_secs(),
        active_sessions: hs.app.sessions.len(),
        active_instances: hs.app.zone_servers.len(),
        unreal_version,
        pending_version,
        deploy_healthy,
        failing_version,
    })
}

/// When the pod is draining, report NotReady immediately so the Service deregisters it
/// before shutdown — no new traffic to a dying pod. Returns `None` when not draining.
fn drain_gate(draining: &std::sync::atomic::AtomicBool) -> Option<Response> {
    if draining.load(std::sync::atomic::Ordering::SeqCst) {
        let body = serde_json::json!({ "status": "draining", "service": "rows" });
        Some((StatusCode::SERVICE_UNAVAILABLE, Json(body)).into_response())
    } else {
        None
    }
}

/// Probes the DB pool; MQ/Agones are optional so they don't gate readiness. 503 when DB is down.
#[utoipa::path(get, path = "/ready", tag = "health",
    responses(
        (status = 200, description = "Ready — DB reachable"),
        (status = 503, description = "Draining or DB unreachable"),
    )
)]
pub(crate) async fn readiness(State(hs): State<HandlerState>) -> axum::response::Response {
    if let Some(resp) = drain_gate(&hs.app.draining) {
        return resp;
    }
    let db_ok = sqlx::query("SELECT 1").execute(&hs.app.db).await.is_ok();
    let mq_ok = hs.app.mq_connected();
    let agones_ok = hs.app.agones.is_some();

    let all_ok = db_ok;
    let status = if all_ok { "ready" } else { "degraded" };
    let http_status = if all_ok {
        axum::http::StatusCode::OK
    } else {
        axum::http::StatusCode::SERVICE_UNAVAILABLE
    };

    let body = serde_json::json!({
        "status": status,
        "service": "rows",
        "database": db_ok,
        "rabbitmq": mq_ok,
        "agones": agones_ok,
        "sessions_cached": hs.app.sessions.len(),
        "zones_tracked": hs.app.zone_servers.len(),
        "spinup_locks": hs.app.zone_spinup_locks.len(),
    });

    (http_status, Json(body)).into_response()
}

#[cfg(test)]
mod drain_tests {
    use super::*;
    use std::sync::atomic::AtomicBool;

    #[test]
    fn drain_gate_blocks_when_draining() {
        let draining = AtomicBool::new(true);
        let resp = drain_gate(&draining);
        assert!(resp.is_some());
        assert_eq!(resp.unwrap().status(), StatusCode::SERVICE_UNAVAILABLE);
    }

    #[test]
    fn drain_gate_passes_when_not_draining() {
        let draining = AtomicBool::new(false);
        assert!(drain_gate(&draining).is_none());
    }
}

#[cfg(test)]
mod allowlist_tests {
    const ROUTING: &str = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../apps/kube/rows/tenants/base/routing.yaml"
    ));
    const ROUTE_SOURCES: &[&str] = &[
        include_str!("mod.rs"),
        include_str!("abilities.rs"),
        include_str!("auth.rs"),
        include_str!("characters.rs"),
        include_str!("global_data.rs"),
        include_str!("instances.rs"),
        include_str!("management.rs"),
        include_str!("system.rs"),
        include_str!("zones.rs"),
        include_str!("../ws.rs"),
    ];
    const OPERATOR_PREFIXES: &[&str] = &[
        "/api/System/",
        "/api/Instance/",
        "/api/Abilities/",
        "/api/Zones/",
        "/api/GlobalData/",
        "/fleet-restart/",
    ];

    #[derive(Debug)]
    struct Rule {
        prefix: bool,
        path: String,
    }

    fn allowlist(yaml: &str) -> Vec<Rule> {
        let mut prefix = false;
        let mut rules = Vec::new();
        for line in yaml.lines().map(str::trim) {
            if let Some(t) = line.strip_prefix("type:") {
                prefix = t.trim() == "PathPrefix";
            } else if let Some(v) = line.strip_prefix("value:") {
                rules.push(Rule {
                    prefix,
                    path: v.trim().to_string(),
                });
            }
        }
        rules
    }

    /// The first string literal after each `.route(` in the files that build the router.
    fn served_routes() -> Vec<String> {
        ROUTE_SOURCES
            .iter()
            .flat_map(|src| {
                src.match_indices(".route(")
                    .filter_map(|(i, _)| src[i..].split('"').nth(1))
                    .map(str::to_string)
            })
            .collect()
    }

    /// String prefixes over-approximate gateway segment matching, so a doubt counts as exposed.
    fn operator_exposed(rule: &Rule) -> bool {
        if rule.path == "/api/Users" || (rule.prefix && "/api/Users".starts_with(&rule.path)) {
            return true;
        }
        if !rule.prefix && rule.path == "/api/System/Status" {
            return false;
        }
        OPERATOR_PREFIXES
            .iter()
            .any(|p| rule.path.starts_with(p) || (rule.prefix && p.starts_with(&rule.path)))
    }

    fn violations(yaml: &str, served: &[String]) -> Vec<String> {
        let mut out = Vec::new();
        for rule in allowlist(yaml) {
            let routed = if rule.prefix {
                served.iter().any(|r| r.starts_with(&rule.path))
            } else {
                served.contains(&rule.path)
            };
            if !routed {
                out.push(format!("{} is not served by rows", rule.path));
            }
            if operator_exposed(&rule) {
                out.push(format!("{} exposes an operator route", rule.path));
            }
        }
        out
    }

    #[test]
    fn public_allowlist_is_served_and_player_only() {
        let rules = allowlist(ROUTING);
        assert!(rules.len() > 10, "routing.yaml parsed to {rules:?}");
        let served = served_routes();
        assert!(served.iter().any(|r| r == "/api/Zones/AddZone"));
        assert!(served.iter().any(|r| r == "/ws"));
        let bad = violations(ROUTING, &served);
        assert!(bad.is_empty(), "{bad:#?}");
    }

    #[test]
    fn checker_catches_unserved_and_operator_paths() {
        let served = served_routes();
        let yaml = |kind: &str, path: &str| format!("type: {kind}\nvalue: {path}\n");
        for (kind, path) in [
            ("Exact", "/api/Zones/AddZone"),
            ("Exact", "/api/Zones/x"),
            ("Exact", "/api/System/FleetStatus"),
            ("Exact", "/api/Instance/GetZoneInstance"),
            ("Exact", "/fleet-restart/status"),
            ("Exact", "/api/Users"),
            ("PathPrefix", "/api"),
            ("PathPrefix", "/api/Users"),
            ("PathPrefix", "/kbve.rows.v1.PublicApiService"),
        ] {
            assert!(
                !violations(&yaml(kind, path), &served).is_empty(),
                "{kind} {path} passed"
            );
        }
        assert!(violations(&yaml("Exact", "/api/System/Status"), &served).is_empty());
        assert!(violations(&yaml("Exact", "/api/Users/Logout"), &served).is_empty());
    }
}
