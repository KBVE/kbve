//! The HTTP door: `/healthz`, and `POST /token` for a netcode `ConnectToken`.
//!
//! A browser cannot put an Authorization header on a WebSocket, so admission
//! cannot happen on the socket. It happens here: the client asks for a token,
//! presenting a Supabase access token or nothing at all, and gets back a
//! short-lived credential the game port accepts. The guest path is this path
//! with the account half missing.
//!
//! The identity travels *inside* the token, in netcode's `user_data`, rather
//! than in a map on the side. `user_data` is covered by the token's signature,
//! so a client cannot rename itself, and there is no per-connection state to
//! keep -- which matters because a token minted before a rolling update is
//! presented to the pod that comes after it.

use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Instant;

use axum::Json;
use axum::body::Bytes;
use axum::extract::State;
use axum::http::{HeaderMap, HeaderName, HeaderValue, Method, StatusCode, header};
use axum::routing::{get, post};
use lightyear::netcode::{ConnectToken, USER_DATA_BYTES};
use serde::{Deserialize, Serialize};
use tower_http::cors::{AllowOrigin, CorsLayer};
use tower_http::set_header::SetResponseHeaderLayer;

use crate::auth::{Accounts, Identity, resolve};
use crate::limits::{PlayerCount, RateLimit};

/// How long a minted token stays usable. Long enough to load a 50 MB wasm
/// bundle on a slow connection, short enough that one copied out of a log is
/// worthless by the time it is read.
const TOKEN_TTL_SECS: u64 = 300;

/// How long netcode waits on a connecting client before dropping it.
const CLIENT_TIMEOUT_SECS: i32 = 15;

/// A guest name is prefixed so the sim can tell the two apart without a second
/// field: `user_data` holds one string, and this keeps it one string.
const GUEST_PREFIX: &str = "guest:";
const ACCOUNT_PREFIX: &str = "user:";

/// Not in `http`'s header constants, and spelling it at each use site is how a
/// typo becomes a header nothing reads.
const CROSS_ORIGIN_RESOURCE_POLICY: HeaderName =
    HeaderName::from_static("cross-origin-resource-policy");

#[derive(Clone)]
pub struct HttpState {
    pub accounts: Option<Arc<Accounts>>,
    pub private_key: [u8; 32],
    /// How many players the sim is holding, and the most it will hold.
    pub players: PlayerCount,
    pub max_players: usize,
    /// Shared, so the limit is the pod's and not one handler's.
    pub mint_limit: Arc<RateLimit>,
    /// The address written into the token, which must be the address the game
    /// socket *binds* -- not the address a player reaches it by.
    ///
    /// netcode checks the two against each other on every connection request:
    /// `server_addr_matches(local_addr, token_addr)` compares the port first
    /// and refuses outright when they differ. Both sides are fed from the one
    /// `MMORPG_GAME_ADDR` read in `main`, which is what keeps them equal.
    ///
    /// Putting the public host here is the obvious-looking change and it breaks
    /// every join: `mmorpg.kbve.com:443` against a listener on `0.0.0.0:7960`
    /// fails the port comparison, the server logs "server ignored connection
    /// request" at info level, and the client waits until it times out. There
    /// are tests below; please read them before changing this field.
    pub game_addr: SocketAddr,
    /// When this process began serving, so `/healthz` can report how long it
    /// has been up. A restart is the first thing to rule out when players
    /// report being dropped, and it is otherwise invisible from outside.
    pub started: Instant,
    /// What a browser should open. Behind the gateway that is a public `wss://`
    /// URL, which is not derivable from the address the server binds to, and is
    /// not interchangeable with [`HttpState::game_addr`]: the browser dials
    /// this one, netcode validates that one.
    pub public_ws_url: String,
}

#[derive(Deserialize, Default)]
pub struct TokenRequest {
    /// A Supabase access token, or absent for a guest.
    #[serde(default)]
    pub jwt: Option<String>,
}

#[derive(Serialize)]
pub struct TokenResponse {
    /// base64 `ConnectToken`, handed straight to lightyear.
    pub token: String,
    /// Where to open the socket.
    pub server_url: String,
    /// The name this player will wear.
    pub name: String,
    /// Whether that name was issued rather than owned.
    pub guest: bool,
}

