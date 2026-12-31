use anyhow::Result;
use std::net::SocketAddr;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::{TcpListener, TcpStream};
use tracing::{info, warn};

use crate::auth::jwt;
use crate::gateway::{ergo, sasl, websocket};

/// Serve IRC passthrough on a TCP port
pub async fn serve() -> Result<()> {
    let port: u16 = std::env::var("IRC_PROXY_PORT")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(6667);
    let addr: SocketAddr = format!("0.0.0.0:{port}").parse()?;

    let listener = TcpListener::bind(addr).await?;
    info!("IRC proxy listening on {addr}");

    loop {
        let (stream, peer) = listener.accept().await?;
        tokio::spawn(async move {
            if let Err(e) = handle_irc_client(stream, peer).await {
                warn!(peer = %peer, "IRC client error: {e}");
            }
        });
    }
}

async fn handle_irc_client(client: TcpStream, peer: SocketAddr) -> Result<()> {
    info!(peer = %peer, "New IRC connection");

    let (reader, mut writer) = client.into_split();
    let mut buf_reader = BufReader::new(reader);
    let mut line = String::new();

    // Read the first line — expect PASS jwt:<token>
    buf_reader.read_line(&mut line).await?;
    let token = line
        .trim()
        .strip_prefix("PASS jwt:")
        .or_else(|| line.trim().strip_prefix("PASS "));

    let token = match token {
        Some(t) => t.to_string(),
        None => {
            writer
                .write_all(
                    b":irc-gateway NOTICE * :Authentication required. Send PASS jwt:<token>\r\n",
                )
                .await?;
            return Ok(());
        }
    };

    let claims = match jwt::validate_token(&token) {
        Ok(c) => c,
        Err(_) => {
            writer
                .write_all(b":irc-gateway NOTICE * :Invalid token\r\n")
                .await?;
            return Ok(());
        }
    };

    let username = match claims.irc_nick() {
        Some(n) => n,
        None => {
            writer
                .write_all(
                    format!(":irc-gateway NOTICE * :{}\r\n", websocket::NO_USERNAME_MSG).as_bytes(),
                )
                .await?;
            return Ok(());
        }
    };

    info!(peer = %peer, user = %username, "IRC client authenticated");

    // Connect to Ergo
    let (ergo_read, mut ergo_write) = ergo::connect_irc().await?.into_split();
    let mut ergo_read = BufReader::new(ergo_read);

    let token = sasl::key().and_then(|k| sasl::token(&k, &username));
    sasl::register(
        &mut ergo_read,
        &mut ergo_write,
        &username,
        &username,
        token.as_deref(),
    )
    .await?;

    loop {
        line.clear();
        if ergo_read.read_line(&mut line).await? == 0 {
            return Ok(());
        }
        if ergo::nick_in_use(&line) {
            warn!(peer = %peer, user = %username, "account nick is held; closing");
            let notice = format!(":irc-gateway NOTICE * :{}\r\n", ergo::NAME_HELD_MSG);
            writer.write_all(notice.as_bytes()).await?;
            tokio::time::sleep(ergo::NAME_HELD_PAUSE).await;
            return Ok(());
        }
        writer.write_all(line.as_bytes()).await?;
        if ergo::command(&line) == "001" {
            break;
        }
    }

    let mut client_read = buf_reader;
    let c2e = tokio::io::copy(&mut client_read, &mut ergo_write);
    let e2c = tokio::io::copy(&mut ergo_read, &mut writer);

    tokio::select! {
        _ = c2e => {},
        _ = e2c => {},
    }

    info!(peer = %peer, user = %username, "IRC session ended");
    Ok(())
}
