//! Signed outbound webhooks for every KBVE service.
//!
//! The address guard is ballot's (services/ballot/src/hook.rs), lifted here so
//! the events deliverer and ballot share one: https only, no credentials in
//! the URL, every resolved address public, the connection pinned to the
//! address checked, no redirects. The signature is the scheme
//! services/workflows verifies on inbound hooks, so one snippet checks both:
//! `x-kbve-signature: sha256=hex(HMAC_SHA256(secret, "{timestamp}.{body}"))`
//! beside `x-kbve-timestamp`, the unix seconds it was signed at.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::time::Duration;

use hmac::{Hmac, KeyInit, Mac};
use sha2::Sha256;

pub const TIMEOUT: Duration = Duration::from_secs(5);
/// How far a receiver should let a timestamp drift, either way.
pub const SKEW_SECS: i64 = 300;

/// `sha256=<hex>` over `"{timestamp}.{body}"`.
pub fn sign(secret: &[u8], timestamp: i64, body: &[u8]) -> String {
    let mut mac = Hmac::<Sha256>::new_from_slice(secret).expect("hmac takes any key length");
    mac.update(timestamp.to_string().as_bytes());
    mac.update(b".");
    mac.update(body);
    format!("sha256={}", hex::encode(mac.finalize().into_bytes()))
}

/// Constant-time check of a signature made by [`sign`], within [`SKEW_SECS`].
pub fn verify(secret: &[u8], timestamp: i64, body: &[u8], signature: &str, now: i64) -> bool {
    if now.abs_diff(timestamp) > SKEW_SECS as u64 {
        return false;
    }
    let Some(hex_sig) = signature.strip_prefix("sha256=") else {
        return false;
    };
    let Ok(sig) = hex::decode(hex_sig) else {
        return false;
    };
    let mut mac = Hmac::<Sha256>::new_from_slice(secret).expect("hmac takes any key length");
    mac.update(timestamp.to_string().as_bytes());
    mac.update(b".");
    mac.update(body);
    mac.verify_slice(&sig).is_ok()
}

/// One delivery: who it is for and what it says.
pub struct Delivery<'a> {
    pub url: &'a str,
    pub secret: &'a [u8],
    pub event_type: &'a str,
    pub delivery_id: &'a str,
    pub body: &'a [u8],
}

/// POSTs a signed delivery to a public https address and returns the status.
/// The response body is never read. An error is stored with the delivery, so it
/// never names the address, which may hold a secret.
pub async fn post(d: &Delivery<'_>, now: i64) -> Result<u16, String> {
    let url = target(d.url)?;
    let addr = pinned(&url).await?;
    send(&url, addr, d, now).await
}

async fn send(
    url: &reqwest::Url,
    addr: SocketAddr,
    d: &Delivery<'_>,
    now: i64,
) -> Result<u16, String> {
    let host = url.host_str().ok_or("no host")?.to_string();
    let client = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(TIMEOUT)
        .resolve(&host, addr)
        .build()
        .map_err(|e| format!("webhook client: {}", e.without_url()))?;
    let response = client
        .post(url.clone())
        .header("content-type", "application/json")
        .header("user-agent", "kbve-webhooks/1")
        .header("x-kbve-event", d.event_type)
        .header("x-kbve-delivery", d.delivery_id)
        .header("x-kbve-timestamp", now.to_string())
        .header("x-kbve-signature", sign(d.secret, now, d.body))
        .body(d.body.to_vec())
        .send()
        .await
        .map_err(|e| format!("webhook send: {}", e.without_url()))?;
    Ok(response.status().as_u16())
}

/// https and a host, nothing else: a webhook carries a signature.
pub fn target(url: &str) -> Result<reqwest::Url, String> {
    let url = crate::supabase::ensure_https(url)?;
    if url.host_str().is_none_or(str::is_empty) {
        return Err("no host".into());
    }
    if !url.username().is_empty() || url.password().is_some() {
        return Err("credentials in the URL".into());
    }
    Ok(url)
}

/// Every address the host resolves to must be public, and the one checked
/// is the one connected to, so a second lookup cannot answer differently.
pub async fn pinned(url: &reqwest::Url) -> Result<SocketAddr, String> {
    let port = url.port_or_known_default().unwrap_or(443);
    let host = url.host_str().ok_or("no host")?;
    let literal = host.trim_start_matches('[').trim_end_matches(']');
    let addrs: Vec<SocketAddr> = match literal.parse::<IpAddr>() {
        Ok(ip) => vec![SocketAddr::new(ip, port)],
        Err(_) => tokio::net::lookup_host((host, port))
            .await
            .map_err(|e| format!("resolve: {e}"))?
            .collect(),
    };
    if addrs.iter().any(|a| !is_global(a.ip())) {
        return Err("not a public address".into());
    }
    addrs
        .into_iter()
        .next()
        .ok_or_else(|| "resolved to nothing".into())
}

