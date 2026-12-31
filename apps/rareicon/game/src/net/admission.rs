//! The connect credential: a signed token from the server's door when one is
//! configured (`RAREICON_TOKEN_URL` natively, `<meta name="rareicon:token-url">`
//! in the browser), otherwise a self-minted token on the all-zero dev key.
//! The door URL is deliberately not read from the query string: a link anyone
//! can send would then silently join a player to somebody else's shard.

use base64::Engine;
use base64::engine::general_purpose::STANDARD as BASE64;
use bevy::prelude::*;
use crossbeam_channel::{Receiver, TryRecvError, bounded};
use lightyear::netcode::{CONNECT_TOKEN_BYTES, ConnectToken, Key};
use lightyear::prelude::Authentication;
use mmorpg_net::dim2::PROTOCOL_ID;
use std::net::SocketAddr;

use super::status::{Rotating, Status, Tries, wait};

/// Matches the server's development fallback. Not a secret: a server accepting
/// it accepts tokens anyone can mint.
const DEV_PRIVATE_KEY: Key = [0u8; 32];

const DOOR_TIMEOUT_SECS: u64 = 10;

/// What a desktop dials when nothing names a door: see [`super::live`].
#[cfg(not(target_arch = "wasm32"))]
const LIVE_DOOR: &str = "https://wss.rareicon.com/token";

/// Past this the knock goes without a ticket, as a guest: Steam answering
/// slowly is no reason to keep a player on the loading screen.
#[cfg(not(target_arch = "wasm32"))]
const TICKET_WAIT: std::time::Duration = std::time::Duration::from_secs(3);

/// A Web API ticket, and the app it was made for: a Playtest and the store
/// app are verified against different ids.
#[derive(Debug, Clone, PartialEq)]
pub struct SteamTicket {
    pub hex: String,
    pub app: u32,
}

#[derive(Resource)]
pub struct Admitted {
    pub auth: Authentication,
    /// `None` on the development path, where the server names the player.
    pub name: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Refusal {
    /// This build and the server disagree on the protocol.
    Stale(String),
    /// Nothing answered, or only the proxy in front of the server did.
    Unreachable(String),
    Refused(String),
}

impl From<String> for Refusal {
    fn from(why: String) -> Self {
        Refusal::Refused(why)
    }
}

impl From<&str> for Refusal {
    fn from(why: &str) -> Self {
        Refusal::Refused(why.to_string())
    }
}

impl std::fmt::Display for Refusal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Refusal::Stale(why) | Refusal::Unreachable(why) | Refusal::Refused(why) => {
                f.write_str(why)
            }
        }
    }
}

type Answer = Result<Admitted, Refusal>;

#[derive(Resource)]
struct Asking(Receiver<Answer>);

/// The session the player is signed in on, when they are.
///
/// A resource rather than a read at the call site, because on a desktop the
/// game itself is what holds a session -- from the environment today, from an
/// in-game sign-in later -- and a resource is where that lands. The browser
/// leaves it empty and is asked at the moment of the knock instead: there the
/// page owns the session and the page is what refreshes it, so the only token
/// worth sending is the one it hands over that instant.
#[derive(Resource, Default, Clone)]
pub struct Credential(pub Option<String>);

/// What makes a returning guest the same guest. Kept by the browser across
/// reloads; a native process keeps it only as long as it runs.
#[derive(Resource, Clone)]
struct Secret(String);

pub struct AdmissionPlugin;

impl Plugin for AdmissionPlugin {
    fn build(&self, app: &mut App) {
        app.insert_resource(Secret(secret()))
            .insert_resource(Credential(held_token()))
            .add_systems(
                Update,
                (retry, ask, collect).chain().in_set(AdmissionSystems),
            )
            // A token is good for seconds, and the ground can take longer
            // than that to be built under load: none is asked for before.
            .configure_sets(
                Update,
                AdmissionSystems.run_if(
                    in_state(crate::front::Way::Realm).and_then(crate::world::ground_ready),
                ),
            );
    }
}

/// Before `connect`, so a token is used the frame it arrives.
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub struct AdmissionSystems;

fn retry(time: Res<Time<Real>>, mut status: ResMut<Status>) {
    if let Status::Waiting { until, .. } = *status
        && time.elapsed_secs_f64() >= until
    {
        *status = Status::Asking;
    }
}

