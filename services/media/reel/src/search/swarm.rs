//! Seeders and leechers, from trackers' scrape answers. A tracker is one
//! implementation of [`Counter`] in [`counters`]. Trackers share peers, so a
//! torrent keeps the largest count any one gave, never their sum.

use crate::vpn::http_client;
use std::collections::HashMap;
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use std::time::Duration;
use tokio::net::UdpSocket;

/// BEP 15 allows about 74 hashes in one scrape packet.
const UDP_BATCH: usize = 70;
/// What a URL holds comfortably.
const HTTP_BATCH: usize = 50;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Peers {
    pub seeders: u32,
    pub leechers: u32,
}

impl Peers {
    pub fn most(self, other: Self) -> Self {
        Self {
            seeders: self.seeders.max(other.seeders),
            leechers: self.leechers.max(other.leechers),
        }
    }
}

/// By lowercase hex info hash; a hash the tracker has no record of is left out.
pub type Counts = HashMap<String, Peers>;
pub type Counting<'a> = Pin<Box<dyn Future<Output = Result<Counts, String>> + Send + 'a>>;

pub trait Counter: Send + Sync {
    /// Short, unique and stable.
    fn id(&self) -> &'static str;
    fn count<'a>(&'a self, hashes: &'a [String]) -> Counting<'a>;
}

/// Adding a tracker is a line here.
pub fn counters() -> Vec<Arc<dyn Counter>> {
    vec![
        Arc::new(Udp::new("tracker.opentrackr.org:1337")),
        Arc::new(Udp::new("open.demonii.com:1337")),
        Arc::new(Udp::new("tracker.torrent.eu.org:451")),
        Arc::new(Udp::new("open.stealth.si:80")),
        // Where the Internet Archive's own torrents announce.
        Arc::new(Http::new("http://bt1.archive.org:6969/scrape")),
    ]
}

fn raw(hash: &str) -> Option<[u8; 20]> {
    let mut out = [0u8; 20];
    if hash.len() != 40 {
        return None;
    }
    for (i, b) in out.iter_mut().enumerate() {
        *b = u8::from_str_radix(hash.get(i * 2..i * 2 + 2)?, 16).ok()?;
    }
    Some(out)
}

fn hex(raw: &[u8]) -> String {
    raw.iter().map(|b| format!("{b:02x}")).collect()
}

pub struct Udp {
    host: &'static str,
}

impl Udp {
    pub fn new(host: &'static str) -> Self {
        Self { host }
    }

    async fn ask(&self, hashes: &[String]) -> Result<Counts, String> {
        let addr = tokio::net::lookup_host(self.host)
            .await
            .map_err(|e| e.to_string())?
            .find(|a| a.is_ipv4())
            .ok_or("no IPv4 address")?;
        let sock = UdpSocket::bind("0.0.0.0:0")
            .await
            .map_err(|e| e.to_string())?;
        sock.connect(addr).await.map_err(|e| e.to_string())?;
        let mut buf = vec![0u8; 8 + 12 * UDP_BATCH];

        let tx = txid();
        let mut hello = Vec::with_capacity(16);
        hello.extend_from_slice(&0x0417_2710_1980u64.to_be_bytes());
        hello.extend_from_slice(&0u32.to_be_bytes());
        hello.extend_from_slice(&tx.to_be_bytes());
        sock.send(&hello).await.map_err(|e| e.to_string())?;
        let n = sock.recv(&mut buf).await.map_err(|e| e.to_string())?;
        let conn = reply(&buf[..n], 0, tx)?;
        let conn: [u8; 8] = conn
            .get(..8)
            .and_then(|c| c.try_into().ok())
            .ok_or("short connect reply")?;

        let mut counts = Counts::new();
        let wanted: Vec<(&String, [u8; 20])> =
            hashes.iter().filter_map(|h| Some((h, raw(h)?))).collect();
        for batch in wanted.chunks(UDP_BATCH) {
            let tx = txid();
            let mut ask = Vec::with_capacity(16 + 20 * batch.len());
            ask.extend_from_slice(&conn);
            ask.extend_from_slice(&2u32.to_be_bytes());
            ask.extend_from_slice(&tx.to_be_bytes());
            for (_, r) in batch {
                ask.extend_from_slice(r);
            }
            sock.send(&ask).await.map_err(|e| e.to_string())?;
            let n = sock.recv(&mut buf).await.map_err(|e| e.to_string())?;
            counts.extend(scraped(
                reply(&buf[..n], 2, tx)?,
                batch.iter().map(|(h, _)| *h),
            ));
        }
        Ok(counts)
    }
}