/// What `/healthz` answers with.
///
/// Public and unauthenticated, so it carries what a player or an operator can
/// act on and nothing else: no bind address, no pod identity, no counts that
/// describe an individual. Every field here is either already public or
/// already implied by being able to connect at all.
#[derive(Serialize)]
pub struct HealthResponse {
    /// Always `ok` while the process is answering. A full world is healthy, and
    /// so is an empty one; the detail below is what distinguishes them.
    pub status: &'static str,
    /// The server build, so a deploy can be confirmed from outside the cluster.
    pub version: &'static str,
    /// The wire contract, as hex.
    ///
    /// A string rather than a number because it does not survive JSON's number
    /// type: it exceeds 2^53, so a browser reading this would round it and
    /// compare two ids that differ as equal -- which is precisely the
    /// comparison this field exists to make possible.
    pub protocol_id: String,
    /// The simulation rate both halves must agree on.
    pub tick_hz: u16,
    /// Seconds since this process started serving.
    pub uptime_seconds: u64,
    /// Players connected right now.
    pub players: usize,
    /// The most this server will admit.
    pub max_players: usize,
    /// Whether accounts can sign in, or whether this server is guest-only.
    /// False means the account half is unconfigured, which otherwise reads to a
    /// player as their login being broken.
    pub accounts: bool,
    /// The socket a client should open, which is the same value `/token`
    /// hands back.
    pub server_url: String,
}

#[derive(Serialize)]
pub struct ErrorResponse {
    pub error: String,
}

pub fn router(state: HttpState) -> axum::Router {
    axum::Router::new()
        .route("/healthz", get(health))
        .route("/token", post(issue))
        .layer(cors())
        .layer(SetResponseHeaderLayer::overriding(
            CROSS_ORIGIN_RESOURCE_POLICY,
            HeaderValue::from_static("cross-origin"),
        ))
        .with_state(state)
}

/// Liveness, readiness, and the answer to "what is actually running there".
///
/// Both kubelet probes hit this path every few seconds, so it does no work
/// beyond an atomic load and a subtraction: no allocation per field beyond the
/// response itself, no lock, nothing that can block. It answers 200 whenever
/// the process is serving -- a full world is alive, and reporting otherwise
/// would have the cluster replace a server that is doing its job.
async fn health(State(state): State<HttpState>) -> Json<HealthResponse> {
    Json(HealthResponse {
        status: "ok",
        version: env!("CARGO_PKG_VERSION"),
        protocol_id: format!("{:#018x}", mmorpg_net::MMORPG_PROTOCOL_ID),
        tick_hz: mmorpg_net::TICK_HZ,
        uptime_seconds: state.started.elapsed().as_secs(),
        players: state.players.get(),
        max_players: state.max_players,
        accounts: state.accounts.is_some(),
        server_url: state.public_ws_url.clone(),
    })
}

/// Who may ask for a token from a browser.
///
/// The browser build is served from somewhere else entirely -- itch serves it
/// from its own CDN host, and the local harness from a loopback port -- so every
/// token request is cross-origin, and the `Content-Type: application/json` on it
/// makes it a preflighted one. Without this layer the preflight `OPTIONS` meets
/// a router that only knows `POST` and the browser never sends the request at
/// all: the client reports "could not reach the server", falls back to
/// single-player, and the game looks like it simply has no multiplayer.
///
/// Open by default rather than an allowlist. This endpoint carries no cookie
/// and reads no ambient credential -- an account presents its Supabase token
/// explicitly, in the body or a header -- so a page that forges a request from a
/// player's browser gets a guest token it could equally have asked for itself.
/// The allowlist it would replace is a list of CDN hostnames that itch is free
/// to change, and the failure when it does is this exact silent one.
/// `MMORPG_ALLOWED_ORIGINS` narrows it to a comma-separated list where that is
/// wanted.
fn cors() -> CorsLayer {
    let layer = CorsLayer::new()
        .allow_methods([Method::POST, Method::GET, Method::OPTIONS])
        .allow_headers([header::CONTENT_TYPE, header::AUTHORIZATION]);

    let configured = std::env::var("MMORPG_ALLOWED_ORIGINS").unwrap_or_default();
    let origins: Vec<HeaderValue> = configured
        .split(',')
        .map(str::trim)
        .filter(|o| !o.is_empty())
        .filter_map(|o| match HeaderValue::from_str(o) {
            Ok(value) => Some(value),
            Err(_) => {
                tracing::warn!(origin = o, "[mmorpg-server/token] unusable allowed origin");
                None
            }
        })
        .collect();

    if origins.is_empty() {
        // Credentials are never allowed alongside it, which is what makes `*`
        // safe here rather than merely convenient.
        layer.allow_origin(AllowOrigin::any())
    } else {
        tracing::info!(
            count = origins.len(),
            "[mmorpg-server/token] origins restricted"
        );
        layer.allow_origin(AllowOrigin::list(origins))
    }
}

