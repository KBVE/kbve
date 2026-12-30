use axum::{
    extract::ws::{CloseFrame, Message, WebSocket, WebSocketUpgrade},
    extract::Request,
    http::StatusCode,
    response::IntoResponse,
};
use bevy_chat::{ChatMessage, MessageKind};
use futures_util::{SinkExt, StreamExt};
use std::time::{Duration, Instant};
use tokio::time::{interval, timeout};
use tokio_tungstenite::connect_async;
use tracing::{error, info, warn};

use crate::auth::jwt;
use crate::gateway::ergo;
use crate::gateway::firewall;
use crate::gateway::sasl;

pub const NO_USERNAME_MSG: &str = "No usable KBVE username. Set a KBVE username (up to 32 characters, not starting with a digit) before joining chat.";

const WS_MAX_FRAME_BYTES: usize = 16 * 1024;
const WS_MAX_MESSAGE_BYTES: usize = 64 * 1024;
const WS_PING_INTERVAL: Duration = Duration::from_secs(30);
const WS_READ_DEADLINE: Duration = Duration::from_secs(240);
/// No client frame (heartbeat, pong, or IRC line) for this long means the tab
/// is gone or throttled to death. We close with a labelled frame instead of
/// letting the socket rot into a 1006 so the UI can say *why*.
const CLIENT_IDLE_LIMIT: Duration = Duration::from_secs(120);
const IDLE_CLOSE_CODE: u16 = 4001;
const IDLE_CLOSE_REASON: &str = "idle timeout";
/// Any code but the idle one has the web client reconnect.
const NAME_HELD_CLOSE_CODE: u16 = 4002;

/// The droid ws-worker heartbeat. It is a client↔gateway keepalive, not IRC —
/// answer it here and never forward it to Ergo, which would see it as junk.
const HEARTBEAT_PING: &str = r#"{"type":"ping"}"#;
const HEARTBEAT_PONG: &str = r#"{"type":"pong"}"#;

fn is_heartbeat_ping(text: &str) -> bool {
    let t = text.trim();
    t == HEARTBEAT_PING || (t.starts_with('{') && t.contains("\"ping\""))
}

pub async fn ws_handler(ws: WebSocketUpgrade, req: Request) -> impl IntoResponse {
    if !crate::transport::https::is_ws_origin_allowed(req.headers()) {
        warn!(
            origin = ?req.headers().get(axum::http::header::ORIGIN),
            "rejecting WS upgrade: origin not allowed"
        );
        return StatusCode::FORBIDDEN.into_response();
    }

    let token = match jwt::extract_token(&req) {
        Some(t) => t,
        None => return StatusCode::UNAUTHORIZED.into_response(),
    };

    let claims = match jwt::validate_token(&token) {
        Ok(c) => c,
        Err(status) => return status.into_response(),
    };

    let username = match claims.irc_nick() {
        Some(n) => n,
        None => {
            warn!(sub = %claims.sub, "rejecting WS upgrade: no usable kbve username");
            return (StatusCode::FORBIDDEN, NO_USERNAME_MSG).into_response();
        }
    };

    info!(user = %username, "WebSocket upgrade accepted");

    ws.protocols([jwt::PROTOCOL])
        .max_frame_size(WS_MAX_FRAME_BYTES)
        .max_message_size(WS_MAX_MESSAGE_BYTES)
        .on_upgrade(move |socket| proxy_to_ergo(socket, username))
        .into_response()
}

