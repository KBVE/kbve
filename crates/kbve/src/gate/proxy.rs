use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use axum::{
    body::Body,
    extract::{FromRequestParts, Request, State, ws::WebSocketUpgrade},
    http::{HeaderMap, HeaderName, HeaderValue, Method, StatusCode, Uri, header},
    response::{IntoResponse, Response},
};
use reqwest::Client;
use tracing::{debug, info, warn};

use super::auth::{
    Authz, Claims, GATE_SESSION_COOKIE, SB_ACCESS_TOKEN_COOKIE, SHARED_TOKEN_COOKIE, StaffGate,
    access_token_in_query, extract_token, validate_token,
};

/// Runtime configuration for the gate, normally built from env in the binary.
pub struct GateConfig {
    /// Upstream base URL, e.g. `http://127.0.0.1:5679`.
    pub upstream: String,
    /// Path prefix prepended to every upstream request, e.g.
    /// `/dashboard/grafana/proxy`. Empty for a transparent proxy. Lets the gate
    /// front an upstream that serves from a sub-path under a different host.
    pub upstream_prefix: String,
    /// Supabase HS256 JWT secret.
    pub jwt_secret: String,
    /// Authorization policy applied after JWT validation.
    pub authz: Authz,
    /// Optional `Authorization: Basic <b64>` value injected on every upstream
    /// request. Lets the upstream keep its own basic-auth lock while the
    /// browser never sees the credential.
    pub upstream_basic: Option<String>,
    /// Where to send unauthenticated browser navigations (302). When unset a
    /// bare 401/403 is returned instead. The gate appends `?redirect_to=<this
    /// URL>` so the login page can post a token back to it; only a form post from
    /// this URL's origin may sign a browser in.
    pub login_redirect: Option<String>,
    /// Domain scope for the minted `kbve_gate` session cookie, e.g. `.kbve.com`,
    /// so every subdomain behind the gate shares it. When unset the cookie is
    /// host-only.
    pub cookie_domain: Option<String>,
    /// Authoritative public origin (`https://host[:port]`) used to build the
    /// `redirect_to` bounce target, overriding `Host` + `X-Forwarded-Proto`.
    /// Required when another reverse proxy rewrites `Host` to the gate's
    /// internal service name (Kong `preserve_host: false`) or terminates TLS
    /// without forwarding the client scheme — both yield an internal
    /// `http://svc:port` target the login page rejects.
    pub external_base: Option<String>,
    /// Staff RPC gate. Required when `authz` is `IsStaff`.
    pub staff: Option<StaffGate>,
    /// PEM CA bundle trusted for the upstream TLS connection. Lets the gate
    /// speak HTTPS to an upstream signed by a private CA (e.g. argocd-server
    /// behind the cluster internal CA) without disabling verification.
    pub upstream_ca_cert_path: Option<String>,
    /// Bearer token injected as `Authorization: Bearer <token>` on every
    /// upstream request, so an upstream that authenticates by API token (e.g.
    /// ArgoCD) treats every gated request as that service account — the user
    /// never sees the upstream's own login.
    pub upstream_bearer: Option<String>,
    /// When set, the authenticated user's identity is forwarded upstream in
    /// this header (e.g. `X-WEBAUTH-USER` for a Grafana auth-proxy). The gate
    /// always overwrites any client-supplied value, so it cannot be spoofed.
    pub forward_user_header: Option<String>,
    /// Constant value for `forward_user_header`, overriding the per-user
    /// identity. Used to log every gated user in as one shared upstream account
    /// (e.g. a single elevated Grafana user) rather than provisioning per-user.
    pub forward_user_value: Option<String>,
    /// Local JWT verifier accepting BOTH the legacy HS256 secret and ES256 keys
    /// from GoTrue's JWKS (the HS256->ES256 transition). When `None` the gate
    /// falls back to HS256-only via `validate_token`.
    pub verifier: Option<jedi::jwks::JwtVerifier>,
    /// Windmill session bridge: provisions a Windmill user for the authed email
    /// and injects a per-user impersonation token upstream. Requires the JWT to
    /// carry an email claim.
    pub windmill: Option<super::windmill::WindmillBridge>,
}

pub struct GateState {
    cfg: GateConfig,
    client: Client,
}

impl GateState {
    pub fn new(cfg: GateConfig) -> Self {
        let mut builder = Client::builder()
            .connect_timeout(std::time::Duration::from_secs(10))
            .pool_idle_timeout(std::time::Duration::from_secs(90));
        if let Some(path) = &cfg.upstream_ca_cert_path {
            match std::fs::read(path).and_then(|pem| {
                reqwest::Certificate::from_pem(&pem)
                    .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))
            }) {
                Ok(cert) => builder = builder.add_root_certificate(cert),
                Err(e) => warn!(%path, "gate upstream CA load failed: {e}"),
            }
        }
        let client = builder.build().unwrap_or_else(|_| Client::new());
        Self { cfg, client }
    }

    pub fn into_router(self) -> axum::Router {
        axum::Router::new()
            .route("/healthz", axum::routing::get(|| async { "ok" }))
            .fallback(gate_handler)
            .with_state(Arc::new(self))
    }
}

/// RFC 6455 upgrade detection.
fn is_websocket_upgrade(headers: &HeaderMap) -> bool {
    fn contains(headers: &HeaderMap, name: &str, needle: &str) -> bool {
        headers
            .get(name)
            .and_then(|v| v.to_str().ok())
            .map(|v| v.split(',').any(|t| t.trim().eq_ignore_ascii_case(needle)))
            .unwrap_or(false)
    }
    contains(headers, "connection", "upgrade") && contains(headers, "upgrade", "websocket")
}

/// True for top-level browser navigations — used to decide redirect vs 401.
fn is_navigation(headers: &HeaderMap) -> bool {
    headers
        .get("sec-fetch-mode")
        .and_then(|v| v.to_str().ok())
        .map(|m| m.eq_ignore_ascii_case("navigate"))
        .unwrap_or(false)
        || headers
            .get(header::ACCEPT)
            .and_then(|v| v.to_str().ok())
            .map(|a| a.contains("text/html"))
            .unwrap_or(false)
}

/// 302 to `location`, optionally planting a `Set-Cookie`.
fn redirect(location: &str, set_cookie: Option<&str>) -> Response {
    let mut builder = Response::builder()
        .status(StatusCode::FOUND)
        .header(header::LOCATION, location);
    if let Some(c) = set_cookie {
        builder = builder.header(header::SET_COOKIE, c);
    }
    builder
        .body(Body::empty())
        .unwrap_or_else(|_| {
            Response::builder()
                .status(StatusCode::INTERNAL_SERVER_ERROR)
                .body(Body::empty())
                .unwrap()
        })
        .into_response()
}

/// Reconstruct the externally-visible URL from proxy headers, used as the
/// `redirect_to` target so the login page can return the browser exactly here —
/// query included, so a deep link (`/project/default/sql?schema=public`) survives
/// the round trip. Any `access_token` is dropped: the login page appends its own,
/// and a stale one must never be echoed back into a redirect.
/// `base` wins over the headers when set — see [`GateConfig::external_base`].
fn external_url(base: Option<&str>, headers: &HeaderMap, uri: &Uri) -> String {
    let mut out = match base {
        Some(base) => format!("{}{}", base.trim_end_matches('/'), uri.path()),
        None => {
            let host = headers
                .get(header::HOST)
                .and_then(|v| v.to_str().ok())
                .unwrap_or("");
            let scheme = headers
                .get("x-forwarded-proto")
                .and_then(|v| v.to_str().ok())
                .unwrap_or("https");
            format!("{scheme}://{host}{}", uri.path())
        }
    };
    if let Some(query) = uri.query() {
        let cleaned = strip_access_token(query);
        if !cleaned.is_empty() {
            out.push('?');
            out.push_str(&cleaned);
        }
    }
    out
}