fn ask(
    endpoint: Res<super::connect::ServerEndpoint>,
    secret: Res<Secret>,
    credential: Res<Credential>,
    tries: Res<Tries>,
    mut status: ResMut<Status>,
    mut commands: Commands,
    #[cfg(all(feature = "steam", not(target_arch = "wasm32")))] steam: Option<
        Res<super::steam::Steam>,
    >,
) {
    if *status != Status::Asking {
        return;
    }
    *status = Status::Knocking;

    let Some(url) = door() else {
        // A fresh id per try: the server may not have noticed the last one leave.
        commands.insert_resource(Admitted {
            auth: manual(
                endpoint.addr,
                endpoint.client_id.wrapping_add(u64::from(tries.0)),
            ),
            name: None,
        });
        return;
    };

    // crossbeam because `std::sync::mpsc::Receiver` is `!Sync` and cannot be a
    // resource. On wasm it carries the answer out of a future rather than a thread.
    let (tx, rx) = bounded(1);
    info!("asking {url} for a connect token");
    #[cfg(all(feature = "steam", not(target_arch = "wasm32")))]
    let ticket = steam.map(|steam| steam.ask());
    #[cfg(not(all(feature = "steam", not(target_arch = "wasm32"))))]
    let ticket = None;
    knock(url, secret.0.clone(), credential.0.clone(), ticket, tx);

    commands.insert_resource(Asking(rx));
}

#[cfg(target_arch = "wasm32")]
const SECRET_KEY: &str = "rareicon:guest";

