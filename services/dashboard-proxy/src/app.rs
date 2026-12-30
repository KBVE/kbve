use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::{
    Json, Router,
    body::Body,
    extract::{Request, State},
    http::{HeaderMap, HeaderName, HeaderValue, Method, StatusCode, header, request::Parts},
    response::{IntoResponse, Response},
    routing::{any, get, post},
};
use jedi::state::sidecar::ClickHouseConfig;
use serde_json::{Value, json};
use tracing::{info, warn};
use uuid::Uuid;

use crate::auth::{Caller, Gate};
use crate::forward::{Upstream, forward};
use crate::ghosts::{Busy, End, Ending, Ghosts, Host, Look};
use crate::machines::{Ask, Refused, cap_of};
use crate::policy::{self, Need, Refusal, Svc, is_read, need};
use crate::reads;
use crate::reel;
use crate::sessions::{Call, Full, Sessions, call, is_id};

/// ROWS serves its OpenAPI document on a port of its own, kept off the gateway.
pub struct Tenant {
    pub api: Upstream,
    pub docs: Option<Upstream>,
}

const ROWS_SPEC: &str = "api-docs/openapi.json";

pub struct AppState {
    pub gate: Gate,
    pub upstreams: HashMap<Svc, Upstream>,
    pub chuckrpg: HashMap<String, Tenant>,
    pub clickhouse: Option<ClickHouseConfig>,
    pub prometheus: Option<crate::cluster::Prometheus>,
    pub accounts: Accounts,
    pub vibeshine_health: crate::health::Health,
    /// Vibeshine's WebRTC signalling, on its own token and with no overall
    /// timeout: the ICE stream is long-lived SSE.
    pub vibeshine_webrtc: Upstream,
    /// The same, waiting out a host slower than the caller is kept for.
    pub vibeshine_open: Upstream,
    pub vibeshine_open_wait: Duration,
    /// The longest an open may take in all, body included.
    pub vibeshine_open_deadline: Duration,
    pub vibeshine_reach: crate::reach::Reach,
    pub vibeshine_sessions: Sessions,
    pub vibeshine_ghosts: Arc<Ghosts>,
    pub vibeshine_machine: crate::machines::Vibeshine,
    pub reel: Option<crate::reel::Reel>,
    pub schedules: Option<crate::schedules::Schedules>,
}

/// The caller's wallet account, for firecracker-net billing. Asked of
/// PostgREST with the caller's own session, so this pod needs no database
/// login and cannot name anyone else's account.
pub struct Accounts {
    rpc: String,
    anon_key: String,
    client: reqwest::Client,
    known: Mutex<HashMap<String, Uuid>>,
}

impl Accounts {
    pub fn new(supabase_url: &str, anon_key: String, client: reqwest::Client) -> Self {
        Self {
            rpc: format!(
                "{}/rest/v1/rpc/proxy_wallet_get_balance",
                supabase_url.trim_end_matches('/')
            ),
            anon_key,
            client,
            known: Mutex::default(),
        }
    }

    pub async fn of(&self, caller: &Caller) -> Option<Uuid> {
        if let Some(id) = self.known.lock().ok()?.get(&caller.info.user_id) {
            return Some(*id);
        }
        let resp = self
            .client
            .post(&self.rpc)
            .header("apikey", &self.anon_key)
            .bearer_auth(&caller.token)
            .header("content-type", "application/json")
            .body("{}")
            .send()
            .await
            .inspect_err(|e| warn!(error = %e, "account lookup failed"))
            .ok()?;
        if !resp.status().is_success() {
            warn!(status = %resp.status(), "account lookup refused");
            return None;
        }
        let body: Value = resp.json().await.ok()?;
        let row = body.as_array().and_then(|a| a.first()).unwrap_or(&body);
        let id: Uuid = row.get("account_id")?.as_str()?.parse().ok()?;
        if let Ok(mut known) = self.known.lock() {
            known.insert(caller.info.user_id.clone(), id);
        }
        Some(id)
    }
}

