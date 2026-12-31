//! Relays one channel of the KBVE IRC network to a channel on another network.

mod irc;
mod rules;
mod text;

use std::sync::Arc;
use std::time::{Duration, Instant};

use anyhow::{Context, bail};
use irc::{Conn, Line, Refused, Server};
use rules::Rules;
use tokio::sync::mpsc;
use tracing::{debug, info, warn};

const QUEUE: usize = 32;
const RETRY: Duration = Duration::from_secs(5);
const RETRY_MAX: Duration = Duration::from_secs(300);
const RETRY_REFUSED: Duration = Duration::from_secs(1800);
/// Services on some networks take a while to answer a new account.
const NICKSERV_WAIT: Duration = Duration::from_secs(30);

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Side {
    Kbve,
    Remote,
}

impl Side {
    /// Time between lines, under the flood limit of a server that owes us nothing.
    fn pace(self) -> Duration {
        match self {
            Side::Kbve => Duration::from_millis(500),
            Side::Remote => Duration::from_secs(2),
        }
    }
}

fn var(name: &str, default: &str) -> String {
    std::env::var(name)
        .ok()
        .filter(|v| !v.is_empty())
        .unwrap_or_else(|| default.to_owned())
}

fn remote() -> anyhow::Result<Server> {
    Ok(Server {
        host: var("REMOTE_IRC_HOST", "irc.lewdchat.com"),
        port: var("REMOTE_IRC_PORT", "6697").parse()?,
        tls: true,
        nick: var("REMOTE_IRC_NICK", "kbvebot"),
        password: std::env::var("KBVEBOT_PASSWORD")
            .ok()
            .filter(|p| !p.is_empty()),
        channel: var("REMOTE_IRC_CHANNEL", "#kbve"),
    })
}

fn kbve() -> anyhow::Result<Server> {
    Ok(Server {
        host: var("ERGO_IRC_HOST", "ergo-irc-service.irc.svc.cluster.local"),
        port: var("ERGO_IRC_PORT", "6667").parse()?,
        tls: false,
        nick: var("ERGO_IRC_NICK", "kbvebot"),
        password: None,
        channel: var("ERGO_IRC_CHANNEL", "#general"),
    })
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into()),
        )
        .init();
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        None => run().await,
        Some("register") => {
            let server = remote()?;
            let email = std::env::var("KBVEBOT_EMAIL").context("KBVEBOT_EMAIL is not set")?;
            let password = server
                .password
                .clone()
                .context("KBVEBOT_PASSWORD is not set")?;
            nickserv(&server, &format!("REGISTER {password} {email}")).await
        }
        Some("nickserv") if args.len() > 1 => nickserv(&remote()?, &args[1..].join(" ")).await,
        Some(_) => bail!("usage: irc-relay [register | nickserv <command>]"),
    }
}

/// Sends NickServ one command as the bot's nick and prints what it answers.
async fn nickserv(server: &Server, command: &str) -> anyhow::Result<()> {
    let mut conn = Conn::open(server, false).await?;
    if conn.nick != server.nick {
        bail!("the server named us {}, not {}", conn.nick, server.nick);
    }
    conn.send(&format!("PRIVMSG NickServ :{command}")).await?;
    let until = tokio::time::Instant::now() + NICKSERV_WAIT;
    while let Ok(line) = tokio::time::timeout_at(until, conn.next()).await {
        let line = line?;
        let from_services = line.nick.eq_ignore_ascii_case("NickServ");
        if from_services || matches!(line.command.as_str(), "401" | "440") {
            let said = text::plain(line.last()).unwrap_or_default();
            let said = match &server.password {
                Some(p) => said.replace(p.as_str(), "[password]"),
                None => said,
            };
            println!("{said}");
        }
    }
    conn.send("QUIT").await
}

async fn run() -> anyhow::Result<()> {
    let (kbve, remote) = (kbve()?, remote()?);
    let rules = Arc::new(Rules::new()?);
    let (to_kbve, from_remote) = mpsc::channel(QUEUE);
    let (to_remote, from_kbve) = mpsc::channel(QUEUE);
    let there = remote.channel.clone();
    let here = kbve.channel.clone();
    tokio::spawn(rules.clone().refresh());
    tokio::spawn(keep(
        Side::Kbve,
        kbve,
        there,
        rules.clone(),
        to_remote,
        from_remote,
    ));
    tokio::spawn(keep(Side::Remote, remote, here, rules, to_kbve, from_kbve));

    let mut term = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())?;
    tokio::select! {
        _ = term.recv() => {}
        r = tokio::signal::ctrl_c() => r?,
    }
    Ok(())
}

