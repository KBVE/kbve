use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader, Lines, ReadHalf, WriteHalf};
use tokio::net::TcpStream;
use tokio::sync::{Mutex, broadcast, mpsc};
use tokio::task::JoinHandle;

use crate::config::{IrcConfig, IrcTransport};
use crate::message::ChatMessage;

const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
const DISCONNECT_TIMEOUT: Duration = Duration::from_secs(2);
const QUIT: &str = "QUIT :bevy_chat disconnecting";

/// Prefix of the error [`ChatClient::connect`] gives when the server answers `433`.
pub(crate) const NICK_IN_USE: &str = "IRC nick in use";

/// Gateways and upstream Ergo reset silent WebSocket links after roughly
/// 60-120 seconds, so keepalive `PING`s go out well inside that floor.
const WS_KEEPALIVE_INTERVAL: Duration = Duration::from_secs(45);

/// Async IRC client that connects to a server, joins channels, and
/// sends/receives structured game messages.
///
/// This client is headless — it uses only tokio, no Bevy dependencies.
/// Both the Discord bot and the isometric game server use it directly via
/// the TCP transport; the isometric desktop client opts into the WebSocket
/// transport to share the same `wss://chat.kbve.com` endpoint as the WASM
/// browser build.
#[derive(Clone)]
pub struct ChatClient {
    config: IrcConfig,
    tx: broadcast::Sender<ChatMessage>,
    writer: Arc<Mutex<Option<Writer>>>,
    last_line: Arc<std::sync::Mutex<Instant>>,
    reader: Arc<std::sync::Mutex<Option<JoinHandle<()>>>>,
    connect_timeout: Duration,
}

type TcpLines = Lines<BufReader<ReadHalf<TcpStream>>>;
type TcpWriter = WriteHalf<TcpStream>;

enum Writer {
    Tcp(TcpWriter),
    Ws(mpsc::UnboundedSender<String>),
}

impl ChatClient {
    /// Create a new client from config. Does NOT connect yet — call [`connect`].
    pub fn new(config: IrcConfig) -> Self {
        let (tx, _) = broadcast::channel(256);
        Self {
            config,
            tx,
            writer: Arc::new(Mutex::new(None)),
            last_line: Arc::new(std::sync::Mutex::new(Instant::now())),
            reader: Arc::new(std::sync::Mutex::new(None)),
            connect_timeout: CONNECT_TIMEOUT,
        }
    }

    /// How long since the server last sent anything at all.
    ///
    /// Subscribers only see `PRIVMSG`s, so a caller watching the message
    /// stream cannot tell a quiet channel from a dead socket. This counts
    /// every inbound line — `PING`, `PONG`, joins, numerics — and so answers
    /// "is the link alive", not "is anyone talking".
    ///
    /// Measured on [`std::time::Instant`] rather than the tokio clock, since
    /// [`ChatClient::new`] is called outside a runtime by the FFI entry point.
    pub fn idle_for(&self) -> Duration {
        self.last_line
            .lock()
            .map(|seen| seen.elapsed())
            .unwrap_or_default()
    }

    fn touch(last_line: &Arc<std::sync::Mutex<Instant>>) {
        if let Ok(mut seen) = last_line.lock() {
            *seen = Instant::now();
        }
    }

    /// Drop the writer once a read loop exits.
    ///
    /// The read half ending means the socket is gone, but the write half is a
    /// separate value that stays `Some` on its own. Without this,
    /// [`ChatClient::is_connected`] keeps reporting `true` for a dead link and
    /// [`ChatClient::send_raw`] keeps accepting lines that go nowhere.
    async fn clear_writer(writer: &Arc<Mutex<Option<Writer>>>) {
        *writer.lock().await = None;
    }

    /// Create a client from environment variables and connect.
    pub async fn from_env() -> Result<Self, String> {
        let config = IrcConfig::from_env();
        let mut client = Self::new(config);
        client.connect().await?;
        Ok(client)
    }

    /// Subscribe to incoming messages. Returns a broadcast receiver.
    pub fn subscribe(&self) -> broadcast::Receiver<ChatMessage> {
        self.tx.subscribe()
    }