pub fn router(state: Arc<AppState>) -> Router {
    Router::new()
        .route("/health", get(|| async { "ok" }))
        .route("/metrics", get(metrics))
        .nest("/dashboard/clickhouse/v1", clickhouse_reads())
        .nest("/dashboard/cluster/v1", cluster_reads())
        .route("/dashboard/ci/schedules/list", post(crate::schedules::list))
        .route("/dashboard/ci/schedules/run", post(crate::schedules::run))
        .route("/dashboard/ci/runners/list", post(crate::runners::list))
        .route("/dashboard/{svc}/proxy", any(proxy))
        .route("/dashboard/{svc}/proxy/", any(proxy))
        .route("/dashboard/{svc}/proxy/{*rest}", any(proxy))
        .route("/fc/{*rest}", any(fc))
        .route("/api/v1/fc/{*rest}", any(fc_api))
        .route("/api/v1/vibeshine/status", get(vibeshine_status))
        .route("/api/v1/vibeshine/webrtc/{*rest}", any(vibeshine_webrtc))
        .route("/api/v1/reel/media-token", get(reel::issue_media_token))
        .route("/api/v1/reel/torrents", post(reel::add).get(reel::pass))
        .route("/api/v1/reel/{*rest}", any(reel::pass))
        .with_state(state)
}

/// kbve.clickhouse.v1, one POST route per read.
fn clickhouse_reads() -> Router<Arc<AppState>> {
    Router::new()
        .route("/errors", post(reads::error_groups))
        .route("/logs", post(reads::recent_logs))
        .route("/stats", post(reads::log_stats))
        .route("/volume", post(reads::log_volume))
        .route("/alerts/recent", post(reads::alerts_recent))
        .route("/alerts/firing", post(reads::alerts_firing))
        .route("/alerts/severity", post(reads::alerts_severity))
        .route("/alerts/top", post(reads::alerts_top))
        .route("/rows/requests", post(reads::rows_requests))
        .route("/rows/status", post(reads::rows_status))
        .route("/rows/endpoints", post(reads::rows_endpoints))
        .route("/rows/errors", post(reads::rows_errors))
        .route("/factorio/current", post(reads::factorio_current))
        .route("/factorio/snapshots", post(reads::factorio_snapshots))
        .route("/factorio/players", post(reads::factorio_players))
        .route("/factorio/chat", post(reads::factorio_chat))
        .route("/factorio/rotations", post(reads::factorio_rotations))
        .route("/advisor", post(reads::advisor))
}

/// kbve.platform.v1 cluster reads.
fn cluster_reads() -> Router<Arc<AppState>> {
    Router::new()
        .route("/overview", post(crate::cluster::overview))
        .route("/namespace", post(crate::cluster::namespace))
        .route("/workload", post(crate::cluster::workload))
        .route("/deployments", post(crate::deployments::deployments))
}

fn status(code: StatusCode, error: &str) -> Response {
    (code, Json(json!({"error": error}))).into_response()
}

/// The svc slug and the raw path after `/proxy/`, read from the URI rather than
/// from axum's decoded captures so the policy sees exactly what is forwarded.
fn split(path: &str) -> Option<(Svc, &str)> {
    let after = path.strip_prefix("/dashboard/")?;
    let (slug, tail) = after.split_once("/proxy")?;
    let rest = match tail {
        "" => "",
        t => t.strip_prefix('/')?,
    };
    Some((Svc::from_slug(slug)?, rest))
}

