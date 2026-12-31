//! HTTP door on its own port: `GET /healthz` for probes, `POST /token` to mint
//! a signed `ConnectToken`, the public rooms at `/lobbies` (see
//! [`crate::lobbies`]) and `POST /reports` (see [`crate::reports`]).
//! Admission is HTTP because a browser cannot put an `Authorization` header on
//! a WebSocket, and it keeps the signing key off the client. Runs on its own
//! tokio runtime so probes never wait on the game tick.

use std::net::SocketAddr;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use axum::extract::State;
use axum::http::{HeaderValue, StatusCode};
use axum::routing::{get, post};
use axum::{Json, Router};
use base64::Engine;
use base64::engine::general_purpose::STANDARD as BASE64;
use bevy::prelude::*;
use lightyear::netcode::{ConnectToken, Key};
use mmorpg_net::dim2::PROTOCOL_ID;
use serde::Serialize;
use tokio::runtime::{Builder, Runtime};
use tower_http::cors::{AllowOrigin, CorsLayer};

use crate::account::Accounts;
use crate::identity::{Identity, Kind};
use crate::lobbies::{self, Board, Refused};
use crate::reports::{Desk, Reporter};
use crate::steam::Steam;

/// Covers a page load and a slow connect; the token is spent on connect, so
/// this is not a session length.
const TOKEN_EXPIRE_SECONDS: i32 = 60;

struct Door {
    key: Key,
    /// `None` when no Supabase project is configured: every caller is then a
    /// guest, as everybody was before sign-in existed.
    accounts: Option<Accounts>,
    /// `None` without a publisher key or an app to accept tickets for.
    steam: Option<Steam>,
    /// What a client dials, not what the pod binds (`0.0.0.0` behind NAT).
    public_addrs: Vec<SocketAddr>,
    next_client_id: AtomicU64,
    shut: Arc<AtomicBool>,
    lobbies: Arc<Board>,
    reports: Desk,
}

#[derive(Serialize)]
struct Admission {
    /// Base64 of the 2048-byte netcode `ConnectToken`.
    token: String,
    name: String,
    expires_in: i32,
    /// netcode rejects a mismatch silently, so this is where a stale client
    /// learns why. A declaration: a client must refuse an unknown id, not adopt it.
    protocol: u64,
    version: &'static str,
}

/// Hex, not a number: a u64 protocol id does not survive a JavaScript number.
#[derive(Serialize)]
struct Build {
    version: &'static str,
    protocol: String,
}

/// Also the runtime `report` and `cluster` spawn onto.
#[derive(Resource)]
pub struct Reactor(pub Runtime);

/// Set once this world is leaving: a token minted now names a server about to
/// exit, and the client that spends it only learns so at its next knock.
#[derive(Resource, Clone, Default)]
pub struct Shut(pub Arc<AtomicBool>);

pub struct DoorPlugin;

impl Plugin for DoorPlugin {
    fn build(&self, app: &mut App) {
        // Two workers, not one a core: the door, the reports and the agones
        // pinger are all it runs, and the rest of the cores are the tick's.
        // More than one, so a slow client cannot hold the pinger up.
        let runtime = Builder::new_multi_thread()
            .worker_threads(2)
            .thread_name("door")
            .enable_all()
            .build()
            .expect("could not start the tokio runtime");

        let shut = Shut::default();
        let steam = Steam::from_env();
        let door = Arc::new(Door {
            // Read once and shared: a second read repeats the dev-key warning.
            key: crate::listen::private_key(),
            accounts: Accounts::from_env(),
            lobbies: Arc::new(
                Board::new(lobbies::verifier(steam.clone()))
                    .denying(std::env::var_os("RAREICON_LOBBY_DENY").map(Into::into)),
            ),
            reports: Desk::default(),
            steam,
            public_addrs: public_addrs(),
            // Clock-seeded so a restarted pod never reissues a live id, which
            // netcode would treat as the same client.
            next_client_id: AtomicU64::new(started_at()),
            shut: Arc::clone(&shut.0),
        });

        let addr = SocketAddr::from((
            std::net::Ipv4Addr::UNSPECIFIED,
            crate::listen::port("RAREICON_HTTP_PORT", DEFAULT_HTTP_PORT),
        ));

        // On the door's runtime, not the game's thread: the first fetch is a
        // network round trip and nothing may wait on it.
        if let Some(accounts) = door.accounts.clone() {
            runtime.spawn(async move { accounts.start().await });
        }

        runtime.spawn(serve(addr, door));

        // A resource rather than leaked, so a test `App` does not leave it running.
        app.insert_resource(Reactor(runtime)).insert_resource(shut);
    }
}