/// True when the login page will accept this URL as a `redirect_to` target: https
/// on a real hostname. A gate whose `Host` has been rewritten to an internal
/// service name (`studio-gate:5678`) or whose scheme arrives as plain http fails
/// here, and every login bounce silently strands the user on the login origin.
fn is_bounceable(url: &str) -> bool {
    match url::Url::parse(url) {
        Ok(u) => {
            u.scheme() == "https"
                && u.host_str()
                    .map(|h| h.contains('.') && !h.ends_with(".local"))
                    .unwrap_or(false)
        }
        Err(_) => false,
    }
}

/// One-shot loud warning for the misconfiguration above. Fires on the first
/// unbounceable deny rather than at boot, because it needs a real request's
/// headers to know what the fronting proxy actually sends.
fn warn_unbounceable(ext_url: &str) {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        warn!(
            redirect_to = %ext_url,
            "gate login bounce target is not https on a public hostname — the login page \
             will reject it and strand the user. A fronting proxy is rewriting Host or \
             dropping X-Forwarded-Proto; set GATE_EXTERNAL_BASE to this gate's public origin."
        );
    });
}

/// The origin this gate's own pages load from: `external_base`, else the `Host` asked for.
/// `None` when a fronting proxy has replaced that `Host` with an internal name.
fn own_origin(base: Option<&str>, headers: &HeaderMap) -> Option<url::Origin> {
    let own = match base {
        Some(base) => base.to_string(),
        None => {
            let host = headers.get(header::HOST)?.to_str().ok()?;
            Some(format!("https://{host}")).filter(|u| is_bounceable(u))?
        }
    };
    Some(url::Url::parse(&own).ok()?.origin())
}

/// A missing, `null` or unparsable `Origin` is never ours.
fn is_from(own: &url::Origin, headers: &HeaderMap) -> bool {
    headers
        .get(header::ORIGIN)
        .and_then(|v| v.to_str().ok())
        .and_then(|o| url::Url::parse(o).ok())
        .is_some_and(|o| o.origin() == *own)
}

/// A browser sends the session cookie whichever page asked, so a request resting on it alone
/// must name the gate's own origin. `Some` is the refusal.
fn refuse_foreign_origin(state: &GateState, headers: &HeaderMap, path: &str) -> Option<Response> {
    let Some(own) = own_origin(state.cfg.external_base.as_deref(), headers) else {
        static ONCE: std::sync::Once = std::sync::Once::new();
        ONCE.call_once(|| {
            warn!(
                host = ?headers.get(header::HOST),
                "gate cannot tell its own origin, so it does not check Origin; \
                 set GATE_EXTERNAL_BASE to this gate's public origin"
            );
        });
        return None;
    };
    if is_from(&own, headers) {
        return None;
    }
    warn!(
        origin = ?headers.get(header::ORIGIN),
        expected = %own.ascii_serialization(),
        %path,
        "gate refused a cookie request from another origin"
    );
    metrics::counter!("gate_auth_total", "result" => "deny_origin").increment(1);
    Some(
        (
            StatusCode::FORBIDDEN,
            axum::Json(serde_json::json!({ "error": "origin not allowed" })),
        )
            .into_response(),
    )
}

fn is_access_token_pair(pair: &str) -> bool {
    pair == "access_token" || pair.starts_with("access_token=")
}

fn has_access_token(query: &str) -> bool {
    query.split('&').any(is_access_token_pair)
}

/// Drop the `access_token` pair from a query string, preserving the rest.
fn strip_access_token(query: &str) -> String {
    query
        .split('&')
        .filter(|p| !is_access_token_pair(p))
        .collect::<Vec<_>>()
        .join("&")
}

/// Same-origin path and query without `access_token`; one leading `/` so it is never `//host`.
fn clean_location(uri: &Uri) -> String {
    let path = format!("/{}", uri.path().trim_start_matches(['/', '\\']));
    match uri.query().map(strip_access_token) {
        Some(q) if !q.is_empty() => format!("{path}?{q}"),
        _ => path,
    }
}

/// Strip the upstream path prefix from a redirect `Location` so the browser
/// never sees the gate's internal sub-path mapping. Handles server-relative
/// (`/prefix/x` → `/x`) and absolute (`scheme://host/prefix/x`) forms; returns
/// `None` when nothing changed.
fn rewrite_location(loc: &str, prefix: &str) -> Option<String> {
    if prefix.is_empty() {
        return None;
    }
    let strip = |path: &str| -> Option<String> {
        let rest = path.strip_prefix(prefix)?;
        if rest.is_empty() {
            Some("/".to_string())
        } else if rest.starts_with('/') {
            Some(rest.to_string())
        } else {
            None
        }
    };
    if loc.starts_with('/') {
        return strip(loc);
    }
    for scheme in ["http://", "https://"] {
        if let Some(after) = loc.strip_prefix(scheme) {
            if let Some(slash) = after.find('/') {
                let (host, path) = after.split_at(slash);
                if let Some(rest) = strip(path) {
                    return Some(format!("{scheme}{host}{rest}"));
                }
            }
            break;
        }
    }
    None
}

fn status_class(status: StatusCode) -> &'static str {
    match status.as_u16() {
        100..=199 => "1xx",
        200..=299 => "2xx",
        300..=399 => "3xx",
        400..=499 => "4xx",
        _ => "5xx",
    }
}

fn unix_now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

/// Mint the `kbve_gate` session cookie from a URL-delivered token, then 302 to a
/// clean URL so the JWT never lingers in history, referrers, or logs. The cookie
/// lifetime tracks the token's own `exp` so it never outlives the JWT.
fn cookie_land(state: &GateState, uri: &Uri, token: &str, exp: i64) -> Response {
    let location = clean_location(uri);
    let max_age = (exp - unix_now()).clamp(0, 86400);
    let mut cookie = format!(
        "{GATE_SESSION_COOKIE}={token}; Path=/; Max-Age={max_age}; HttpOnly; Secure; SameSite=Lax"
    );
    if let Some(domain) = &state.cfg.cookie_domain {
        cookie.push_str("; Domain=");
        cookie.push_str(domain);
    }
    redirect(&location, Some(&cookie))
}

fn deny(
    state: &GateState,
    headers: &HeaderMap,
    status: StatusCode,
    msg: &str,
    ext_url: &str,
    bounced: bool,
) -> Response {
    // Scanners hit the gate unauthenticated all day; a 401/403 is the gate
    // working, and its own faults answer 5xx without coming through here.
    match status {
        StatusCode::UNAUTHORIZED => {
            debug!(%status, reason = %msg, path = %ext_url, bounced, "gate deny")
        }
        StatusCode::FORBIDDEN => {
            info!(%status, reason = %msg, path = %ext_url, bounced, "gate deny")
        }
        _ => warn!(%status, reason = %msg, path = %ext_url, bounced, "gate deny"),
    }
    let result = match status {
        StatusCode::UNAUTHORIZED => "deny_unauthorized",
        StatusCode::FORBIDDEN => "deny_forbidden",
        _ => "deny_other",
    };
    metrics::counter!("gate_auth_total", "result" => result).increment(1);
    if status == StatusCode::UNAUTHORIZED {
        if bounced && is_navigation(headers) {
            return loop_break_page(msg);
        }
        if let Some(target) = &state.cfg.login_redirect
            && is_navigation(headers)
        {
            if !is_bounceable(ext_url) {
                warn_unbounceable(ext_url);
            }
            let enc: String = url::form_urlencoded::byte_serialize(ext_url.as_bytes()).collect();
            let sep = if target.contains('?') { '&' } else { '?' };
            let location = format!("{target}{sep}redirect_to={enc}");
            return redirect(&location, None);
        }
    }
    if status == StatusCode::FORBIDDEN && is_navigation(headers) {
        return forbidden_page();
    }
    (status, axum::Json(serde_json::json!({ "error": msg }))).into_response()
}