async fn proxy(State(state): State<Arc<AppState>>, req: Request<Body>) -> Response {
    let (parts, body) = req.into_parts();
    let Some((svc, rest)) = split(parts.uri.path()) else {
        return status(StatusCode::NOT_FOUND, "Not found");
    };
    let slug = svc.slug();
    let required = match need(svc, &parts.method, rest) {
        Ok(n) => n,
        Err(Refusal::BadPath) => return status(StatusCode::BAD_REQUEST, "Invalid path"),
        Err(Refusal::NotFound) => return status(StatusCode::NOT_FOUND, "Not found"),
        Err(Refusal::Method) => {
            return status(StatusCode::METHOD_NOT_ALLOWED, "Method not allowed");
        }
    };
    let caller = match state.gate.check(&parts.headers, required, slug).await {
        Ok(c) => c,
        Err(denied) => return denied.into_response(),
    };
    if svc == Svc::Vibeshine {
        let ask = Ask::Api {
            write: required == Need::Manage,
        };
        if let Err(r) = state.vibeshine_machine.allow(&caller, ask, slug) {
            return r.into_response();
        }
    }

    let write = (required == Need::Manage && !is_read(&parts.method))
        .then(|| (parts.method.clone(), rest.to_string()));
    let resp = match svc {
        Svc::ChuckRpg => {
            let (tenant, tail) = rest.split_once('/').unwrap_or((rest, ""));
            let Some(t) = state.chuckrpg.get(tenant) else {
                return status(StatusCode::NOT_FOUND, "Unknown ROWS tenant");
            };
            let up = match t.docs.as_ref() {
                Some(docs) if tail == ROWS_SPEC => docs,
                _ => &t.api,
            };
            forward(
                slug,
                up,
                Some(&caller),
                parts.method,
                tail,
                parts.uri.query(),
                parts.headers,
                body,
                Vec::new(),
            )
            .await
        }
        _ => {
            let Some(up) = state.upstreams.get(&svc) else {
                return status(
                    StatusCode::SERVICE_UNAVAILABLE,
                    &format!("{slug} proxy not configured"),
                );
            };
            let extra = if svc == Svc::FirecrackerNet {
                account_header(state.accounts.of(&caller).await)
            } else {
                Vec::new()
            };
            forward(
                slug,
                up,
                Some(&caller),
                parts.method,
                rest,
                parts.uri.query(),
                parts.headers,
                body,
                extra,
            )
            .await
        }
    };
    if let Some((method, path)) = write {
        let status = resp.status().as_u16();
        info!(svc = slug, user_id = %caller.info.user_id, %method, path, status, "dashboard write");
    }
    resp
}

fn account_header(id: Option<Uuid>) -> Vec<(HeaderName, HeaderValue)> {
    id.and_then(|id| HeaderValue::from_str(&id.to_string()).ok())
        .map(|v| vec![(HeaderName::from_static("x-kbve-account-id"), v)])
        .unwrap_or_default()
}

/// A firecracker-ctl-net endpoint by name: staff need DASHBOARD_MANAGE, and
/// `/fc/public/` is anonymous, ctl-net refusing any endpoint not deployed public.
async fn fc(State(state): State<Arc<AppState>>, req: Request<Body>) -> Response {
    let (parts, body) = req.into_parts();
    let rest = parts.uri.path().strip_prefix("/fc/").unwrap_or_default();
    let (public, path) = match policy::fc(rest) {
        Ok(p) => p,
        Err(why) => return status(StatusCode::BAD_REQUEST, why),
    };
    let slug = Svc::FirecrackerNet.slug();
    let caller = if public {
        None
    } else {
        match state.gate.check(&parts.headers, Need::Manage, slug).await {
            Ok(c) => Some(c),
            Err(denied) => return denied.into_response(),
        }
    };
    let Some(up) = state.upstreams.get(&Svc::FirecrackerNet) else {
        return status(
            StatusCode::SERVICE_UNAVAILABLE,
            "firecracker-net proxy not configured",
        );
    };
    forward(
        slug,
        up,
        caller.as_ref(),
        parts.method,
        &path,
        parts.uri.query(),
        parts.headers,
        body,
        Vec::new(),
    )
    .await
}

