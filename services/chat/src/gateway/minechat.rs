//! `/minechat` — JSON-framed WebSocket endpoint for Minecraft/Unity clients.
//!
//! ## Why this exists
//!
//! The existing `/ws` endpoint proxies raw IRC protocol frames so browser
//! IRC clients can talk to ergo as if they spoke IRC directly. That's great
//! for people running an IRC client in the browser, but it makes every new
//! game client re-implement an IRC parser just to say "hello".
//!
//! `/minechat` terminates the IRC protocol on the server side. Clients send
//! and receive structured [`ChatMessage`] JSON frames and never see a PRIVMSG
//! in their lives. The gateway translates JSON ↔ IRC internally, auto-joins
//! the game channel on connect, and enforces a channel + kind whitelist so a
//! malicious client can't send arbitrary raw IRC.
//!
//! ## Wire format (both directions)
//!
//! ```json
//! { "kind": "chat", "sender": "mc-abcd1234", "platform": "minecraft",
//!   "channel": "#world-events", "content": "hello", "payload": null }
//! ```
//!
//! ## Auth
//!
//! Reuses the JWT flow from [`/ws`]. The client nick is deterministically
//! derived from the JWT subject so a player can't impersonate another
//! player on the wire: `mc-<first 8 alnum chars of sub>`.
//!
//! ## Safety rails
//!
//! - **Channel whitelist** — clients can only publish to channels in
//!   [`ALLOWED_CHANNELS`]. Attempts on other channels are silently dropped
//!   (logged at debug).
//! - **Server-side platform tag** — the client's `platform` field is
//!   overwritten with the authenticated session's platform ("minecraft"
//!   for now). Prevents a client from claiming to be someone else's
//!   platform.
//! - **Server-side sender tag** — same treatment as `platform`; the server
//!   pins it to the authenticated nick.
//! - **No raw IRC passthrough** — there is no escape hatch to send arbitrary
//!   IRC commands from this endpoint. If you want raw IRC, use `/ws`.

use axum::{
    extract::ws::{Message, WebSocket, WebSocketUpgrade},
    extract::Request,
    http::StatusCode,
    response::IntoResponse,
};
use bevy_chat::{ChatMessage, MessageKind};
use futures_util::{SinkExt, StreamExt};
use std::sync::Arc;
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::sync::Mutex;
use tokio::time::{interval, timeout};
use tracing::{debug, error, info, warn};

const WS_PING_INTERVAL: Duration = Duration::from_secs(30);
const WS_READ_DEADLINE: Duration = Duration::from_secs(90);

use crate::auth::jwt;
use crate::gateway::ergo;
use crate::gateway::sasl;

/// Handle to the ergo writer, shared between the two session tasks so
/// either one can emit a line (PONG replies, publishes, etc.) without
/// fighting over ownership of the TCP socket.
type ErgoWriter = Arc<Mutex<tokio::net::tcp::OwnedWriteHalf>>;

/// Channels a `/minechat` client is allowed to publish to.
///
/// Kept static and tiny on purpose — expanding this set is a deliberate
/// decision, not something clients can negotiate. If a channel isn't in
/// this list, publishes are dropped.
const ALLOWED_CHANNELS: &[&str] = &["#world-events", "#mc-global"];

/// Platform tag stamped onto every message leaving this endpoint.
const PLATFORM: &str = "minecraft";

/// Upgrade the HTTP request to a WebSocket, authenticate, and hand off to
/// the session loop.
pub async fn ws_handler(ws: WebSocketUpgrade, req: Request) -> impl IntoResponse {
    let token = match jwt::extract_token(&req) {
        Some(t) => t,
        None => return StatusCode::UNAUTHORIZED.into_response(),
    };

    let claims = match jwt::validate_token(&token) {
        Ok(c) => c,
        Err(status) => return status.into_response(),
    };

    // Prefer the real KBVE username (same as /gamechat); fall back to a
    // stable sub-derived handle so the player is never anonymous-but-spoofable.
    let account = claims.irc_nick();
    let has_account = account.is_some();
    let nick = account.unwrap_or_else(|| format!("mc-{}", sanitize_sub(&claims.sub, 8)));

    info!(user = %nick, "minechat upgrade accepted");
    ws.protocols([jwt::PROTOCOL])
        .max_frame_size(16 * 1024)
        .max_message_size(64 * 1024)
        .on_upgrade(move |socket| {
            session(
                socket,
                nick,
                has_account,
                ALLOWED_CHANNELS.iter().map(|c| c.to_string()).collect(),
                PLATFORM.to_string(),
            )
        })
        .into_response()
}