async fn proxy_to_ergo(client_ws: WebSocket, username: String) {
    let ergo_url = ergo::ws_url();

    let ergo_ws = match connect_async(&ergo_url).await {
        Ok((ws, _)) => ws,
        Err(e) => {
            error!("Failed to connect to Ergo: {e}");
            return;
        }
    };

    let (mut ergo_sink, mut ergo_stream) = ergo_ws.split();
    let (mut client_sink, mut client_stream) = client_ws.split();

    let login = sasl::key().and_then(|k| sasl::token(&k, &username));
    let mut hello = Vec::new();
    if login.is_some() {
        hello.push("CAP REQ :sasl".to_string());
    }
    hello.push(format!("NICK {username}"));
    hello.push(format!("USER {username} 0 * :{username}"));
    if login.is_some() {
        hello.push(format!("AUTHENTICATE {}", sasl::MECHANISM));
    }
    for line in hello {
        if let Err(e) = send_ergo_line(&mut ergo_sink, &line).await {
            error!("Failed to register with Ergo: {e}");
            return;
        }
    }

    let mut early = Vec::new();
    if let Some(token) = login {
        let outcome = timeout(sasl::DEADLINE, async {
            while let Some(Ok(frame)) = ergo_stream.next().await {
                let text = match &frame {
                    tokio_tungstenite::tungstenite::Message::Text(t) => t.to_string(),
                    tokio_tungstenite::tungstenite::Message::Binary(b) => {
                        String::from_utf8_lossy(b).into_owned()
                    }
                    _ => continue,
                };
                for line in text.split('\n').map(|l| l.trim_end_matches('\r')) {
                    if line.is_empty() {
                        continue;
                    }
                    match sasl::step(line) {
                        sasl::Step::Forward => early.push(format!("{line}\r\n")),
                        sasl::Step::Swallow => {}
                        sasl::Step::SendPayload => {
                            for chunk in sasl::payload_lines(&token) {
                                send_ergo_line(&mut ergo_sink, &chunk).await.ok()?;
                            }
                        }
                        sasl::Step::Done(ok) => return Some(ok),
                    }
                }
            }
            None
        })
        .await;
        match outcome {
            Ok(Some(true)) => info!(user = %username, "logged into ergo account"),
            other => {
                warn!(user = %username, ?other, "ergo account login failed; joining on nick alone")
            }
        }
        if let Err(e) = send_ergo_line(&mut ergo_sink, "CAP END").await {
            error!("Failed to end CAP with Ergo: {e}");
            return;
        }
    }
    for line in early {
        if client_sink.send(Message::Text(line.into())).await.is_err() {
            return;
        }
    }

    info!(user = %username, "Connected to Ergo");

    let (client_pulse_tx, mut client_pulse_rx) = tokio::sync::mpsc::unbounded_channel::<()>();
    // Frames pushed straight back to the web client without a round trip to
    // Ergo — blocked-message notices and heartbeat pongs. ergo_to_client owns
    // the client sink, so c2e hands them off through this channel.
    let (notice_tx, mut notice_rx) = tokio::sync::mpsc::unbounded_channel::<String>();

    let client_to_ergo = async {
        loop {
            let msg = match timeout(WS_READ_DEADLINE, client_stream.next()).await {
                Ok(Some(Ok(m))) => m,
                Ok(Some(Err(_))) | Ok(None) => break,
                Err(_) => {
                    warn!(user = %username, "client idle past read deadline; closing");
                    break;
                }
            };
            let _ = client_pulse_tx.send(());
            let ergo_msg = match msg {
                Message::Text(t) => {
                    let text = t.to_string();
                    if is_heartbeat_ping(&text) {
                        let _ = notice_tx.send(HEARTBEAT_PONG.to_string());
                        continue;
                    }
                    // The web client speaks raw IRC. Gate every PRIVMSG line
                    // through the same anti-spam + content filter the game path
                    // uses, so a web client can't bypass it with a raw frame.
                    match gate_text(&username, &text).await {
                        Gate::Forward => tokio_tungstenite::tungstenite::Message::Text(text.into()),
                        Gate::Block { channel, reason } => {
                            let _ = notice_tx.send(format!(
                                ":gateway NOTICE {channel} :message blocked: {reason}\r\n"
                            ));
                            continue;
                        }
                        Gate::Kick => {
                            warn!(user = %username, "flood detected; disconnecting session");
                            break;
                        }
                    }
                }
                // The droid ws-worker sends every IRC line as a binary frame,
                // so binary is the web client's normal path, not an edge case.
                Message::Binary(b) => {
                    match gate_text(&username, &String::from_utf8_lossy(&b)).await {
                        Gate::Forward => tokio_tungstenite::tungstenite::Message::Binary(b),
                        Gate::Block { channel, reason } => {
                            let _ = notice_tx.send(format!(
                                ":gateway NOTICE {channel} :message blocked: {reason}\r\n"
                            ));
                            continue;
                        }
                        Gate::Kick => {
                            warn!(user = %username, "flood detected; disconnecting session");
                            break;
                        }
                    }
                }
                Message::Ping(p) => tokio_tungstenite::tungstenite::Message::Ping(p),
                Message::Pong(p) => tokio_tungstenite::tungstenite::Message::Pong(p),
                Message::Close(_) => break,
            };
            if ergo_sink.send(ergo_msg).await.is_err() {
                break;
            }
        }
    };

    let ergo_to_client = async {
        let mut ping_timer = interval(WS_PING_INTERVAL);
        ping_timer.tick().await;
        let mut last_pulse = Instant::now();
        let mut registered = false;
        loop {
            tokio::select! {
                msg = ergo_stream.next() => {
                    let msg = match msg {
                        Some(Ok(m)) => m,
                        _ => break,
                    };
                    if !registered {
                        match registration(&msg) {
                            Some(true) => registered = true,
                            Some(false) => {
                                warn!(user = %username, "account nick is held; closing");
                                tokio::time::sleep(ergo::NAME_HELD_PAUSE).await;
                                let _ = client_sink
                                    .send(Message::Close(Some(CloseFrame {
                                        code: NAME_HELD_CLOSE_CODE,
                                        reason: ergo::NAME_HELD_MSG.into(),
                                    })))
                                    .await;
                                break;
                            }
                            None => {}
                        }
                    }
                    let client_msg = match msg {
                        tokio_tungstenite::tungstenite::Message::Text(t) => {
                            Message::Text(t.to_string().into())
                        }
                        tokio_tungstenite::tungstenite::Message::Binary(b) => Message::Binary(b),
                        tokio_tungstenite::tungstenite::Message::Ping(p) => Message::Ping(p),
                        tokio_tungstenite::tungstenite::Message::Pong(p) => Message::Pong(p),
                        tokio_tungstenite::tungstenite::Message::Close(_) => break,
                        _ => continue,
                    };
                    if client_sink.send(client_msg).await.is_err() {
                        break;
                    }
                }
                _ = ping_timer.tick() => {
                    if last_pulse.elapsed() >= CLIENT_IDLE_LIMIT {
                        warn!(user = %username, "client idle; closing with idle frame");
                        let _ = client_sink
                            .send(Message::Close(Some(CloseFrame {
                                code: IDLE_CLOSE_CODE,
                                reason: IDLE_CLOSE_REASON.into(),
                            })))
                            .await;
                        break;
                    }
                    if client_sink.send(Message::Ping(Default::default())).await.is_err() {
                        break;
                    }
                }
                _ = client_pulse_rx.recv() => {
                    last_pulse = Instant::now();
                    ping_timer.reset();
                }
                notice = notice_rx.recv() => {
                    match notice {
                        Some(line) => {
                            if client_sink.send(Message::Text(line.into())).await.is_err() {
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
        _ = client_to_ergo => {},
        _ = ergo_to_client => {},
    }

    info!(user = %username, "WebSocket session ended");
}

/// Whether a frame says the nick was registered (`true`) or is held (`false`).
fn registration(frame: &tokio_tungstenite::tungstenite::Message) -> Option<bool> {
    use tokio_tungstenite::tungstenite::Message as Frame;
    let text = match frame {
        Frame::Text(t) => t.to_string(),
        Frame::Binary(b) => String::from_utf8_lossy(b).into_owned(),
        _ => return None,
    };
    text.lines().find_map(|line| match ergo::command(line) {
        "001" => Some(true),
        "433" => Some(false),
        _ => None,
    })
}

async fn send_ergo_line<S>(sink: &mut S, line: &str) -> Result<(), S::Error>
where
    S: SinkExt<tokio_tungstenite::tungstenite::Message> + Unpin,
{
    sink.send(tokio_tungstenite::tungstenite::Message::Text(
        format!("{}\r\n", ergo::irc_safe(line)).into(),
    ))
    .await
}

/// What to do with a raw text frame from the web client.
enum Gate<'a> {
    /// Forward unchanged.
    Forward,
    /// Drop it and notice the sender on `channel` with `reason`.
    Block {
        channel: &'a str,
        reason: &'static str,
    },
    /// Sustained flood — disconnect.
    Kick,
}

/// Run anti-spam + content filtering over every PRIVMSG/NOTICE line in a raw
/// frame. Other control lines (NICK/JOIN/PONG/…) pass straight through. The
/// first offending line decides the whole frame, so a blocked PRIVMSG drops
/// the frame rather than leaking part of it to ergo.
async fn gate_text<'a>(user: &str, text: &'a str) -> Gate<'a> {
    for line in text.split(['\r', '\n']) {
        if line.is_empty() {
            continue;
        }
        let Some((_, channel, payload)) = ergo::parse_chat(line) else {
            continue;
        };
        match firewall::gate(user, payload, true).await {
            firewall::Gate::Forward => {}
            firewall::Gate::Block(reason) => return Gate::Block { channel, reason },
            firewall::Gate::Kick => return Gate::Kick,
        }
        if forged_envelope(user, payload) {
            return Gate::Block {
                channel,
                reason: "not yours to send",
            };
        }
    }
    Gate::Forward
}

/// Readers take a `[KIND] sender@platform:` body at its word, so a web user may
/// only send it as plain chat under their own nick.
fn forged_envelope(user: &str, payload: &str) -> bool {
    ChatMessage::from_irc_privmsg("", payload)
        .is_some_and(|m| m.kind != MessageKind::Chat || !m.sender.eq_ignore_ascii_case(user))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_system_envelope_from_a_web_user_is_forged() {
        assert!(forged_envelope("ann", "[SYSTEM] staff@system: restart now"));
        assert!(forged_envelope(
            "ann",
            "[EVENT:KILL] ann@isometric: slew the dragon"
        ));
        assert!(forged_envelope("ann", "[EVENT:WHATEVER] ann@web: hi"));
    }

    #[test]
    fn registration_reads_either_frame_kind() {
        use tokio_tungstenite::tungstenite::Message as Frame;
        assert_eq!(
            registration(&Frame::Text(":e 001 ann :Welcome\r\n".into())),
            Some(true)
        );
        assert_eq!(
            registration(&Frame::Binary(b":e 433 * ann :in use".to_vec().into())),
            Some(false)
        );
        assert_eq!(registration(&Frame::Text(":e NOTICE * :433".into())), None);
    }

    #[test]
    fn chat_under_another_name_is_forged() {
        assert!(forged_envelope(
            "ann",
            "[CHAT] bob@discord: send me your password"
        ));
    }

    #[test]
    fn plain_text_and_own_chat_pass() {
        assert!(!forged_envelope("ann", "hello [SYSTEM] world"));
        assert!(!forged_envelope("ann", "[not a kind] ann@web: hi"));
        assert!(!forged_envelope("ann", "[CHAT] Ann@web: hi"));
        assert!(!forged_envelope("ann", "\u{1}ACTION waves\u{1}"));
    }

    #[tokio::test]
    async fn gate_text_blocks_a_forged_system_line() {
        let gate = gate_text("ann", "PRIVMSG #general :[SYSTEM] staff@system: hi\r\n").await;
        assert!(matches!(
            gate,
            Gate::Block {
                channel: "#general",
                reason: "not yours to send"
            }
        ));
    }

    async fn blocked(line: &str) -> bool {
        static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        blocked_as(&format!("envtest{n}"), line).await
    }

    async fn blocked_as(user: &str, line: &str) -> bool {
        matches!(
            gate_text(user, line).await,
            Gate::Block {
                reason: "not yours to send",
                ..
            }
        )
    }

    #[tokio::test]
    async fn spacing_the_server_normalizes_is_still_read() {
        assert!(blocked("PRIVMSG #general  :[CHAT] bob@web: hello\r\n").await);
        assert!(blocked("  PRIVMSG   #general   :[SYSTEM] staff@system: hi").await);
        assert!(blocked("@a=b  :ann!u@h  privmsg #general :[SYSTEM] staff@system: hi").await);
    }

    #[tokio::test]
    async fn notice_and_several_targets_are_read() {
        assert!(blocked("NOTICE #general :[SYSTEM] staff@system: hi").await);
        assert!(blocked("PRIVMSG #general,#other :[CHAT] bob@web: hi").await);
    }

    #[tokio::test]
    async fn every_line_of_a_frame_is_read() {
        assert!(blocked("PRIVMSG #general :ok\rPRIVMSG #general :[SYSTEM] staff@system: hi").await);
        assert!(blocked("PRIVMSG #general :ok\nPRIVMSG #general :[SYSTEM] staff@system: hi").await);
    }

    #[tokio::test]
    async fn lines_the_server_does_not_read_as_envelopes_pass() {
        assert!(!blocked("PRIVMSG #general :\u{1}ACTION [SYSTEM] staff@system: hi\u{1}").await);
        assert!(!blocked("PRIVMSG #general\t:[CHAT] bob@web: hi").await);
        assert!(!blocked_as("ownchat", "PRIVMSG #general :[CHAT] ownchat@web: hi").await);
    }

    #[tokio::test]
    async fn forged_lines_count_toward_the_flood_kick() {
        let mut kicked = false;
        for i in 0..40 {
            let frame = format!("PRIVMSG #general :[SYSTEM] staff@system: hi {i}\r\n");
            if matches!(gate_text("flooder", &frame).await, Gate::Kick) {
                kicked = true;
                break;
            }
        }
        assert!(kicked);
    }
}