/// `/api/v1/fc/<rest>` to ctl-net's `/fc/<rest>`, billed to the caller.
async fn fc_api(State(state): State<Arc<AppState>>, req: Request<Body>) -> Response {
    let (parts, body) = req.into_parts();
    let rest = parts
        .uri
        .path()
        .strip_prefix("/api/v1/fc/")
        .unwrap_or_default();
    if !policy::clean(rest) {
        return status(StatusCode::BAD_REQUEST, "Invalid path");
    }
    let slug = Svc::FirecrackerNet.slug();
    let caller = match state.gate.check(&parts.headers, Need::Manage, slug).await {
        Ok(c) => c,
        Err(denied) => return denied.into_response(),
    };
    let Some(up) = state.upstreams.get(&Svc::FirecrackerNet) else {
        return status(
            StatusCode::SERVICE_UNAVAILABLE,
            "firecracker-net proxy not configured",
        );
    };
    let extra = account_header(state.accounts.of(&caller).await);
    forward(
        slug,
        up,
        Some(&caller),
        parts.method,
        &format!("fc/{rest}"),
        parts.uri.query(),
        parts.headers,
        body,
        extra,
    )
    .await
}

/// Within which the player is told, though the host is still being asked.
const STATUS_WAIT: Duration = Duration::from_secs(5);

/// Open to the cluster; the gateway routes nothing here.
async fn metrics(State(state): State<Arc<AppState>>) -> Response {
    (
        [(header::CONTENT_TYPE, "text/plain; version=0.0.4")],
        state.vibeshine_health.gauges(),
    )
        .into_response()
}

async fn vibeshine_status(State(state): State<Arc<AppState>>, headers: HeaderMap) -> Response {
    let slug = Svc::Vibeshine.slug();
    let caller = match state.gate.check(&headers, Need::View, slug).await {
        Ok(c) => c,
        Err(denied) => return denied.into_response(),
    };
    if let Err(r) = state.vibeshine_machine.allow(&caller, Ask::Status, slug) {
        return r.into_response();
    }
    match state.vibeshine_health.now(STATUS_WAIT).await {
        Some(probe) => Json(probe).into_response(),
        None => status(StatusCode::SERVICE_UNAVAILABLE, "Vibeshine is not watched"),
    }
}