pub fn is_global(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => is_global_v4(v4),
        IpAddr::V6(v6) => is_global_v6(v6),
    }
}

fn in_v4(ip: Ipv4Addr, net: [u8; 4], bits: u32) -> bool {
    let mask = u32::MAX.checked_shl(32 - bits).unwrap_or(0);
    u32::from(ip) & mask == u32::from(Ipv4Addr::from(net)) & mask
}

fn is_global_v4(ip: Ipv4Addr) -> bool {
    const BLOCKED: [([u8; 4], u32); 15] = [
        ([0, 0, 0, 0], 8),
        ([10, 0, 0, 0], 8),
        ([100, 64, 0, 0], 10),
        ([127, 0, 0, 0], 8),
        ([169, 254, 0, 0], 16),
        ([172, 16, 0, 0], 12),
        ([192, 0, 0, 0], 24),
        ([192, 0, 2, 0], 24),
        ([192, 88, 99, 0], 24),
        ([192, 168, 0, 0], 16),
        ([198, 18, 0, 0], 15),
        ([198, 51, 100, 0], 24),
        ([203, 0, 113, 0], 24),
        ([224, 0, 0, 0], 4),
        ([240, 0, 0, 0], 4),
    ];
    !BLOCKED.iter().any(|(net, bits)| in_v4(ip, *net, *bits))
}

fn in_v6(ip: Ipv6Addr, net: Ipv6Addr, bits: u32) -> bool {
    let mask = u128::MAX.checked_shl(128 - bits).unwrap_or(0);
    u128::from(ip) & mask == u128::from(net) & mask
}