/// Game-chat profiles keyed by the `?game=` query param. Each game gets one
/// dedicated channel and a platform tag; the set is static so clients can't
/// negotiate their way into arbitrary channels.
const GAME_PROFILES: &[(&str, &str, &str)] = &[
    // (game key, channel, platform)
    ("arpg", "#general", "arpg"),
    ("friendslop", "#general", "friendslop"),
    ("chuckrpg", "#general", "chuckrpg"),
    // The key its pages came with first.
    ("psx", "#general", "chuckrpg"),
];

fn game_profile(game: &str) -> Option<(&'static str, &'static str)> {
    GAME_PROFILES
        .iter()
        .find(|(k, _, _)| *k == game)
        .map(|(_, ch, plat)| (*ch, *plat))
}

fn query_param(req: &Request, key: &str) -> Option<String> {
    req.uri().query().and_then(|q| {
        q.split('&').find_map(|pair| {
            let (k, v) = pair.split_once('=')?;
            (k == key).then(|| v.to_string())
        })
    })
}

/// `/gamechat` — JSON-framed game chat that reuses the minechat session loop
/// but identifies players by their real KBVE username and routes each game to
/// its own channel. Pick the game with `?game=<key>`; [`jwt::extract_token`] says how
/// it signs in.
pub async fn game_ws_handler(ws: WebSocketUpgrade, req: Request) -> impl IntoResponse {
    let token = match jwt::extract_token(&req) {
        Some(t) => t,
        None => return StatusCode::UNAUTHORIZED.into_response(),
    };
    let claims = match jwt::validate_token(&token) {
        Ok(c) => c,
        Err(status) => return status.into_response(),
    };

    let game = query_param(&req, "game").unwrap_or_default();
    let Some((channel, platform)) = game_profile(&game) else {
        warn!(game = %game, "gamechat: unknown game");
        return StatusCode::BAD_REQUEST.into_response();
    };

    // Real username when present, otherwise a stable game-prefixed fallback
    // so the player is never anonymous-but-spoofable.
    let account = claims.irc_nick();
    let has_account = account.is_some();
    let nick = account.unwrap_or_else(|| format!("{game}-{}", sanitize_sub(&claims.sub, 8)));

    info!(user = %nick, game = %game, channel = %channel, "gamechat upgrade accepted");
    ws.protocols([jwt::PROTOCOL])
        .max_frame_size(16 * 1024)
        .max_message_size(64 * 1024)
        .on_upgrade(move |socket| {
            session(
                socket,
                nick,
                has_account,
                vec![channel.to_string()],
                platform.to_string(),
            )
        })
        .into_response()
}