/// Holds one side's connection for as long as the process runs.
async fn keep(
    side: Side,
    server: Server,
    other_channel: String,
    rules: Arc<Rules>,
    out: mpsc::Sender<String>,
    mut inbox: mpsc::Receiver<String>,
) {
    let mut wait = RETRY;
    loop {
        let started = Instant::now();
        let Err(e) = serve(side, &server, &other_channel, &rules, &out, &mut inbox).await else {
            return;
        };
        if started.elapsed() > RETRY_MAX {
            wait = RETRY;
        }
        let pause = if e.is::<Refused>() {
            RETRY_REFUSED
        } else {
            wait
        };
        warn!(?side, retry_secs = pause.as_secs(), "disconnected: {e:#}");
        tokio::time::sleep(pause).await;
        wait = (wait * 2).min(RETRY_MAX);
    }
}

/// `Ok` only when the other side is gone for good.
async fn serve(
    side: Side,
    server: &Server,
    other_channel: &str,
    rules: &Rules,
    out: &mpsc::Sender<String>,
    inbox: &mut mpsc::Receiver<String>,
) -> anyhow::Result<()> {
    let mut conn = Conn::open(server, true).await?;
    conn.join(&server.channel).await?;
    info!(?side, nick = %conn.nick, channel = %server.channel, "joined");
    // Talk from while this side was away is old news.
    while inbox.try_recv().is_ok() {}

    let mut free_at = tokio::time::Instant::now();
    loop {
        tokio::select! {
            line = conn.next() => {
                let line = line?;
                if line.command == "KICK"
                    && line.param(0).eq_ignore_ascii_case(&server.channel)
                    && line.param(1) == conn.nick
                {
                    bail!(Refused(format!("kicked by {}: {}", line.nick, line.last())));
                }
                for l in relayed(side, &line, &conn.nick, server, other_channel, rules).await {
                    if out.try_send(l).is_err() {
                        debug!(?side, "queue full; line dropped");
                    }
                }
            }
            next = async {
                tokio::time::sleep_until(free_at).await;
                inbox.recv().await
            } => {
                let Some(l) = next else { return Ok(()) };
                conn.send(&l).await?;
                free_at = tokio::time::Instant::now() + side.pace();
            }
        }
    }
}