async fn vibeshine_webrtc(State(state): State<Arc<AppState>>, req: Request<Body>) -> Response {
    let (parts, body) = req.into_parts();
    let rest = parts
        .uri
        .path()
        .strip_prefix("/api/v1/vibeshine/webrtc/")
        .unwrap_or_default();
    if !policy::clean(rest) {
        return status(StatusCode::BAD_REQUEST, "Invalid path");
    }
    let Some(asked) = call(&parts.method, rest) else {
        return status(StatusCode::NOT_FOUND, "Not found");
    };
    let slug = "vibeshine-webrtc";
    let caller = match state.gate.check(&parts.headers, Need::View, slug).await {
        Ok(c) => c,
        Err(denied) => return denied.into_response(),
    };
    let by_name_call = matches!(asked, Call::Look(_))
        || (matches!(asked, Call::End(_)) && forced(parts.uri.query()));
    let mut viewless = false;
    let caps = match state
        .vibeshine_machine
        .allow(&caller, Ask::Webrtc { by_name: false }, slug)
    {
        Ok(c) => c,
        Err(Refused::Forbidden) if by_name_call => {
            match state
                .vibeshine_machine
                .allow(&caller, Ask::Webrtc { by_name: true }, slug)
            {
                Ok(c) => {
                    viewless = true;
                    c
                }
                Err(r) => return r.into_response(),
            }
        }
        Err(r) => return r.into_response(),
    };
    let user = caller.info.user_id.as_str();
    if let Call::Look(id) | Call::Signal(id) | Call::End(id) = asked {
        let owner = state.vibeshine_sessions.owner(id);
        let refused = match owner.as_deref() {
            Some(o) if o == user => None,
            Some(_) => Some("This stream was opened by someone else"),
            // From before a restart, or never recorded: only staff, by name.
            None => Some("This stream's owner is not known; staff can end it"),
        };
        if viewless && refused.is_none() {
            return status(StatusCode::FORBIDDEN, "Not allowed on this machine");
        }
        if let Some(why) = refused {
            // Never a Signal: staff must not read or write another's SDP.
            if !by_name_call {
                warn!(
                    session = id,
                    user_id = user,
                    ?owner,
                    path = rest,
                    "another's stream left alone"
                );
                return status(StatusCode::FORBIDDEN, why);
            }
            let by_name = Ask::Webrtc { by_name: true };
            if let Err(r) = state.vibeshine_machine.allow(&caller, by_name, slug) {
                return r.into_response();
            }
            info!(
                user_id = user,
                session = id,
                owner = owner.as_deref().unwrap_or("unknown"),
                by_staff = if matches!(asked, Call::End(_)) {
                    "end"
                } else {
                    "look"
                },
                "staff reached another's stream"
            );
        }
    }
    let body = match read_in_time(body).await {
        Ok(body) => body,
        Err((code, why)) => return status(code, why),
    };
    if asked == Call::Open {
        // The stream carries input straight to the host, past this proxy.
        if caps & jedi::machine_access::cap::CONTROL == 0 {
            return status(StatusCode::FORBIDDEN, "Not allowed on this machine");
        }
        return open(state, caller, parts, body).await;
    }
    let staff = asked == Call::List && caps & cap_of(Ask::Webrtc { by_name: true }) != 0;
    let offer = match asked {
        Call::Signal(id) if rest.ends_with("/offer") => match state.vibeshine_ghosts.offering(id) {
            Ok(offer) => offer,
            Err(Ending) => {
                return status(StatusCode::GONE, "This stream waited too long to start");
            }
        },
        _ => None,
    };
    let path = format!("api/webrtc/{rest}");
    let forwarding = forward(
        slug,
        &state.vibeshine_webrtc,
        Some(&caller),
        parts.method,
        &path,
        parts.uri.query(),
        parts.headers,
        body,
        Vec::new(),
    );
    let resp = if offer.is_some() {
        match tokio::time::timeout(OFFER_HOLD, forwarding).await {
            Ok(resp) => resp,
            Err(_) => {
                return status(
                    StatusCode::GATEWAY_TIMEOUT,
                    "vibeshine-webrtc upstream timed out",
                );
            }
        }
    } else {
        forwarding.await
    };
    drop(offer);
    match asked {
        Call::List if !staff => return listed(&state.vibeshine_sessions, user, resp).await,
        Call::End(id) if resp.status().is_success() => {
            // Apart from the caller, who may leave once the host has ended it.
            let settling = tokio::spawn(settle_end(
                state.clone(),
                id.to_string(),
                user.to_string(),
                resp,
            ));
            return settling.await.unwrap_or_else(|_| {
                status(StatusCode::BAD_GATEWAY, "vibeshine-webrtc reply unreadable")
            });
        }
        _ => {}
    }
    with_public_candidates(&state.vibeshine_reach, rest, resp).await
}

async fn settle_end(state: Arc<AppState>, id: String, user: String, resp: Response) -> Response {
    let (ended, resp) = ended(resp).await;
    // The DELETE's "not found" is also said of a live session, so only the
    // host's GET can say it is gone.
    let ended = ended || VibeshineHost(state.clone()).look(&id).await == Look::Gone;
    if ended {
        info!(session = id, user_id = user, "vibeshine stream ended");
        state.vibeshine_sessions.closed(&id);
        state.vibeshine_ghosts.forget(&id);
    }
    resp
}

