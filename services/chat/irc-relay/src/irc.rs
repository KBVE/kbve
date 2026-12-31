//! One IRC connection: login, join, keepalive and paced sending.

use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context, anyhow, bail};
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use tokio::io::{
    AsyncBufReadExt, AsyncRead, AsyncWrite, AsyncWriteExt, BufReader, ReadHalf, WriteHalf,
};
use tokio::net::TcpStream;
use tokio::time::timeout;
use tokio_rustls::TlsConnector;
use tokio_rustls::rustls::{ClientConfig, RootCertStore, pki_types::ServerName};

const CONNECT: Duration = Duration::from_secs(20);
const LOGIN: Duration = Duration::from_secs(60);
/// How long a server may be silent before it is pinged, and again before it is given up on.
const QUIET: Duration = Duration::from_secs(120);

#[derive(Clone)]
pub struct Server {
    pub host: String,
    pub port: u16,
    pub tls: bool,
    pub nick: String,
    pub password: Option<String>,
    pub channel: String,
}

/// The server said no; asking again soon would be rude.
#[derive(Debug)]
pub struct Refused(pub String);

impl std::fmt::Display for Refused {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "refused: {}", self.0)
    }
}

impl std::error::Error for Refused {}

#[derive(Debug, PartialEq, Eq)]
pub struct Line {
    pub nick: String,
    pub command: String,
    pub params: Vec<String>,
}

impl Line {
    pub fn parse(raw: &str) -> Option<Self> {
        let mut rest = raw.trim_matches(['\r', '\n', ' ']);
        if rest.starts_with('@') {
            rest = rest.split_once(' ')?.1.trim_start();
        }
        let mut nick = "";
        if let Some(r) = rest.strip_prefix(':') {
            let (prefix, r) = r.split_once(' ')?;
            nick = prefix.split(['!', '@']).next().unwrap_or(prefix);
            rest = r.trim_start();
        }
        let (command, mut rest) = rest.split_once(' ').unwrap_or((rest, ""));
        let mut params = Vec::new();
        loop {
            rest = rest.trim_start_matches(' ');
            if rest.is_empty() {
                break;
            }
            if let Some(last) = rest.strip_prefix(':') {
                params.push(last.to_owned());
                break;
            }
            let (p, r) = rest.split_once(' ').unwrap_or((rest, ""));
            params.push(p.to_owned());
            rest = r;
        }
        (!command.is_empty()).then(|| Self {
            nick: nick.to_owned(),
            command: command.to_ascii_uppercase(),
            params,
        })
    }

    pub fn param(&self, i: usize) -> &str {
        self.params.get(i).map_or("", String::as_str)
    }

    pub fn last(&self) -> &str {
        self.params.last().map_or("", String::as_str)
    }
}

trait Stream: AsyncRead + AsyncWrite + Send + Unpin {}
impl<T: AsyncRead + AsyncWrite + Send + Unpin> Stream for T {}

pub struct Conn {
    reader: BufReader<ReadHalf<Box<dyn Stream>>>,
    writer: WriteHalf<Box<dyn Stream>>,
    buf: Vec<u8>,
    unsent: Vec<u8>,
    pinged: bool,
    /// The nick the server knows us by.
    pub nick: String,
}

impl Conn {
    /// Connects and registers, logged into the nick's account when `login` is set.
    pub async fn open(server: &Server, login: bool) -> anyhow::Result<Self> {
        let stream = timeout(CONNECT, dial(server))
            .await
            .context("connect timed out")??;
        let (r, writer) = tokio::io::split(stream);
        let mut conn = Self {
            reader: BufReader::new(r),
            writer,
            buf: Vec::new(),
            unsent: Vec::new(),
            pinged: false,
            nick: server.nick.clone(),
        };
        let password = server.password.as_deref().filter(|_| login);
        timeout(LOGIN, conn.register(server, password))
            .await
            .context("login timed out")??;
        Ok(conn)
    }

    async fn register(&mut self, server: &Server, password: Option<&str>) -> anyhow::Result<()> {
        if password.is_some() {
            self.send("CAP REQ :sasl").await?;
        }
        self.send(&format!("NICK {}", server.nick)).await?;
        self.send(&format!(
            "USER {} 0 * :KBVE relay bot, https://kbve.com",
            server.nick
        ))
        .await?;
        let mut identified = false;
        loop {
            let line = self.next().await?;
            match (line.command.as_str(), password) {
                ("CAP", Some(_)) if line.param(1) == "ACK" => {
                    self.send("AUTHENTICATE PLAIN").await?;
                }
                ("CAP", Some(_)) if line.param(1) == "NAK" => self.send("CAP END").await?,
                ("AUTHENTICATE", Some(pw)) => {
                    let n = &server.nick;
                    let blob = STANDARD.encode(format!("{n}\0{n}\0{pw}"));
                    self.send(&format!("AUTHENTICATE {blob}")).await?;
                }
                ("903", _) => {
                    identified = true;
                    self.send("CAP END").await?;
                }
                ("902" | "904" | "905" | "908", _) => {
                    bail!(Refused(format!("login: {}", line.last())))
                }
                ("432" | "465", _) => bail!(Refused(line.last().to_owned())),
                ("433" | "436" | "437", _) => bail!("nick {} is taken", server.nick),
                ("001", _) => {
                    self.nick = line.param(0).to_owned();
                    if let (Some(pw), false) = (password, identified) {
                        self.send(&format!("PRIVMSG NickServ :IDENTIFY {pw}"))
                            .await?;
                        // Services answer in their own time, and +R channels need it done.
                        tokio::time::sleep(Duration::from_secs(3)).await;
                    }
                    return Ok(());
                }
                _ => {}
            }
        }
    }