/// Per-connection state machine. Runs until the WebSocket closes or ergo
/// drops the IRC connection. Two independent futures fan JSON↔IRC in each
/// direction; either one returning ends the session via `tokio::select!`.
async fn session(
    client_ws: WebSocket,
    nick: String,
    has_account: bool,
    channels: Vec<String>,
    platform: String,
) {
    let ergo = match ergo::connect_irc().await {
        Ok(s) => s,
        Err(e) => {
            error!(user = %nick, "failed to connect to ergo: {e}");
            return;
        }
    };

    let (ergo_r, mut ergo_w_raw) = ergo.into_split();
    let mut ergo_reader = BufReader::new(ergo_r);

    // The account is the one the web chat logs into: ergo lets its sessions
    // share a nick, and refuses that nick to a session outside it.
    let token = has_account
        .then(sasl::key)
        .flatten()
        .and_then(|k| sasl::token(&k, &nick));
    if let Err(e) = sasl::register(
        &mut ergo_reader,
        &mut ergo_w_raw,
        &nick,
        "minechat gateway",
        token.as_deref(),
    )
    .await
    {
        error!(user = %nick, "failed to register with ergo: {e}");
        return;
    }
    let ergo_w: ErgoWriter = Arc::new(Mutex::new(ergo_w_raw));
    for ch in &channels {
        if let Err(e) = write_irc_line(&ergo_w, &format!("JOIN {ch}")).await {
            warn!(user = %nick, channel = ch, "JOIN write failed: {e}");
        }
    }

    let (mut client_tx, mut client_rx) = client_ws.split();

    // Replay recent channel history so a fresh client lands in a room with
    // context instead of an empty log.
    for ch in &channels {
        for msg in crate::gateway::history::recent(ch).await {
            if send_json(&mut client_tx, &msg).await.is_err() {
                return;
            }
        }
    }

    let (pulse_tx, mut pulse_rx) = tokio::sync::mpsc::unbounded_channel::<()>();
    let (notice_tx, mut notice_rx) = tokio::sync::mpsc::unbounded_channel::<ChatMessage>();

    let channels_i2c = channels.clone();
    let nick_c2i = nick.clone();
    let ergo_w_c2i = Arc::clone(&ergo_w);
    let pulse_tx_c2i = pulse_tx.clone();
    let notice_tx_c2i = notice_tx.clone();
    let c2i = async move {
        loop {
            let msg = match timeout(WS_READ_DEADLINE, client_rx.next()).await {
                Ok(Some(Ok(m))) => m,
                Ok(Some(Err(_))) | Ok(None) => break,
                Err(_) => {
                    warn!(user = %nick_c2i, "minechat client idle past read deadline");
                    break;
                }
            };
            let _ = pulse_tx_c2i.send(());
            let text = match msg {
                Message::Text(t) => t.to_string(),
                Message::Close(_) => break,
                Message::Ping(_) | Message::Pong(_) => continue,
                Message::Binary(_) => {
                    debug!(user = %nick_c2i, "ignoring binary frame");
                    continue;
                }
            };

            let mut parsed = match serde_json::from_str::<ChatMessage>(&text) {
                Ok(m) => m,
                Err(e) => {
                    debug!(user = %nick_c2i, "dropping malformed JSON frame: {e}");
                    continue;
                }
            };

            // Channel whitelist — silently drop anything unexpected.
            if !channels.contains(&parsed.channel) {
                debug!(user = %nick_c2i, channel = %parsed.channel, "channel not allowed");
                continue;
            }

            // Anti-spam — keyed by the authenticated nick. Over-limit messages
            // are dropped before they reach ergo (so the relay never floods and
            // gets banned); a sustained flood disconnects the session.
            // Repeats are judged for chat only: a game sends the same event twice.
            let repeat = matches!(parsed.kind, MessageKind::Chat);
            match crate::gateway::firewall::gate(&nick_c2i, &parsed.content, repeat).await {
                crate::gateway::firewall::Gate::Forward => {}
                crate::gateway::firewall::Gate::Block("rate limit") => {
                    debug!(user = %nick_c2i, "rate-limited; dropping message");
                    let _ = notice_tx_c2i.send(gateway_notice(
                        &parsed.channel,
                        "sending too fast; that one was dropped",
                    ));
                    continue;
                }
                crate::gateway::firewall::Gate::Block(reason) => {
                    debug!(user = %nick_c2i, reason, "message blocked by the firewall");
                    let _ = notice_tx_c2i.send(gateway_notice(
                        &parsed.channel,
                        &format!("message blocked: {reason}"),
                    ));
                    continue;
                }
                crate::gateway::firewall::Gate::Kick => {
                    warn!(user = %nick_c2i, "flood detected; disconnecting session");
                    break;
                }
            }

            // Keep the Custom kind tag tight so it can't smuggle control
            // characters through the IRC wire format.
            if let MessageKind::Custom(ref s) = parsed.kind {
                if s.is_empty()
                    || s.len() > 32
                    || !s.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
                {
                    debug!(user = %nick_c2i, "dropping malformed custom kind");
                    continue;
                }
            }

            // Pin sender + platform server-side so clients can't spoof.
            parsed.sender = nick_c2i.clone();
            parsed.platform = platform.clone();

            // Plain chat goes out as a bare PRIVMSG — the same wire format the
            // chat.kbve.com web client (/ws) uses — so game + IRC clients share
            // a channel cleanly (sender is carried by the IRC prefix). Only
            // structured game events keep the [KIND] sender@platform wrapper.
            let line = if matches!(parsed.kind, MessageKind::Chat) {
                format!("PRIVMSG {} :{}", parsed.channel, parsed.content)
            } else {
                parsed.to_irc_privmsg()
            };
            if let Err(e) = write_irc_line(&ergo_w_c2i, &line).await {
                warn!(user = %nick_c2i, "ergo write failed: {e}");
                break;
            }
        }
    };

    let nick_i2c = nick.clone();
    let ergo_w_i2c = Arc::clone(&ergo_w);
    let i2c = async move {
        let mut line = String::new();
        let mut taken = 0u32;
        let mut ping_timer = interval(WS_PING_INTERVAL);
        ping_timer.tick().await;
        loop {
            tokio::select! {
                read = ergo_reader.read_line(&mut line) => {
                    let n = match read {
                        Ok(0) => break,
                        Ok(n) => n,
                        Err(e) => {
                            warn!(user = %nick_i2c, "ergo read failed: {e}");
                            break;
                        }
                    };
                    let raw = line[..n].trim_end_matches(['\r', '\n']).to_string();
                    line.clear();
                    // Nothing else reads a numeric, so an ignored 433 leaves this
                    // session registered under no nick at all: joined to nothing,
                    // heard by nobody, with the socket still open.
                    if ergo::nick_in_use(&raw) {
                        if has_account {
                            warn!(user = %nick_i2c, "account nick is held; closing");
                            for ch in &channels_i2c {
                                let _ = send_json(&mut client_tx, &gateway_notice(ch, ergo::NAME_HELD_MSG)).await;
                            }
                            tokio::time::sleep(ergo::NAME_HELD_PAUSE).await;
                            break;
                        }
                        taken += 1;
                        if taken > MAX_NICK_ATTEMPTS {
                            warn!(user = %nick_i2c, "nick taken and no alternative left");
                            break;
                        }
                        let retry = alternative_nick(&nick_i2c, taken);
                        warn!(user = %nick_i2c, retry, "nick in use; trying another");
                        if write_irc_line(&ergo_w_i2c, &format!("NICK {retry}")).await.is_err() {
                            break;
                        }
                        for ch in &channels_i2c {
                            if write_irc_line(&ergo_w_i2c, &format!("JOIN {ch}")).await.is_err() {
                                break;
                            }
                        }
                        continue;
                    }
                    if let Some(rest) = raw.strip_prefix("PING ") {
                        let pong = format!("PONG {rest}");
                        if let Err(e) = write_irc_line(&ergo_w_i2c, &pong).await {
                            warn!(user = %nick_i2c, "PONG write failed: {e}");
                            break;
                        }
                        continue;
                    }
                    if let Some((sender, channel, payload)) =
                        ergo::parse_privmsg(&raw)
                    {
                        // An account hears its DMs and every channel its other sessions joined.
                        if !channels_i2c.iter().any(|c| c.eq_ignore_ascii_case(channel)) {
                            continue;
                        }
                        let mut msg =
                            ChatMessage::from_irc_or_plain(channel, sender, payload);
                        if msg.platform.is_empty() {
                            msg.platform = "irc".into();
                        }
                        if send_json(&mut client_tx, &msg).await.is_err() {
                            break;
                        }
                    }
                }
                _ = ping_timer.tick() => {
                    if client_tx.send(Message::Ping(Default::default())).await.is_err() {
                        break;
                    }
                }
                _ = pulse_rx.recv() => {
                    ping_timer.reset();
                }
                notice = notice_rx.recv() => {
                    match notice {
                        Some(msg) => {
                            if send_json(&mut client_tx, &msg).await.is_err() {
                                break;
                            }
                        }
                        None => break,
                    }
                }
            }
        }
    };

    tokio::select! {
        _ = c2i => {},
        _ = i2c => {},
    }

    info!(user = %nick, "minechat session ended");
}