fn txid() -> u32 {
    use std::hash::{BuildHasher, Hasher};
    let mut h = std::collections::hash_map::RandomState::new().build_hasher();
    h.write_u128(
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos(),
    );
    h.finish() as u32
}

/// The body of a tracker's reply to `action`, or what it said went wrong.
fn reply(p: &[u8], action: u32, tx: u32) -> Result<&[u8], String> {
    let word = |i: usize| {
        p.get(i..i + 4)
            .map(|b| u32::from_be_bytes(b.try_into().unwrap()))
    };
    let (Some(got), Some(back)) = (word(0), word(4)) else {
        return Err("short reply".into());
    };
    if back != tx {
        return Err("reply to another question".into());
    }
    match got {
        3 => Err(String::from_utf8_lossy(&p[8..]).into_owned()),
        a if a == action => Ok(&p[8..]),
        a => Err(format!("action {a} for {action}")),
    }
}

/// Seeders, completed, leechers per hash, in the order asked. A tracker answers
/// zeros for what it has never seen, so zeros say nothing and are left out.
fn scraped<'a>(body: &[u8], asked: impl Iterator<Item = &'a String>) -> Counts {
    asked
        .zip(body.as_chunks::<12>().0)
        .filter_map(|(h, c)| {
            let n = |i: usize| u32::from_be_bytes(c[i..i + 4].try_into().unwrap());
            let p = Peers {
                seeders: n(0),
                leechers: n(8),
            };
            (p != Peers::default()).then(|| (h.clone(), p))
        })
        .collect()
}

impl Counter for Udp {
    fn id(&self) -> &'static str {
        self.host
    }
    fn count<'a>(&'a self, hashes: &'a [String]) -> Counting<'a> {
        Box::pin(self.ask(hashes))
    }
}

pub struct Http {
    url: &'static str,
}

impl Http {
    pub fn new(url: &'static str) -> Self {
        Self { url }
    }

    async fn ask(&self, hashes: &[String]) -> Result<Counts, String> {
        let mut counts = Counts::new();
        let wanted: Vec<[u8; 20]> = hashes.iter().filter_map(|h| raw(h)).collect();
        for batch in wanted.chunks(HTTP_BATCH) {
            let query: Vec<String> = batch
                .iter()
                .map(|r| {
                    let esc: String = r.iter().map(|b| format!("%{b:02X}")).collect();
                    format!("info_hash={esc}")
                })
                .collect();
            let body = http_client()
                .get(format!("{}?{}", self.url, query.join("&")))
                .timeout(Duration::from_secs(8))
                .send()
                .await
                .and_then(|r| r.error_for_status())
                .map_err(|e| e.to_string())?
                .bytes()
                .await
                .map_err(|e| e.to_string())?;
            counts.extend(files(&body)?);
        }
        Ok(counts)
    }
}

impl Counter for Http {
    fn id(&self) -> &'static str {
        self.url
    }
    fn count<'a>(&'a self, hashes: &'a [String]) -> Counting<'a> {
        Box::pin(self.ask(hashes))
    }
}

#[derive(Debug, PartialEq)]
enum Ben<'a> {
    Int(i64),
    Bytes(&'a [u8]),
    List(Vec<Ben<'a>>),
    Dict(Vec<(&'a [u8], Ben<'a>)>),
}

impl<'a> Ben<'a> {
    fn get(&self, key: &[u8]) -> Option<&Ben<'a>> {
        match self {
            Ben::Dict(d) => d.iter().find(|(k, _)| *k == key).map(|(_, v)| v),
            _ => None,
        }
    }
    fn int(&self) -> Option<u32> {
        match self {
            Ben::Int(n) => u32::try_from(*n).ok(),
            _ => None,
        }
    }
}

const DEPTH: usize = 8;

