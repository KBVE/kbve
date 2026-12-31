//! Shared ergo connection config + IRC line parsing.
//!
//! The gateway opens several independent ergo connections (one per minechat
//! session, one per history listener, the raw IRC proxy). They all read the
//! same env vars and parse the same `PRIVMSG` shape, so the host/port lookup
//! and the parser live here instead of being copy-pasted per task.

use std::time::Duration;

use tokio::io::{AsyncBufRead, AsyncBufReadExt, AsyncWrite, AsyncWriteExt, BufReader};
use tokio::net::TcpStream;
use tokio::time::{sleep, timeout};

const DEFAULT_HOST: &str = "ergo-irc-service.irc.svc.cluster.local";
const DEFAULT_IRC_PORT: u16 = 6667;
const DEFAULT_WS_URL: &str = "ws://ergo-irc-service.irc.svc.cluster.local:8080";

/// ergo IRC host from `ERGO_IRC_HOST`, defaulting to the in-cluster service.
pub fn irc_host() -> String {
    std::env::var("ERGO_IRC_HOST").unwrap_or_else(|_| DEFAULT_HOST.into())
}

/// ergo IRC port from `ERGO_IRC_PORT`, defaulting to 6667.
pub fn irc_port() -> u16 {
    std::env::var("ERGO_IRC_PORT")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(DEFAULT_IRC_PORT)
}

/// ergo WebSocket URL from `ERGO_WS_URL`.
pub fn ws_url() -> String {
    std::env::var("ERGO_WS_URL").unwrap_or_else(|_| DEFAULT_WS_URL.into())
}

/// Open a TCP connection to ergo's IRC port using the configured host/port.
pub async fn connect_irc() -> std::io::Result<TcpStream> {
    TcpStream::connect(format!("{}:{}", irc_host(), irc_port())).await
}

/// Open a throwaway ergo connection, register as `conn_nick`, join `channel`,
/// and send a single pre-built `PRIVMSG` line (e.g. a gateway announcement).
/// Used by the staff moderation endpoint; the message rides the normal
/// envelope wire form so the history listener and live clients pick it up.
pub async fn announce(channel: &str, conn_nick: &str, privmsg_line: &str) -> std::io::Result<()> {
    let safe: String = conn_nick
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
        .take(crate::auth::jwt::MAX_NICK_LEN)
        .collect();
    let safe = if safe.is_empty() { "mod".into() } else { safe };

    let stream = connect_irc().await?;
    let (r, mut w) = stream.into_split();
    let mut r = BufReader::new(r);
    write_line(&mut w, &format!("NICK {safe}")).await?;
    write_line(&mut w, &format!("USER {safe} 0 * :gateway announce")).await?;
    welcomed(&mut r, &mut w).await?;
    write_line(&mut w, &format!("JOIN {channel}")).await?;
    write_line(&mut w, privmsg_line).await?;
    w.flush().await?;
    // Let ergo relay to channel members before the socket drops.
    sleep(Duration::from_millis(200)).await;
    Ok(())
}

/// One IRC line, whatever built it: a CR, LF or NUL left in would end the line
/// early and run the rest as a command under the gateway's own nick.
pub fn irc_safe(line: &str) -> String {
    line.replace(['\r', '\n', '\0'], " ")
}

const WELCOME_DEADLINE: Duration = Duration::from_secs(10);

/// How long a session whose name is held stays open, so a client that
/// reconnects at once does not spin.
pub const NAME_HELD_PAUSE: Duration = Duration::from_secs(5);

/// What a client is told when somebody else holds its name.
pub const NAME_HELD_MSG: &str = "your name is held by another session; trying again";

/// The numeric or command of a server line, past its tags and source.
pub fn command(line: &str) -> &str {
    let mut words = line.split(' ').filter(|w| !w.is_empty()).peekable();
    words.next_if(|w| w.starts_with('@'));
    words.next_if(|w| w.starts_with(':'));
    words.next().unwrap_or("").trim_end_matches(['\r', '\n'])
}

/// `ERR_NICKNAMEINUSE`: the connection has no nick, and stays open without one.
pub fn nick_in_use(line: &str) -> bool {
    command(line) == "433"
}

/// Waits until ergo has registered the nick; a refusal is an error, since
/// whatever is sent after it reaches nobody.
pub async fn welcomed<R, W>(r: &mut R, w: &mut W) -> std::io::Result<()>
where
    R: AsyncBufRead + Unpin,
    W: AsyncWrite + Unpin,
{
    let wait = async {
        let mut line = String::new();
        loop {
            line.clear();
            if r.read_line(&mut line).await? == 0 {
                return Err(std::io::ErrorKind::UnexpectedEof.into());
            }
            match command(&line) {
                "001" => return Ok(()),
                "PING" => write_line(w, &line.trim_end().replacen("PING", "PONG", 1)).await?,
                "432" | "433" | "ERROR" => return Err(std::io::Error::other(line.trim_end())),
                _ => {}
            }
        }
    };
    timeout(WELCOME_DEADLINE, wait).await?
}

pub async fn write_line<W: AsyncWrite + Unpin>(w: &mut W, line: &str) -> std::io::Result<()> {
    w.write_all(irc_safe(line).as_bytes()).await?;
    w.write_all(b"\r\n").await?;
    w.flush().await
}

/// Parse `:nick!user@host PRIVMSG #channel :payload` → `(sender, channel,
/// payload)`. `sender` is the IRC nick from the prefix (empty when absent),
/// used for the plain-IRC fallback. Returns `None` for any other IRC line.
pub fn parse_privmsg(line: &str) -> Option<(&str, &str, &str)> {
    parse_command(line, "PRIVMSG")
}