/// Mint a token for whoever is asking.
///
/// The JWT may arrive in the body or as a bearer header: a browser fetch finds
/// the body easier and a curl finds the header easier, and neither needs to be
/// wrong.
///
/// The body is read as bytes rather than through `Json`, because a guest has
/// nothing to send and the client sends exactly that: an empty body typed
/// `application/json`. `Option<Json<_>>` is `None` only when the content type
/// is absent, so a typed empty body was a 400 and every guest -- which is every
/// player today -- was refused a token and left in a single-player world. An
/// empty body is the request with nothing in it; a non-empty one that will not
/// parse is still an error, because that is a client saying something it got
/// wrong rather than a client saying nothing.
async fn issue(
    State(state): State<HttpState>,
    headers: HeaderMap,
    body: Bytes,
) -> Result<Json<TokenResponse>, (StatusCode, Json<ErrorResponse>)> {
    // Cheapest refusal first: a request that will not be served should not pay
    // for a JWKS fetch or a signature.
    if !state.mint_limit.allow() {
        return Err((
            StatusCode::TOO_MANY_REQUESTS,
            Json(ErrorResponse {
                error: "too many players are joining at once — try again in a moment".to_owned(),
            }),
        ));
    }

    // Approximate on purpose, and it cannot be otherwise: a token is minted
    // here and spent on the game port some seconds later, so a burst can admit
    // a few past the line. The rate limit above is what bounds how many tokens
    // can be in flight at once, which is what keeps that overshoot small.
    let playing = state.players.get();
    if playing >= state.max_players {
        return Err((
            StatusCode::SERVICE_UNAVAILABLE,
            Json(ErrorResponse {
                error: format!(
                    "the world is full ({playing}/{}) — try again shortly",
                    state.max_players
                ),
            }),
        ));
    }

    let from_header = headers
        .get(axum::http::header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "))
        .map(str::to_owned);
    let presented = match from_header {
        Some(jwt) => Some(jwt),
        None => {
            let body = body.trim_ascii();
            if body.is_empty() {
                None
            } else {
                serde_json::from_slice::<TokenRequest>(body)
                    .map_err(|e| {
                        (
                            StatusCode::BAD_REQUEST,
                            Json(ErrorResponse {
                                error: format!("unreadable token request: {e}"),
                            }),
                        )
                    })?
                    .jwt
            }
        }
    };

    let who = resolve(state.accounts.as_deref(), presented.as_deref()).map_err(|reason| {
        (
            StatusCode::UNAUTHORIZED,
            Json(ErrorResponse { error: reason }),
        )
    })?;

    // netcode refuses client id 0, and two players must never share one: a
    // collision would evict whoever connected first.
    let client_id = rand::random::<u64>().max(1);

    let token = ConnectToken::build(
        &[state.game_addr][..],
        mmorpg_net::MMORPG_PROTOCOL_ID,
        client_id,
        state.private_key,
    )
    .user_data(pack_identity(&who))
    .expire_seconds(TOKEN_TTL_SECS as i32)
    .timeout_seconds(CLIENT_TIMEOUT_SECS)
    .generate()
    .map_err(|e| {
        tracing::error!(error = %e, "[mmorpg-server/token] could not mint a token");
        (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(ErrorResponse {
                error: "could not issue a token".to_owned(),
            }),
        )
    })?;

    let token = bevy_kbve_net::net_config::token_to_base64(token).map_err(|e| {
        tracing::error!(error = %e, "[mmorpg-server/token] could not encode a token");
        (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(ErrorResponse {
                error: "could not issue a token".to_owned(),
            }),
        )
    })?;

    tracing::info!(
        name = %who.name,
        guest = who.guest,
        client_id,
        "[mmorpg-server/token] admitted"
    );

    Ok(Json(TokenResponse {
        token,
        server_url: state.public_ws_url.clone(),
        name: who.name,
        guest: who.guest,
    }))
}

/// Write an identity into the token's signed `user_data`.
fn pack_identity(who: &Identity) -> [u8; USER_DATA_BYTES] {
    let prefix = if who.guest {
        GUEST_PREFIX
    } else {
        ACCOUNT_PREFIX
    };
    bevy_kbve_net::net_config::pack_user_data(&format!("{prefix}{}", who.name))
}

/// Read back what `pack_identity` wrote.
///
/// Anything unreadable becomes a fresh guest rather than a refusal: the only
/// ways to get here are a token from an older build or one minted before a
/// rolling update, and neither is the player's fault.
pub fn unpack_identity(user_data: &[u8; USER_DATA_BYTES]) -> Identity {
    let Some(raw) = bevy_kbve_net::net_config::unpack_user_data(user_data) else {
        return Identity::guest();
    };
    if let Some(name) = raw.strip_prefix(ACCOUNT_PREFIX) {
        return Identity {
            name: name.to_owned(),
            guest: false,
        };
    }
    if let Some(name) = raw.strip_prefix(GUEST_PREFIX) {
        return Identity {
            name: name.to_owned(),
            guest: true,
        };
    }
    Identity::guest()
}

/// netcode's own rule for whether a connection request belongs to this server,
/// reproduced from `lightyear_netcode::server::server_addr_matches` so the
/// tests assert against the real comparison rather than a description of it.
#[cfg(test)]
fn server_addr_matches(local_addr: SocketAddr, token_addr: SocketAddr) -> bool {
    if local_addr.port() != token_addr.port() || local_addr.is_ipv4() != token_addr.is_ipv4() {
        return false;
    }
    local_addr.ip() == token_addr.ip()
        || (local_addr.ip().is_unspecified() && token_addr.ip().is_loopback())
        || (local_addr.ip().is_loopback() && token_addr.ip().is_unspecified())
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::body::Body;
    use axum::http::Request;
    use tower::ServiceExt;

    fn test_router() -> axum::Router {
        state_router(PlayerCount::default(), crate::limits::DEFAULT_MAX_PLAYERS)
    }

    fn state_router(players: PlayerCount, max_players: usize) -> axum::Router {
        router(HttpState {
            accounts: None,
            private_key: [0u8; 32],
            game_addr: "127.0.0.1:7100".parse().unwrap(),
            public_ws_url: "wss://mmorpg.test/ws".to_owned(),
            started: Instant::now(),
            players,
            max_players,
            mint_limit: Arc::new(RateLimit::new(
                crate::limits::DEFAULT_MINT_PER_SEC,
                crate::limits::DEFAULT_MINT_BURST,
            )),
        })
    }

    async fn ask(router: axum::Router) -> StatusCode {
        router
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri("/token")
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from("{}"))
                    .unwrap(),
            )
            .await
            .unwrap()
            .status()
    }

    /// A full world turns players away with an answer they can act on, rather
    /// than admitting them into a sim that then runs badly for everyone.
    #[tokio::test]
    async fn a_full_world_refuses_politely() {
        let players = PlayerCount::default();
        for _ in 0..4 {
            players.joined();
        }
        assert_eq!(
            ask(state_router(players.clone(), 4)).await,
            StatusCode::SERVICE_UNAVAILABLE
        );

        players.left();
        assert_eq!(ask(state_router(players, 4)).await, StatusCode::OK);
    }

    #[tokio::test]
    async fn a_world_with_room_admits() {
        assert_eq!(ask(test_router()).await, StatusCode::OK);
    }

    async fn ask_with(router: axum::Router, body: &'static str) -> StatusCode {
        router
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri("/token")
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(body))
                    .unwrap(),
            )
            .await
            .unwrap()
            .status()
    }

    /// What the client actually sends: `application/json` and no body at all,
    /// because a guest has no credential to put in one. The tests used to post
    /// `{}` and so agreed with nothing that exists -- the shipped client was
    /// refused every token it ever asked for.
    #[tokio::test]
    async fn an_empty_body_is_a_guest() {
        assert_eq!(ask_with(test_router(), "").await, StatusCode::OK);
    }

    /// Saying something unreadable is not the same as saying nothing, and is
    /// still refused: silently treating it as a guest would hide a client
    /// sending a malformed credential.
    #[tokio::test]
    async fn an_unreadable_body_is_refused() {
        assert_eq!(
            ask_with(test_router(), "{\"jwt\":").await,
            StatusCode::BAD_REQUEST
        );
    }

    /// The health check must answer while the world is full: it is how the
    /// cluster decides whether this pod is alive, and a full server is alive.
    #[tokio::test]
    async fn a_full_world_is_still_healthy() {
        let players = PlayerCount::default();
        players.joined();
        let response = state_router(players, 1)
            .oneshot(
                Request::builder()
                    .uri("/healthz")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert!(response.status().is_success());
    }

    /// The detail exists to be read, so it is pinned: a player comparing their
    /// client against a server reads these fields, and a field that quietly
    /// changed name is a comparison that silently stops happening.
    #[tokio::test]
    async fn the_health_check_reports_what_is_running() {
        let players = PlayerCount::default();
        players.joined();
        players.joined();
        let response = state_router(players, 64)
            .oneshot(
                Request::builder()
                    .uri("/healthz")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();

        assert!(response.status().is_success());
        let body = axum::body::to_bytes(response.into_body(), usize::MAX)
            .await
            .unwrap();
        let json: serde_json::Value = serde_json::from_slice(&body).unwrap();

        assert_eq!(json["status"], "ok");
        assert_eq!(json["version"], env!("CARGO_PKG_VERSION"));
        assert_eq!(json["players"], 2);
        assert_eq!(json["max_players"], 64);
        assert_eq!(json["tick_hz"], mmorpg_net::TICK_HZ);
        assert_eq!(json["accounts"], false);
        assert_eq!(json["server_url"], "wss://mmorpg.test/ws");
        assert!(json["uptime_seconds"].is_u64());
    }

    /// The protocol id is the one field a client compares against its own, and
    /// it is larger than 2^53. Serialized as a JSON number it would arrive at a
    /// browser rounded -- making two ids that differ compare equal, which is
    /// the exact failure this field exists to expose.
    #[tokio::test]
    async fn the_protocol_id_survives_a_javascript_reader() {
        let response = test_router()
            .oneshot(
                Request::builder()
                    .uri("/healthz")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        let body = axum::body::to_bytes(response.into_body(), usize::MAX)
            .await
            .unwrap();
        let json: serde_json::Value = serde_json::from_slice(&body).unwrap();

        let reported = json["protocol_id"]
            .as_str()
            .expect("a string, not a number");
        assert_eq!(
            u64::from_str_radix(reported.trim_start_matches("0x"), 16).unwrap(),
            mmorpg_net::MMORPG_PROTOCOL_ID,
        );
        // A `const` block rather than a runtime assert: the premise is about
        // the constant itself, so an id small enough to survive a JSON number
        // should fail to build rather than fail a test run.
        const { assert!(mmorpg_net::MMORPG_PROTOCOL_ID > (1u64 << 53)) };
    }

    /// The bind address admits a connection and the signing key authorises one,
    /// so neither belongs on a door anyone may knock on.
    #[tokio::test]
    async fn the_health_check_keeps_the_private_details_private() {
        let response = test_router()
            .oneshot(
                Request::builder()
                    .uri("/healthz")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        let body = axum::body::to_bytes(response.into_body(), usize::MAX)
            .await
            .unwrap();
        let text = String::from_utf8(body.to_vec()).unwrap();

        assert!(!text.contains("7100"), "the bind address leaked: {text}");
        assert!(
            !text.contains("game_addr"),
            "the bind address leaked: {text}"
        );
        assert!(
            !text.to_lowercase().contains("key"),
            "a key field leaked: {text}"
        );
    }

    /// The browser build is always cross-origin and always sends JSON, so it
    /// always preflights. A router that answers the `POST` but not the
    /// `OPTIONS` before it is a router the browser never reaches -- and the
    /// client treats that as "no server" and plays on alone, so nothing about
    /// the failure looks like a failure.
    #[tokio::test]
    async fn a_browser_preflight_is_answered() {
        let response = test_router()
            .oneshot(
                Request::builder()
                    .method(Method::OPTIONS)
                    .uri("/token")
                    .header(header::ORIGIN, "https://html-classic.itch.zone")
                    .header(header::ACCESS_CONTROL_REQUEST_METHOD, "POST")
                    .header(header::ACCESS_CONTROL_REQUEST_HEADERS, "content-type")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();

        assert!(
            response.status().is_success(),
            "preflight answered {}",
            response.status()
        );
        assert_eq!(
            response
                .headers()
                .get(header::ACCESS_CONTROL_ALLOW_ORIGIN)
                .and_then(|v| v.to_str().ok()),
            Some("*"),
        );
    }

    /// COEP: require-corp is on the page the bundle ships as, because
    /// SharedArrayBuffer needs it. A cross-origin response that passes a CORS
    /// check satisfies it, and this header says so a second time for the
    /// browsers that check it first.
    #[tokio::test]
    async fn the_health_check_is_readable_from_an_isolated_page() {
        let response = test_router()
            .oneshot(
                Request::builder()
                    .uri("/healthz")
                    .header(header::ORIGIN, "https://html-classic.itch.zone")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();

        assert!(response.status().is_success());
        assert_eq!(
            response
                .headers()
                .get(CROSS_ORIGIN_RESOURCE_POLICY)
                .and_then(|v| v.to_str().ok()),
            Some("cross-origin"),
        );
    }

    /// The address in the token and the address the socket binds are one value,
    /// and netcode requires that they agree. `main` reads MMORPG_GAME_ADDR once
    /// and hands it to both halves; this pins the property that makes doing so
    /// correct rather than coincidental.
    #[test]
    fn the_token_names_the_address_the_socket_binds() {
        let bound: SocketAddr = "0.0.0.0:7960".parse().unwrap();
        assert!(
            server_addr_matches(bound, bound),
            "netcode must accept a request for the address it listens on"
        );
    }

    /// The change someone will eventually try, and the reason it must not be
    /// made.
    ///
    /// The public URL is a different fact doing a different job: the browser
    /// dials wss://mmorpg.kbve.com/ws, the gateway terminates TLS and forwards
    /// to the pod, and netcode never sees that hostname. Writing it into the
    /// token replaces a working check with a silent refusal -- no error to the
    /// player, no warning above info level, just a join that never completes.
    #[test]
    fn the_public_gateway_address_would_be_refused() {
        let bound: SocketAddr = "0.0.0.0:7960".parse().unwrap();
        let public_gateway: SocketAddr = "10.0.0.74:443".parse().unwrap();
        assert!(
            !server_addr_matches(bound, public_gateway),
            "a token naming the public address is ignored by the server, and the player \
             sees a connection that never finishes"
        );
    }

    /// Even keeping the port, only one substitution is allowed: unspecified
    /// against loopback, which is how a local server and a local client find
    /// each other.
    #[test]
    fn a_local_client_still_matches_a_wildcard_listener() {
        let bound: SocketAddr = "0.0.0.0:7960".parse().unwrap();
        let loopback: SocketAddr = "127.0.0.1:7960".parse().unwrap();
        assert!(server_addr_matches(bound, loopback));
        assert!(server_addr_matches(loopback, bound));
    }

    /// The same port on a different interface is not the same server.
    #[test]
    fn another_host_on_the_same_port_is_not_this_server() {
        let bound: SocketAddr = "10.0.0.5:7960".parse().unwrap();
        let elsewhere: SocketAddr = "10.0.0.6:7960".parse().unwrap();
        assert!(!server_addr_matches(bound, elsewhere));
    }

    #[test]
    fn an_account_survives_the_round_trip() {
        let who = Identity {
            name: "h0lybyte".to_owned(),
            guest: false,
        };
        assert_eq!(unpack_identity(&pack_identity(&who)), who);
    }

    #[test]
    fn a_guest_survives_the_round_trip_still_flagged() {
        let who = Identity::guest();
        let back = unpack_identity(&pack_identity(&who));
        assert_eq!(back, who);
        assert!(back.guest, "a guest must not come back as an account");
    }

    #[test]
    fn a_name_that_looks_like_the_other_prefix_cannot_promote_itself() {
        // A player whose username is literally "guest:nine" is still an account.
        let who = Identity {
            name: "guest:nine".to_owned(),
            guest: false,
        };
        let back = unpack_identity(&pack_identity(&who));
        assert!(!back.guest, "the outer prefix decides, not the name");
        assert_eq!(back.name, "guest:nine");
    }

    #[test]
    fn empty_user_data_is_a_guest_not_a_crash() {
        let back = unpack_identity(&[0u8; USER_DATA_BYTES]);
        assert!(back.guest);
        assert!(back.name.starts_with("guest-"));
    }
}