fn ben(b: &[u8], depth: usize) -> Option<(Ben<'_>, &[u8])> {
    if depth > DEPTH {
        return None;
    }
    match *b.first()? {
        b'i' => {
            let end = b.iter().position(|&c| c == b'e')?;
            let n = std::str::from_utf8(&b[1..end]).ok()?.parse().ok()?;
            Some((Ben::Int(n), &b[end + 1..]))
        }
        b'l' => {
            let (mut rest, mut items) = (&b[1..], Vec::new());
            while *rest.first()? != b'e' {
                let (v, r) = ben(rest, depth + 1)?;
                items.push(v);
                rest = r;
            }
            Some((Ben::List(items), &rest[1..]))
        }
        b'd' => {
            let (mut rest, mut items) = (&b[1..], Vec::new());
            while *rest.first()? != b'e' {
                let (Ben::Bytes(k), r) = ben(rest, depth + 1)? else {
                    return None;
                };
                let (v, r) = ben(r, depth + 1)?;
                items.push((k, v));
                rest = r;
            }
            Some((Ben::Dict(items), &rest[1..]))
        }
        b'0'..=b'9' => {
            let colon = b.iter().position(|&c| c == b':')?;
            let len: usize = std::str::from_utf8(&b[..colon]).ok()?.parse().ok()?;
            let start = colon + 1;
            let body = b.get(start..start.checked_add(len)?)?;
            Some((Ben::Bytes(body), &b[start + len..]))
        }
        _ => None,
    }
}

/// An HTTP scrape: `files` maps each raw hash to its counts.
fn files(body: &[u8]) -> Result<Counts, String> {
    let (doc, _) = ben(body, 0).ok_or("not a scrape answer")?;
    if let Some(Ben::Bytes(why)) = doc.get(b"failure reason") {
        return Err(String::from_utf8_lossy(why).into_owned());
    }
    let Some(Ben::Dict(files)) = doc.get(b"files") else {
        return Err("no files in the scrape answer".into());
    };
    Ok(files
        .iter()
        .filter(|(k, _)| k.len() == 20)
        .filter_map(|(k, v)| {
            let p = Peers {
                seeders: v.get(b"complete")?.int()?,
                leechers: v.get(b"incomplete")?.int()?,
            };
            Some((hex(k), p))
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    const A: &str = "08ada5a7a6183aae1e09d831df6748d566095a10";
    const B: &str = "dd8255ecdc7ca55fb0bbf81323d87062db1f6d1c";

    #[test]
    fn hashes_go_to_bytes_and_back() {
        assert_eq!(hex(&raw(A).unwrap()), A);
        assert_eq!(raw("zz"), None);
        assert_eq!(raw(&"g".repeat(40)), None);
    }

    #[test]
    fn a_udp_scrape_is_read_in_the_order_asked_and_zeros_dropped() {
        let mut body = Vec::new();
        for n in [312u32, 900, 110, 0, 0, 0] {
            body.extend_from_slice(&n.to_be_bytes());
        }
        let asked = [A.to_string(), B.to_string()];
        let c = scraped(&body, asked.iter());
        assert_eq!(c.len(), 1);
        assert_eq!(
            c[A],
            Peers {
                seeders: 312,
                leechers: 110
            }
        );
    }

    #[test]
    fn a_udp_reply_must_answer_this_question() {
        let pack =
            |a: u32, t: u32, rest: &[u8]| [&a.to_be_bytes()[..], &t.to_be_bytes(), rest].concat();
        assert_eq!(reply(&pack(2, 7, b"x"), 2, 7), Ok(&b"x"[..]));
        assert!(reply(&pack(2, 8, b"x"), 2, 7).is_err());
        assert_eq!(
            reply(&pack(3, 7, b"slow down"), 2, 7),
            Err("slow down".into())
        );
        assert!(reply(&[0, 0], 2, 7).is_err());
    }

    #[test]
    fn an_http_scrape_is_read_by_hash() {
        let a = raw(A).unwrap();
        let mut body = b"d5:filesd20:".to_vec();
        body.extend_from_slice(&a);
        body.extend_from_slice(b"d8:completei2e10:downloadedi9e10:incompletei5eeee");
        let c = files(&body).unwrap();
        assert_eq!(
            c[A],
            Peers {
                seeders: 2,
                leechers: 5
            }
        );
        assert_eq!(files(b"d14:failure reason4:nopee"), Err("nope".into()));
        assert!(files(b"d5:filesl").is_err());
        assert!(files(b"999999999999999999999:x").is_err());
    }

    #[test]
    fn deep_nesting_is_refused() {
        let deep = format!("{}{}", "l".repeat(64), "e".repeat(64));
        assert!(ben(deep.as_bytes(), 0).is_none());
    }

    #[test]
    fn the_largest_count_wins() {
        let p = Peers {
            seeders: 3,
            leechers: 9,
        }
        .most(Peers {
            seeders: 5,
            leechers: 1,
        });
        assert_eq!(
            p,
            Peers {
                seeders: 5,
                leechers: 9
            }
        );
    }

    #[test]
    fn every_counter_has_its_own_name() {
        let mut ids: Vec<&str> = counters().iter().map(|c| c.id()).collect();
        let n = ids.len();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), n);
    }
}