pub const DEFAULT_HTTP_PORT: u16 = 7992;

/// Empty is fine on a laptop: netcode does not check the list (see
/// `server_addr_check` in [`crate::listen`]).
fn public_addrs() -> Vec<SocketAddr> {
    let Ok(raw) = std::env::var("RAREICON_PUBLIC_ADDRS") else {
        return Vec::new();
    };

    raw.split(',')
        .map(str::trim)
        .filter(|entry| !entry.is_empty())
        .map(|entry| {
            entry
                .parse()
                .unwrap_or_else(|_| panic!("RAREICON_PUBLIC_ADDRS holds a bad address: {entry:?}"))
        })
        .collect()
}

fn started_at() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|since| since.as_secs())
        .unwrap_or(1)
        // A million admissions per second of uptime before ids could overlap.
        .saturating_mul(1_000_000)
}

/// Origins are a parameter, not read from env here, so tests need not mutate
/// process-wide variables.
fn router(door: Arc<Door>, origins: AllowOrigin) -> Router {
    let board = Arc::clone(&door.lobbies);
    Router::new()
        .route("/healthz", get(healthz))
        .route("/version", get(build))
        .route("/token", post(admit))
        .route("/reports", post(report))
        .with_state(door)
        .merge(lobbies::routes(board))
        .layer(cors(origins))
}

/// No `allow_credentials`: it would make the wildcard origin illegal.
fn cors(origins: AllowOrigin) -> CorsLayer {
    CorsLayer::new()
        .allow_origin(origins)
        .allow_methods([
            axum::http::Method::GET,
            axum::http::Method::POST,
            axum::http::Method::DELETE,
        ])
        .allow_headers([axum::http::header::CONTENT_TYPE])
}

/// Exact origins, scheme included, no trailing slash. Unset means any: every
/// caller is a guest, so there is nothing to protect yet and a closed default
/// would only break dev. It will matter once sign-in exists.
fn allowed_origins() -> AllowOrigin {
    let Ok(raw) = std::env::var("RAREICON_ALLOWED_ORIGINS") else {
        warn!("RAREICON_ALLOWED_ORIGINS is unset: any origin may read the door's answers");
        return AllowOrigin::any();
    };

    let origins: Vec<HeaderValue> = raw
        .split(',')
        .map(str::trim)
        .filter(|entry| !entry.is_empty())
        .map(|entry| {
            HeaderValue::from_str(entry).unwrap_or_else(|_| {
                panic!("RAREICON_ALLOWED_ORIGINS holds a bad origin: {entry:?}")
            })
        })
        .collect();

    // Set but empty is deliberate, so it closes rather than opens.
    if origins.is_empty() {
        warn!("RAREICON_ALLOWED_ORIGINS is empty: no origin may read the door's answers");
        return AllowOrigin::list(Vec::new());
    }

    info!("the door answers pages on: {raw}");
    AllowOrigin::list(origins)
}

async fn serve(addr: SocketAddr, door: Arc<Door>) {
    let app = router(door, allowed_origins());

    match tokio::net::TcpListener::bind(addr).await {
        Ok(listener) => {
            info!("http door listening on {addr}");
            // The socket's address for `lobbies`, where no gateway says it.
            let app = app.into_make_service_with_connect_info::<SocketAddr>();
            if let Err(error) = axum::serve(listener, app).await {
                error!("the http door stopped: {error}");
            }
        }
        // Not a panic: the readiness probe fails the pod anyway, after this log.
        Err(error) => error!("could not bind the http door on {addr}: {error}"),
    }
}