    /// Connect to the IRC server, register, and join configured channels.
    /// Branches on `IrcConfig.transport` so the same `ChatClient` API works
    /// for both raw-TCP IRC servers (bot, lightyear) and WebSocket
    /// gateways (`wss://chat.kbve.com`). Over TCP it returns only once the
    /// server has accepted the nick.
    pub async fn connect(&mut self) -> Result<(), String> {
        self.disconnect().await;
        match self.config.transport {
            IrcTransport::Tcp => self.connect_tcp().await,
            IrcTransport::WebSocket => self.connect_ws().await,
        }
    }

    async fn connect_tcp(&mut self) -> Result<(), String> {
        let addr = format!("{}:{}", self.config.host, self.config.port);
        tracing::info!("IRC connecting to {} (tcp)", addr);

        let (mut lines, mut writer) =
            tokio::time::timeout(self.connect_timeout, self.register_tcp(&addr))
                .await
                .map_err(|_| {
                    format!(
                        "IRC connect timed out after {:?}: {}",
                        self.connect_timeout, addr
                    )
                })??;

        for channel in &self.config.channels {
            write_line(&mut writer, &format!("JOIN {}", channel)).await?;
        }

        tracing::info!(
            "IRC registered as {} on {} channels (tcp)",
            self.config.nick,
            self.config.channels.len()
        );

        *self.writer.lock().await = Some(Writer::Tcp(writer));

        let tx = self.tx.clone();
        let nick = self.config.nick.clone();
        let writer_clone = self.writer.clone();
        let last_line = self.last_line.clone();
        Self::touch(&last_line);
        let task = tokio::spawn(async move {
            while let Ok(Some(line)) = lines.next_line().await {
                Self::touch(&last_line);
                if line.starts_with("PING") {
                    let pong = line.replacen("PING", "PONG", 1);
                    if let Some(Writer::Tcp(ref mut w)) = *writer_clone.lock().await {
                        let _ = w.write_all(format!("{}\r\n", pong).as_bytes()).await;
                    }
                    continue;
                }
                if let Some(privmsg) = parse_privmsg(&line, &nick) {
                    let _ = tx.send(privmsg);
                }
            }
            tracing::warn!("IRC read loop ended (tcp)");
            Self::clear_writer(&writer_clone).await;
        });
        self.keep_reader(task);

        Ok(())
    }

    /// Open the socket and register, returning once the server sends `001`.
    async fn register_tcp(&self, addr: &str) -> Result<(TcpLines, TcpWriter), String> {
        let stream = TcpStream::connect(addr)
            .await
            .map_err(|e| format!("IRC connect failed: {}", e))?;
        let (reader, mut writer) = tokio::io::split(stream);
        let mut lines = BufReader::new(reader).lines();

        if let Some(ref pass) = self.config.password {
            write_line(&mut writer, &format!("PASS {}", pass)).await?;
        }
        write_line(&mut writer, &format!("NICK {}", self.config.nick)).await?;
        write_line(
            &mut writer,
            &format!("USER {} 0 * :bevy_chat client", self.config.nick),
        )
        .await?;

        loop {
            let line = lines
                .next_line()
                .await
                .map_err(|e| format!("IRC registration read failed: {}", e))?
                .ok_or_else(|| "IRC server closed the link before registering".to_owned())?;
            match registration_reply(&line) {
                Registration::Welcome => return Ok((lines, writer)),
                Registration::NickInUse => return Err(format!("{NICK_IN_USE}: {line}")),
                Registration::Refused => return Err(format!("IRC registration refused: {line}")),
                Registration::Ping(params) => {
                    write_line(&mut writer, &format!("PONG{params}")).await?
                }
                Registration::Pending => {}
            }
        }
    }

    fn keep_reader(&self, task: JoinHandle<()>) {
        if let Ok(mut slot) = self.reader.lock() {
            *slot = Some(task);
        }
    }

    /// Abort the read task and wait it out, so it cannot clear a later
    /// connection's writer.
    async fn stop_reader(&self) {
        let task = self.reader.lock().ok().and_then(|mut slot| slot.take());
        if let Some(task) = task {
            task.abort();
            let _ = task.await;
        }
    }