/// HTML 403 for a signed-in user who lacks access — a bare JSON body reads as a
/// broken page in the browser.
fn forbidden_page() -> Response {
    let body = "<!doctype html><meta charset=utf-8><title>Not authorized</title>\
         <body style=\"font-family:system-ui;max-width:32rem;margin:4rem auto;padding:0 1rem\">\
         <h1>Not authorized</h1>\
         <p>You are signed in, but your account does not have access to this service.</p>\
         <p>Ask an administrator to grant access, then reload.</p>\
         </body>";
    Response::builder()
        .status(StatusCode::FORBIDDEN)
        .header(header::CONTENT_TYPE, "text/html; charset=utf-8")
        .body(Body::from(body))
        .unwrap_or_else(|_| {
            Response::builder()
                .status(StatusCode::INTERNAL_SERVER_ERROR)
                .body(Body::empty())
                .unwrap()
        })
        .into_response()
}

/// Terminal HTML shown when a post-login bounce token is rejected — breaks the
/// login↔gate redirect loop and surfaces the underlying reason.
fn loop_break_page(reason: &str) -> Response {
    let safe = reason
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;");
    let body = format!(
        "<!doctype html><meta charset=utf-8><title>Sign-in failed</title>\
         <body style=\"font-family:system-ui;max-width:32rem;margin:4rem auto;padding:0 1rem\">\
         <h1>Sign-in failed</h1>\
         <p>Your session was rejected by the gateway, so we stopped before looping back to login.</p>\
         <p style=\"color:#666\">Reason: {safe}</p>\
         <p>Sign out and back in. If it persists the gateway JWT secret is out of sync with auth.</p>\
         </body>"
    );
    Response::builder()
        .status(StatusCode::UNAUTHORIZED)
        .header(header::CONTENT_TYPE, "text/html; charset=utf-8")
        .body(Body::from(body))
        .unwrap_or_else(|_| {
            Response::builder()
                .status(StatusCode::INTERNAL_SERVER_ERROR)
                .body(Body::empty())
                .unwrap()
        })
        .into_response()
}

/// `landing` holds the token only when it came from the login page and was the one verified.
struct Authorized {
    exp: i64,
    user: String,
    email: Option<String>,
    landing: Option<String>,
    by_cookie: bool,
}

/// Validate the JWT and apply the authz policy.
///
/// The error is the response to send, which is the axum pattern: a failure here
/// has already decided its status and body. clippy wants that boxed because it
/// is 128 bytes, but boxing it would put an allocation on the rejection path
/// and a deref at every call site to buy back stack that this async fn is not
/// short of.
#[allow(clippy::result_large_err)]
async fn authorize(
    state: &GateState,
    headers: &HeaderMap,
    posted: Option<String>,
    query: Option<&str>,
    ext_url: &str,
    bounced: bool,
) -> Result<Authorized, Response> {
    let text = |name| {
        headers
            .get(name)
            .and_then(|v: &HeaderValue| v.to_str().ok())
    };
    let bearer = extract_token(text(header::AUTHORIZATION), None, None);
    let cookie = extract_token(None, text(header::COOKIE), None);
    let by_cookie = posted.is_none() && bearer.is_none() && cookie.is_some();
    let held = bearer.or(cookie).filter(|_| posted.is_none());
    let lands = held.is_none();
    let token = held
        .or(posted)
        .or_else(|| query.and_then(access_token_in_query));

    let token = match token {
        Some(t) if !t.is_empty() => t,
        _ => {
            return Err(deny(
                state,
                headers,
                StatusCode::UNAUTHORIZED,
                "missing token",
                ext_url,
                bounced,
            ));
        }
    };

    let claims = match state.cfg.verifier.as_ref() {
        Some(v) => v
            .verify_refreshed::<Claims>(&token)
            .await
            .map_err(|e| e.to_string()),
        None => validate_token(&token, &state.cfg.jwt_secret)
            .map(|d| d.claims)
            .map_err(|e| e.to_string()),
    };
    let claims = match claims {
        Ok(c) => c,
        Err(reason) => {
            return Err(deny(
                state,
                headers,
                StatusCode::UNAUTHORIZED,
                &reason,
                ext_url,
                bounced,
            ));
        }
    };
    let exp = claims.exp;
    let email = claims.email.clone();
    let user = claims
        .kbve_username
        .clone()
        .or_else(|| claims.email.clone())
        .unwrap_or_else(|| claims.sub.clone());
    let sub = claims.sub;
    let landing = lands.then_some(token);
    let ok = Authorized {
        exp,
        user,
        email,
        landing,
        by_cookie,
    };

    match &state.cfg.authz {
        Authz::JwtOnly => Ok(ok),
        Authz::IsStaff => {
            let staff = match &state.cfg.staff {
                Some(s) => s,
                None => {
                    metrics::counter!("gate_auth_total", "result" => "error_backend").increment(1);
                    return Err((
                        StatusCode::SERVICE_UNAVAILABLE,
                        axum::Json(serde_json::json!({ "error": "staff gate unconfigured" })),
                    )
                        .into_response());
                }
            };
            match staff.is_staff(&sub).await {
                Ok(true) => Ok(ok),
                Ok(false) => Err(deny(
                    state,
                    headers,
                    StatusCode::FORBIDDEN,
                    "staff only",
                    ext_url,
                    bounced,
                )),
                Err(e) => {
                    metrics::counter!("gate_auth_total", "result" => "error_backend").increment(1);
                    Err((
                        StatusCode::BAD_GATEWAY,
                        axum::Json(serde_json::json!({ "error": e.to_string() })),
                    )
                        .into_response())
                }
            }
        }
    }
}

/// Largest sign-in form read: one access token.
const SIGN_IN_FORM_MAX: usize = 16 << 10;

/// The login page posts the token to the page it returns to. No other POST from its
/// origin is let through on a cookie, so the upstream loses none.
fn is_sign_in_post(state: &GateState, req: &Request<Body>) -> bool {
    let headers = req.headers();
    let form = headers
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| v.starts_with("application/x-www-form-urlencoded"));
    req.method() == Method::POST
        && form
        && !headers.contains_key(header::AUTHORIZATION)
        && state
            .cfg
            .login_redirect
            .as_deref()
            .and_then(|l| url::Url::parse(l).ok())
            .is_some_and(|l| is_from(&l.origin(), headers))
}