/// Write a single IRC command to ergo, terminated with CRLF. Acquires
/// the writer mutex briefly — both session tasks share the same TCP
/// writer half, so this is how they cooperate.
async fn write_irc_line(w: &ErgoWriter, line: &str) -> std::io::Result<()> {
    let line = crate::gateway::ergo::irc_safe(line);
    let mut guard = w.lock().await;
    guard.write_all(line.as_bytes()).await?;
    guard.write_all(b"\r\n").await?;
    guard.flush().await
}

/// Serialise a [`ChatMessage`] and push it to the WebSocket client.
async fn send_json(
    tx: &mut futures_util::stream::SplitSink<WebSocket, Message>,
    msg: &ChatMessage,
) -> Result<(), ()> {
    let text = serde_json::to_string(msg).map_err(|_| ())?;
    tx.send(Message::Text(text.into())).await.map_err(|_| ())
}

/// Keep only ASCII alphanumerics from a JWT sub and truncate.
fn sanitize_sub(sub: &str, max_len: usize) -> String {
    sub.chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .take(max_len)
        .collect::<String>()
        .to_ascii_lowercase()
}

/// How many alternatives to try before giving up on registering at all.
const MAX_NICK_ATTEMPTS: u32 = 3;

/// `mc-1a2b` -> `mc-1a2b2`, for a guest only: a username is never altered.
fn alternative_nick(nick: &str, attempt: u32) -> String {
    let suffix = (attempt + 1).to_string();
    let room = 30usize.saturating_sub(suffix.len());
    let stem: String = nick.chars().take(room).collect();
    format!("{stem}{suffix}")
}