/// A PRIVMSG or a NOTICE: both reach every member of a channel, so the
/// client→ergo gate has to read either.
pub fn parse_chat(line: &str) -> Option<(&str, &str, &str)> {
    parse_command(line, "PRIVMSG").or_else(|| parse_command(line, "NOTICE"))
}

// Read the way ergo's ircmsg does: any case, after IRCv3 tags, params split on
// runs of spaces, and a middle param stands for the text when there is no trailing.
fn parse_command<'a>(line: &'a str, command: &str) -> Option<(&'a str, &'a str, &'a str)> {
    let mut line = line.trim_start_matches(' ');
    if line.starts_with('@') {
        line = line.split_once(' ')?.1.trim_start_matches(' ');
    }
    let mut sender = "";
    if let Some(r) = line.strip_prefix(':') {
        let (prefix, rest) = r.split_once(' ')?;
        sender = prefix.split(['!', '@']).next().unwrap_or(prefix);
        line = rest.trim_start_matches(' ');
    }
    let (cmd, mut rest) = line.split_once(' ')?;
    if !cmd.eq_ignore_ascii_case(command) {
        return None;
    }
    let mut params = Vec::with_capacity(2);
    while params.len() < 2 {
        rest = rest.trim_start_matches(' ');
        if rest.is_empty() {
            break;
        }
        if let Some(trailing) = rest.strip_prefix(':') {
            params.push(trailing);
            break;
        }
        let (param, after) = rest.split_once(' ').unwrap_or((rest, ""));
        params.push(param);
        rest = after;
    }
    let [channel, payload] = params[..] else {
        return None;
    };
    Some((sender, channel, payload))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_simple_privmsg() {
        let (sender, channel, payload) =
            parse_privmsg(":bob!u@h PRIVMSG #general :hello world").unwrap();
        assert_eq!(sender, "bob");
        assert_eq!(channel, "#general");
        assert_eq!(payload, "hello world");
    }

    #[test]
    fn handles_missing_prefix() {
        let (sender, channel, payload) = parse_privmsg("PRIVMSG #t :hi").unwrap();
        assert_eq!(sender, "");
        assert_eq!(channel, "#t");
        assert_eq!(payload, "hi");
    }

    #[test]
    fn ignores_non_privmsg() {
        assert!(parse_privmsg(":srv 001 nick :welcome").is_none());
        assert!(parse_privmsg("PING :token").is_none());
    }

    #[test]
    fn reads_through_tags_and_case() {
        let (_, channel, payload) =
            parse_privmsg("@+draft/reply=abc;x=1 privmsg #general :https://spam").unwrap();
        assert_eq!(channel, "#general");
        assert_eq!(payload, "https://spam");
        assert!(parse_privmsg("@+typing=active TAGMSG #general").is_none());
    }

    #[test]
    fn chat_covers_notice() {
        let (_, channel, payload) = parse_chat("NOTICE #general :www.spam").unwrap();
        assert_eq!(channel, "#general");
        assert_eq!(payload, "www.spam");
        assert!(parse_chat(":srv 001 nick :welcome").is_none());
    }

    #[test]
    fn params_split_on_runs_of_spaces() {
        let (_, channel, payload) = parse_chat("PRIVMSG #general  :[CHAT] bob@web: hello").unwrap();
        assert_eq!(channel, "#general");
        assert_eq!(payload, "[CHAT] bob@web: hello");
        let (_, channel, payload) =
            parse_chat("  @a=b   :ann!u@h   notice    #general   :x").unwrap();
        assert_eq!(channel, "#general");
        assert_eq!(payload, "x");
    }

    #[test]
    fn a_bare_middle_param_is_the_text() {
        let (_, _, payload) = parse_chat("PRIVMSG #general [SYSTEM] staff@system: hi").unwrap();
        assert_eq!(payload, "[SYSTEM]");
        assert!(parse_chat("PRIVMSG :#general :[SYSTEM] x").is_none());
        assert!(parse_chat("PRIVMSG #general").is_none());
    }

    #[test]
    fn a_taken_nick_is_recognised_however_the_server_phrases_it() {
        assert!(nick_in_use(
            ":irc.example.net 433 * bob :Nickname is already in use"
        ));
        assert!(nick_in_use("@time=x :irc 433 * bob :in use\r\n"));
        assert!(nick_in_use("433 * bob :Nickname is already in use"));
        assert!(!nick_in_use(":irc.example.net 001 bob :Welcome"));
        assert!(!nick_in_use(":bob!u@h PRIVMSG #general :433 is a number"));
    }

    #[tokio::test]
    async fn a_connection_is_welcomed_or_it_is_an_error() {
        let mut out = Vec::new();
        let mut ok: &[u8] = b":e NOTICE * :hi\r\nPING :x\r\n:e 001 a :Welcome\r\n:e 002 a :x\r\n";
        welcomed(&mut ok, &mut out).await.unwrap();
        assert_eq!(out, b"PONG :x\r\n");
        assert!(ok.starts_with(b":e 002"));
        let mut held: &[u8] = b":e 433 * a :Nickname is already in use\r\n";
        assert!(welcomed(&mut held, &mut out).await.is_err());
        let mut gone: &[u8] = b"";
        assert!(welcomed(&mut gone, &mut out).await.is_err());
    }

    #[test]
    fn a_tab_is_not_a_separator() {
        assert!(parse_chat("PRIVMSG\t#general :hi").is_none());
        let (_, channel, payload) = parse_chat("PRIVMSG #general\t:[CHAT] bob@web: hi").unwrap();
        assert_eq!(channel, "#general\t:[CHAT]");
        assert_eq!(payload, "bob@web:");
    }
}