/// Only `"status": true` is an end: the host answers a 200 without it for a
/// session it did not end.
async fn ended(resp: Response) -> (bool, Response) {
    let (parts, body) = resp.into_parts();
    let read = tokio::time::timeout(ASK, axum::body::to_bytes(body, 1024 * 1024));
    let Ok(Ok(bytes)) = read.await else {
        return (
            false,
            status(StatusCode::BAD_GATEWAY, "vibeshine-webrtc reply unreadable"),
        );
    };
    let ended = serde_json::from_slice::<Value>(&bytes).is_ok_and(|r| r["status"] == true);
    (ended, Response::from_parts(parts, Body::from(bytes)))
}

/// Asked for by name, so a page that clears the host as it connects never ends
/// everyone's stream just because staff opened it.
fn forced(query: Option<&str>) -> bool {
    query.is_some_and(|q| q.split('&').any(|kv| kv == "force=1"))
}

/// Read whole before an open or offer holds anything, so a stalled or
/// trickled body cannot keep a stream from being reaped.
const BODY_WAIT: Duration = Duration::from_secs(10);
const MAX_SIGNAL_BODY: usize = 256 * 1024;
/// The longest an offer keeps its stream from being reaped.
const OFFER_HOLD: Duration = Duration::from_secs(30);

pub(crate) async fn read_in_time(body: Body) -> Result<Body, (StatusCode, &'static str)> {
    match tokio::time::timeout(BODY_WAIT, axum::body::to_bytes(body, MAX_SIGNAL_BODY)).await {
        Ok(Ok(bytes)) => Ok(Body::from(bytes)),
        Ok(Err(_)) => Err((StatusCode::PAYLOAD_TOO_LARGE, "Request body too large")),
        Err(_) => Err((StatusCode::REQUEST_TIMEOUT, "Request body too slow")),
    }
}

/// Runs to the end even if the caller goes or is told it timed out: the host
/// may open the stream either way, and only its reply names it.
async fn open(state: Arc<AppState>, caller: Caller, parts: Parts, body: Body) -> Response {
    let permit = match admit(&state, &caller.info.user_id) {
        Ok(permit) => permit,
        Err((code, why)) => return status(code, why),
    };
    let wait = state.vibeshine_open_wait;
    let opening = tokio::spawn(async move {
        let _permit = permit;
        let read = async {
            let resp = forward(
                "vibeshine-webrtc",
                &state.vibeshine_open,
                Some(&caller),
                parts.method,
                "api/webrtc/sessions",
                parts.uri.query(),
                parts.headers,
                body,
                Vec::new(),
            )
            .await;
            let (parts, body) = resp.into_parts();
            let bytes = axum::body::to_bytes(body, 1024 * 1024)
                .await
                .unwrap_or_default();
            Response::from_parts(parts, Body::from(bytes))
        };
        match tokio::time::timeout(state.vibeshine_open_deadline, read).await {
            Ok(resp) => opened(&state, &caller.info.user_id, resp).await,
            Err(_) => {
                warn!(
                    user_id = caller.info.user_id,
                    "vibeshine stream open outran its deadline"
                );
                status(
                    StatusCode::GATEWAY_TIMEOUT,
                    "vibeshine-webrtc upstream timed out",
                )
            }
        }
    });
    match tokio::time::timeout(wait, opening).await {
        Ok(Ok(resp)) => resp,
        Ok(Err(e)) => {
            warn!(error = %e, "vibeshine stream open failed");
            status(StatusCode::INTERNAL_SERVER_ERROR, "Stream open failed")
        }
        Err(_) => status(
            StatusCode::GATEWAY_TIMEOUT,
            "vibeshine-webrtc upstream timed out",
        ),
    }
}

