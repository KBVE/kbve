//! Gives a game-stream host's LAN candidates a public twin, so a player off the
//! host's network can connect straight to it. Any WebRTC client gets them.

use std::net::{IpAddr, Ipv4Addr};

use axum::body::{Body, Bytes};
use futures_util::{StreamExt, stream};
use serde_json::Value;
use tracing::warn;

/// Where players outside the host's network find it: an IPv4 or a DNS name,
/// looked up on each session so a changed home address is followed.
pub struct Reach {
    host: Option<String>,
}

impl Reach {
    pub fn new(host: Option<String>) -> Self {
        Self {
            host: host.map(|h| h.trim().to_string()).filter(|h| !h.is_empty()),
        }
    }

    pub async fn public_ips(&self) -> Vec<Ipv4Addr> {
        let Some(host) = &self.host else {
            return Vec::new();
        };
        let mut ips: Vec<Ipv4Addr> = match host.parse::<IpAddr>() {
            Ok(IpAddr::V4(ip)) => vec![ip],
            Ok(IpAddr::V6(_)) => Vec::new(),
            Err(_) => match tokio::net::lookup_host((host.as_str(), 0)).await {
                Ok(addrs) => addrs
                    .filter_map(|a| match a.ip() {
                        IpAddr::V4(ip) => Some(ip),
                        IpAddr::V6(_) => None,
                    })
                    .collect(),
                Err(e) => {
                    warn!(host, error = %e, "public host lookup failed");
                    Vec::new()
                }
            },
        };
        ips.retain(|ip| is_public(*ip));
        ips.sort();
        ips.dedup();
        ips
    }
}

pub fn is_public(ip: Ipv4Addr) -> bool {
    let [a, b, ..] = ip.octets();
    !(ip.is_private()
        || ip.is_loopback()
        || ip.is_link_local()
        || ip.is_unspecified()
        || ip.is_broadcast()
        || ip.is_multicast()
        || (a == 100 && (64..128).contains(&b)))
}

/// The home LAN, not the WireGuard range: players never go over wg.
fn is_lan(ip: Ipv4Addr) -> bool {
    let [a, b, ..] = ip.octets();
    ip.is_private() && !(a == 10 && b == 10)
}

/// The same port at the public address, since the home router keeps ports.
pub fn twin(line: &str, ip: Ipv4Addr, n: usize) -> Option<String> {
    let (prefix, body) = match line.strip_prefix("a=") {
        Some(rest) => ("a=", rest),
        None => ("", line),
    };
    let f: Vec<&str> = body.split_whitespace().collect();
    if f.len() < 8 || !f[0].starts_with("candidate:") {
        return None;
    }
    let lan: Ipv4Addr = f[4].parse().ok()?;
    if !f[2].eq_ignore_ascii_case("udp") || f[7] != "host" || !is_lan(lan) {
        return None;
    }
    let priority = (100u32 << 24) + (f[3].parse::<u32>().ok()? & 0x00ff_ffff);
    Some(format!(
        "{prefix}{}9{n} {} udp {priority} {ip} {port} typ srflx raddr {lan} rport {port}",
        f[0],
        f[1],
        port = f[5],
    ))
}

fn twins(line: &str, ips: &[Ipv4Addr]) -> Vec<String> {
    ips.iter()
        .enumerate()
        .filter_map(|(n, ip)| twin(line, *ip, n))
        .collect()
}

pub fn add_to_sdp(sdp: &str, ips: &[Ipv4Addr]) -> String {
    let mut out = String::with_capacity(sdp.len());
    for line in sdp.split_inclusive('\n') {
        out.push_str(line);
        let eol = if line.ends_with("\r\n") { "\r\n" } else { "\n" };
        for t in twins(line.trim_end(), ips) {
            out.push_str(&t);
            out.push_str(eol);
        }
    }
    out
}

/// A JSON reply carrying an `sdp` field, as the offer and answer calls return.
pub fn add_to_json(body: &[u8], ips: &[Ipv4Addr]) -> Option<Vec<u8>> {
    let mut v: Value = serde_json::from_slice(body).ok()?;
    let sdp = v.get("sdp")?.as_str()?;
    let more = add_to_sdp(sdp, ips);
    if more.len() == sdp.len() {
        return None;
    }
    v["sdp"] = Value::String(more);
    serde_json::to_vec(&v).ok()
}