    /// Connect over the WebSocket gateway.
    ///
    /// `IrcConfig::host` may be a full `ws://`/`wss://` URL or a bare
    /// hostname; a bare hostname defaults to `wss://` so production
    /// `chat.kbve.com` works untouched, and `tls = false` forces plain
    /// `ws://` for local development.
    async fn connect_ws(&mut self) -> Result<(), String> {
        use futures_util::{SinkExt, StreamExt};
        use tokio_tungstenite::tungstenite::Message as WsMessage;

        let url = if self.config.host.starts_with("ws://") || self.config.host.starts_with("wss://")
        {
            self.config.host.clone()
        } else if self.config.tls {
            format!("wss://{}", self.config.host)
        } else {
            format!("ws://{}", self.config.host)
        };
        tracing::info!("IRC connecting to {} (websocket)", url);

        let (ws, _resp) =
            tokio::time::timeout(CONNECT_TIMEOUT, tokio_tungstenite::connect_async(&url))
                .await
                .map_err(|_| {
                    format!(
                        "IRC-WS connect timed out after {:?}: {}",
                        CONNECT_TIMEOUT, url
                    )
                })?
                .map_err(|e| format!("IRC-WS connect failed: {}", e))?;
        let (mut sink, mut stream) = ws.split();

        let (out_tx, mut out_rx) = mpsc::unbounded_channel::<String>();

        tokio::spawn(async move {
            while let Some(line) = out_rx.recv().await {
                if sink.send(WsMessage::Text(line.into())).await.is_err() {
                    break;
                }
            }
            tracing::warn!("IRC-WS outbound pump ended");
        });

        {
            let mut w = self.writer.lock().await;
            *w = Some(Writer::Ws(out_tx));
        }

        if !self.config.skip_registration {
            if let Some(ref pass) = self.config.password {
                self.send_raw(&format!("PASS {}", pass)).await?;
            }
            self.send_raw(&format!("NICK {}", self.config.nick)).await?;
            self.send_raw(&format!(
                "USER {} 0 * :bevy_chat ws client",
                self.config.nick
            ))
            .await?;
        }

        for channel in &self.config.channels {
            self.send_raw(&format!("JOIN {}", channel)).await?;
        }

        tracing::info!(
            "IRC {} {} on {} channels (websocket)",
            if self.config.skip_registration {
                "joined as gateway-registered user"
            } else {
                "registered as"
            },
            self.config.nick,
            self.config.channels.len()
        );

        let writer_keepalive = self.writer.clone();
        tokio::spawn(async move {
            let mut interval = tokio::time::interval(WS_KEEPALIVE_INTERVAL);
            interval.tick().await;
            loop {
                interval.tick().await;
                let Some(Writer::Ws(ref out)) = *writer_keepalive.lock().await else {
                    break;
                };
                if out.send("PING :keepalive\r\n".to_owned()).is_err() {
                    break;
                }
            }
            tracing::warn!("IRC-WS keepalive task ended");
        });

        let tx = self.tx.clone();
        let nick = self.config.nick.clone();
        let writer_clone = self.writer.clone();
        let last_line = self.last_line.clone();
        Self::touch(&last_line);
        let task = tokio::spawn(async move {
            while let Some(item) = stream.next().await {
                Self::touch(&last_line);
                let payload = match item {
                    Ok(WsMessage::Text(t)) => t.to_string(),
                    Ok(WsMessage::Binary(b)) => match String::from_utf8(b.to_vec()) {
                        Ok(s) => s,
                        Err(_) => continue,
                    },
                    Ok(WsMessage::Ping(_)) | Ok(WsMessage::Pong(_)) => continue,
                    Ok(WsMessage::Close(_)) => break,
                    Ok(_) => continue,
                    Err(e) => {
                        tracing::warn!("IRC-WS read error: {e}");
                        break;
                    }
                };
                let trimmed = payload
                    .trim_end_matches('\n')
                    .trim_end_matches('\r')
                    .to_string();
                let lines: Vec<String> = if trimmed.is_empty() {
                    Vec::new()
                } else if trimmed.contains('\n') {
                    trimmed
                        .split('\n')
                        .map(|s| s.trim_end_matches('\r').to_string())
                        .filter(|s| !s.is_empty())
                        .collect()
                } else {
                    vec![trimmed]
                };
                for line in &lines {
                    if line.starts_with("PING") {
                        let pong = line.replacen("PING", "PONG", 1);
                        if let Some(Writer::Ws(ref out)) = *writer_clone.lock().await {
                            let _ = out.send(format!("{}\r\n", pong));
                        }
                        continue;
                    }
                    if let Some(privmsg) = parse_privmsg(line, &nick) {
                        let _ = tx.send(privmsg);
                    }
                }
            }
            tracing::warn!("IRC read loop ended (websocket)");
            Self::clear_writer(&writer_clone).await;
        });
        self.keep_reader(task);

        Ok(())
    }

