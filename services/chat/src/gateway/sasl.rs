//! Logs a web session into the user's ergo account.
//!
//! ergo keeps an account's client in its channels after its last connection
//! goes (always-on), so a phone that drops its socket whenever the browser is
//! backgrounded comes back to the same client rather than leaving and joining
//! in front of everyone. ergo trusts a short-lived token signed with a key only
//! it and the gateway hold (accounts.jwt-auth), and creates the account on the
//! first login.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use base64::engine::general_purpose::STANDARD;
use base64::Engine;
use jsonwebtoken::{encode, EncodingKey, Header};
use serde::Serialize;
use tokio::io::{AsyncBufRead, AsyncBufReadExt, AsyncWrite};
use tokio::time::timeout;
use tracing::{info, warn};

use crate::gateway::ergo::write_line;

/// Long enough to cross one handshake, short enough to be worthless after.
const TOKEN_TTL_SECS: u64 = 60;

/// SASL carries a payload in AUTHENTICATE lines of at most this many bytes.
const CHUNK: usize = 400;

pub const MECHANISM: &str = "IRCV3BEARER";

pub const DEADLINE: Duration = Duration::from_secs(5);

/// `ERGO_JWT_KEY`. Unset leaves sessions on a bare nick, as before accounts.
pub fn key() -> Option<String> {
    std::env::var("ERGO_JWT_KEY").ok().filter(|k| !k.is_empty())
}

#[derive(Serialize)]
struct Claims<'a> {
    preferred_username: &'a str,
    iat: u64,
    exp: u64,
}

pub fn token(key: &str, account: &str) -> Option<String> {
    let iat = SystemTime::now().duration_since(UNIX_EPOCH).ok()?.as_secs();
    encode(
        &Header::default(),
        &Claims {
            preferred_username: account,
            iat,
            exp: iat + TOKEN_TTL_SECS,
        },
        &EncodingKey::from_secret(key.as_bytes()).ok()?,
    )
    .ok()
}

pub fn payload_lines(token: &str) -> Vec<String> {
    let blob = STANDARD.encode(format!("\0jwt\0{token}"));
    let mut lines: Vec<String> = blob
        .as_bytes()
        .chunks(CHUNK)
        .map(|c| format!("AUTHENTICATE {}", String::from_utf8_lossy(c)))
        .collect();
    // A last chunk of exactly CHUNK bytes reads as "more to come" otherwise.
    if blob.len() % CHUNK == 0 {
        lines.push("AUTHENTICATE +".into());
    }
    lines
}

#[derive(Debug, PartialEq, Eq)]
pub enum Step {
    /// Not part of the login: the client should still see it.
    Forward,
    /// Login chatter the client never asked for.
    Swallow,
    SendPayload,
    Done(bool),
}

pub fn step(line: &str) -> Step {
    let line = match line.strip_prefix('@') {
        Some(tagged) => tagged.split_once(' ').map_or("", |(_, r)| r),
        None => line,
    };
    let rest = match line.strip_prefix(':') {
        Some(r) => r.split_once(' ').map_or("", |(_, r)| r),
        None => line,
    };
    let mut words = rest.split(' ');
    match words.next().unwrap_or("").to_ascii_uppercase().as_str() {
        "AUTHENTICATE" if words.next() == Some("+") => Step::SendPayload,
        "CAP" => match words.nth(1).map(str::to_ascii_uppercase).as_deref() {
            Some("ACK") => Step::Swallow,
            Some("NAK") => Step::Done(false),
            _ => Step::Forward,
        },
        "900" => Step::Swallow,
        "903" => Step::Done(true),
        "902" | "904" | "905" | "906" | "907" | "908" => Step::Done(false),
        _ => Step::Forward,
    }
}

/// Registers a plain IRC connection as `nick`, inside its account when there is a `token`.
pub async fn register<R, W>(
    reader: &mut R,
    writer: &mut W,
    nick: &str,
    realname: &str,
    token: Option<&str>,
) -> std::io::Result<()>
where
    R: AsyncBufRead + Unpin,
    W: AsyncWrite + Unpin,
{
    if token.is_some() {
        write_line(writer, "CAP REQ :sasl").await?;
    }
    write_line(writer, &format!("NICK {nick}")).await?;
    write_line(writer, &format!("USER {nick} 0 * :{realname}")).await?;
    let Some(token) = token else {
        return Ok(());
    };
    write_line(writer, &format!("AUTHENTICATE {MECHANISM}")).await?;
    match timeout(DEADLINE, answer(reader, writer, token)).await {
        Ok(Ok(true)) => info!(user = %nick, "logged into ergo account"),
        Ok(Err(e)) => return Err(e),
        other => {
            warn!(user = %nick, ?other, "ergo account login failed; joining on nick alone")
        }
    }
    write_line(writer, "CAP END").await
}