/// Turn a posted token into the session cookie. A fresh sign-in, so it wins over a held cookie.
async fn sign_in(state: &GateState, headers: &HeaderMap, req: Request<Body>) -> Response {
    let uri = req.uri().clone();
    let ext_url = external_url(state.cfg.external_base.as_deref(), headers, &uri);
    let Ok(body) = axum::body::to_bytes(req.into_body(), SIGN_IN_FORM_MAX).await else {
        return StatusCode::PAYLOAD_TOO_LARGE.into_response();
    };
    let posted = std::str::from_utf8(&body)
        .ok()
        .and_then(access_token_in_query)
        .unwrap_or_default();
    match authorize(state, headers, Some(posted), None, &ext_url, true).await {
        Ok(Authorized {
            exp,
            landing: Some(token),
            ..
        }) => {
            metrics::counter!("gate_auth_total", "result" => "allow").increment(1);
            let mut resp = cookie_land(state, &uri, &token, exp);
            *resp.status_mut() = StatusCode::SEE_OTHER;
            resp
        }
        Ok(_) => StatusCode::BAD_REQUEST.into_response(),
        Err(resp) => resp,
    }
}

async fn gate_handler(State(state): State<Arc<GateState>>, req: Request<Body>) -> Response {
    let headers = req.headers().clone();
    if is_sign_in_post(&state, &req) {
        return sign_in(&state, &headers, req).await;
    }
    let query = req.uri().query().map(|q| q.to_string());
    let ext_url = external_url(state.cfg.external_base.as_deref(), &headers, req.uri());
    let bounced = query.as_deref().and_then(access_token_in_query).is_some();

    let Authorized {
        exp,
        user,
        email,
        landing,
        by_cookie,
    } = match authorize(&state, &headers, None, query.as_deref(), &ext_url, bounced).await {
        Ok(ok) => ok,
        Err(resp) => return resp,
    };
    if by_cookie
        && (!req.method().is_safe() || is_websocket_upgrade(&headers))
        && let Some(refusal) = refuse_foreign_origin(&state, &headers, req.uri().path())
    {
        return refusal;
    }
    metrics::counter!("gate_auth_total", "result" => "allow").increment(1);

    if !is_websocket_upgrade(&headers) {
        if let Some(token) = landing {
            metrics::counter!("gate_url_token_total").increment(1);
            return cookie_land(&state, req.uri(), &token, exp);
        }
        if query.as_deref().is_some_and(has_access_token) {
            return redirect(&clean_location(req.uri()), None);
        }
    }

    // Windmill bridge: swap the gate identity for a per-user upstream token so
    // Windmill sees the request as that user (its CE build has no custom SSO).
    let upstream_token = match &state.cfg.windmill {
        Some(bridge) => {
            let email = match email {
                Some(e) => e,
                None => {
                    return deny(
                        &state,
                        &headers,
                        StatusCode::FORBIDDEN,
                        "email claim required for windmill bridge",
                        &ext_url,
                        bounced,
                    );
                }
            };
            match bridge.ensure_token(&state.client, &email).await {
                Ok(t) => Some(t),
                Err(e) => {
                    warn!(%email, "windmill bridge failed: {e}");
                    metrics::counter!("gate_auth_total", "result" => "error_backend").increment(1);
                    return (
                        StatusCode::BAD_GATEWAY,
                        axum::Json(serde_json::json!({ "error": "windmill bridge failed" })),
                    )
                        .into_response();
                }
            }
        }
        None => None,
    };

    if is_websocket_upgrade(&headers) {
        return ws_bridge(&state, req, &user, upstream_token).await;
    }

    forward_http(&state, req, &user, upstream_token).await
}

const HOP_BY_HOP: &[&str] = &[
    "connection",
    "keep-alive",
    "proxy-connection",
    "te",
    "trailers",
    "transfer-encoding",
    "upgrade",
];

/// Identity headers an auth proxy upstream may trust. Only the gate speaks for
/// who the caller is, so a client's copy of any of these never gets through —
/// not just the one header `forward_user_header` names today.
const IDENTITY_PREFIXES: &[&str] = &[
    "x-webauth-",
    "x-auth-request-",
    "x-forwarded-user",
    "x-forwarded-email",
    "x-forwarded-groups",
    "x-forwarded-preferred-username",
    "x-remote-",
    "remote-user",
];

fn strip_identity_headers(headers: &mut HeaderMap) {
    let claimed: Vec<HeaderName> = headers
        .keys()
        .filter(|k| IDENTITY_PREFIXES.iter().any(|p| k.as_str().starts_with(p)))
        .cloned()
        .collect();
    for name in claimed {
        headers.remove(name);
    }
}

/// Drop every cookie carrying a KBVE token from a Cookie header, leaving the
/// upstream's own cookies (e.g. Grafana's session) intact.
fn strip_gate_cookies(cookie_header: &str) -> String {
    cookie_header
        .split(';')
        .map(|p| p.trim())
        .filter(|p| !p.is_empty())
        .filter(|p| {
            let name = p.split_once('=').map(|(k, _)| k).unwrap_or(p);
            ![
                GATE_SESSION_COOKIE,
                SB_ACCESS_TOKEN_COOKIE,
                SHARED_TOKEN_COOKIE,
            ]
            .contains(&name)
        })
        .collect::<Vec<_>>()
        .join("; ")
}

/// Rewrite the Cookie header so the upstream sees its own cookies but never the
/// gate's auth tokens.
fn sanitize_cookies(headers: &mut HeaderMap) {
    let kept = headers
        .get(header::COOKIE)
        .and_then(|v| v.to_str().ok())
        .map(strip_gate_cookies);
    headers.remove(header::COOKIE);
    if let Some(kept) = kept
        && !kept.is_empty()
        && let Ok(v) = HeaderValue::from_str(&kept)
    {
        headers.insert(header::COOKIE, v);
    }
}

fn upstream_uri(upstream: &str, prefix: &str, uri: &Uri) -> String {
    let path = uri.path();
    let query = uri
        .query()
        .map(strip_access_token)
        .filter(|q| !q.is_empty())
        .map(|q| format!("?{q}"))
        .unwrap_or_default();
    let applied_prefix =
        if prefix.is_empty() || path == prefix || path.starts_with(&format!("{prefix}/")) {
            ""
        } else {
            prefix
        };
    format!(
        "{}{}{}{}",
        upstream.trim_end_matches('/'),
        applied_prefix,
        path,
        query
    )
}

/// Inject the gate's upstream credentials: an optional Basic/Bearer
/// `Authorization` and an optional trusted user header. `insert` overwrites any
/// client-supplied value, so the user header cannot be spoofed.
fn inject_upstream_auth(
    state: &GateState,
    headers: &mut HeaderMap,
    user: &str,
    bearer_override: Option<&str>,
) {
    if let Some(basic) = &state.cfg.upstream_basic
        && let Ok(v) = HeaderValue::from_str(basic)
    {
        headers.insert(header::AUTHORIZATION, v);
    }
    if let Some(bearer) = &state.cfg.upstream_bearer
        && let Ok(v) = HeaderValue::from_str(&format!("Bearer {bearer}"))
    {
        headers.insert(header::AUTHORIZATION, v);
    }
    if let Some(bearer) = bearer_override
        && let Ok(v) = HeaderValue::from_str(&format!("Bearer {bearer}"))
    {
        headers.insert(header::AUTHORIZATION, v);
    }
    if let Some(name) = &state.cfg.forward_user_header {
        let value = state.cfg.forward_user_value.as_deref().unwrap_or(user);
        if let (Ok(hn), Ok(hv)) = (
            HeaderName::from_bytes(name.as_bytes()),
            HeaderValue::from_str(value),
        ) {
            headers.insert(hn, hv);
        }
    }
}