    /// Send a structured `ChatMessage` to its target channel.
    pub async fn send(&self, msg: &ChatMessage) -> Result<(), String> {
        let irc_line = msg.to_irc_privmsg();
        self.send_raw(&irc_line).await
    }

    /// Send a raw IRC line (with automatic CRLF).
    ///
    /// The WebSocket transport hands the line to an unbounded channel and
    /// releases the writer lock before returning, so concurrent senders are
    /// never serialized behind socket-write latency. The TCP transport owns
    /// the socket directly and must hold the lock across the write to keep
    /// interleaved lines from corrupting the stream.
    pub async fn send_raw(&self, line: &str) -> Result<(), String> {
        let framed = format!("{}\r\n", line);

        let mut guard = self.writer.lock().await;
        match guard.as_mut() {
            None => Err("IRC not connected".to_owned()),
            Some(Writer::Ws(tx)) => {
                let tx = tx.clone();
                drop(guard);
                tx.send(framed)
                    .map_err(|e| format!("IRC-WS send failed: {}", e))
            }
            Some(Writer::Tcp(stream)) => stream
                .write_all(framed.as_bytes())
                .await
                .map_err(|e| format!("IRC send failed: {}", e)),
        }
    }

    /// Whether the client has an active writer (connected).
    ///
    /// Goes back to `false` on its own once a read loop exits, so a caller
    /// polling this learns about a dropped socket without sending a probe.
    pub async fn is_connected(&self) -> bool {
        self.writer.lock().await.is_some()
    }

    /// Reconnect in the background for as long as the client is alive.
    ///
    /// The read loops exit on a dropped socket and leave the client deaf;
    /// this supervises that, re-running [`ChatClient::connect`] — which
    /// re-registers and re-joins every configured channel — whenever
    /// [`ChatClient::is_connected`] goes `false`.
    ///
    /// Opt-in: nothing calls it implicitly, so a caller that wants a single
    /// connection attempt keeps the existing behavior. A
    /// `reconnect_delay_secs` of 0 disables reconnection entirely and this
    /// returns without spawning, matching the field's documented meaning.
    ///
    /// Subscribers survive across reconnects — the broadcast channel lives on
    /// the client, not the socket — so a receiver from
    /// [`ChatClient::subscribe`] keeps working without being re-acquired.
    pub fn spawn_supervisor(&self) -> Option<tokio::task::JoinHandle<()>> {
        let delay = match self.config.reconnect_delay_secs {
            0 => return None,
            secs => Duration::from_secs(secs),
        };
        let mut client = self.clone();
        Some(tokio::spawn(async move {
            loop {
                tokio::time::sleep(delay).await;
                if client.is_connected().await {
                    continue;
                }
                match client.connect().await {
                    Ok(()) => tracing::info!("IRC reconnected"),
                    Err(e) => tracing::warn!("IRC reconnect failed: {e}"),
                }
            }
        }))
    }

    /// Disconnect from the IRC server and end the read task.
    ///
    /// Bounded, since a send stalled on a dead socket holds the writer lock.
    pub async fn disconnect(&self) {
        self.stop_reader().await;
        let quit = async {
            match self.writer.lock().await.take() {
                Some(Writer::Tcp(mut stream)) => {
                    let _ = write_line(&mut stream, QUIT).await;
                }
                Some(Writer::Ws(tx)) => {
                    let _ = tx.send(format!("{QUIT}\r\n"));
                }
                None => {}
            }
        };
        let _ = tokio::time::timeout(DISCONNECT_TIMEOUT, quit).await;
    }
}

async fn write_line(writer: &mut TcpWriter, line: &str) -> Result<(), String> {
    writer
        .write_all(format!("{line}\r\n").as_bytes())
        .await
        .map_err(|e| format!("IRC send failed: {}", e))
}

#[derive(Debug, PartialEq, Eq)]
enum Registration<'a> {
    Pending,
    Ping(&'a str),
    Welcome,
    NickInUse,
    Refused,
}