/// Only global unicast (2000::/3) passes, less the parts of it that are
/// documentation or tunnel an IPv4 address that may itself be private.
fn is_global_v6(ip: Ipv6Addr) -> bool {
    if let Some(v4) = ip.to_ipv4_mapped() {
        return is_global_v4(v4);
    }
    let net = |s: &str| s.parse::<Ipv6Addr>().unwrap_or(Ipv6Addr::UNSPECIFIED);
    in_v6(ip, net("2000::"), 3)
        && !in_v6(ip, net("2001::"), 23)
        && !in_v6(ip, net("2001:db8::"), 32)
        && !in_v6(ip, net("2002::"), 16)
        && !in_v6(ip, net("3fff::"), 20)
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{Router, http::HeaderMap, routing::post as route_post};
    use std::sync::{Arc, Mutex};

    fn ip(s: &str) -> IpAddr {
        s.parse().unwrap()
    }

    #[test]
    fn private_and_special_addresses_are_not_global() {
        for s in [
            "127.0.0.1",
            "10.1.2.3",
            "172.16.0.1",
            "192.168.1.1",
            "169.254.169.254",
            "100.64.0.1",
            "0.0.0.0",
            "224.0.0.1",
            "255.255.255.255",
            "192.0.2.1",
            "198.18.0.1",
            "::1",
            "::",
            "fc00::1",
            "fd12:3456::1",
            "fe80::1",
            "ff02::1",
            "2001:db8::1",
            "2002:7f00:1::",
            "::ffff:127.0.0.1",
            "::ffff:10.0.0.1",
            "64:ff9b::a00:1",
        ] {
            assert!(!is_global(ip(s)), "{s}");
        }
    }

    #[test]
    fn public_addresses_are_global() {
        for s in [
            "1.1.1.1",
            "8.8.8.8",
            "162.159.135.232",
            "2606:4700::6810:84e5",
            "::ffff:8.8.8.8",
        ] {
            assert!(is_global(ip(s)), "{s}");
        }
    }

    #[tokio::test]
    async fn a_hook_to_a_private_address_is_refused() {
        for url in [
            "https://127.0.0.1/hook",
            "https://10.0.0.5/hook",
            "https://[::1]/hook",
            "https://169.254.169.254/latest/meta-data",
            "https://localhost/hook",
        ] {
            let parsed = target(url).unwrap();
            assert!(pinned(&parsed).await.is_err(), "{url}");
        }
    }

    #[test]
    fn timestamp_checks_cover_the_full_integer_range() {
        for timestamp in [i64::MIN, i64::MAX] {
            let signature = sign(b"fixture", timestamp, b"{}");
            assert!(!verify(b"fixture", timestamp, b"{}", &signature, 0));
        }
        let signature = sign(b"fixture", 0, b"{}");
        for now in [-SKEW_SECS, SKEW_SECS] {
            assert!(verify(b"fixture", 0, b"{}", &signature, now));
        }
    }

    #[test]
    fn a_signature_verifies_only_with_its_secret_body_and_time() {
        let sig = sign(b"whsec_x", 1_800_000_000, b"{\"a\":1}");
        assert!(sig.starts_with("sha256=") && sig.len() == 7 + 64);
        // The same vector the receiver snippets in the herbmail agent guide produce.
        assert_eq!(
            sig,
            "sha256=f20d18d08da09ed70c7d90a4cc6242e6c8fd59c4145ce0c03a09fb20e01ef470"
        );
        assert!(verify(
            b"whsec_x",
            1_800_000_000,
            b"{\"a\":1}",
            &sig,
            1_800_000_100
        ));
        assert!(!verify(
            b"whsec_y",
            1_800_000_000,
            b"{\"a\":1}",
            &sig,
            1_800_000_100
        ));
        assert!(!verify(
            b"whsec_x",
            1_800_000_000,
            b"{\"a\":2}",
            &sig,
            1_800_000_100
        ));
        assert!(!verify(
            b"whsec_x",
            1_800_000_000,
            b"{\"a\":1}",
            &sig,
            1_800_000_000 + SKEW_SECS + 1
        ));
        assert!(!verify(
            b"whsec_x",
            1_800_000_000,
            b"{\"a\":1}",
            "sha256=zz",
            1_800_000_000
        ));
    }

    #[tokio::test]
    async fn a_delivery_to_a_private_address_is_refused_before_any_request() {
        let d = Delivery {
            url: "https://127.0.0.1:9/hook",
            secret: b"s",
            event_type: "ping",
            delivery_id: "d1",
            body: b"{}",
        };
        assert!(
            post(&d, 0)
                .await
                .unwrap_err()
                .contains("not a public address")
        );
        let d = Delivery {
            url: "http://example.com/hook",
            ..d
        };
        assert!(post(&d, 0).await.is_err());
    }

    #[tokio::test]
    async fn an_error_does_not_carry_the_address() {
        const FAKE_TOKEN: &str = "not-a-real-token";
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        // Accepts and hangs up, so the request fails after it connects.
        tokio::spawn(async move { while listener.accept().await.is_ok() {} });

        let address = format!("http://receiver.test:{}/{FAKE_TOKEN}", addr.port());
        let delivery = |url| Delivery {
            url,
            secret: b"s",
            event_type: "ping",
            delivery_id: "d1",
            body: b"{}",
        };
        let sent = send(
            &reqwest::Url::parse(&address).unwrap(),
            addr,
            &delivery(&address),
            0,
        )
        .await
        .unwrap_err();
        assert!(sent.starts_with("webhook send: "), "{sent}");

        let mut errors = vec![sent];
        for url in [
            address.as_str(),
            "https://receiver.invalid/not-a-real-token",
            "https://127.0.0.1/not-a-real-token",
            "https://user:not-a-real-token@receiver.test/",
            "https://receiver.test:bad/not-a-real-token",
        ] {
            errors.push(post(&delivery(url), 0).await.unwrap_err());
        }
        for error in errors {
            for part in [FAKE_TOKEN, "receiver", "127.0.0.1"] {
                assert!(!error.contains(part), "{error}");
            }
        }
    }

    #[tokio::test]
    async fn a_delivery_carries_headers_a_receiver_can_verify() {
        type Seen = Arc<Mutex<Option<(HeaderMap, Vec<u8>)>>>;
        let seen: Seen = Arc::default();
        let keep = seen.clone();
        let app = Router::new().route(
            "/hook",
            route_post(move |headers: HeaderMap, body: axum::body::Bytes| {
                let keep = keep.clone();
                async move {
                    *keep.lock().unwrap() = Some((headers, body.to_vec()));
                    axum::http::StatusCode::NO_CONTENT
                }
            }),
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });

        // http to a pinned loopback address: the guard is tested above, this is the wire.
        let url =
            reqwest::Url::parse(&format!("http://receiver.test:{}/hook", addr.port())).unwrap();
        let d = Delivery {
            url: "unused",
            secret: b"whsec_t",
            event_type: "mail.message.received",
            delivery_id: "dl-1",
            body: br#"{"x":1}"#,
        };
        assert_eq!(send(&url, addr, &d, 1_800_000_000).await.unwrap(), 204);

        let (headers, body) = seen.lock().unwrap().take().unwrap();
        let h = |k: &str| headers.get(k).unwrap().to_str().unwrap().to_string();
        assert_eq!(h("x-kbve-event"), "mail.message.received");
        assert_eq!(h("x-kbve-delivery"), "dl-1");
        let ts: i64 = h("x-kbve-timestamp").parse().unwrap();
        assert!(verify(b"whsec_t", ts, &body, &h("x-kbve-signature"), ts));
    }
}