async fn forward_http(
    state: &GateState,
    req: Request<Body>,
    user: &str,
    upstream_token: Option<String>,
) -> Response {
    let method = req.method().clone();
    let url = upstream_uri(&state.cfg.upstream, &state.cfg.upstream_prefix, req.uri());
    let mut headers = req.headers().clone();

    headers.remove(header::HOST);
    headers.remove(header::AUTHORIZATION);
    headers.remove(header::ACCEPT_ENCODING);
    sanitize_cookies(&mut headers);
    strip_identity_headers(&mut headers);
    for h in HOP_BY_HOP {
        headers.remove(*h);
    }

    inject_upstream_auth(state, &mut headers, user, upstream_token.as_deref());

    let body = reqwest::Body::wrap_stream(req.into_body().into_data_stream());

    debug!(%url, %method, "gate forward");

    let started = std::time::Instant::now();
    let resp = match state
        .client
        .request(method, &url)
        .headers(reqwest_headers(&headers))
        .body(body)
        .send()
        .await
    {
        Ok(r) => r,
        Err(e) => {
            warn!(%url, "gate upstream error: {e}");
            metrics::counter!("gate_upstream_responses_total", "class" => "error").increment(1);
            return (
                StatusCode::BAD_GATEWAY,
                axum::Json(serde_json::json!({ "error": "upstream unreachable" })),
            )
                .into_response();
        }
    };

    let status =
        StatusCode::from_u16(resp.status().as_u16()).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR);
    metrics::histogram!("gate_upstream_duration_seconds").record(started.elapsed().as_secs_f64());
    metrics::counter!("gate_upstream_responses_total", "class" => status_class(status))
        .increment(1);

    let mut out_headers = HeaderMap::new();
    for (k, v) in resp.headers() {
        if let (Ok(name), Ok(val)) = (
            HeaderName::from_bytes(k.as_str().as_bytes()),
            HeaderValue::from_bytes(v.as_bytes()),
        ) {
            out_headers.append(name, val);
        }
    }
    out_headers.remove("content-encoding");
    for h in HOP_BY_HOP {
        out_headers.remove(*h);
    }

    let rewritten = out_headers
        .get(header::LOCATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|loc| rewrite_location(loc, &state.cfg.upstream_prefix));
    if let Some(loc) = rewritten
        && let Ok(v) = HeaderValue::from_str(&loc)
    {
        out_headers.insert(header::LOCATION, v);
    }

    let body = Body::from_stream(resp.bytes_stream());
    let mut builder = Response::builder().status(status);
    if let Some(h) = builder.headers_mut() {
        *h = out_headers;
    }
    builder
        .body(body)
        .unwrap_or_else(|_| {
            Response::builder()
                .status(StatusCode::INTERNAL_SERVER_ERROR)
                .body(Body::empty())
                .unwrap()
        })
        .into_response()
}

fn reqwest_headers(headers: &HeaderMap) -> reqwest::header::HeaderMap {
    let mut out = reqwest::header::HeaderMap::with_capacity(headers.len());
    for (k, v) in headers {
        if let (Ok(name), Ok(val)) = (
            reqwest::header::HeaderName::from_bytes(k.as_str().as_bytes()),
            reqwest::header::HeaderValue::from_bytes(v.as_bytes()),
        ) {
            out.append(name, val);
        }
    }
    out
}

/// Bridge a browser WebSocket to the upstream. reqwest is HTTP-only, so the
/// upgrade leg uses tokio-tungstenite directly.
async fn ws_bridge(
    state: &GateState,
    req: Request<Body>,
    user: &str,
    upstream_token: Option<String>,
) -> Response {
    let mut ws_url = upstream_uri(&state.cfg.upstream, &state.cfg.upstream_prefix, req.uri());
    if let Some(rest) = ws_url.strip_prefix("http://") {
        ws_url = format!("ws://{rest}");
    } else if let Some(rest) = ws_url.strip_prefix("https://") {
        ws_url = format!("wss://{rest}");
    }
    let auth = upstream_token
        .map(|t| format!("Bearer {t}"))
        .or_else(|| {
            state
                .cfg
                .upstream_bearer
                .as_ref()
                .map(|b| format!("Bearer {b}"))
        })
        .or_else(|| state.cfg.upstream_basic.clone());
    let user_header = state.cfg.forward_user_header.clone().map(|h| {
        let v = state
            .cfg
            .forward_user_value
            .clone()
            .unwrap_or_else(|| user.to_string());
        (h, v)
    });

    let (mut parts, _body) = req.into_parts();
    let cookie = parts
        .headers
        .get(header::COOKIE)
        .and_then(|v| v.to_str().ok())
        .map(strip_gate_cookies)
        .filter(|c| !c.is_empty());
    let ws = match WebSocketUpgrade::from_request_parts(&mut parts, &()).await {
        Ok(ws) => ws,
        Err(rej) => return rej.into_response(),
    };

    ws.on_upgrade(move |browser_ws| async move {
        if let Err(e) = pump_ws(browser_ws, ws_url.clone(), auth, cookie, user_header).await {
            warn!(%ws_url, "gate ws bridge error: {e}");
        }
    })
}