/// Liveness only; reporting on the simulation would restart a busy server.
async fn healthz() -> &'static str {
    "ok"
}

async fn build() -> Json<Build> {
    Json(Build {
        version: env!("CARGO_PKG_VERSION"),
        protocol: format!("{PROTOCOL_ID:016x}"),
    })
}

/// A malformed secret is no secret rather than a refusal: the player still
/// gets in, only as somebody new.
fn secret_in(body: &[u8]) -> Option<String> {
    let secret = field_in(body, "secret")?;
    (SECRET_BYTES.contains(&secret.len()) && secret.bytes().all(|byte| byte.is_ascii_graphic()))
        .then_some(secret)
}

/// The Supabase access token a signed-in page sends. Bounded before it reaches
/// the verifier so a megabyte of base64 is dropped rather than parsed.
fn token_in(body: &[u8]) -> Option<String> {
    let token = field_in(body, "token")?;
    (TOKEN_BYTES.contains(&token.len())).then_some(token)
}

/// The hex ticket and the app the client initialized Steam with. [`Steam`]
/// checks the ticket's shape, since it is what puts it in a URL.
fn steam_in(body: &[u8]) -> Option<(String, u32)> {
    let ticket = field_in(body, "steam_ticket")?;
    let body: serde_json::Value = serde_json::from_slice(body).ok()?;
    let app = u32::try_from(body.get("steam_app")?.as_u64()?).ok()?;
    Some((ticket, app))
}

fn field_in(body: &[u8], name: &str) -> Option<String> {
    let body: serde_json::Value = serde_json::from_slice(body).ok()?;
    Some(body.get(name)?.as_str()?.to_string())
}

const SECRET_BYTES: std::ops::RangeInclusive<usize> = 32..=128;
const TOKEN_BYTES: std::ops::RangeInclusive<usize> = 32..=8192;
/// Room for a token, a Steam ticket and a secret, with slack.
const BODY_BYTES: usize = 64 * 1024;

/// The body is read as bytes, not `Json`, so the browser can send it as
/// `text/plain` and skip a CORS preflight.
async fn admit(
    State(door): State<Arc<Door>>,
    request: axum::extract::Request,
) -> Result<Json<Admission>, StatusCode> {
    let (from, body) = lobbies::read(request, BODY_BYTES).await?;
    // A refusal the client retries, which is what carries it to the next world.
    if door.shut.load(Ordering::Acquire) {
        return Err(StatusCode::SERVICE_UNAVAILABLE);
    }
    let client_id = door.next_client_id.fetch_add(1, Ordering::Relaxed);

    // A token that does not verify falls through to the guest path rather than
    // refusing: a session that lapsed while the page was open costs the player
    // their name, not their evening.
    let signed_in = match (&door.accounts, token_in(&body)) {
        (Some(accounts), Some(token)) => accounts.identify(&token).await,
        _ => None,
    };

    // Asked only when the token did not answer, so a signed-in page never
    // waits on Steam.
    let steamed = match (&signed_in, &door.steam, steam_in(&body)) {
        (None, Some(steam), Some((ticket, app))) => {
            let now = std::time::Instant::now();
            match door.lobbies.may_ask(from, now) {
                true => {
                    let identity = steam.identify(&ticket, app).await;
                    if identity.is_none() {
                        door.lobbies.unvouched(from, now);
                    }
                    identity
                }
                false => None,
            }
        }
        _ => None,
    };

    if barred(&door.lobbies, steamed.as_ref(), std::time::Instant::now()) {
        return Err(StatusCode::FORBIDDEN);
    }

    let identity = admitted(
        signed_in.or(steamed),
        secret_in(&body).map(|secret| Identity::guest(&door.key, &secret)),
        client_id,
    );

    // A token needs at least one address.
    let addrs = if door.public_addrs.is_empty() {
        vec![SocketAddr::from((
            std::net::Ipv4Addr::LOCALHOST,
            crate::listen::port("RAREICON_UDP_PORT", crate::listen::DEFAULT_UDP_PORT),
        ))]
    } else {
        door.public_addrs.clone()
    };

    let token = ConnectToken::build(addrs.as_slice(), PROTOCOL_ID, client_id, door.key)
        .expire_seconds(TOKEN_EXPIRE_SECONDS)
        .user_data(identity.to_user_data())
        .generate()
        .map_err(|error| {
            error!("could not mint a connect token: {error}");
            StatusCode::INTERNAL_SERVER_ERROR
        })?;

    let bytes = token.try_into_bytes().map_err(|error| {
        error!("could not serialize a connect token: {error}");
        StatusCode::INTERNAL_SERVER_ERROR
    })?;

    Ok(Json(Admission {
        token: BASE64.encode(bytes),
        name: identity.name,
        expires_in: TOKEN_EXPIRE_SECONDS,
        protocol: PROTOCOL_ID,
        version: env!("CARGO_PKG_VERSION"),
    }))
}