/// The permit is taken before the count is read, so two opens racing for the
/// last slot cannot both pass.
pub(crate) fn admit(
    state: &AppState,
    user: &str,
) -> Result<crate::ghosts::Opening, (StatusCode, &'static str)> {
    let permit = match state.vibeshine_ghosts.opening(user) {
        Ok(permit) => permit,
        Err(Busy::User) => return Err((StatusCode::TOO_MANY_REQUESTS, "Too many streams opening")),
        Err(Busy::All) => {
            return Err((
                StatusCode::SERVICE_UNAVAILABLE,
                "Too many streams are opening",
            ));
        }
    };
    let others = state.vibeshine_ghosts.opening_for(user) - 1;
    if state.vibeshine_sessions.full(user, others) {
        return Err((StatusCode::TOO_MANY_REQUESTS, "Too many streams open"));
    }
    Ok(permit)
}

const ASK: Duration = Duration::from_secs(10);

pub struct VibeshineHost(pub Arc<AppState>);

impl VibeshineHost {
    async fn ask(&self, method: Method, id: &str) -> Option<(StatusCode, Value)> {
        let asked = async {
            let resp = forward(
                "vibeshine-webrtc",
                &self.0.vibeshine_webrtc,
                None,
                method,
                &format!("api/webrtc/sessions/{id}"),
                None,
                HeaderMap::new(),
                Body::empty(),
                Vec::new(),
            )
            .await;
            let code = resp.status();
            let bytes = axum::body::to_bytes(resp.into_body(), 1024 * 1024)
                .await
                .ok()?;
            Some((code, serde_json::from_slice(&bytes).unwrap_or_default()))
        };
        tokio::time::timeout(ASK, asked).await.ok().flatten()
    }
}

impl Host for VibeshineHost {
    async fn look(&self, id: &str) -> Look {
        match self.ask(Method::GET, id).await {
            Some((code, reply)) if code.is_success() => {
                match reply["session"]["has_remote_offer"].as_bool() {
                    Some(true) => Look::Offered,
                    Some(false) => Look::Waiting,
                    None => Look::Unknown,
                }
            }
            // confighttp.cpp getWebRTCSession, 2.18.9.
            Some((StatusCode::BAD_REQUEST, reply)) if reply["error"] == "Session not found" => {
                Look::Gone
            }
            _ => Look::Unknown,
        }
    }

    async fn end(&self, id: &str) -> End {
        match self.ask(Method::DELETE, id).await {
            Some((code, reply)) if code.is_success() && reply["status"] == true => {
                self.0.vibeshine_sessions.closed(id);
                End::Ended
            }
            // A 200 without a status is the host's "not found", which it also
            // says of a live session while it is busy.
            Some((code, _)) if code.is_success() || code.is_client_error() => End::Refused,
            _ => End::Unclear,
        }
    }

    fn gone(&self, id: &str) {
        self.0.vibeshine_sessions.closed(id);
    }
}

/// Everyone's settings, which a viewer joining must match, but only the
/// caller's own ids.
async fn listed(sessions: &Sessions, user: &str, resp: Response) -> Response {
    if !resp.status().is_success() {
        return resp;
    }
    let (mut parts, body) = resp.into_parts();
    let Ok(bytes) = axum::body::to_bytes(body, 1024 * 1024).await else {
        return status(StatusCode::BAD_GATEWAY, "vibeshine-webrtc reply unreadable");
    };
    let Ok(mut reply) = serde_json::from_slice::<Value>(&bytes) else {
        return status(StatusCode::BAD_GATEWAY, "vibeshine-webrtc reply unreadable");
    };
    if let Some(list) = reply.get_mut("sessions").and_then(Value::as_array_mut) {
        for s in list.iter_mut().filter_map(Value::as_object_mut) {
            let mine = s
                .get("id")
                .and_then(Value::as_str)
                .is_some_and(|id| sessions.owner(id).as_deref() == Some(user));
            if !mine {
                s.remove("id");
            }
        }
    } else if reply.get("sessions").is_some() {
        return status(StatusCode::BAD_GATEWAY, "vibeshine-webrtc reply unreadable");
    }
    parts.headers.remove(axum::http::header::CONTENT_LENGTH);
    Response::from_parts(parts, Body::from(reply.to_string()))
}