async fn pump_ws(
    browser: axum::extract::ws::WebSocket,
    upstream_url: String,
    auth: Option<String>,
    cookie: Option<String>,
    user_header: Option<(String, String)>,
) -> Result<(), String> {
    use futures_util::{SinkExt, StreamExt};
    use tokio_tungstenite::tungstenite::Message as TMsg;
    use tokio_tungstenite::tungstenite::client::IntoClientRequest;

    let mut request = upstream_url
        .as_str()
        .into_client_request()
        .map_err(|e| format!("ws request build: {e}"))?;
    if let Some(b) = &auth {
        request.headers_mut().insert(
            "authorization",
            b.parse().map_err(|e| format!("ws auth header: {e}"))?,
        );
    }
    if let Some((name, value)) = &user_header {
        let hn =
            tokio_tungstenite::tungstenite::http::header::HeaderName::from_bytes(name.as_bytes())
                .map_err(|e| format!("ws user header name: {e}"))?;
        request.headers_mut().insert(
            hn,
            value.parse().map_err(|e| format!("ws user header: {e}"))?,
        );
    }
    if let Some(c) = &cookie {
        request.headers_mut().insert(
            "cookie",
            c.parse().map_err(|e| format!("ws cookie header: {e}"))?,
        );
    }

    let (upstream, _resp) = tokio_tungstenite::connect_async(request)
        .await
        .map_err(|e| format!("ws connect: {e}"))?;

    let (mut up_tx, mut up_rx) = upstream.split();
    let (mut br_tx, mut br_rx) = browser.split();

    let browser_to_upstream = async {
        while let Some(Ok(msg)) = br_rx.next().await {
            use axum::extract::ws::Message as AMsg;
            let out = match msg {
                AMsg::Text(t) => TMsg::Text(t.as_str().into()),
                AMsg::Binary(b) => TMsg::Binary(b),
                AMsg::Ping(b) => TMsg::Ping(b),
                AMsg::Pong(b) => TMsg::Pong(b),
                AMsg::Close(_) => {
                    let _ = up_tx.send(TMsg::Close(None)).await;
                    break;
                }
            };
            if up_tx.send(out).await.is_err() {
                break;
            }
        }
    };

    let upstream_to_browser = async {
        while let Some(Ok(msg)) = up_rx.next().await {
            use axum::extract::ws::Message as AMsg;
            let out = match msg {
                TMsg::Text(t) => AMsg::Text(t.as_str().into()),
                TMsg::Binary(b) => AMsg::Binary(b),
                TMsg::Ping(b) => AMsg::Ping(b),
                TMsg::Pong(b) => AMsg::Pong(b),
                TMsg::Close(_) => {
                    let _ = br_tx.send(AMsg::Close(None)).await;
                    break;
                }
                TMsg::Frame(_) => continue,
            };
            if br_tx.send(out).await.is_err() {
                break;
            }
        }
    };

    tokio::select! {
        _ = browser_to_upstream => {}
        _ = upstream_to_browser => {}
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_clean_location_never_leaves_the_host() {
        for raw in [
            "//foreign.invalid/x?access_token=a.b.c",
            "/\\foreign.invalid/x?access_token=a.b.c",
            "/\\/foreign.invalid",
        ] {
            let uri: Uri = raw.parse().unwrap();
            let loc = clean_location(&uri);
            assert!(loc.starts_with("/foreign.invalid"), "{raw} -> {loc}");
        }
    }

    fn headers(host: &str, proto: Option<&str>) -> HeaderMap {
        let mut h = HeaderMap::new();
        h.insert(header::HOST, HeaderValue::from_str(host).unwrap());
        if let Some(p) = proto {
            h.insert("x-forwarded-proto", HeaderValue::from_str(p).unwrap());
        }
        h
    }

    #[test]
    fn a_caller_cannot_claim_an_identity_header() {
        let mut h = headers("gate.example.test", Some("https"));
        for name in [
            "x-webauth-user",
            "X-WEBAUTH-EMAIL",
            "x-webauth-groups",
            "x-forwarded-user",
            "remote-user",
            "x-auth-request-email",
        ] {
            h.insert(
                HeaderName::from_bytes(name.as_bytes()).unwrap(),
                HeaderValue::from_static("admin"),
            );
        }

        strip_identity_headers(&mut h);

        assert_eq!(h.len(), 2, "left {h:?}");
        assert!(h.contains_key("x-forwarded-proto"));
    }

    #[test]
    fn external_url_from_headers() {
        let uri: Uri = "/project/default".parse().unwrap();
        assert_eq!(
            external_url(None, &headers("grafana.kbve.com", None), &uri),
            "https://grafana.kbve.com/project/default"
        );
    }

    #[test]
    fn external_base_overrides_proxy_rewritten_host_and_scheme() {
        let uri: Uri = "/project/default".parse().unwrap();
        let h = headers("studio-gate:5678", Some("http"));
        assert_eq!(
            external_url(None, &h, &uri),
            "http://studio-gate:5678/project/default"
        );
        assert_eq!(
            external_url(Some("https://supabase.kbve.com"), &h, &uri),
            "https://supabase.kbve.com/project/default"
        );
    }

    #[test]
    fn external_base_trailing_slash_does_not_double() {
        let uri: Uri = "/".parse().unwrap();
        assert_eq!(
            external_url(
                Some("https://supabase.kbve.com/"),
                &headers("studio-gate:5678", Some("http")),
                &uri
            ),
            "https://supabase.kbve.com/"
        );
    }

    #[test]
    fn external_url_preserves_query() {
        let uri: Uri = "/project/default/sql?schema=public&tab=new"
            .parse()
            .unwrap();
        assert_eq!(
            external_url(Some("https://supabase.kbve.com"), &HeaderMap::new(), &uri),
            "https://supabase.kbve.com/project/default/sql?schema=public&tab=new"
        );
        assert_eq!(
            external_url(None, &headers("grafana.kbve.com", None), &uri),
            "https://grafana.kbve.com/project/default/sql?schema=public&tab=new"
        );
    }

    #[test]
    fn external_url_drops_access_token_from_query() {
        let uri: Uri = "/d/abc?from=now-6h&access_token=leaked&to=now"
            .parse()
            .unwrap();
        assert_eq!(
            external_url(None, &headers("grafana.kbve.com", None), &uri),
            "https://grafana.kbve.com/d/abc?from=now-6h&to=now"
        );
    }

    #[test]
    fn external_url_omits_empty_query() {
        let uri: Uri = "/d/abc?access_token=leaked".parse().unwrap();
        assert_eq!(
            external_url(None, &headers("grafana.kbve.com", None), &uri),
            "https://grafana.kbve.com/d/abc"
        );
    }

    #[test]
    fn bounceable_only_for_https_public_hosts() {
        assert!(is_bounceable("https://supabase.kbve.com/project/default"));
        assert!(is_bounceable("https://grafana.kbve.com/?a=b"));
        assert!(!is_bounceable("http://studio-gate:5678/project/default"));
        assert!(!is_bounceable("https://studio-gate/project/default"));
        assert!(!is_bounceable("https://studio-gate.svc.local/x"));
        assert!(!is_bounceable("http://supabase.kbve.com/x"));
        assert!(!is_bounceable("https:///x"));
        assert!(!is_bounceable("not a url"));
    }

    const SECRET: &str = "synthetic-local-fixture-not-for-real-signing-0123456789";

    fn jwt(sub: &str) -> String {
        let claims = Claims {
            sub: sub.into(),
            exp: unix_now() + 3600,
            iss: String::new(),
            role: "authenticated".into(),
            email: None,
            kbve_username: None,
        };
        jsonwebtoken::encode(
            &jsonwebtoken::Header::new(jsonwebtoken::Algorithm::HS256),
            &claims,
            &jsonwebtoken::EncodingKey::from_secret(SECRET.as_bytes()).unwrap(),
        )
        .unwrap()
    }

    fn gate(external_base: Option<&str>) -> axum::Router {
        GateState::new(GateConfig {
            upstream: "http://127.0.0.1:9".into(),
            upstream_prefix: String::new(),
            jwt_secret: SECRET.into(),
            authz: Authz::JwtOnly,
            upstream_basic: None,
            login_redirect: Some("https://example.test/login".into()),
            cookie_domain: Some(".example.test".into()),
            external_base: external_base.map(str::to_string),
            staff: None,
            upstream_ca_cert_path: None,
            upstream_bearer: None,
            forward_user_header: None,
            forward_user_value: None,
            verifier: None,
            windmill: None,
        })
        .into_router()
    }

    async fn call(uri: &str, cookie: Option<&str>) -> Response {
        use tower::ServiceExt;
        let mut req = Request::builder()
            .uri(uri)
            .header(header::HOST, "grafana.example.test");
        if let Some(c) = cookie {
            req = req.header(header::COOKIE, c);
        }
        gate(None)
            .oneshot(req.body(Body::empty()).unwrap())
            .await
            .unwrap()
    }

    fn set_cookie(resp: &Response) -> Option<String> {
        resp.headers()
            .get(header::SET_COOKIE)
            .map(|v| v.to_str().unwrap().to_string())
    }

    #[tokio::test]
    async fn a_verified_url_token_becomes_the_session_cookie() {
        let token = jwt("me");
        let resp = call(&format!("/d/x?a=1&access_token={token}"), None).await;
        assert_eq!(resp.status(), StatusCode::FOUND);
        assert_eq!(resp.headers()[header::LOCATION], "/d/x?a=1");
        assert!(
            set_cookie(&resp)
                .unwrap()
                .starts_with(&format!("kbve_gate={token};"))
        );
    }

    #[tokio::test]
    async fn a_url_token_never_replaces_a_valid_cookie() {
        let cookie = format!("kbve_gate={}", jwt("me"));
        let other = jwt("attacker");
        for q in ["garbage", "a;Domain=foreign.invalid", other.as_str()] {
            let resp = call(&format!("//d/x?access_token={q}"), Some(&cookie)).await;
            assert_eq!(resp.status(), StatusCode::FOUND, "{q}");
            assert_eq!(set_cookie(&resp), None, "{q}");
            assert_eq!(resp.headers()[header::LOCATION], "/d/x", "{q}");
        }
    }

    #[tokio::test]
    async fn a_malformed_url_token_is_never_landed() {
        for q in ["a.b.c;Domain=foreign.invalid", "a.b.c,x", "a.b.c%0D%0Ax"] {
            let resp = call(&format!("/?access_token={q}"), None).await;
            assert_eq!(resp.status(), StatusCode::UNAUTHORIZED, "{q}");
            assert_eq!(set_cookie(&resp), None, "{q}");
        }
    }

    async fn post(body: String, headers: &[(&str, &str)]) -> Response {
        use tower::ServiceExt;
        let mut req = Request::builder()
            .method("POST")
            .uri("/d/x?a=1")
            .header(header::HOST, HOST)
            .header(header::ACCEPT, "text/html");
        for (k, v) in headers {
            req = req.header(*k, *v);
        }
        gate(BASE)
            .oneshot(req.body(Body::from(body)).unwrap())
            .await
            .unwrap()
    }

    const FORM: (&str, &str) = ("content-type", "application/x-www-form-urlencoded");
    const LOGIN: (&str, &str) = ("origin", "https://example.test");

    #[tokio::test]
    async fn a_token_the_login_page_posts_becomes_the_session_cookie() {
        let token = jwt("me");
        let held = format!("kbve_gate={}", jwt("before"));
        for cookie in [
            None,
            Some(("cookie", held.as_str())),
            Some(("cookie", "kbve_gate=stale")),
        ] {
            let mut h = vec![FORM, LOGIN];
            h.extend(cookie);
            let resp = post(format!("access_token={token}"), &h).await;
            assert_eq!(resp.status(), StatusCode::SEE_OTHER, "{cookie:?}");
            assert_eq!(resp.headers()[header::LOCATION], "/d/x?a=1");
            let set = set_cookie(&resp).unwrap();
            assert!(
                set.starts_with(&format!("kbve_gate={token};")),
                "{cookie:?}"
            );
        }
    }

    #[tokio::test]
    async fn only_the_login_page_may_post_a_token() {
        let body = format!("access_token={}", jwt("attacker"));
        for origin in FOREIGN
            .into_iter()
            .chain([Some("http://example.test"), Some(OWN)])
        {
            let mut h = vec![FORM];
            h.extend(origin.map(|o| ("origin", o)));
            let resp = post(body.clone(), &h).await;
            assert_eq!(set_cookie(&resp), None, "{origin:?}");
            assert_eq!(resp.status(), StatusCode::FOUND, "{origin:?}");
            let to = resp.headers()[header::LOCATION].to_str().unwrap();
            assert!(to.starts_with("https://example.test/login?"), "{origin:?}");
        }
    }

    #[tokio::test]
    async fn a_posted_token_that_does_not_verify_stops_without_a_loop() {
        let big = "a".repeat(SIGN_IN_FORM_MAX + 1);
        for (body, want) in [
            (String::new(), StatusCode::UNAUTHORIZED),
            ("access_token=".into(), StatusCode::UNAUTHORIZED),
            ("access_token=a.b.c".into(), StatusCode::UNAUTHORIZED),
            (
                "access_token=a.b.c;Domain=foreign.invalid".into(),
                StatusCode::UNAUTHORIZED,
            ),
            (big, StatusCode::PAYLOAD_TOO_LARGE),
        ] {
            let resp = post(body, &[FORM, LOGIN]).await;
            assert_eq!(resp.status(), want);
            assert_eq!(set_cookie(&resp), None);
        }
    }

    const BASE: Option<&str> = Some("https://grafana.example.test");
    const HOST: &str = "grafana.example.test";
    const OWN: &str = "https://grafana.example.test";
    /// What the gate answers once it lets a request through: there is no upstream.
    const PASSED: StatusCode = StatusCode::BAD_GATEWAY;
    /// The same for an upgrade, which `oneshot` has no connection to perform.
    const WS_PASSED: StatusCode = StatusCode::UPGRADE_REQUIRED;
    const WS: [(&str, &str); 4] = [
        ("connection", "Upgrade"),
        ("upgrade", "websocket"),
        ("sec-websocket-version", "13"),
        ("sec-websocket-key", "dGhlIHNhbXBsZSBub25jZQ=="),
    ];

    async fn ask(
        base: Option<&str>,
        host: &str,
        method: &str,
        uri: &str,
        headers: &[(&str, &str)],
    ) -> StatusCode {
        use tower::ServiceExt;
        let mut req = Request::builder()
            .method(method)
            .uri(uri)
            .header(header::HOST, host);
        for (k, v) in headers {
            req = req.header(*k, *v);
        }
        gate(base)
            .oneshot(req.body(Body::empty()).unwrap())
            .await
            .unwrap()
            .status()
    }

    fn cookie() -> String {
        format!("kbve_gate={}", jwt("me"))
    }

    const FOREIGN: [Option<&str>; 8] = [
        None,
        Some("null"),
        Some(""),
        Some("https://foreign.invalid"),
        Some("https://other.example.test"),
        Some("https://grafana.example.test.foreign.invalid"),
        Some("http://grafana.example.test"),
        Some("https://grafana.example.test:8443"),
    ];

    #[tokio::test]
    async fn a_cookie_write_needs_the_gates_own_origin() {
        for name in ["kbve_gate", "sb-access-token"] {
            let cookie = format!("{name}={}", jwt("me"));
            for method in ["POST", "PUT", "PATCH", "DELETE"] {
                for origin in FOREIGN {
                    let mut h = vec![("cookie", cookie.as_str())];
                    h.extend(origin.map(|o| ("origin", o)));
                    let got = ask(BASE, HOST, method, "/x", &h).await;
                    assert_eq!(got, StatusCode::FORBIDDEN, "{name} {method} {origin:?}");
                }
                let h = [("cookie", cookie.as_str()), ("origin", OWN)];
                assert_eq!(ask(BASE, HOST, method, "/x", &h).await, PASSED, "{method}");
            }
        }
    }

    #[tokio::test]
    async fn a_cookie_websocket_needs_the_gates_own_origin() {
        let cookie = cookie();
        for origin in FOREIGN {
            let mut h = WS.to_vec();
            h.push(("cookie", cookie.as_str()));
            h.extend(origin.map(|o| ("origin", o)));
            let got = ask(BASE, HOST, "GET", "/ws", &h).await;
            assert_eq!(got, StatusCode::FORBIDDEN, "{origin:?}");
        }
        let mut h = WS.to_vec();
        h.extend([("cookie", cookie.as_str()), ("origin", OWN)]);
        assert_eq!(ask(BASE, HOST, "GET", "/ws", &h).await, WS_PASSED);
    }

    #[tokio::test]
    async fn a_bearer_caller_is_not_asked_for_an_origin() {
        let bearer = format!("Bearer {}", jwt("me"));
        let cookie = cookie();
        for origin in FOREIGN {
            for with_cookie in [false, true] {
                let mut h = vec![("authorization", bearer.as_str())];
                h.extend(with_cookie.then_some(("cookie", cookie.as_str())));
                h.extend(origin.map(|o| ("origin", o)));
                let got = ask(BASE, HOST, "POST", "/x", &h).await;
                assert_eq!(got, PASSED, "{origin:?} cookie={with_cookie}");
                h.extend(WS);
                let got = ask(BASE, HOST, "GET", "/ws", &h).await;
                assert_eq!(got, WS_PASSED, "{origin:?} cookie={with_cookie}");
            }
        }
    }

    #[tokio::test]
    async fn another_authorization_scheme_does_not_excuse_a_cookie() {
        let cookie = cookie();
        let h = [
            ("cookie", cookie.as_str()),
            ("authorization", "Basic YTpi"),
            ("origin", "https://foreign.invalid"),
        ];
        let got = ask(BASE, HOST, "POST", "/x", &h).await;
        assert_eq!(got, StatusCode::FORBIDDEN);
    }

    #[tokio::test]
    async fn a_url_token_does_not_excuse_a_cookie() {
        let cookie = cookie();
        let uri = format!("/x?access_token={}", jwt("me"));
        let h = [
            ("cookie", cookie.as_str()),
            ("origin", "https://foreign.invalid"),
        ];
        let got = ask(BASE, HOST, "POST", &uri, &h).await;
        assert_eq!(got, StatusCode::FORBIDDEN);
    }

    #[tokio::test]
    async fn a_safe_method_is_not_asked_for_an_origin() {
        let cookie = cookie();
        for method in ["GET", "HEAD", "OPTIONS"] {
            for origin in FOREIGN {
                let mut h = vec![("cookie", cookie.as_str())];
                h.extend(origin.map(|o| ("origin", o)));
                let got = ask(BASE, HOST, method, "/x", &h).await;
                assert_eq!(got, PASSED, "{method} {origin:?}");
            }
        }
    }

    #[tokio::test]
    async fn a_signed_out_write_is_still_unauthorized() {
        let h = [("origin", "https://foreign.invalid")];
        let got = ask(BASE, HOST, "POST", "/x", &h).await;
        assert_eq!(got, StatusCode::UNAUTHORIZED);
    }

    #[tokio::test]
    async fn without_a_base_the_origin_must_match_the_host_asked_for() {
        let cookie = cookie();
        for (host, origin, want) in [
            ("git.example.test", Some("https://git.example.test"), PASSED),
            (
                "forgejo.example.test",
                Some("https://forgejo.example.test"),
                PASSED,
            ),
            (
                "git.example.test",
                Some("https://forgejo.example.test"),
                StatusCode::FORBIDDEN,
            ),
            (
                "git.example.test",
                Some("http://git.example.test"),
                StatusCode::FORBIDDEN,
            ),
            ("git.example.test", Some("null"), StatusCode::FORBIDDEN),
            ("git.example.test", None, StatusCode::FORBIDDEN),
        ] {
            let mut h = vec![("cookie", cookie.as_str())];
            h.extend(origin.map(|o| ("origin", o)));
            let got = ask(None, host, "POST", "/x", &h).await;
            assert_eq!(got, want, "{host} {origin:?}");
        }
    }

    #[tokio::test]
    async fn without_a_base_or_a_public_host_nothing_is_locked_out() {
        let cookie = cookie();
        for host in ["test-gateway:5678", "service.local"] {
            let h = [("cookie", cookie.as_str()), ("origin", OWN)];
            assert_eq!(ask(None, host, "POST", "/x", &h).await, PASSED, "{host}");
        }
    }

    #[tokio::test]
    async fn the_base_decides_over_a_rewritten_host() {
        let cookie = cookie();
        for (origin, want) in [
            (OWN, PASSED),
            ("https://test-gateway:5678", StatusCode::FORBIDDEN),
        ] {
            let h = [("cookie", cookie.as_str()), ("origin", origin)];
            let got = ask(BASE, "test-gateway:5678", "POST", "/x", &h).await;
            assert_eq!(got, want, "{origin}");
        }
    }

    #[test]
    fn the_url_token_is_not_forwarded_upstream() {
        let uri: Uri = "/api/live/ws?orgId=1&access_token=a.b.c".parse().unwrap();
        assert_eq!(
            upstream_uri("http://127.0.0.1:3000", "", &uri),
            "http://127.0.0.1:3000/api/live/ws?orgId=1"
        );
        let uri: Uri = "/ws?access_token=a.b.c".parse().unwrap();
        assert_eq!(
            upstream_uri("http://127.0.0.1:3000", "", &uri),
            "http://127.0.0.1:3000/ws"
        );
    }

    #[test]
    fn a_kbve_token_cookie_is_stripped_and_the_upstreams_own_is_kept() {
        for name in ["kbve_gate", "sb-access-token", "kbve_auth_token"] {
            assert_eq!(strip_gate_cookies(&format!("{name}=a.b.c")), "", "{name}");
            assert_eq!(
                strip_gate_cookies(&format!("a=1; {name}=a.b.c; {name}_x=2")),
                format!("a=1; {name}_x=2")
            );
        }
    }

    async fn serve(app: axum::Router) -> String {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        addr.to_string()
    }

    /// A gate whose upstream answers with the Cookie header it got: as the body, or as the
    /// first websocket message.
    async fn gate_over_cookie_echo() -> String {
        use axum::extract::ws::{Message, WebSocket, rejection::WebSocketUpgradeRejection};

        async fn echo(
            ws: Result<WebSocketUpgrade, WebSocketUpgradeRejection>,
            headers: HeaderMap,
        ) -> Response {
            let seen = headers
                .get_all(header::COOKIE)
                .iter()
                .map(|v| v.to_str().unwrap())
                .collect::<Vec<_>>()
                .join("; ");
            match ws {
                Ok(ws) => ws.on_upgrade(move |mut socket: WebSocket| async move {
                    let _ = socket.send(Message::Text(seen.into())).await;
                }),
                Err(_) => seen.into_response(),
            }
        }

        let upstream = serve(axum::Router::new().fallback(echo)).await;
        let gate = GateState::new(GateConfig {
            upstream: format!("http://{upstream}"),
            upstream_prefix: String::new(),
            jwt_secret: SECRET.into(),
            authz: Authz::JwtOnly,
            upstream_basic: None,
            login_redirect: Some("https://example.test/login".into()),
            cookie_domain: None,
            external_base: None,
            staff: None,
            upstream_ca_cert_path: None,
            upstream_bearer: None,
            forward_user_header: None,
            forward_user_value: None,
            verifier: None,
            windmill: None,
        });
        serve(gate.into_router()).await
    }

    const SENT_COOKIES: &str =
        "grafana_session=s; kbve_auth_token=a.b.c; kbve_gate=d.e.f; sb-access-token=g.h.i; theme=x";
    const KEPT_COOKIES: &str = "grafana_session=s; theme=x";

    #[tokio::test]
    async fn no_kbve_token_cookie_reaches_an_http_upstream() {
        let gate = gate_over_cookie_echo().await;
        let resp = Client::new()
            .get(format!("http://{gate}/x"))
            .header("authorization", format!("Bearer {}", jwt("me")))
            .header("cookie", SENT_COOKIES)
            .send()
            .await
            .unwrap();
        assert_eq!(resp.status().as_u16(), 200);
        assert_eq!(resp.text().await.unwrap(), KEPT_COOKIES);
    }

    #[tokio::test]
    async fn no_kbve_token_cookie_reaches_a_websocket_upstream() {
        use futures_util::StreamExt;
        use tokio_tungstenite::tungstenite::client::IntoClientRequest;

        let gate = gate_over_cookie_echo().await;
        let mut req = format!("ws://{gate}/ws").into_client_request().unwrap();
        let bearer = format!("Bearer {}", jwt("me"));
        req.headers_mut()
            .insert("authorization", bearer.parse().unwrap());
        req.headers_mut()
            .insert("cookie", SENT_COOKIES.parse().unwrap());
        let (mut socket, _) = tokio_tungstenite::connect_async(req).await.unwrap();
        let first = socket.next().await.unwrap().unwrap();
        assert_eq!(first.into_text().unwrap().as_str(), KEPT_COOKIES);
    }
}