fn registration_reply(line: &str) -> Registration<'_> {
    // Only the command and its parameters belong in a PONG. Tags and
    // a server prefix may themselves contain the word PING.
    let mut body = line;
    for prefix in ['@', ':'] {
        if body.starts_with(prefix) {
            let Some((_, rest)) = body.split_once(' ') else {
                return Registration::Pending;
            };
            body = rest.trim_start_matches(' ');
        }
    }
    let command = body.split(' ').next().unwrap_or_default();
    match command {
        "001" => Registration::Welcome,
        "PING" => Registration::Ping(&body[command.len()..]),
        "433" => Registration::NickInUse,
        // Bad nick, nick collision, bad password, banned.
        "432" | "436" | "464" | "465" | "ERROR" => Registration::Refused,
        _ => Registration::Pending,
    }
}

/// Parse a raw IRC PRIVMSG line into a `ChatMessage`.
/// Ignores messages from ourselves (nick match).
fn parse_privmsg(line: &str, own_nick: &str) -> Option<ChatMessage> {
    let line = line.strip_prefix(':')?;
    let (prefix, rest) = line.split_once(' ')?;
    let sender_nick = prefix.split('!').next()?;
    if sender_nick == own_nick {
        return None;
    }
    let rest = rest.strip_prefix("PRIVMSG ")?;
    let (channel, message) = rest.split_once(" :")?;
    ChatMessage::from_irc_privmsg(channel, message)
        .or_else(|| Some(ChatMessage::chat(sender_nick, "irc", channel, message)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::message::MessageKind;
    use tokio::net::TcpListener;

    type Served = BufReader<TcpStream>;

    async fn read_until(sock: &mut Served, prefix: &str) {
        let mut line = String::new();
        while !line.starts_with(prefix) {
            line.clear();
            assert_ne!(sock.read_line(&mut line).await.expect("read"), 0, "eof");
        }
    }

    async fn answer(listener: &TcpListener, reply: &str) -> Served {
        let (sock, _) = listener.accept().await.expect("accept");
        let mut sock = BufReader::new(sock);
        read_until(&mut sock, "USER").await;
        sock.write_all(reply.as_bytes()).await.expect("reply");
        sock
    }

    async fn welcome(listener: &TcpListener) -> Served {
        let mut sock = answer(listener, ":ergo 001 probe :Welcome\r\n").await;
        read_until(&mut sock, "JOIN").await;
        sock
    }

    async fn probe() -> (TcpListener, ChatClient) {
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let client = ChatClient::new(IrcConfig {
            host: "127.0.0.1".to_owned(),
            port: listener.local_addr().expect("addr").port(),
            nick: "probe".to_owned(),
            ..IrcConfig::default()
        });
        (listener, client)
    }

    #[test]
    fn tagged_replies_use_the_command_after_the_server_prefix() {
        assert_eq!(
            registration_reply("@time=123 :server 001 probe :Welcome"),
            Registration::Welcome
        );
        assert_eq!(
            registration_reply("@id=PING :server  PING :cookie PING"),
            Registration::Ping(" :cookie PING")
        );
        assert_eq!(
            registration_reply("@id=123 :server 433 * probe :In use"),
            Registration::NickInUse
        );
        for line in ["@id=001", ":server", ":server NOTICE probe :001", "PINGING"] {
            assert_eq!(registration_reply(line), Registration::Pending);
        }
    }

    #[tokio::test]
    async fn a_refused_registration_is_an_error() {
        for (reply, expected) in [
            (
                ":ergo 433 * probe :Nickname is already in use\r\n",
                NICK_IN_USE,
            ),
            ("ERROR :Closing link\r\n", "refused"),
        ] {
            let (listener, mut client) = probe().await;
            let (result, _sock) = tokio::join!(client.connect(), answer(&listener, reply));

            let error = result.expect_err("refused");
            assert!(error.contains(expected), "got {error}");
            assert!(!client.is_connected().await);
        }
    }

    #[tokio::test]
    async fn a_silent_server_times_out() {
        let (listener, mut client) = probe().await;
        client.connect_timeout = Duration::from_millis(300);
        let silent = async { listener.accept().await.expect("accept") };
        let (result, _sock) = tokio::join!(client.connect(), silent);

        let error = result.expect_err("no welcome");
        assert!(error.contains("timed out"), "got {error}");
        assert!(!client.is_connected().await);
    }

    #[tokio::test]
    async fn a_ping_before_the_welcome_is_answered() {
        for (ping, welcome) in [
            ("PING :cookie\r\n", ":ergo 001 probe :Welcome\r\n"),
            (
                "@id=PING :server PING :cookie\r\n",
                "@time=123 :ergo 001 probe :Welcome\r\n",
            ),
        ] {
            let (listener, mut client) = probe().await;
            let server = async {
                let mut sock = answer(&listener, ping).await;
                let mut reply = String::new();
                sock.read_line(&mut reply).await.expect("pong");
                assert_eq!(reply, "PONG :cookie\r\n");
                sock.write_all(welcome.as_bytes()).await.expect("welcome");
                sock
            };
            let (result, _sock) = tokio::join!(client.connect(), server);
            result.expect("connect");
            assert!(client.is_connected().await);
            client.disconnect().await;
        }
    }

    #[tokio::test]
    async fn disconnect_closes_the_socket() {
        let (listener, mut client) = probe().await;
        let (result, mut sock) = tokio::join!(client.connect(), welcome(&listener));
        result.expect("connect");

        client.disconnect().await;

        let mut rest = String::new();
        tokio::time::timeout(Duration::from_secs(5), async {
            while sock.read_line(&mut rest).await.expect("read") > 0 {}
        })
        .await
        .expect("socket closed");
        assert!(rest.contains("QUIT"), "got {rest:?}");
        assert!(!client.is_connected().await);
    }

    #[tokio::test]
    async fn a_refused_reconnect_lets_go_of_the_old_link() {
        let (listener, mut client) = probe().await;
        let (result, _first) = tokio::join!(client.connect(), welcome(&listener));
        result.expect("connect");

        let refusal = answer(
            &listener,
            ":ergo 433 * probe :Nickname is already in use\r\n",
        );
        let (result, _second) = tokio::join!(client.connect(), refusal);

        result.expect_err("refused");
        assert!(!client.is_connected().await);
    }

    #[tokio::test]
    async fn disconnect_is_not_held_up_by_a_stalled_send() {
        let (listener, mut client) = probe().await;
        let (result, _sock) = tokio::join!(client.connect(), welcome(&listener));
        result.expect("connect");
        let _stalled = client.writer.clone().lock_owned().await;

        tokio::time::timeout(Duration::from_secs(10), client.disconnect())
            .await
            .expect("bounded");
    }

    /// A quiet channel is not a dead link. Subscribers only ever see
    /// `PRIVMSG`s, so anything judging health by the message stream tears
    /// down a perfectly good connection the moment nobody is talking.
    #[tokio::test]
    async fn server_traffic_other_than_privmsg_counts_as_liveness() {
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let addr = listener.local_addr().expect("addr");

        let server = tokio::spawn(async move {
            let mut sock = welcome(&listener).await;
            tokio::time::sleep(Duration::from_millis(400)).await;
            sock.write_all(b"PING :hello\r\n").await.expect("ping");
            sock
        });

        let mut client = ChatClient::new(IrcConfig {
            host: "127.0.0.1".to_owned(),
            port: addr.port(),
            tls: false,
            nick: "probe".to_owned(),
            channels: vec!["#general".to_owned()],
            password: None,
            reconnect_delay_secs: 0,
            transport: IrcTransport::Tcp,
            skip_registration: false,
        });
        client.connect().await.expect("connect");
        let mut rx = client.subscribe();

        tokio::time::sleep(Duration::from_millis(350)).await;
        let before = client.idle_for();

        tokio::time::sleep(Duration::from_millis(250)).await;
        let after = client.idle_for();

        assert!(
            after < before,
            "inbound PING should reset idle: before={before:?} after={after:?}"
        );
        assert!(
            rx.try_recv().is_err(),
            "a PING must not surface as a chat message"
        );
        let _ = server.await;
    }

    /// A dropped socket must not leave the client reporting a live link.
    /// The read half ending is the only signal we get; if the write half is
    /// left in place, callers keep queueing lines into a dead connection.
    #[tokio::test]
    async fn dropped_socket_clears_connected_state() {
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let addr = listener.local_addr().expect("addr");

        tokio::spawn(async move {
            drop(welcome(&listener).await);
        });

        let mut client = ChatClient::new(IrcConfig {
            host: "127.0.0.1".to_owned(),
            port: addr.port(),
            transport: IrcTransport::Tcp,
            ..IrcConfig::default()
        });
        client.connect().await.expect("connect");

        for _ in 0..50 {
            if !client.is_connected().await {
                break;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }

        assert!(
            !client.is_connected().await,
            "is_connected must go false once the read loop ends"
        );
        assert!(
            client
                .send_raw("PRIVMSG #general :anyone there")
                .await
                .is_err(),
            "sending on a dead link must fail rather than vanish"
        );
    }

    /// The whole point of the supervisor: a dropped socket must heal without
    /// the caller noticing, and a receiver taken before the first connect must
    /// keep delivering afterwards. The broadcast channel lives on the client
    /// rather than the socket, so it survives the reconnect.
    #[tokio::test]
    async fn supervisor_reconnects_and_keeps_subscribers() {
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let addr = listener.local_addr().expect("addr");

        let server = tokio::spawn(async move {
            drop(welcome(&listener).await);

            let mut second = welcome(&listener).await;
            second
                .write_all(b":ergo!u@h PRIVMSG #general :[CHAT] bob@discord: after reconnect\r\n")
                .await
                .expect("write");
            second
        });

        let mut client = ChatClient::new(IrcConfig {
            host: "127.0.0.1".to_owned(),
            port: addr.port(),
            nick: "probe".to_owned(),
            channels: vec!["#general".to_owned()],
            reconnect_delay_secs: 1,
            transport: IrcTransport::Tcp,
            ..IrcConfig::default()
        });

        let mut rx = client.subscribe();
        client.connect().await.expect("initial connect");
        let supervisor = client.spawn_supervisor().expect("supervisor spawns");

        let msg = tokio::time::timeout(Duration::from_secs(15), rx.recv())
            .await
            .expect("supervisor should reconnect and deliver")
            .expect("broadcast stays open across reconnects");

        assert_eq!(msg.sender, "bob");
        assert_eq!(msg.content, "after reconnect");
        assert!(
            client.is_connected().await,
            "client is live again after the supervisor reconnected"
        );

        supervisor.abort();
        let _ = server.await;
    }

    /// `reconnect_delay_secs: 0` is documented as "no reconnect", so the
    /// supervisor must decline to spawn rather than spin at zero delay.
    #[tokio::test]
    async fn supervisor_declines_when_reconnect_is_disabled() {
        let client = ChatClient::new(IrcConfig {
            reconnect_delay_secs: 0,
            ..IrcConfig::default()
        });
        assert!(client.spawn_supervisor().is_none());

        let client = ChatClient::new(IrcConfig {
            reconnect_delay_secs: 5,
            ..IrcConfig::default()
        });
        let handle = client.spawn_supervisor().expect("supervisor spawns");
        handle.abort();
    }

    #[test]
    fn parse_privmsg_chat() {
        let msg = parse_privmsg(
            ":Player1!user@host PRIVMSG #global :[CHAT] Player1@discord: hello",
            "bot-nick",
        )
        .unwrap();
        assert_eq!(msg.kind, MessageKind::Chat);
        assert_eq!(msg.sender, "Player1");
        assert_eq!(msg.platform, "discord");
        assert_eq!(msg.channel, "#global");
        assert_eq!(msg.content, "hello");
    }

    #[test]
    fn parse_privmsg_raw_fallback() {
        let msg = parse_privmsg(
            ":Someone!user@host PRIVMSG #global :just a plain message",
            "bot-nick",
        )
        .unwrap();
        assert_eq!(msg.kind, MessageKind::Chat);
        assert_eq!(msg.sender, "Someone");
        assert_eq!(msg.platform, "irc");
        assert_eq!(msg.content, "just a plain message");
    }

    #[test]
    fn parse_privmsg_ignores_self() {
        let msg = parse_privmsg(
            ":bot-nick!user@host PRIVMSG #global :my own echo",
            "bot-nick",
        );
        assert!(msg.is_none());
    }

    #[test]
    fn parse_privmsg_event() {
        let msg = parse_privmsg(
            ":mud-abc!user@host PRIVMSG #world-events :[EVENT:KILL] Hero@discord: slew the boss",
            "iso-42",
        )
        .unwrap();
        assert_eq!(msg.kind, MessageKind::Kill);
        assert_eq!(msg.sender, "Hero");
        assert_eq!(msg.channel, "#world-events");
    }
}