/// One SSE event, followed by an id-less candidate event per twin so the
/// client's resume cursor is untouched.
pub fn add_to_event(event: &str, ips: &[Ipv4Addr]) -> String {
    let mut kind = "message";
    let mut data = String::new();
    for line in event.lines() {
        if let Some(v) = line.strip_prefix("event:") {
            kind = v.trim();
        } else if let Some(v) = line.strip_prefix("data:") {
            data.push_str(v.trim());
        }
    }
    let mut out = format!("{event}\n\n");
    if kind != "candidate" {
        return out;
    }
    let Ok(v) = serde_json::from_str::<Value>(&data) else {
        return out;
    };
    let Some(line) = v.get("candidate").and_then(Value::as_str) else {
        return out;
    };
    for t in twins(line, ips) {
        let mut c = v.clone();
        c["candidate"] = Value::String(t);
        out.push_str(&format!("event: candidate\ndata: {c}\n\n"));
    }
    out
}

pub fn sse(body: Body, ips: Vec<Ipv4Addr>) -> Body {
    let state = (body.into_data_stream(), String::new(), ips, false);
    Body::from_stream(stream::unfold(
        state,
        |(mut s, mut buf, ips, done)| async move {
            if done {
                return None;
            }
            loop {
                if let Some(i) = buf.find("\n\n") {
                    let event: String = buf.drain(..i + 2).collect();
                    let out = add_to_event(event.trim_end_matches('\n'), &ips);
                    return Some((Ok::<_, axum::Error>(Bytes::from(out)), (s, buf, ips, false)));
                }
                match s.next().await {
                    Some(Ok(chunk)) => {
                        buf.push_str(&String::from_utf8_lossy(&chunk).replace("\r\n", "\n"))
                    }
                    Some(Err(e)) => return Some((Err(e), (s, buf, ips, true))),
                    None if buf.is_empty() => return None,
                    None => {
                        let rest = std::mem::take(&mut buf);
                        return Some((Ok(Bytes::from(rest)), (s, buf, ips, true)));
                    }
                }
            }
        },
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    const PUB: Ipv4Addr = Ipv4Addr::new(203, 0, 113, 7);
    const HOST: &str = "candidate:1 1 udp 2122260223 192.168.1.50 55583 typ host generation 0";

    #[test]
    fn a_lan_udp_host_gets_a_public_twin_on_the_same_port() {
        assert_eq!(
            twin(HOST, PUB, 0).as_deref(),
            Some(
                "candidate:190 1 udp 1686052607 203.0.113.7 55583 typ srflx raddr 192.168.1.50 rport 55583"
            )
        );
        assert!(
            twin(&format!("a={HOST}"), PUB, 1)
                .unwrap()
                .starts_with("a=candidate:191 ")
        );
    }

    #[test]
    fn wireguard_tcp_and_non_host_candidates_get_none() {
        for line in [
            "candidate:1 1 udp 2122260223 10.10.0.5 55583 typ host",
            "candidate:1 1 tcp 2122260223 192.168.1.50 9 typ host tcptype active",
            "candidate:1 1 udp 1686052607 203.0.113.9 55583 typ srflx raddr 192.168.1.50 rport 55583",
            "candidate:1 1 udp 2122260223 8.8.8.8 55583 typ host",
            "a=end-of-candidates",
        ] {
            assert_eq!(twin(line, PUB, 0), None, "{line}");
        }
    }

    #[test]
    fn only_public_addresses_count() {
        for ip in [
            "192.168.1.1",
            "10.10.0.5",
            "100.64.0.1",
            "127.0.0.1",
            "169.254.1.1",
            "0.0.0.0",
        ] {
            assert!(!is_public(ip.parse().unwrap()), "{ip}");
        }
        assert!(is_public("108.55.229.12".parse().unwrap()));
    }

    #[tokio::test]
    async fn reach_takes_an_ip_and_drops_private_or_unset() {
        assert_eq!(
            Reach::new(Some(" 108.55.229.12 ".into()))
                .public_ips()
                .await,
            vec![Ipv4Addr::new(108, 55, 229, 12)]
        );
        assert!(
            Reach::new(Some("192.168.1.50".into()))
                .public_ips()
                .await
                .is_empty()
        );
        assert!(
            Reach::new(Some(String::new()))
                .public_ips()
                .await
                .is_empty()
        );
        assert!(Reach::new(None).public_ips().await.is_empty());
        assert!(
            Reach::new(Some("localhost".into()))
                .public_ips()
                .await
                .is_empty()
        );
    }

    #[test]
    fn sdp_keeps_every_line_and_adds_twins_after_their_host() {
        let sdp = format!("v=0\r\na={HOST}\r\na=end-of-candidates\r\n");
        let out = add_to_sdp(&sdp, &[PUB]);
        let lines: Vec<&str> = out.split("\r\n").collect();
        assert_eq!(lines[0], "v=0");
        assert_eq!(lines[1], format!("a={HOST}"));
        assert!(
            lines[2].starts_with("a=candidate:190 1 udp ")
                && lines[2].contains(" 203.0.113.7 55583 typ srflx")
        );
        assert_eq!(lines[3], "a=end-of-candidates");
        assert_eq!(add_to_sdp(&sdp, &[]), sdp);
    }

    #[test]
    fn json_without_a_twin_is_left_alone() {
        let body =
            serde_json::json!({"type": "answer", "sdp": format!("a={HOST}\r\n")}).to_string();
        let out: Value =
            serde_json::from_slice(&add_to_json(body.as_bytes(), &[PUB]).unwrap()).unwrap();
        assert_eq!(out["type"], "answer");
        assert!(out["sdp"].as_str().unwrap().contains("203.0.113.7"));
        assert_eq!(add_to_json(br#"{"sdp":"v=0\r\n"}"#, &[PUB]), None);
        assert_eq!(add_to_json(b"{}", &[PUB]), None);
        assert_eq!(add_to_json(b"not json", &[PUB]), None);
    }

    #[test]
    fn an_sse_candidate_is_followed_by_its_twin_without_an_id() {
        let data = serde_json::json!({"candidate": HOST, "sdpMid": "0", "sdpMLineIndex": 0});
        let out = add_to_event(&format!("id: 4\nevent: candidate\ndata: {data}"), &[PUB]);
        let events: Vec<&str> = out.split("\n\n").filter(|e| !e.is_empty()).collect();
        assert_eq!(events.len(), 2);
        assert!(events[0].starts_with("id: 4\n"));
        assert!(!events[1].contains("id:"));
        let twin: Value = serde_json::from_str(events[1].split("data: ").nth(1).unwrap()).unwrap();
        assert_eq!(twin["sdpMid"], "0");
        assert!(
            twin["candidate"]
                .as_str()
                .unwrap()
                .contains("203.0.113.7 55583 typ srflx")
        );
        assert_eq!(
            add_to_event("event: done\ndata: {}", &[PUB]),
            "event: done\ndata: {}\n\n"
        );
        assert_eq!(add_to_event(": keepalive", &[PUB]), ": keepalive\n\n");
    }

    #[tokio::test]
    async fn sse_rejoins_events_split_across_chunks() {
        use http_body_util::BodyExt;
        let data = serde_json::json!({"candidate": HOST}).to_string();
        let whole = format!("id: 1\nevent: candidate\ndata: {data}\n\n: ping\n\n");
        let (a, b) = whole.split_at(20);
        let chunks = vec![
            Ok::<_, std::io::Error>(Bytes::from(a.to_string())),
            Ok(Bytes::from(b.to_string())),
        ];
        let body = sse(Body::from_stream(stream::iter(chunks)), vec![PUB]);
        let out = String::from_utf8(body.collect().await.unwrap().to_bytes().to_vec()).unwrap();
        assert!(out.starts_with(&format!(
            "id: 1\nevent: candidate\ndata: {data}\n\nevent: candidate\n"
        )));
        assert!(out.ends_with(": ping\n\n"));
    }
}