    /// Joins, and returns once the server says we are in.
    pub async fn join(&mut self, channel: &str) -> anyhow::Result<()> {
        // Marked as a bot, and its address cloaked before anyone in the channel sees it.
        self.send(&format!("MODE {} +Bx", self.nick)).await?;
        self.send(&format!("JOIN {channel}")).await?;
        timeout(LOGIN, async {
            loop {
                let line = self.next().await?;
                match line.command.as_str() {
                    "JOIN" if line.nick == self.nick => return Ok(()),
                    "403" | "405" | "471" | "473" | "474" | "475" | "476" | "477" | "489" => {
                        bail!(Refused(format!("join: {}", line.last())))
                    }
                    _ => {}
                }
            }
        })
        .await
        .context("join timed out")?
    }

    /// The next line that is not keepalive. Safe to drop part way.
    pub async fn next(&mut self) -> anyhow::Result<Line> {
        loop {
            self.flush().await?;
            match timeout(QUIET, self.reader.read_until(b'\n', &mut self.buf)).await {
                Err(_) if self.pinged => bail!("server went silent"),
                Err(_) => {
                    self.pinged = true;
                    self.send("PING :irc-relay").await?;
                    continue;
                }
                Ok(n) => {
                    if n? == 0 {
                        bail!("connection closed");
                    }
                }
            }
            self.pinged = false;
            let raw = String::from_utf8_lossy(&self.buf).into_owned();
            self.buf.clear();
            let Some(line) = Line::parse(&raw) else {
                continue;
            };
            match line.command.as_str() {
                "PING" => self.send(&format!("PONG :{}", line.last())).await?,
                "PONG" => {}
                "ERROR" => bail!("server closed the link: {}", line.last()),
                "NICK" if line.nick == self.nick => self.nick = line.param(0).to_owned(),
                _ => return Ok(line),
            }
        }
    }

    /// One line, whatever is in it: CR, LF and NUL cannot start a second command.
    pub async fn send(&mut self, line: &str) -> anyhow::Result<()> {
        let mut line = line.replace(['\r', '\n', '\0'], " ");
        line.push_str("\r\n");
        self.unsent.extend_from_slice(line.as_bytes());
        self.flush().await
    }

    /// Dropped part way, it leaves the rest of the line for the next call.
    async fn flush(&mut self) -> anyhow::Result<()> {
        while !self.unsent.is_empty() {
            let n = self.writer.write(&self.unsent).await?;
            if n == 0 {
                bail!("connection closed");
            }
            self.unsent.drain(..n);
        }
        Ok(self.writer.flush().await?)
    }
}

async fn dial(server: &Server) -> anyhow::Result<Box<dyn Stream>> {
    let tcp = TcpStream::connect((server.host.as_str(), server.port)).await?;
    if !server.tls {
        return Ok(Box::new(tcp));
    }
    let roots = RootCertStore {
        roots: webpki_roots::TLS_SERVER_ROOTS.to_vec(),
    };
    let config =
        ClientConfig::builder_with_provider(Arc::new(rustls::crypto::ring::default_provider()))
            .with_safe_default_protocol_versions()?
            .with_root_certificates(roots)
            .with_no_client_auth();
    let name = ServerName::try_from(server.host.clone()).map_err(|e| anyhow!(e))?;
    Ok(Box::new(
        TlsConnector::from(Arc::new(config))
            .connect(name, tcp)
            .await?,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_prefix_tags_and_trailing() {
        let l = Line::parse("@time=x :bob!u@h privmsg  #kbve :hi : there\r\n").unwrap();
        assert_eq!((l.nick.as_str(), l.command.as_str()), ("bob", "PRIVMSG"));
        assert_eq!(l.params, ["#kbve", "hi : there"]);
        let l = Line::parse(":irc.test 001 kbvebot :Welcome").unwrap();
        assert_eq!(l.param(0), "kbvebot");
        assert_eq!(Line::parse("PING x").unwrap().last(), "x");
        assert_eq!(Line::parse("\r\n"), None);
    }
}