/// The reporter is a signed-in account or a Steam ticket the board vouches
/// for, never a name in the body. A denied player files nothing.
async fn report(State(door): State<Arc<Door>>, request: axum::extract::Request) -> StatusCode {
    let (from, body) = match lobbies::read(request, BODY_BYTES).await {
        Ok(read) => read,
        Err(status) => return status,
    };
    let now = std::time::Instant::now();
    let account = match (&door.accounts, token_in(&body)) {
        (Some(accounts), Some(token)) => accounts
            .identify(&token)
            .await
            .and_then(|identity| identity.key),
        _ => None,
    };
    let reporter = match (account, ticket_in(&body)) {
        (Some(key), _) => Reporter::Account(key),
        (None, Some((ticket, app))) => match door.lobbies.vouch(ticket, app, from, now).await {
            Ok(steamid) if door.lobbies.denies(steamid, now) => return StatusCode::FORBIDDEN,
            Ok(steamid) => Reporter::Steam(steamid),
            Err(refused) => return refused.status(),
        },
        (None, None) => return Refused::Unvouched.status(),
    };
    match door
        .reports
        .take(reporter, &body, std::time::Instant::now())
    {
        Ok(_) => StatusCode::NO_CONTENT,
        Err(refused) => refused.status(),
    }
}

/// The ticket as `/lobbies` names it, which is what the game already sends.
fn ticket_in(body: &[u8]) -> Option<(String, u32)> {
    let ticket = field_in(body, "ticket")?;
    let body: serde_json::Value = serde_json::from_slice(body).ok()?;
    let app = u32::try_from(body.get("app_id")?.as_u64()?).ok()?;
    Some((ticket, app))
}

/// A Steam player on the lobby denylist. Only Steam names a SteamID, so a
/// guest or a Supabase account is never barred here.
fn barred(board: &Board, steamed: Option<&Identity>, now: std::time::Instant) -> bool {
    steamed
        .and_then(Identity::steamid)
        .is_some_and(|steamid| board.denies(steamid, now))
}