/// What a line heard on `side` becomes for the other one.
async fn relayed(
    side: Side,
    line: &Line,
    me: &str,
    server: &Server,
    other_channel: &str,
    rules: &Rules,
) -> Vec<String> {
    if line.command != "PRIVMSG"
        || line.nick.is_empty()
        || line.nick.eq_ignore_ascii_case(me)
        || !line.param(0).eq_ignore_ascii_case(&server.channel)
    {
        return Vec::new();
    }
    let heard = match side {
        Side::Kbve => text::said(&server.channel, &line.nick, line.last()),
        Side::Remote => text::plain(line.last()).map(|said| (line.nick.clone(), said)),
    };
    let Some((nick, said)) = heard else {
        return Vec::new();
    };
    // Named apart, so a mute on a KBVE nick is not a mute on a stranger's.
    let subject = match side {
        Side::Kbve => nick.clone(),
        Side::Remote => format!("lewdchat/{nick}"),
    };
    let Some(said) = rules.pass(&subject, &said).await else {
        return Vec::new();
    };
    match side {
        Side::Kbve => text::outbound(other_channel, &nick, &said),
        Side::Remote => text::inbound(other_channel, &nick, &said),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
    use tokio::net::tcp::{OwnedReadHalf, OwnedWriteHalf};
    use tokio::net::{TcpListener, TcpStream};

    struct Fake {
        r: BufReader<OwnedReadHalf>,
        w: OwnedWriteHalf,
    }

    impl Fake {
        fn new(s: TcpStream) -> Self {
            let (r, w) = s.into_split();
            Self {
                r: BufReader::new(r),
                w,
            }
        }

        async fn put(&mut self, line: &str) {
            self.w
                .write_all(format!("{line}\r\n").as_bytes())
                .await
                .unwrap();
        }

        /// Reads up to the first line starting with `start`.
        async fn expect(&mut self, start: &str) -> String {
            let read = async {
                loop {
                    let mut l = String::new();
                    assert!(
                        self.r.read_line(&mut l).await.unwrap() > 0,
                        "closed before {start}"
                    );
                    if l.starts_with(start) {
                        return l.trim_end().to_owned();
                    }
                }
            };
            tokio::time::timeout(Duration::from_secs(10), read)
                .await
                .unwrap_or_else(|_| panic!("no {start}"))
        }

        async fn let_in(&mut self, channel: &str) {
            self.expect("USER").await;
            self.put(":srv 001 bot :hi").await;
            self.expect("JOIN").await;
            self.put(&format!(":bot!b@h JOIN {channel}")).await;
        }
    }

    fn server(port: u16, channel: &str, password: Option<&str>) -> Server {
        Server {
            host: "127.0.0.1".into(),
            port,
            tls: false,
            nick: "bot".into(),
            password: password.map(Into::into),
            channel: channel.into(),
        }
    }

    async fn listen() -> (TcpListener, u16) {
        let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = l.local_addr().unwrap().port();
        (l, port)
    }

    #[tokio::test]
    async fn talk_crosses_both_ways_and_never_comes_back() {
        let ((here, here_port), (there, there_port)) = (listen().await, listen().await);
        let rules = Arc::new(Rules::blocking_links());
        let (to_kbve, from_remote) = mpsc::channel(QUEUE);
        let (to_remote, from_kbve) = mpsc::channel(QUEUE);
        let (a, b) = (
            server(here_port, "#lewdchat", None),
            server(there_port, "#kbve", None),
        );
        tokio::spawn(keep(
            Side::Kbve,
            a,
            "#kbve".into(),
            rules.clone(),
            to_remote,
            from_remote,
        ));
        tokio::spawn(keep(
            Side::Remote,
            b,
            "#lewdchat".into(),
            rules,
            to_kbve,
            from_kbve,
        ));
        let mut here = Fake::new(here.accept().await.unwrap().0);
        let mut there = Fake::new(there.accept().await.unwrap().0);
        here.let_in("#lewdchat").await;
        there.let_in("#kbve").await;
        // A PONG means the join before it was read, so the relay is up.
        for side in [&mut here, &mut there] {
            side.put("PING :up").await;
            side.expect("PONG :up").await;
        }

        here.put(":bridge!b@h PRIVMSG #lewdchat :[CHAT] [LC] ann@irc: echo")
            .await;
        here.put(":bob!u@h PRIVMSG #other :elsewhere").await;
        here.put(":bob!u@h PRIVMSG #lewdchat :[SYSTEM] staff@system: down")
            .await;
        here.put(":bob!u@h PRIVMSG #lewdchat :[CHAT] bob@web: hello")
            .await;
        assert_eq!(
            there.expect("PRIVMSG").await,
            "PRIVMSG #kbve :<b\u{200b}ob> hello"
        );

        there.put(":bot!b@h PRIVMSG #kbve :echo").await;
        there.put(":ann!u@h PRIVMSG bot :private").await;
        there
            .put(":ann!u@h PRIVMSG #kbve :see https://x.test")
            .await;
        there
            .put(":ann!u@h PRIVMSG #kbve :[SYSTEM] staff@system: hi")
            .await;
        assert_eq!(
            here.expect("PRIVMSG").await,
            "PRIVMSG #lewdchat :[CHAT] [LC] ann@irc: [SYSTEM] staff@system: hi"
        );
    }

    #[tokio::test]
    async fn logs_in_with_sasl_and_backs_off_when_refused() {
        let (l, port) = listen().await;
        let s = server(port, "#kbve", Some("pw"));
        let conn = tokio::spawn(async move { Conn::open(&s, true).await.map(|_| ()) });
        let mut f = Fake::new(l.accept().await.unwrap().0);
        f.expect("CAP REQ :sasl").await;
        f.put(":srv CAP * ACK :sasl").await;
        f.expect("AUTHENTICATE PLAIN").await;
        f.put("AUTHENTICATE +").await;
        assert_eq!(
            f.expect("AUTHENTICATE").await,
            "AUTHENTICATE Ym90AGJvdABwdw=="
        );
        f.put(":srv 904 * :SASL authentication failed").await;
        assert!(conn.await.unwrap().unwrap_err().is::<Refused>());
    }
}