/// A stream with no recorded owner could never be signalled, so it is ended
/// rather than left on the host.
pub(crate) async fn opened(state: &Arc<AppState>, user: &str, resp: Response) -> Response {
    if !resp.status().is_success() {
        return resp;
    }
    let (parts, body) = resp.into_parts();
    let bytes = axum::body::to_bytes(body, 1024 * 1024).await.ok();
    let reply: Value = bytes
        .as_deref()
        .and_then(|b| serde_json::from_slice(b).ok())
        .unwrap_or_default();
    let id = reply["session"]["id"].as_str().filter(|id| is_id(id));
    let refused = match (id, &bytes) {
        (Some(id), Some(bytes)) => match state.vibeshine_sessions.opened(id, user) {
            Ok(()) => match state
                .vibeshine_ghosts
                .watch(VibeshineHost(state.clone()), id, user)
            {
                Ok(()) => {
                    info!(session = id, user_id = user, "vibeshine stream opened");
                    return Response::from_parts(parts, Body::from(bytes.clone()));
                }
                Err(busy) => {
                    state.vibeshine_sessions.closed(id);
                    match busy {
                        Busy::User => {
                            status(StatusCode::TOO_MANY_REQUESTS, "Too many streams open")
                        }
                        Busy::All => {
                            status(StatusCode::SERVICE_UNAVAILABLE, "Too many streams open")
                        }
                    }
                }
            },
            Err(Full) => status(StatusCode::TOO_MANY_REQUESTS, "Too many streams open"),
        },
        _ => status(StatusCode::BAD_GATEWAY, "vibeshine-webrtc reply unreadable"),
    };
    warn!(
        user_id = user,
        session = id,
        status = %refused.status(),
        "vibeshine stream opened but not kept"
    );
    if let Some(id) = id {
        let end = forward(
            "vibeshine-webrtc",
            &state.vibeshine_webrtc,
            None,
            Method::DELETE,
            &format!("api/webrtc/sessions/{id}"),
            None,
            HeaderMap::new(),
            Body::empty(),
            Vec::new(),
        )
        .await;
        if !end.status().is_success() {
            warn!(session = id, status = %end.status(), "vibeshine stream left on the host");
        }
    }
    refused
}

async fn with_public_candidates(
    reach: &crate::reach::Reach,
    rest: &str,
    resp: Response,
) -> Response {
    if !resp.status().is_success() {
        return resp;
    }
    let stream = rest.ends_with("/ice/stream");
    if !stream && !rest.ends_with("/offer") && !rest.ends_with("/answer") {
        return resp;
    }
    let ips = reach.public_ips().await;
    if ips.is_empty() {
        return resp;
    }
    let (mut parts, body) = resp.into_parts();
    parts.headers.remove(axum::http::header::CONTENT_LENGTH);
    if stream {
        return Response::from_parts(parts, crate::reach::sse(body, ips));
    }
    let Ok(bytes) = axum::body::to_bytes(body, 1024 * 1024).await else {
        return status(StatusCode::BAD_GATEWAY, "vibeshine-webrtc reply unreadable");
    };
    let out = crate::reach::add_to_json(&bytes, &ips).unwrap_or_else(|| bytes.to_vec());
    Response::from_parts(parts, Body::from(out))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn split_reads_svc_and_raw_rest() {
        assert_eq!(
            split("/dashboard/edge/proxy/health"),
            Some((Svc::Edge, "health"))
        );
        assert_eq!(split("/dashboard/edge/proxy"), Some((Svc::Edge, "")));
        assert_eq!(split("/dashboard/edge/proxy/"), Some((Svc::Edge, "")));
        assert_eq!(
            split("/dashboard/firecracker-net/proxy/proxy/app/"),
            Some((Svc::FirecrackerNet, "proxy/app/"))
        );
        assert_eq!(split("/dashboard/edge/proxyx"), None);
        assert_eq!(split("/dashboard/kasm/proxy/x"), None);
    }
}