/// Whoever vouched, then the guest a secret makes, then nobody.
fn admitted(vouched: Option<Identity>, returning: Option<Identity>, client_id: u64) -> Identity {
    vouched.or(returning).unwrap_or_else(|| Identity {
        name: format!("guest-{:06x}", client_id & 0xFF_FFFF),
        key: None,
        kind: Kind::Guest,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_door_path_is_routed_by_the_gateway() {
        let route = include_str!("../../../../kube/agones/rareicon/manifests/game-httproute.yaml");
        for path in ["/token", "/healthz", "/version", "/lobbies", "/reports"] {
            assert!(
                route.contains(&format!("value: {path}\n")),
                "{path} is not in game-httproute.yaml"
            );
        }
    }

    #[test]
    fn each_admission_gets_its_own_client_id() {
        let ids = AtomicU64::new(started_at());

        let first = ids.fetch_add(1, Ordering::Relaxed);
        let second = ids.fetch_add(1, Ordering::Relaxed);

        assert_ne!(first, second);
    }

    #[test]
    fn a_restart_starts_past_where_it_began() {
        assert!(started_at() > 1_000_000);
    }

    use axum::body::Body;
    use axum::http::{Request, StatusCode};
    use tower::ServiceExt;

    fn door() -> Arc<Door> {
        Arc::new(Door {
            key: [0u8; 32],
            accounts: None,
            steam: None,
            public_addrs: Vec::new(),
            next_client_id: AtomicU64::new(started_at()),
            shut: Arc::default(),
            lobbies: Arc::new(Board::new(None)),
            reports: Desk::default(),
        })
    }

    async fn call(request: Request<Body>) -> (StatusCode, Vec<u8>) {
        let response = router(door(), AllowOrigin::any())
            .oneshot(request)
            .await
            .unwrap();
        let status = response.status();
        let body = axum::body::to_bytes(response.into_body(), usize::MAX)
            .await
            .unwrap();
        (status, body.to_vec())
    }

    #[tokio::test]
    async fn healthz_is_up() {
        let (status, body) = call(
            Request::builder()
                .uri("/healthz")
                .body(Body::empty())
                .unwrap(),
        )
        .await;

        assert_eq!(status, StatusCode::OK);
        assert_eq!(body, b"ok");
    }

    #[tokio::test]
    async fn the_door_names_the_protocol_it_speaks() {
        let (status, body) = call(
            Request::builder()
                .method("POST")
                .uri("/token")
                .body(Body::empty())
                .unwrap(),
        )
        .await;

        assert_eq!(status, StatusCode::OK);

        let answer: serde_json::Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(
            answer["protocol"].as_u64(),
            Some(PROTOCOL_ID),
            "the door minted a token against a protocol it did not name"
        );
        assert!(
            answer["version"].as_str().is_some_and(|it| !it.is_empty()),
            "a mismatch has to be able to name the build that is not stale"
        );
    }

    #[tokio::test]
    async fn a_shut_door_mints_nothing() {
        let door = door();
        door.shut.store(true, Ordering::Release);
        let response = router(door, AllowOrigin::any())
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/token")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();

        assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
    }

    #[tokio::test]
    async fn the_version_names_the_protocol_without_minting() {
        let (status, body) = call(
            Request::builder()
                .uri("/version")
                .body(Body::empty())
                .unwrap(),
        )
        .await;

        assert_eq!(status, StatusCode::OK);

        let answer: serde_json::Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(
            answer["protocol"].as_str(),
            Some(format!("{PROTOCOL_ID:016x}").as_str())
        );
        assert_eq!(answer["version"].as_str(), Some(env!("CARGO_PKG_VERSION")));
        assert!(answer.get("token").is_none());
    }

    #[tokio::test]
    async fn a_token_is_a_whole_connect_token() {
        let (status, body) = call(
            Request::builder()
                .method("POST")
                .uri("/token")
                .body(Body::empty())
                .unwrap(),
        )
        .await;

        assert_eq!(status, StatusCode::OK);

        let answer: serde_json::Value = serde_json::from_slice(&body).unwrap();
        let encoded = answer["token"].as_str().expect("an answer carries a token");
        let raw = BASE64.decode(encoded).expect("the token is base64");

        assert_eq!(raw.len(), lightyear::netcode::CONNECT_TOKEN_BYTES);
        assert!(answer["expires_in"].is_number());
    }

    #[tokio::test]
    async fn two_admissions_are_two_players() {
        let door = door();

        let mut names = Vec::new();
        for _ in 0..2 {
            let response = router(Arc::clone(&door), AllowOrigin::any())
                .oneshot(
                    Request::builder()
                        .method("POST")
                        .uri("/token")
                        .body(Body::empty())
                        .unwrap(),
                )
                .await
                .unwrap();
            let body = axum::body::to_bytes(response.into_body(), usize::MAX)
                .await
                .unwrap();
            let answer: serde_json::Value = serde_json::from_slice(&body).unwrap();
            names.push(answer["name"].as_str().unwrap().to_owned());
        }

        assert_ne!(names[0], names[1]);
    }

    async fn name_for(door: &Arc<Door>, body: &'static str) -> String {
        let response = router(Arc::clone(door), AllowOrigin::any())
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/token")
                    .body(Body::from(body))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        let body = axum::body::to_bytes(response.into_body(), usize::MAX)
            .await
            .unwrap();
        let answer: serde_json::Value = serde_json::from_slice(&body).unwrap();
        answer["name"].as_str().unwrap().to_owned()
    }

    #[tokio::test]
    async fn a_returning_secret_is_the_same_guest() {
        let door = door();
        let secret =
            r#"{"secret":"00112233445566778899aabbccddeeff00112233445566778899aabbccddeeff"}"#;

        assert_eq!(name_for(&door, secret).await, name_for(&door, secret).await);
    }

    #[tokio::test]
    async fn a_different_secret_is_a_different_guest() {
        let door = door();
        let one =
            r#"{"secret":"00112233445566778899aabbccddeeff00112233445566778899aabbccddeeff"}"#;
        let two =
            r#"{"secret":"00112233445566778899aabbccddeeff00112233445566778899aabbccddeef0"}"#;

        assert_ne!(name_for(&door, one).await, name_for(&door, two).await);
    }

    /// An unconfigured door (every laptop, and every test here) has nobody to
    /// ask about a token, so the secret beside it still decides who this is.
    #[tokio::test]
    async fn a_token_no_one_can_verify_leaves_a_guest_a_guest() {
        let door = door();
        let secret = "00112233445566778899aabbccddeeff00112233445566778899aabbccddeeff";
        let alone =
            r#"{"secret":"00112233445566778899aabbccddeeff00112233445566778899aabbccddeeff"}"#;
        let with_token: &'static str = Box::leak(
            format!(r#"{{"secret":"{secret}","token":"{}"}}"#, "z".repeat(64)).into_boxed_str(),
        );

        assert_eq!(
            name_for(&door, alone).await,
            name_for(&door, with_token).await
        );
    }

    fn steam_door(apps: Vec<u32>) -> Arc<Door> {
        Arc::new(Door {
            key: [0u8; 32],
            accounts: None,
            steam: Some(crate::steam::unreachable(apps)),
            public_addrs: Vec::new(),
            next_client_id: AtomicU64::new(started_at()),
            shut: Arc::default(),
            lobbies: Arc::new(Board::new(None)),
            reports: Desk::default(),
        })
    }

    const SECRET: &str =
        r#"{"secret":"00112233445566778899aabbccddeeff00112233445566778899aabbccddeeff"}"#;

    fn with_ticket_for(app: u32) -> &'static str {
        Box::leak(
            format!(
                r#"{{"secret":"00112233445566778899aabbccddeeff00112233445566778899aabbccddeeff","steam_ticket":"00112233445566778899aabbccddeeff","steam_app":{app}}}"#
            )
            .into_boxed_str(),
        )
    }

    #[tokio::test]
    async fn a_ticket_for_an_app_not_listed_leaves_a_guest_a_guest() {
        let door = steam_door(vec![2_238_370]);

        assert_eq!(
            name_for(&door, SECRET).await,
            name_for(&door, with_ticket_for(480)).await
        );
    }

    #[tokio::test]
    async fn a_ticket_steam_cannot_be_asked_about_leaves_a_guest_a_guest() {
        let door = steam_door(vec![2_238_370]);

        assert_eq!(
            name_for(&door, SECRET).await,
            name_for(&door, with_ticket_for(2_238_370)).await
        );
    }

    #[test]
    fn a_ticket_and_its_app_are_read_out_of_the_body() {
        assert_eq!(
            steam_in(with_ticket_for(2_238_370).as_bytes()),
            Some(("00112233445566778899aabbccddeeff".to_string(), 2_238_370))
        );
        assert_eq!(steam_in(br#"{"steam_ticket":"00"}"#), None);
        assert_eq!(
            steam_in(br#"{"steam_ticket":"00","steam_app":4294967296}"#),
            None
        );
    }

    #[test]
    fn whoever_vouched_comes_before_a_secret_and_a_secret_before_nobody() {
        let steam = Identity::steam(76_561_197_960_287_930, "gabe".to_string());
        let guest = Identity::guest(&[0; 32], "0123456789abcdef0123456789abcdef");

        assert_eq!(admitted(Some(steam.clone()), Some(guest.clone()), 1), steam);
        assert_eq!(admitted(None, Some(guest.clone()), 1), guest);
        let nobody = admitted(None, None, 1);
        assert_eq!((nobody.key, nobody.kind), (None, Kind::Guest));
    }

    #[test]
    fn a_denied_steam_player_is_barred_and_nobody_else() {
        const DENIED: u64 = 76_561_197_960_287_930;
        let dir = std::env::temp_dir().join(format!("rareicon-door-deny-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("steamids");
        std::fs::write(&file, format!("{DENIED} # griefing\n")).unwrap();
        let board = Board::new(None).denying(Some(file));
        let now = std::time::Instant::now();

        let denied = Identity::steam(DENIED, "gabe".to_string());
        assert_eq!(denied.steamid(), Some(DENIED));
        assert!(barred(&board, Some(&denied), now));
        let other = Identity::steam(DENIED + 1, "other".to_string());
        assert!(!barred(&board, Some(&other), now));
        let guest = Identity::guest(&[0; 32], "0123456789abcdef0123456789abcdef");
        assert_eq!(guest.steamid(), None);
        assert!(!barred(&board, Some(&guest), now));
        assert!(!barred(&board, None, now));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_token_is_read_out_of_the_body_beside_the_secret() {
        let body = br#"{"secret":"s","token":"0123456789abcdef0123456789abcdef0123"}"#;

        assert_eq!(
            token_in(body).as_deref(),
            Some("0123456789abcdef0123456789abcdef0123")
        );
    }

    /// Bounded before the verifier sees it: too short to be a JWT, or long
    /// enough to be an attack, is not a token.
    #[test]
    fn a_token_of_the_wrong_size_is_no_token() {
        assert_eq!(token_in(br#"{"token":"short"}"#), None);
        let long = format!(r#"{{"token":"{}"}}"#, "a".repeat(9000));
        assert_eq!(token_in(long.as_bytes()), None);
    }

    #[tokio::test]
    async fn a_short_secret_is_no_secret() {
        let door = door();
        let short = r#"{"secret":"abc"}"#;

        assert_ne!(name_for(&door, short).await, name_for(&door, short).await);
    }

    use axum::http::header::ACCESS_CONTROL_ALLOW_ORIGIN;

    /// The `Access-Control-Allow-Origin` a page on `origin` would receive.
    async fn as_page(origins: AllowOrigin, origin: &str) -> Option<String> {
        let response = router(door(), origins)
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/token")
                    .header("origin", origin)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();

        assert_eq!(response.status(), StatusCode::OK);
        response
            .headers()
            .get(ACCESS_CONTROL_ALLOW_ORIGIN)
            .map(|value| value.to_str().unwrap().to_owned())
    }

    #[tokio::test]
    async fn a_listed_origin_may_read_the_answer() {
        let listed = AllowOrigin::list([HeaderValue::from_static("https://rareicon.com")]);

        assert_eq!(
            as_page(listed, "https://rareicon.com").await.as_deref(),
            Some("https://rareicon.com")
        );
    }

    /// The token is still minted; CORS only withholds the header.
    #[tokio::test]
    async fn an_unlisted_origin_may_not() {
        let listed = AllowOrigin::list([HeaderValue::from_static("https://rareicon.com")]);

        assert_eq!(as_page(listed, "https://not-rareicon.example").await, None);
    }

    /// `astro dev` serves on `localhost:4321`.
    #[tokio::test]
    async fn the_default_lets_a_dev_page_read_the_answer() {
        assert_eq!(
            as_page(AllowOrigin::any(), "http://localhost:4321")
                .await
                .as_deref(),
            Some("*")
        );
    }

    /// rareicon.com reads the public rooms across origins, as it reads a token.
    #[tokio::test]
    async fn the_site_may_read_the_public_rooms() {
        let listed = AllowOrigin::list([HeaderValue::from_static("https://rareicon.com")]);
        let response = router(door(), listed)
            .oneshot(
                Request::builder()
                    .uri("/lobbies")
                    .header("origin", "https://rareicon.com")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();

        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(
            response.headers().get(ACCESS_CONTROL_ALLOW_ORIGIN).unwrap(),
            "https://rareicon.com"
        );
    }

    #[tokio::test]
    async fn an_empty_list_lets_nobody_read_the_answer() {
        assert_eq!(
            as_page(AllowOrigin::list(Vec::new()), "https://rareicon.com").await,
            None
        );
    }

    const ALICE: u64 = 76_561_197_960_287_930;
    const BOB: u64 = 76_561_197_960_287_931;
    const ALICE_TICKET: &str = "00112233445566778899aabbccddeeff";

    /// A door whose board vouches for Alice's ticket alone.
    fn reporting_door(deny: Option<std::path::PathBuf>) -> Arc<Door> {
        let verify: lobbies::Verify = Arc::new(|ticket: String, _app: u32| -> lobbies::Verdict {
            Box::pin(async move { (ticket == ALICE_TICKET).then_some(ALICE) })
        });
        Arc::new(Door {
            key: [0u8; 32],
            accounts: None,
            steam: None,
            public_addrs: Vec::new(),
            next_client_id: AtomicU64::new(started_at()),
            shut: Arc::default(),
            lobbies: Arc::new(Board::new(Some(verify)).denying(deny)),
            reports: Desk::default(),
        })
    }

    fn reported(ticket: &str, target: u64) -> Request<Body> {
        Request::builder()
            .method("POST")
            .uri("/reports")
            .header("content-type", "text/plain")
            .body(Body::from(
                serde_json::json!({
                    "ticket": ticket,
                    "app_id": 3_791_950,
                    "target_steamid": target.to_string(),
                    "reason": "harassment",
                })
                .to_string(),
            ))
            .unwrap()
    }

    #[tokio::test]
    async fn a_report_is_taken_once_per_window_from_a_vouched_player() {
        let door = reporting_door(None);
        let send = |request| router(Arc::clone(&door), AllowOrigin::any()).oneshot(request);

        assert_eq!(
            send(reported(ALICE_TICKET, BOB)).await.unwrap().status(),
            StatusCode::NO_CONTENT
        );
        assert_eq!(
            send(reported(ALICE_TICKET, BOB)).await.unwrap().status(),
            StatusCode::TOO_MANY_REQUESTS
        );
    }

    #[tokio::test]
    async fn a_report_from_nobody_steam_vouches_for_is_refused() {
        let door = reporting_door(None);
        let send = |request| router(Arc::clone(&door), AllowOrigin::any()).oneshot(request);

        assert_eq!(
            send(reported("ffeeddccbbaa99887766554433221100", BOB))
                .await
                .unwrap()
                .status(),
            StatusCode::UNAUTHORIZED
        );
        let anonymous = Request::builder()
            .method("POST")
            .uri("/reports")
            .body(Body::from(
                serde_json::json!({ "target_steamid": BOB.to_string(), "reason": "other" })
                    .to_string(),
            ))
            .unwrap();
        assert_eq!(
            send(anonymous).await.unwrap().status(),
            StatusCode::UNAUTHORIZED
        );
    }

    #[tokio::test]
    async fn a_denied_player_files_no_report() {
        let dir = std::env::temp_dir().join(format!("rareicon-report-deny-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("steamids");
        std::fs::write(&file, format!("{ALICE}\n")).unwrap();
        let door = reporting_door(Some(file));

        let status = router(door, AllowOrigin::any())
            .oneshot(reported(ALICE_TICKET, BOB))
            .await
            .unwrap()
            .status();
        std::fs::remove_dir_all(&dir).ok();

        assert_eq!(status, StatusCode::FORBIDDEN);
    }
}