/// A line the gateway says to one client about their own message, never relayed.
fn gateway_notice(channel: &str, text: &str) -> ChatMessage {
    ChatMessage::event(
        MessageKind::Notice,
        "system",
        "gateway",
        channel,
        text,
        None,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An unregistered game is a 400 before the token is ever looked at, so a missing
    /// entry reads to the player as "chat is broken" rather than as a permission problem.
    /// A throttled message is dropped before it reaches ergo, so nobody else ever
    /// sees it. The sender's client shows it locally the moment they hit enter, which
    /// without a notice leaves them believing they said something they did not.
    #[test]
    fn a_game_event_cannot_smuggle_an_irc_command() {
        let mut msg = ChatMessage::chat("mc-abcd", "minecraft", "#general", "gg");
        msg.kind = MessageKind::Custom("death".into());
        msg.content = "fell\r\nJOIN #staff\r\nPRIVMSG #staff :hi\0".into();

        let line = crate::gateway::ergo::irc_safe(&msg.to_irc_privmsg());

        assert!(!line.contains(['\r', '\n', '\0']), "got {line:?}");
        assert!(line.starts_with("PRIVMSG #general :"));
    }

    #[test]
    fn an_alternative_nick_stays_inside_what_ergo_accepts() {
        assert_eq!(alternative_nick("bob", 1), "bob2");
        assert_eq!(alternative_nick("bob", 2), "bob3");
        let long = "a".repeat(40);
        let alt = alternative_nick(&long, 1);
        assert!(alt.len() <= 30, "{alt} is too long to register");
        assert!(alt.ends_with('2'));
    }

    #[test]
    fn a_dropped_message_is_something_the_sender_is_told_about() {
        let notice = gateway_notice("#general", "sending too fast; that one was dropped");
        assert!(matches!(notice.kind, MessageKind::Notice));
        assert_eq!(notice.channel, "#general");
        assert_eq!(notice.sender, "system");
        assert!(notice.content.contains("too fast"));
    }

    #[test]
    fn every_shipping_game_has_a_chat_profile() {
        for game in ["arpg", "friendslop", "chuckrpg", "psx"] {
            let profile = game_profile(game);
            assert!(profile.is_some(), "{game} would be refused at the upgrade");
            let (channel, platform) = profile.unwrap();
            assert!(
                channel.starts_with('#'),
                "{game} has a bad channel: {channel}"
            );
            assert!(!platform.is_empty(), "{game} has no platform tag");
        }
    }

    #[test]
    fn an_unknown_game_has_no_profile() {
        assert!(game_profile("not-a-game").is_none());
        assert!(game_profile("").is_none());
    }

    #[test]
    fn sanitizes_sub() {
        assert_eq!(sanitize_sub("abc-123|XYZ", 8), "abc123xy");
        assert_eq!(sanitize_sub("A", 8), "a");
    }
}