fn fresh_secret() -> String {
    lightyear::netcode::generate_key()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

fn usable(secret: &str) -> bool {
    secret.len() == 64 && secret.bytes().all(|byte| byte.is_ascii_hexdigit())
}

#[cfg(not(target_arch = "wasm32"))]
fn secret() -> String {
    std::env::var("RAREICON_GUEST_SECRET")
        .ok()
        .filter(|secret| usable(secret))
        .unwrap_or_else(fresh_secret)
}

/// A browser that refuses storage (private mode, blocked cookies) still
/// plays, as a new guest each load.
#[cfg(target_arch = "wasm32")]
fn secret() -> String {
    if let Some(kept) = crate::page::stored(SECRET_KEY).filter(|kept| usable(kept)) {
        return kept;
    }
    let made = fresh_secret();
    crate::page::store(SECRET_KEY, &made);
    made
}

/// The secret always goes: it is what the player falls back to when the door
/// cannot verify the token or the ticket, and the door prefers those when it
/// can -- the token first.
fn door_body(secret: &str, token: Option<&str>, steam: Option<&SteamTicket>) -> String {
    let mut body = serde_json::json!({ "secret": secret });
    if let Some(token) = token {
        body["token"] = token.into();
    }
    if let Some(steam) = steam {
        body["steam_ticket"] = steam.hex.as_str().into();
        body["steam_app"] = steam.app.into();
    }
    body.to_string()
}

/// What the game starts holding. An environment variable today -- how a Steam
/// build or a launcher hands a session over -- and whatever an in-game sign-in
/// puts there afterwards.
#[cfg(not(target_arch = "wasm32"))]
fn held_token() -> Option<String> {
    std::env::var("RAREICON_ACCESS_TOKEN")
        .ok()
        .map(|token| token.trim().to_string())
        .filter(|token| !token.is_empty())
}

/// Empty: the browser asks the page per knock rather than holding anything.
#[cfg(target_arch = "wasm32")]
fn held_token() -> Option<String> {
    None
}

#[cfg(not(target_arch = "wasm32"))]
pub(super) fn door() -> Option<String> {
    std::env::var("RAREICON_TOKEN_URL")
        .ok()
        .or_else(|| super::live().then(|| LIVE_DOOR.to_string()))
}

/// A missing tag means development (e.g. a bare file server), not an error.
#[cfg(target_arch = "wasm32")]
pub(super) fn door() -> Option<String> {
    crate::page::meta("rareicon:token-url")
}

#[cfg(not(target_arch = "wasm32"))]
fn knock(
    url: String,
    secret: String,
    token: Option<String>,
    ticket: Option<Receiver<SteamTicket>>,
    tx: crossbeam_channel::Sender<Answer>,
) {
    // Detached: on timeout the thread ends and the closed channel reads as a refusal.
    std::thread::spawn(move || {
        let ticket = ticket.and_then(|ticket| match ticket.recv_timeout(TICKET_WAIT) {
            Ok(ticket) => {
                info!("knocking with a steam ticket for app {}", ticket.app);
                Some(ticket)
            }
            Err(crossbeam_channel::RecvTimeoutError::Timeout) => {
                warn!("steam sent no ticket in time; knocking without one");
                None
            }
            Err(crossbeam_channel::RecvTimeoutError::Disconnected) => None,
        });
        let _ = tx.send(fetch(&url, &secret, token.as_deref(), ticket.as_ref()));
    });
}

#[cfg(target_arch = "wasm32")]
fn knock(
    url: String,
    secret: String,
    token: Option<String>,
    _steam: Option<Receiver<SteamTicket>>,
    tx: crossbeam_channel::Sender<Answer>,
) {
    wasm_bindgen_futures::spawn_local(async move {
        // Asked now rather than held: the page's session refreshes, and the
        // token worth sending is the one it has at this moment.
        let token = match token {
            Some(token) => Some(token),
            None => crate::page::token().await,
        };
        let _ = tx.send(fetch(&url, &secret, token.as_deref()).await);
    });
}

/// What an ingress answers for a server that is down: a cluster rebooting
/// reads as this, and as "turned away" it told the player nothing.
fn gone(status: u16) -> bool {
    matches!(status, 502..=504)
}

fn manual(addr: SocketAddr, client_id: u64) -> Authentication {
    Authentication::Manual {
        server_addr: addr,
        client_id,
        private_key: DEV_PRIVATE_KEY,
        protocol_id: PROTOCOL_ID,
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn fetch(url: &str, secret: &str, token: Option<&str>, steam: Option<&SteamTicket>) -> Answer {
    let response = ureq::post(url)
        .timeout(std::time::Duration::from_secs(DOOR_TIMEOUT_SECS))
        .set("Content-Type", "application/json")
        .send_string(&door_body(secret, token, steam))
        .map_err(|error| match error {
            ureq::Error::Status(status, _) if !gone(status) => {
                Refusal::Refused(format!("the door refused: {error}"))
            }
            _ => Refusal::Unreachable(format!("could not reach the door: {error}")),
        })?;

    // Not `into_json`: ureq's `json` feature pulls in a second serde_json.
    let body = response
        .into_string()
        .map_err(|error| format!("could not read the door's answer: {error}"))?;
    parse(&body)
}

#[cfg(target_arch = "wasm32")]
async fn fetch(url: &str, secret: &str, token: Option<&str>) -> Answer {
    use wasm_bindgen::JsCast;

    let options = web_sys::RequestInit::new();
    options.set_method("POST");
    // A string body goes as `text/plain`, which spares a CORS preflight; the
    // door reads the bytes whatever they are labelled.
    let body = door_body(secret, token, None);
    options.set_body(&wasm_bindgen::JsValue::from_str(&body));
    // `fetch` has no timeout of its own; without this a hung door leaves the
    // player on the loading screen forever.
    let deadline = deadline(DOOR_TIMEOUT_SECS);
    options.set_signal(Some(&deadline.signal()));

    let request = web_sys::Request::new_with_str_and_init(url, &options)
        .map_err(|error| format!("the door's address would not parse: {}", say(&error)))?;

    let response = wasm_bindgen_futures::JsFuture::from(crate::page::fetch(&request))
        .await
        .map_err(|error| {
            Refusal::Unreachable(format!("could not reach the door: {}", say(&error)))
        })?;
    let response: web_sys::Response = response
        .dyn_into()
        .map_err(|_| "fetch did not answer with a response".to_string())?;

    // A 4xx/5xx resolves the promise rather than rejecting it.
    if !response.ok() {
        let why = format!("the door answered {}", response.status());
        return Err(match gone(response.status()) {
            true => Refusal::Unreachable(why),
            false => why.into(),
        });
    }

    let body = wasm_bindgen_futures::JsFuture::from(
        response
            .text()
            .map_err(|error| format!("the door's answer had no body: {}", say(&error)))?,
    )
    .await
    .map_err(|error| format!("could not read the door's answer: {}", say(&error)))?;

    parse(
        &body
            .as_string()
            .ok_or_else(|| "the door's answer was not text".to_string())?,
    )
}

/// `once_into_js` because a dropped `Closure` is freed while the browser still
/// holds it, and the timer silently fires into nothing. Leaking one per
/// connection attempt is the cheaper mistake.
#[cfg(target_arch = "wasm32")]
fn deadline(secs: u64) -> web_sys::AbortController {
    use wasm_bindgen::closure::Closure;

    let control = web_sys::AbortController::new().expect("no AbortController in this browser");

    let fire = control.clone();
    let alarm = Closure::once_into_js(move || fire.abort());
    crate::page::after((secs * 1_000) as i32, &alarm);

    control
}

/// A thrown `JsValue` is not promised to be an `Error`, so stringify it.
#[cfg(target_arch = "wasm32")]
fn say(error: &wasm_bindgen::JsValue) -> String {
    js_sys::JSON::stringify(error)
        .ok()
        .and_then(|text| text.as_string())
        .unwrap_or_else(|| "an error with nothing to say".to_string())
}

/// Shared by both platforms so the token checks cannot diverge between builds.
fn parse(body: &str) -> Answer {
    let body: serde_json::Value = serde_json::from_str(body)
        .map_err(|error| format!("the door's answer was not json: {error}"))?;

    // Checked before the token, since netcode would refuse a mismatch silently.
    // A door that names no protocol predates the field and is not a mismatch.
    if let Some(theirs) = body.get("protocol").and_then(serde_json::Value::as_u64)
        && theirs != PROTOCOL_ID
    {
        let named = body
            .get("version")
            .and_then(|version| version.as_str())
            .unwrap_or("an unknown build");
        return Err(Refusal::Stale(format!(
            "this build speaks protocol {PROTOCOL_ID:#x} and the server speaks {theirs:#x} \
             (server {named}). Reload the page to pick up the current client."
        )));
    }

    let encoded = body
        .get("token")
        .and_then(|token| token.as_str())
        .ok_or_else(|| "the door's answer had no token".to_string())?;

    let bytes = BASE64
        .decode(encoded)
        .map_err(|error| format!("the token was not base64: {error}"))?;

    let bytes: [u8; CONNECT_TOKEN_BYTES] = bytes.try_into().map_err(|bytes: Vec<u8>| {
        format!(
            "the token was {} bytes, not {CONNECT_TOKEN_BYTES}",
            bytes.len()
        )
    })?;

    let token = ConnectToken::try_from_bytes(&bytes)
        .map_err(|error| format!("the token would not parse: {error}"))?;

    Ok(Admitted {
        auth: Authentication::Token(token),
        name: body
            .get("name")
            .and_then(|name| name.as_str())
            .map(str::to_string),
    })
}

fn collect(
    asking: Option<Res<Asking>>,
    time: Res<Time<Real>>,
    rotating: Option<Res<Rotating>>,
    mut status: ResMut<Status>,
    mut tries: ResMut<Tries>,
    mut commands: Commands,
) {
    let Some(asking) = asking else {
        return;
    };

    let why = match asking.0.try_recv() {
        Ok(Ok(admitted)) => {
            if let Some(name) = &admitted.name {
                info!("admitted as {name}");
            }
            commands.insert_resource(admitted);
            commands.remove_resource::<Asking>();
            return;
        }
        Ok(Err(Refusal::Stale(why))) => {
            error!("not admitted: {why}");
            commands.remove_resource::<Asking>();
            *status = Status::Stale;
            return;
        }
        Ok(Err(Refusal::Unreachable(why))) => {
            error!("not admitted: {why}");
            crate::i18n::keys::net::why::UNREACHABLE
        }
        Ok(Err(Refusal::Refused(why))) => {
            error!("not admitted: {why}");
            crate::i18n::keys::net::why::TURNED_AWAY
        }
        Err(TryRecvError::Empty) => return,
        Err(TryRecvError::Disconnected) => {
            error!("the door never answered");
            crate::i18n::keys::net::why::NOT_ANSWERING
        }
    };

    // The old world's door is gone and the new one not yet up.
    let why = match rotating {
        Some(_) => crate::i18n::keys::net::why::UPDATING,
        None => why,
    };
    commands.remove_resource::<Asking>();
    tries.0 += 1;
    *status = Status::Waiting {
        until: time.elapsed_secs_f64() + wait(tries.0, rotating.is_some()),
        why,
    };
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Not `expect_err`: `Admitted` is not `Debug`.
    fn refusal(answer: &str) -> String {
        match parse(answer) {
            Ok(_) => panic!("the door's answer was accepted: {answer}"),
            Err(why) => why.to_string(),
        }
    }

    #[test]
    fn a_stale_client_is_told_so_rather_than_left_on_a_dead_socket() {
        let answer = format!(
            r#"{{"token":"","name":"guest","expires_in":60,"protocol":{},"version":"9.9.9"}}"#,
            PROTOCOL_ID + 1
        );

        let refused = refusal(&answer);
        assert!(refused.contains("Reload"), "unhelpful refusal: {refused}");
        assert!(
            refused.contains("9.9.9"),
            "the server was not named: {refused}"
        );
    }

    /// Stale is the one refusal that is not retried.
    #[test]
    fn a_mismatch_is_stale_and_nothing_else_is() {
        let stale = format!(r#"{{"token":"","protocol":{}}}"#, PROTOCOL_ID + 1);
        assert!(matches!(parse(&stale), Err(Refusal::Stale(_))));

        let broken = format!(r#"{{"token":"eA==","protocol":{PROTOCOL_ID}}}"#);
        assert!(matches!(parse(&broken), Err(Refusal::Refused(_))));
        assert!(matches!(parse("not json"), Err(Refusal::Refused(_))));
    }

    #[test]
    fn only_a_proxy_speaking_for_a_down_server_is_unreachable() {
        assert!([502, 503, 504].into_iter().all(gone));
        assert!(![400, 401, 403, 429, 500].into_iter().any(gone));
    }

    #[test]
    fn a_secret_is_kept_only_if_it_is_one_we_made() {
        assert!(usable(&fresh_secret()));
        assert_ne!(fresh_secret(), fresh_secret());
        assert!(!usable("short"));
        assert!(!usable(&"g".repeat(64)));
    }

    #[test]
    fn the_door_is_sent_the_secret() {
        let body: serde_json::Value = serde_json::from_str(&door_body("abc", None, None)).unwrap();
        assert_eq!(body["secret"], "abc");
        assert!(
            body.get("token").is_none(),
            "an unsigned-in player sent one"
        );
    }

    /// Both, because the token decides who this is and the secret is what the
    /// door falls back to when it cannot verify one.
    #[test]
    fn a_signed_in_player_sends_the_secret_too() {
        let body: serde_json::Value =
            serde_json::from_str(&door_body("abc", Some("jwt"), None)).unwrap();

        assert_eq!(body["secret"], "abc");
        assert_eq!(body["token"], "jwt");
        assert!(body.get("steam_ticket").is_none());
    }

    #[test]
    fn a_steam_player_sends_the_ticket_its_app_and_the_secret() {
        let ticket = SteamTicket {
            hex: "00ff".to_string(),
            app: crate::facts::STEAM_FULL,
        };
        let body: serde_json::Value =
            serde_json::from_str(&door_body("abc", Some("jwt"), Some(&ticket))).unwrap();

        assert_eq!(body["secret"], "abc");
        assert_eq!(body["token"], "jwt");
        assert_eq!(body["steam_ticket"], "00ff");
        assert_eq!(body["steam_app"], crate::facts::STEAM_FULL);
    }

    fn waiting_app() -> App {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .insert_resource(Status::Waiting {
                until: 60.0,
                why: crate::i18n::keys::net::why::LOST,
            })
            .add_systems(Update, retry);
        app
    }

    #[test]
    fn a_wait_is_waited_out_before_asking_again() {
        let mut app = waiting_app();
        app.world_mut().run_schedule(Update);
        assert!(matches!(
            *app.world().resource::<Status>(),
            Status::Waiting { .. }
        ));

        app.insert_resource(Status::Waiting {
            until: -1.0,
            why: crate::i18n::keys::net::why::LOST,
        });
        app.world_mut().run_schedule(Update);
        assert_eq!(*app.world().resource::<Status>(), Status::Asking);
    }

    #[test]
    fn the_protocol_is_checked_before_the_token() {
        let answer = format!(
            r#"{{"name":"guest","expires_in":60,"protocol":{}}}"#,
            PROTOCOL_ID + 1
        );

        let refused = refusal(&answer);
        assert!(refused.contains("protocol"), "{refused}");
    }

    #[test]
    fn a_door_that_names_no_protocol_is_not_a_mismatch() {
        let refused = refusal(r#"{"name":"guest","expires_in":60}"#);
        assert!(
            refused.contains("no token"),
            "an older door was refused for the wrong reason: {refused}"
        );
    }

    #[test]
    fn an_agreeing_door_is_read_on_to_the_token() {
        let answer = format!(r#"{{"token":"bm90IGEgdG9rZW4=","protocol":{PROTOCOL_ID}}}"#);

        let refused = refusal(&answer);
        assert!(
            refused.contains("bytes"),
            "stopped before the token: {refused}"
        );
    }
}
