//! The Vibeshine host's health for Prometheus: whether it can be played on,
//! and whether it offers HEVC, which its tokenless serverinfo says.

use std::fmt::Write;
use std::time::Duration;

use axum::http::header;
use tokio::sync::watch;
use tracing::{info, warn};

use crate::health::TIMEOUT;

/// GameStream's `ServerCodecModeSupport` bit.
const HEVC: u64 = 0x100;

pub type Hevc = watch::Receiver<Option<bool>>;

/// `None` while the host does not say. Ends when every receiver is dropped.
pub fn watch_hevc(client: reqwest::Client, url: String, every: Duration) -> Hevc {
    let (tx, rx) = watch::channel(None);
    tokio::spawn(async move {
        loop {
            let hevc = ask(&client, &url).await;
            let was = tx.send_replace(hevc);
            if was != hevc {
                match hevc {
                    Some(true) => info!("vibeshine host offers HEVC"),
                    Some(false) => warn!("vibeshine host has lost HEVC"),
                    None => warn!("vibeshine host no longer says its codecs"),
                }
            }
            tokio::select! {
                () = tokio::time::sleep(every) => {}
                () = tx.closed() => return,
            }
        }
    });
    rx
}

async fn ask(client: &reqwest::Client, url: &str) -> Option<bool> {
    let resp = client
        .get(url)
        .timeout(TIMEOUT)
        .header(header::CONNECTION, "close")
        .send()
        .await
        .ok()?;
    offers_hevc(&resp.error_for_status().ok()?.text().await.ok()?)
}

fn offers_hevc(serverinfo: &str) -> Option<bool> {
    let (_, rest) = serverinfo.split_once("<ServerCodecModeSupport>")?;
    let (bits, _) = rest.split_once('<')?;
    Some(bits.trim().parse::<u64>().ok()? & HEVC != 0)
}

/// A gauge nobody has an answer for is left out, not written as 0.
pub fn render(up: Option<bool>, hevc: Option<bool>) -> String {
    let mut out = String::new();
    for (name, help, value) in [
        (
            "vibeshine_up",
            "1 while a stream can be opened on the Vibeshine host.",
            up,
        ),
        (
            "vibeshine_hevc",
            "1 while the Vibeshine host offers HEVC; absent while it does not say.",
            hevc,
        ),
    ] {
        if let Some(v) = value {
            let v = u8::from(v);
            let _ = write!(
                out,
                "# HELP {name} {help}\n# TYPE {name} gauge\n{name} {v}\n"
            );
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use axum::{Router, http::StatusCode, routing::get};

    use super::*;

    fn info(codecs: &str) -> String {
        format!(
            "<?xml version=\"1.0\"?><root status_code=\"200\"><MaxLumaPixelsHEVC>1869449984</MaxLumaPixelsHEVC><ServerCodecModeSupport>{codecs}</ServerCodecModeSupport></root>"
        )
    }

    #[test]
    fn hevc_is_read_from_its_bit() {
        // What the gmktec answered on 2026-12-24 with every encoder found.
        assert_eq!(offers_hevc(&info("126026497")), Some(true));
        assert_eq!(offers_hevc(&info("256")), Some(true));
        // H.264 alone, and H.264 with AV1.
        assert_eq!(offers_hevc(&info("1")), Some(false));
        assert_eq!(offers_hevc(&info("65537")), Some(false));
        for unsaid in ["", "<html>", &info(""), &info("many")] {
            assert_eq!(offers_hevc(unsaid), None, "{unsaid}");
        }
    }

    #[test]
    fn an_unknown_is_left_out() {
        assert_eq!(render(None, None), "");
        let down = render(Some(false), None);
        assert!(down.contains("\nvibeshine_up 0\n") && !down.contains("vibeshine_hevc"));
        let both = render(Some(true), Some(false));
        assert!(both.contains("\nvibeshine_up 1\n") && both.ends_with("\nvibeshine_hevc 0\n"));
    }

    #[tokio::test]
    async fn hevc_is_followed_as_the_host_changes() {
        let said = Arc::new(Mutex::new((StatusCode::OK, info("257"))));
        let app = Router::new().route(
            "/serverinfo",
            get({
                let said = said.clone();
                move || async move { said.lock().unwrap().clone() }
            }),
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}/serverinfo", listener.local_addr().unwrap());
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });

        let client = crate::vibeshine_client(None, TIMEOUT).unwrap();
        let mut hevc = watch_hevc(client, url, Duration::from_millis(20));
        for (status, codecs, want) in [
            (StatusCode::OK, "257", Some(true)),
            (StatusCode::OK, "1", Some(false)),
            (StatusCode::SERVICE_UNAVAILABLE, "257", None),
            (StatusCode::OK, "257", Some(true)),
        ] {
            *said.lock().unwrap() = (status, info(codecs));
            tokio::time::timeout(Duration::from_secs(10), hevc.wait_for(|h| *h == want))
                .await
                .expect("the change was seen")
                .unwrap();
        }
    }
}