async fn answer<R, W>(reader: &mut R, writer: &mut W, token: &str) -> std::io::Result<bool>
where
    R: AsyncBufRead + Unpin,
    W: AsyncWrite + Unpin,
{
    let mut line = String::new();
    loop {
        line.clear();
        if reader.read_line(&mut line).await? == 0 {
            return Err(std::io::ErrorKind::UnexpectedEof.into());
        }
        match step(line.trim_end_matches(['\r', '\n'])) {
            Step::Forward | Step::Swallow => {}
            Step::SendPayload => {
                for chunk in payload_lines(token) {
                    write_line(writer, &chunk).await?;
                }
            }
            Step::Done(ok) => return Ok(ok),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::AsyncWriteExt;

    use jsonwebtoken::{decode, Algorithm, DecodingKey, Validation};

    #[test]
    fn the_token_names_the_account_and_lapses() {
        #[derive(serde::Deserialize)]
        struct Read {
            preferred_username: String,
            iat: u64,
            exp: u64,
        }
        let t = token("k", "fudster").unwrap();
        let read = decode::<Read>(
            &t,
            &DecodingKey::from_secret(b"k").unwrap(),
            &Validation::new(Algorithm::HS256),
        )
        .unwrap()
        .claims;
        assert_eq!(read.preferred_username, "fudster");
        assert_eq!(read.exp - read.iat, TOKEN_TTL_SECS);
    }

    #[test]
    fn the_payload_is_typed_jwt_and_chunked() {
        let lines = payload_lines("abc");
        assert_eq!(lines.len(), 1);
        let blob = lines[0].strip_prefix("AUTHENTICATE ").unwrap();
        assert_eq!(STANDARD.decode(blob).unwrap(), b"\0jwt\0abc");

        // 300 raw bytes encode to exactly 400.
        let exact = "x".repeat(300 - "\0jwt\0".len());
        let lines = payload_lines(&exact);
        assert_eq!(lines.len(), 2);
        assert_eq!(lines[1], "AUTHENTICATE +");

        let long = payload_lines(&"y".repeat(600));
        assert!(long.len() > 1 && long.iter().all(|l| l.len() <= CHUNK + 13));
    }

    #[test]
    fn steps_follow_ergo() {
        assert_eq!(step(":irc.kbve.com CAP * ACK sasl"), Step::Swallow);
        assert_eq!(step(":irc.kbve.com CAP * NAK :sasl"), Step::Done(false));
        assert_eq!(step(":irc.kbve.com AUTHENTICATE +"), Step::SendPayload);
        assert_eq!(
            step(":irc.kbve.com 900 * * fudster :You are now logged in as fudster"),
            Step::Swallow
        );
        assert_eq!(
            step(":irc.kbve.com 903 * :Authentication successful"),
            Step::Done(true)
        );
        assert_eq!(
            step(":irc.kbve.com 904 * :SASL authentication failed"),
            Step::Done(false)
        );
        assert_eq!(
            step(":irc.kbve.com NOTICE * :*** Looking up your hostname..."),
            Step::Forward
        );
    }

    /// What `register` sends to a server that answers the payload with `verdict`.
    async fn registering(token: Option<&str>, verdict: &str) -> Vec<String> {
        let (ours, theirs) = tokio::io::duplex(4096);
        let (r, mut w) = tokio::io::split(ours);
        let (sr, mut sw) = tokio::io::split(theirs);
        let verdict = verdict.to_string();
        let server = tokio::spawn(async move {
            let mut seen = Vec::new();
            let mut lines = tokio::io::BufReader::new(sr).lines();
            while let Some(line) = lines.next_line().await.unwrap() {
                if line.starts_with("AUTHENTICATE ") {
                    let reply = if line.ends_with(MECHANISM) {
                        ":ergo CAP * ACK sasl\r\n:ergo AUTHENTICATE +\r\n"
                    } else {
                        verdict.as_str()
                    };
                    sw.write_all(reply.as_bytes()).await.unwrap();
                }
                seen.push(line);
            }
            seen
        });
        let mut reader = tokio::io::BufReader::new(r);
        register(&mut reader, &mut w, "ann", "game", token)
            .await
            .unwrap();
        w.shutdown().await.unwrap();
        drop((reader, w));
        server.await.unwrap()
    }

    #[tokio::test]
    async fn a_game_session_logs_into_the_account_before_it_registers() {
        let sent = registering(Some("tok"), ":ergo 903 * :ok\r\n").await;
        assert_eq!(
            sent,
            [
                "CAP REQ :sasl",
                "NICK ann",
                "USER ann 0 * :game",
                "AUTHENTICATE IRCV3BEARER",
                payload_lines("tok")[0].as_str(),
                "CAP END",
            ]
        );
    }

    #[tokio::test]
    async fn a_refused_login_still_registers_on_the_nick() {
        let sent = registering(Some("tok"), ":ergo 904 * :no\r\n").await;
        assert_eq!(sent.last().unwrap(), "CAP END");
    }

    #[tokio::test]
    async fn no_token_registers_without_negotiation() {
        assert_eq!(
            registering(None, "").await,
            ["NICK ann", "USER ann 0 * :game"]
        );
    }
}
