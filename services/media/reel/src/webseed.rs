//! A torrent's web seeds as one more peer, on loopback: it has every piece and
//! reads them over HTTPS, so the session checks, streams and skips as ever.

use bytes::Bytes;
use std::collections::{HashMap, HashSet};
use std::net::{Ipv4Addr, SocketAddr};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::{OnceCell, Semaphore, mpsc};

/// A torrent may name any URL, the cluster's own among them.
const HOSTS: &[&str] = &["archive.org", "webtorrent.io"];
const MAX_PIECE: u64 = 32 << 20;
const CACHED: u64 = 64 << 20;
const FETCHES: usize = 4;
const ATTEMPTS: u32 = 4;
/// The session's window is 2 MiB, which is one piece of a large torrent at a time.
const AHEAD: u64 = 8 << 20;
/// Asked for and not yet answered. The session asks for 128.
const WAITING: usize = 512;
/// The session hangs up on two minutes of silence.
const KEEPALIVE: Duration = Duration::from_secs(30);
/// Each is some 40 bytes of ours for as few as two of the torrent's.
const MAX_VALUES: u32 = 1 << 20;
/// Pieces hashed before a fetch, and for how long at most.
const PROBES: usize = 16;
const PROBE_FOR: Duration = Duration::from_secs(15);

pub fn trusted(url: &url::Url) -> bool {
    let host = url.host_str().unwrap_or_default();
    url.scheme() == "https"
        && url.port().is_none()
        && HOSTS
            .iter()
            .any(|h| host == *h || host.strip_suffix(h).is_some_and(|p| p.ends_with('.')))
}

// ---- just enough bencode to find `url-list` and the files

#[derive(Debug, PartialEq)]
enum Value<'a> {
    Int(i64),
    Bytes(&'a [u8]),
    List(Vec<Value<'a>>),
    Dict(Vec<(&'a [u8], Value<'a>)>),
}

impl<'a> Value<'a> {
    fn get(&self, key: &str) -> Option<&Value<'a>> {
        match self {
            Value::Dict(d) => d.iter().find(|(k, _)| *k == key.as_bytes()).map(|(_, v)| v),
            _ => None,
        }
    }
    fn bytes(&self) -> Option<&'a [u8]> {
        match self {
            Value::Bytes(b) => Some(b),
            _ => None,
        }
    }
    fn text(&self) -> Option<String> {
        String::from_utf8(self.bytes()?.to_vec()).ok()
    }
    fn size(&self) -> Option<u64> {
        match self {
            Value::Int(n) => u64::try_from(*n).ok(),
            _ => None,
        }
    }
    fn list(&self) -> Option<&[Value<'a>]> {
        match self {
            Value::List(l) => Some(l),
            _ => None,
        }
    }
}

fn value<'a>(b: &'a [u8], at: &mut usize, left: &mut u32, depth: u8) -> Option<Value<'a>> {
    *left = left.checked_sub(1)?;
    if depth > 16 {
        return None;
    }
    match *b.get(*at)? {
        b'i' => {
            let end = *at + b.get(*at..)?.iter().position(|c| *c == b'e')?;
            let n = std::str::from_utf8(b.get(*at + 1..end)?)
                .ok()?
                .parse()
                .ok()?;
            *at = end + 1;
            Some(Value::Int(n))
        }
        c @ (b'l' | b'd') => {
            *at += 1;
            let (mut list, mut dict) = (Vec::new(), Vec::new());
            while *b.get(*at)? != b'e' {
                let v = value(b, at, left, depth + 1)?;
                if c == b'l' {
                    list.push(v);
                } else {
                    dict.push((v.bytes()?, value(b, at, left, depth + 1)?));
                }
            }
            *at += 1;
            Some(if c == b'l' {
                Value::List(list)
            } else {
                Value::Dict(dict)
            })
        }
        _ => {
            let colon = *at + b.get(*at..)?.iter().take(12).position(|c| *c == b':')?;
            let n: usize = std::str::from_utf8(b.get(*at..colon)?).ok()?.parse().ok()?;
            let start = colon + 1;
            let end = start.checked_add(n)?;
            let s = b.get(start..end)?;
            *at = end;
            Some(Value::Bytes(s))
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct File {
    /// Within the torrent, as librqbit numbers and names them.
    pub path: String,
    pub len: u64,
    start: u64,
    padding: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Seeds {
    bases: Vec<url::Url>,
    name: String,
    single: bool,
    pub files: Vec<File>,
    piece_len: u64,
    total: u64,
    hashes: Vec<u8>,
}

impl Seeds {
    /// None for a torrent with no web seed worth trusting.
    pub fn read(torrent: &[u8]) -> Option<Self> {
        let root = value(torrent, &mut 0, &mut MAX_VALUES.clone(), 0)?;
        let urls = root.get("url-list")?;
        let urls: Vec<String> = match urls.list() {
            Some(l) => l.iter().filter_map(Value::text).collect(),
            None => vec![urls.text()?],
        };
        let mut bases: Vec<url::Url> = urls
            .iter()
            .filter_map(|u| u.parse().ok())
            .filter(trusted)
            .collect();
        bases.dedup();
        if bases.is_empty() {
            return None;
        }
        let info = root.get("info")?;
        let name = info.get("name")?.text()?;
        let piece_len = info.get("piece length")?.size()?;
        let hashes = info.get("pieces")?.bytes()?;
        let pieces = hashes.len() as u64 / 20;
        let mut files = Vec::new();
        let mut start = 0u64;
        let single = info.get("files").is_none();
        if single {
            files.push((name.clone(), info.get("length")?.size()?, false));
        } else {
            for f in info.get("files")?.list()? {
                let path: Option<Vec<String>> =
                    f.get("path")?.list()?.iter().map(Value::text).collect();
                let padding = f
                    .get("attr")
                    .and_then(Value::bytes)
                    .is_some_and(|a| a.contains(&b'p'));
                files.push((path?.join("/"), f.get("length")?.size()?, padding));
            }
        }
        let files: Option<Vec<File>> = files
            .into_iter()
            .map(|(path, len, padding)| {
                let f = File {
                    path,
                    len,
                    start,
                    padding,
                };
                start = start.checked_add(len)?;
                Some(f)
            })
            .collect();
        let fits =
            (1..=MAX_PIECE).contains(&piece_len) && pieces == start.div_ceil(piece_len.max(1));
        (fits && start > 0).then_some(Self {
            bases,
            name,
            single,
            files: files?,
            piece_len,
            total: start,
            hashes: hashes.to_vec(),
        })
    }

    fn pieces(&self) -> u64 {
        self.total.div_ceil(self.piece_len)
    }

    fn url(&self, base: &url::Url, file: &File) -> Option<url::Url> {
        // A single file's URL may be the file itself.
        if self.single && !base.path().ends_with('/') {
            return Some(base.clone());
        }
        let mut u = base.clone();
        {
            let mut parts = u.path_segments_mut().ok()?;
            parts.pop_if_empty().push(&self.name);
            if !self.single {
                parts.extend(file.path.split('/'));
            }
        }
        Some(u)
    }

    async fn piece(&self, n: u64, http: &reqwest::Client) -> Option<Bytes> {
        let from = n.checked_mul(self.piece_len)?;
        let to = (from + self.piece_len).min(self.total);
        let mut out = Vec::with_capacity((to - from) as usize);
        for f in &self.files {
            let (a, b) = (from.max(f.start), to.min(f.start + f.len));
            if a >= b {
                continue;
            }
            if f.padding {
                out.resize(out.len() + (b - a) as usize, 0);
                continue;
            }
            let got = self.range(f, a - f.start, b - f.start, http).await?;
            out.extend_from_slice(&got);
        }
        Some(out.into())
    }

    fn touches(&self, f: &File, piece: u64) -> bool {
        f.len > 0
            && (f.start / self.piece_len..=(f.start + f.len - 1) / self.piece_len).contains(&piece)
    }

    /// Which files to take, None for all. A piece shared with a record that has
    /// been edited can never be had again, and what reaches into it never lands.
    pub async fn choose(&self) -> Option<Vec<usize>> {
        self.choose_with(&client()).await
    }

    async fn choose_with(&self, http: &reqwest::Client) -> Option<Vec<usize>> {
        if !self.files.iter().any(|f| is_record(&f.path)) {
            return None;
        }
        let mut shared: Vec<u64> = Vec::new();
        let wanted = |f: &&File| !f.padding && !is_record(&f.path);
        for r in self
            .files
            .iter()
            .filter(|f| is_record(&f.path) && f.len > 0)
        {
            let ends = [r.start, r.start + r.len - 1].map(|at| at / self.piece_len);
            for piece in ends {
                if !shared.contains(&piece)
                    && shared.len() < PROBES
                    && self
                        .files
                        .iter()
                        .filter(wanted)
                        .any(|f| self.touches(f, piece))
                {
                    shared.push(piece);
                }
            }
        }
        let mut asked = tokio::task::JoinSet::new();
        for piece in shared {
            let (this, http) = (self.clone(), http.clone());
            asked.spawn(async move {
                let want = this.hashes.chunks(20).nth(piece as usize)?;
                let got = this.piece(piece, &http).await?;
                use sha1::Digest;
                (sha1::Sha1::digest(&got)[..] != *want).then_some(piece)
            });
        }
        let mut lost = HashSet::new();
        // What could not be asked is taken to be as it was.
        let _ = tokio::time::timeout(PROBE_FOR, async {
            while let Some(r) = asked.join_next().await {
                lost.extend(r.ok().flatten());
            }
        })
        .await;
        worth_having(&self.files, |f| !lost.iter().any(|&p| self.touches(f, p)))
            .or_else(|| worth_having(&self.files, |_| true))
    }

    async fn range(&self, f: &File, from: u64, to: u64, http: &reqwest::Client) -> Option<Vec<u8>> {
        for attempt in 0..ATTEMPTS {
            let base = &self.bases[attempt as usize % self.bases.len()];
            let url = self.url(base, f)?;
            let got = async {
                let mut r = http
                    .get(url)
                    .header("Range", format!("bytes={from}-{}", to - 1))
                    .send()
                    .await
                    .ok()?
                    .error_for_status()
                    .ok()?;
                // A whole file where a part was asked for is not read to its end.
                let whole = r.status() == reqwest::StatusCode::OK && (from > 0 || to < f.len);
                if whole {
                    return None;
                }
                let want = (to - from) as usize;
                let mut b = Vec::with_capacity(want);
                while let Some(c) = r.chunk().await.ok()? {
                    if b.len() + c.len() > want {
                        return None;
                    }
                    b.extend_from_slice(&c);
                }
                (b.len() == want).then_some(b)
            };
            if let Some(b) = got.await {
                return Some(b);
            }
            tokio::time::sleep(Duration::from_millis(500 << attempt)).await;
        }
        tracing::warn!(event = "webseed_failed", file = %f.path, from, "web seed did not answer");
        None
    }
}

fn client() -> reqwest::Client {
    // A redirect leads to a mirror, and no further than where it may start.
    let stay = reqwest::redirect::Policy::custom(|a| {
        if a.previous().len() < 5 && trusted(a.url()) {
            a.follow()
        } else {
            a.stop()
        }
    });
    reqwest::Client::builder()
        .user_agent(concat!("kbve-reel/", env!("CARGO_PKG_VERSION")))
        .redirect(stay)
        .connect_timeout(Duration::from_secs(10))
        .read_timeout(Duration::from_secs(20))
        .timeout(Duration::from_secs(300))
        .build()
        .unwrap_or_default()
}

type Slot = Arc<OnceCell<Option<Bytes>>>;

/// How often one was asked for, and each with when it last was.
type Pieces = (u64, HashMap<u64, (u64, Slot)>);

struct Store {
    seeds: Seeds,
    http: reqwest::Client,
    pieces: Mutex<Pieces>,
    fetches: Semaphore,
    /// Of its own, so a skip never waits on what nobody has asked for.
    ahead: Semaphore,
    chosen: Option<Vec<usize>>,
}

impl Store {
    fn ahead_of(&self, n: u64) -> Vec<u64> {
        let many = AHEAD / self.seeds.piece_len;
        let wanted = |p: &u64| {
            *p < self.seeds.pieces()
                && self.chosen.as_ref().is_none_or(|c| {
                    c.iter()
                        .filter_map(|&i| self.seeds.files.get(i))
                        .any(|f| self.seeds.touches(f, *p))
                })
        };
        (n + 1..=n + many.min(8)).filter(wanted).collect()
    }

    /// Whole pieces, because the session asks for a piece 16 KiB at a time.
    async fn piece(&self, n: u64, gate: &Semaphore) -> Option<Bytes> {
        let slot = {
            let mut g = self.pieces.lock().unwrap();
            g.0 += 1;
            let (now, keep) = (g.0, (CACHED / self.seeds.piece_len).max(2) as usize);
            while g.1.len() >= keep && !g.1.contains_key(&n) {
                let oldest =
                    g.1.iter()
                        .min_by_key(|(_, (used, _))| *used)
                        .map(|(k, _)| *k);
                g.1.remove(&oldest?);
            }
            let entry = g.1.entry(n).or_insert_with(|| (now, Slot::default()));
            entry.0 = now;
            entry.1.clone()
        };
        let got = slot
            .get_or_init(|| async {
                let _permit = gate.acquire().await.ok()?;
                self.seeds.piece(n, &self.http).await
            })
            .await
            .clone();
        if got.is_none() {
            self.pieces.lock().unwrap().1.remove(&n);
        }
        got
    }
}

/// Serves until dropped.
pub struct Bridge {
    pub addr: SocketAddr,
    task: tokio::task::JoinHandle<()>,
}

impl Drop for Bridge {
    fn drop(&mut self) {
        self.task.abort();
    }
}

impl Bridge {
    pub async fn start(
        seeds: Seeds,
        chosen: Option<Vec<usize>>,
        info_hash: [u8; 20],
    ) -> std::io::Result<Self> {
        Self::with(seeds, chosen, info_hash, client()).await
    }

    async fn with(
        seeds: Seeds,
        chosen: Option<Vec<usize>>,
        info_hash: [u8; 20],
        http: reqwest::Client,
    ) -> std::io::Result<Self> {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await?;
        let addr = listener.local_addr()?;
        let store = Arc::new(Store {
            seeds,
            http,
            pieces: Mutex::default(),
            fetches: Semaphore::new(FETCHES),
            ahead: Semaphore::new(FETCHES),
            chosen,
        });
        let task = tokio::spawn(async move {
            let mut peers = tokio::task::JoinSet::new();
            while let Ok((s, _)) = listener.accept().await {
                while peers.try_join_next().is_some() {}
                let store = store.clone();
                peers.spawn(async move {
                    if let Err(e) = peer(s, store, info_hash).await {
                        tracing::debug!(error = %e, "web seed peer closed");
                    }
                });
            }
        });
        Ok(Self { addr, task })
    }
}

async fn peer(mut s: TcpStream, store: Arc<Store>, info_hash: [u8; 20]) -> std::io::Result<()> {
    let wrong = || std::io::Error::other("not this torrent");
    let mut hello = [0u8; 68];
    s.read_exact(&mut hello).await?;
    if hello[0] != 19 || hello[28..48] != info_hash {
        return Err(wrong());
    }
    let mut out = vec![19];
    out.extend(b"BitTorrent protocol");
    out.extend([0; 8]);
    out.extend(info_hash);
    out.extend(b"-KW0001-reelwebseed0");
    // Every piece, and free to ask for them.
    let pieces = store.seeds.pieces();
    let mut have = vec![0xff; pieces.div_ceil(8) as usize];
    if !pieces.is_multiple_of(8) {
        *have.last_mut().expect("at least one piece") = 0xffu8 << (8 - pieces % 8);
    }
    out.extend((have.len() as u32 + 1).to_be_bytes());
    out.push(5);
    out.extend(have);
    out.extend([0, 0, 0, 1, 1]);
    let (mut r, mut w) = s.into_split();
    w.write_all(&out).await?;

    let (tx, mut rx) = mpsc::channel::<Vec<u8>>(64);
    let writer = async move {
        loop {
            match tokio::time::timeout(KEEPALIVE, rx.recv()).await {
                Ok(Some(m)) => w.write_all(&m).await?,
                Ok(None) => return std::io::Result::Ok(()),
                Err(_) => w.write_all(&[0; 4]).await?,
            }
        }
    };
    let (ask, mut asks) = mpsc::channel::<(u32, usize, usize)>(64);
    // On its own: a read given up half way loses what it had.
    let reader = async move {
        loop {
            let len = r.read_u32().await? as usize;
            if len > 1 << 20 {
                return Err(wrong());
            }
            let mut m = vec![0u8; len];
            r.read_exact(&mut m).await?;
            if len != 13 || m[0] != 6 {
                continue;
            }
            let at = |i: usize| u32::from_be_bytes([m[i], m[i + 1], m[i + 2], m[i + 3]]);
            let (index, begin, size) = (at(1), at(5) as usize, at(9) as usize);
            if u64::from(index) >= pieces || size > 128 << 10 {
                return Err(wrong());
            }
            if ask.send((index, begin, size)).await.is_err() {
                return std::io::Result::Ok(());
            }
        }
    };
    let answers = async move {
        let mut asked = tokio::task::JoinSet::new();
        let mut ahead = tokio::task::JoinSet::new();
        let mut last = None;
        loop {
            let (index, begin, size) = tokio::select! {
                biased;
                Some(done) = asked.join_next() => match done {
                    Ok(true) => continue,
                    _ => return Err(std::io::Error::other("a piece could not be read")),
                },
                Some(a) = asks.recv(), if asked.len() < WAITING => a,
                else => return std::io::Result::Ok(()),
            };
            while ahead.try_join_next().is_some() {}
            if last.replace(index) != Some(index) && ahead.len() < WAITING {
                for n in store.ahead_of(u64::from(index)) {
                    let store = store.clone();
                    ahead.spawn(async move { store.piece(n, &store.ahead).await.is_some() });
                }
            }
            let (store, tx) = (store.clone(), tx.clone());
            asked.spawn(async move {
                let Some(piece) = store.piece(u64::from(index), &store.fetches).await else {
                    return false;
                };
                let Some(data) = piece.get(begin..begin.saturating_add(size)) else {
                    return false;
                };
                let mut m = Vec::with_capacity(13 + size);
                m.extend((size as u32 + 9).to_be_bytes());
                m.push(7);
                m.extend(index.to_be_bytes());
                m.extend((begin as u32).to_be_bytes());
                m.extend_from_slice(data);
                tx.send(m).await.is_ok()
            });
        }
    };
    tokio::select! {
        r = reader => r,
        a = answers => a,
        w = writer => w,
    }
}

/// What every encode of one film shares: `film`, `film_512kb`, `film_edit`.
fn film(path: &str) -> &str {
    let mut stem = path.rsplit_once('.').map_or(path, |(s, _)| s);
    while let Some((head, tail)) = stem.rsplit_once(['_', '.']) {
        let rate = tail
            .strip_suffix("kb")
            .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()));
        if head.is_empty() || !(rate || matches!(tail, "edit" | "ia")) {
            break;
        }
        stem = head;
    }
    stem
}

/// What the Archive writes about an item, and goes on editing.
fn is_record(path: &str) -> bool {
    let n = path.rsplit('/').next().unwrap_or(path);
    n.ends_with("_meta.xml")
        || n.ends_with("_meta.sqlite")
        || n.ends_with("_files.xml")
        || n == "__ia_thumb.jpg"
        || path.contains(".thumbs/")
}

/// The Archive keeps everything in half a dozen encodings. What is left is one of
/// each film and each recording, and the subtitles; of anything else, all but the
/// records. None for a torrent that is not the Archive's.
fn worth_having(files: &[File], can_land: impl Fn(&File) -> bool) -> Option<Vec<usize>> {
    use crate::play::{is_playable, is_video};
    if !files.iter().any(|f| is_record(&f.path)) {
        return None;
    }
    let kept: Vec<(usize, &File)> = files
        .iter()
        .enumerate()
        .filter(|(_, f)| !f.padding && !is_record(&f.path) && can_land(f))
        .collect();
    let films: HashSet<&str> = kept
        .iter()
        .filter(|(_, f)| is_video(&f.path))
        .map(|(_, f)| film(&f.path))
        .collect();
    let ext = |p: &str| {
        p.rsplit('.')
            .next()
            .unwrap_or_default()
            .to_ascii_lowercase()
    };
    let sound = |f: &File| is_playable(&f.path) && !is_video(&f.path);
    // A book in one file, beside its chapters.
    let chapters = kept.iter().any(|(_, f)| sound(f) && ext(&f.path) != "m4b");
    let mut best: HashMap<(bool, &str), (u8, u64, usize)> = HashMap::new();
    let mut keep = Vec::new();
    for &(i, f) in &kept {
        let (video, ext, name) = (is_video(&f.path), ext(&f.path), film(&f.path));
        let rank = if video {
            // Played as it is, before anything that has to be encoded.
            match ext.as_str() {
                "mp4" | "m4v" | "mkv" => 2,
                "ogv" | "rm" | "rmvb" => 0,
                _ => 1,
            }
        } else if sound(f) {
            // A film's own sound, kept as music.
            if films.contains(name) || (ext == "m4b" && chapters) {
                continue;
            }
            match ext.as_str() {
                "mp3" | "m4a" | "m4b" => 2,
                "ogg" | "oga" | "opus" => 1,
                _ => 0,
            }
        } else {
            if crate::subtitles::is_subtitle(&f.path) {
                keep.push(i);
            }
            continue;
        };
        let this = (rank, f.len, i);
        let b = best.entry((video, name)).or_insert(this);
        *b = this.max(*b);
    }
    keep.extend(best.into_values().map(|(_, _, i)| i));
    if keep.is_empty() {
        keep.extend(kept.iter().map(|(i, _)| *i));
    }
    keep.sort_unstable();
    (!keep.is_empty()).then_some(keep)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(b: &[u8]) -> Vec<u8> {
        [format!("{}:", b.len()).as_bytes(), b].concat()
    }

    fn torrent(url: &str, files: &[(&str, u64)], piece: u64, pieces: usize) -> Vec<u8> {
        let mut t = b"d4:infod5:filesl".to_vec();
        for (p, n) in files {
            t.extend(format!("d6:lengthi{n}e4:pathl").bytes());
            p.split('/').for_each(|c| t.extend(s(c.as_bytes())));
            t.extend(b"ee");
        }
        t.extend(format!("e4:name4:item12:piece lengthi{piece}e6:pieces").bytes());
        t.extend(s(&vec![0; pieces * 20]));
        t.extend(b"e8:url-listl");
        t.extend(s(url.as_bytes()));
        t.extend(b"ee");
        t
    }

    #[test]
    fn reads_files_and_builds_their_urls() {
        let t = torrent(
            "https://archive.org/download/",
            &[("a b/é.mp4", 10), ("c.txt", 7)],
            4,
            5,
        );
        let w = Seeds::read(&t).unwrap();
        assert_eq!((w.total, w.pieces()), (17, 5));
        assert_eq!(
            w.url(&w.bases[0], &w.files[0]).unwrap().as_str(),
            "https://archive.org/download/item/a%20b/%C3%A9.mp4"
        );
    }

    #[test]
    fn only_known_hosts_are_read_from() {
        for bad in [
            "http://archive.org/",
            "https://archive.org:8443/",
            "https://evilarchive.org/",
            "https://archive.org.evil.com/",
            "https://archive.org@10.96.0.1/",
            "https://10.96.0.1/",
            "file:///etc/passwd",
        ] {
            assert!(
                Seeds::read(&torrent(bad, &[("a", 4)], 4, 1)).is_none(),
                "{bad}"
            );
        }
        assert!(trusted(&"https://ia800.us.archive.org/x".parse().unwrap()));
    }

    #[test]
    fn nonsense_is_not_a_web_seed() {
        let good = torrent("https://archive.org/", &[("a", 4)], 4, 1);
        for n in 0..good.len() {
            assert!(Seeds::read(&good[..n]).is_none(), "{n}");
        }
        assert!(Seeds::read(&torrent("https://archive.org/", &[("a", 4)], 4, 9)).is_none());
        assert!(Seeds::read(&torrent("https://archive.org/", &[("a", 4)], 0, 1)).is_none());
        let two = [("a", u64::MAX / 2), ("b", u64::MAX / 2 + 9)];
        assert!(Seeds::read(&torrent("https://archive.org/", &two, 4, 1)).is_none());
        assert!(Seeds::read(&b"l".repeat(5000)).is_none());
    }

    #[test]
    fn an_archive_item_is_one_of_each_film_without_its_records() {
        let f = |p: &str, len| File {
            path: p.into(),
            len,
            start: 0,
            padding: false,
        };
        let item = [
            f("film.mpeg", 900),
            f("film.mp4", 300),
            f("film_512kb.mp4", 90),
            f("film.ogv", 200),
            f("film_edit.mp4", 100),
            f("film_256kb.rm", 80),
            f("film.mp3", 9),
            f("theme.mp3", 9),
            f("film.en.srt", 1),
            f("second.avi", 50),
            f("item_meta.xml", 1),
            f("film.thumbs/film_000001.jpg", 1),
            f("cover.jpg", 1),
        ];
        let all = |f: &[File]| worth_having(f, |_| true);
        assert_eq!(all(&item), Some(vec![1, 7, 8, 9]));
        assert_eq!(all(&item[..10]), None, "not the Archive's");
        let without = worth_having(&item, |f| f.path != "film.mp4");
        assert_eq!(without, Some(vec![4, 7, 8, 9]), "the next best of it");

        let book = [
            f("book_librivox.m4b", 900),
            f("book_01.mp3", 90),
            f("book_01.ogg", 60),
            f("book_01_64kb.mp3", 40),
            f("book_02.flac", 500),
            f("book_meta.xml", 1),
        ];
        assert_eq!(all(&book), Some(vec![1, 4]));
        assert_eq!(all(&[book[0].clone(), book[5].clone()]), Some(vec![0]));
        let text = [f("scan.pdf", 9), f("scan_meta.xml", 1)];
        assert_eq!(all(&text), Some(vec![0]), "never its records");
    }

    async fn serve(files: Vec<(&'static str, Vec<u8>)>) -> url::Url {
        let mut app = axum::Router::new();
        for (name, data) in files {
            app = app.route(
                &format!("/item/{name}"),
                axum::routing::get(move |h: axum::http::HeaderMap| async move {
                    let range = h.get("range").and_then(|r| r.to_str().ok());
                    let (len, data) = (data.len() as u64, std::io::Cursor::new(data));
                    crate::stream::serve_range(data, len, range, "x/y").await
                }),
            );
        }
        let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}/", l.local_addr().unwrap());
        tokio::spawn(async move { axum::serve(l, app).await.unwrap() });
        base.parse().unwrap()
    }

    async fn join(addr: SocketAddr, pieces: u64) -> TcpStream {
        let mut s = TcpStream::connect(addr).await.unwrap();
        let mut m = vec![19];
        m.extend(b"BitTorrent protocol");
        m.extend([0; 8]);
        m.extend([7; 20]);
        m.extend([1; 20]);
        s.write_all(&m).await.unwrap();
        let mut head = vec![0; 68 + 5 + pieces.div_ceil(8) as usize + 5];
        s.read_exact(&mut head).await.unwrap();
        s
    }

    #[tokio::test]
    async fn a_peer_is_not_hung_up_on_over_a_long_fetch() {
        const BLOCK: usize = 16 << 10;
        let data: Vec<u8> = (0..4000 * BLOCK).map(|i| (i / 7) as u8).collect();
        let base = serve(vec![("a.bin", data.clone())]).await;
        let pieces = data.len().div_ceil(1 << 20);
        let mut seeds = Seeds::read(&torrent(
            "https://archive.org/",
            &[("a.bin", data.len() as u64)],
            1 << 20,
            pieces,
        ))
        .unwrap();
        seeds.bases = vec![base];
        let b = Bridge::with(seeds, None, [7; 20], reqwest::Client::new())
            .await
            .unwrap();
        let (mut r, mut w) = join(b.addr, pieces as u64).await.into_split();
        let gate = Arc::new(Semaphore::new(128));
        let open = gate.clone();
        let asking = tokio::spawn(async move {
            for n in 0..4000usize {
                open.acquire().await.unwrap().forget();
                let (piece, begin) = ((n * BLOCK) >> 20, (n * BLOCK) % (1 << 20));
                let mut ask = vec![0, 0, 0, 13, 6];
                for v in [piece as u32, begin as u32, BLOCK as u32] {
                    ask.extend(v.to_be_bytes());
                }
                // In two halves, so an answer lands in the middle of one.
                w.write_all(&ask[..7]).await.unwrap();
                tokio::task::yield_now().await;
                w.write_all(&ask[7..]).await.unwrap();
            }
            w
        });
        for n in 0..4000 {
            let len = r.read_u32().await.unwrap_or_else(|e| panic!("{n}: {e}"));
            let mut m = vec![0; len as usize];
            r.read_exact(&mut m).await.unwrap();
            let at = |i: usize| u32::from_be_bytes(m[i..i + 4].try_into().unwrap()) as usize;
            let from = (at(1) << 20) + at(5);
            assert!(m[9..] == data[from..from + BLOCK], "{n}");
            gate.add_permits(1);
        }
        asking.await.unwrap();
    }

    #[tokio::test]
    async fn a_lost_piece_hangs_up_although_another_came_first() {
        let base = serve(vec![("a.bin", vec![1; 16 << 10])]).await;
        let mut seeds = Seeds::read(&torrent(
            "https://archive.org/",
            &[("a.bin", 16 << 10), ("gone.bin", 16 << 10)],
            16 << 10,
            2,
        ))
        .unwrap();
        seeds.bases = vec![base];
        let b = Bridge::with(seeds, None, [7; 20], reqwest::Client::new())
            .await
            .unwrap();
        let mut s = join(b.addr, 2).await;
        for piece in [0u32, 1] {
            let mut ask = vec![0, 0, 0, 13, 6];
            for v in [piece, 0, 4096] {
                ask.extend(v.to_be_bytes());
            }
            s.write_all(&ask).await.unwrap();
            if piece == 0 {
                s.read_exact(&mut [0; 13 + 4096]).await.unwrap();
            }
        }
        let mut rest = Vec::new();
        let ended = tokio::time::timeout(Duration::from_secs(60), s.read_to_end(&mut rest)).await;
        assert!(ended.is_ok(), "left waiting");
    }

    #[test]
    fn reads_ahead_only_into_what_is_wanted() {
        let mb = 1u64 << 20;
        let files = [("a.mp3", 4 * mb), ("b.flac", 4 * mb), ("c.mp3", 4 * mb)];
        let seeds = Seeds::read(&torrent("https://archive.org/", &files, mb, 12)).unwrap();
        let store = |chosen| Store {
            seeds: seeds.clone(),
            http: reqwest::Client::new(),
            pieces: Mutex::default(),
            fetches: Semaphore::new(1),
            ahead: Semaphore::new(1),
            chosen,
        };
        assert_eq!(store(Some(vec![0, 2])).ahead_of(1), [2, 3, 8, 9]);
        assert_eq!(store(None).ahead_of(9), [10, 11]);
    }

    #[tokio::test]
    async fn no_more_is_read_than_was_asked_for() {
        let base = serve(vec![("a.bin", vec![1; 1 << 20])]).await;
        let mut seeds =
            Seeds::read(&torrent("https://archive.org/", &[("a.bin", 4)], 4, 1)).unwrap();
        seeds.bases = vec![base];
        let http = reqwest::Client::new();
        assert!(
            seeds.piece(0, &http).await.is_some(),
            "the range is honoured"
        );
        let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
        seeds.bases = vec![
            format!("http://{}/", l.local_addr().unwrap())
                .parse()
                .unwrap(),
        ];
        let app = axum::Router::new().fallback(|| async { vec![1u8; 1 << 20] });
        tokio::spawn(async move { axum::serve(l, app).await.unwrap() });
        assert!(seeds.piece(0, &http).await.is_none());
    }

    #[tokio::test]
    async fn a_film_sharing_a_piece_with_an_edited_record_is_passed_over() {
        let files = [
            ("film.mpeg", 8u64),
            ("film.mp4", 6),
            ("film_meta.xml", 2),
            ("film.avi", 8),
        ];
        let mut seeds = Seeds::read(&torrent("https://archive.org/", &files, 8, 3)).unwrap();
        let bytes: Vec<u8> = (0..24).collect();
        use sha1::Digest;
        seeds.hashes = bytes
            .chunks(8)
            .flat_map(|c| sha1::Sha1::digest(c).to_vec())
            .collect();
        let http = reqwest::Client::new();
        for (record, chosen) in [(vec![14, 15], 1), (vec![99, 99], 0)] {
            let base = serve(vec![
                ("film.mpeg", bytes[..8].to_vec()),
                ("film.mp4", bytes[8..14].to_vec()),
                ("film_meta.xml", record),
                ("film.avi", bytes[16..].to_vec()),
            ])
            .await;
            seeds.bases = vec![base];
            let got = seeds.choose_with(&http).await.unwrap();
            assert_eq!(got.contains(&1), chosen == 1, "{got:?}");
            assert_eq!(got.len(), 1, "{got:?}");
        }
    }

    #[tokio::test]
    async fn a_peer_is_served_pieces_and_turned_away_when_lost() {
        let data: Vec<u8> = (0..40u32 << 10).map(|i| i as u8).collect();
        let served = data.clone();
        let app = axum::Router::new().route(
            "/item/a.bin",
            axum::routing::get(move |h: axum::http::HeaderMap| async move {
                let range = h.get("range").and_then(|r| r.to_str().ok());
                let len = served.len() as u64;
                crate::stream::serve_range(std::io::Cursor::new(served), len, range, "x/y").await
            }),
        );
        let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base: url::Url = format!("http://{}/", l.local_addr().unwrap())
            .parse()
            .unwrap();
        tokio::spawn(async move { axum::serve(l, app).await.unwrap() });
        let mut seeds = Seeds::read(&torrent(
            "https://archive.org/",
            &[("a.bin", 40 << 10)],
            16 << 10,
            3,
        ))
        .unwrap();
        seeds.bases = vec![base];
        let hash = [7; 20];
        let b = Bridge::with(seeds, None, hash, reqwest::Client::new())
            .await
            .unwrap();
        let hello = |h: [u8; 20]| {
            let mut m = vec![19];
            m.extend(b"BitTorrent protocol");
            m.extend([0; 8]);
            m.extend(h);
            m.extend([1; 20]);
            m
        };
        let mut s = TcpStream::connect(b.addr).await.unwrap();
        s.write_all(&hello(hash)).await.unwrap();
        let mut head = [0; 68 + 6 + 5];
        s.read_exact(&mut head).await.unwrap();
        assert_eq!(head[28..48], hash);
        assert_eq!(head[68..], [0, 0, 0, 2, 5, 0b1110_0000, 0, 0, 0, 1, 1]);
        // The last piece is short.
        let mut ask = vec![0, 0, 0, 13, 6];
        for n in [2u32, 4096, 4096] {
            ask.extend(n.to_be_bytes());
        }
        s.write_all(&ask).await.unwrap();
        let mut got = vec![0; 13 + 4096];
        s.read_exact(&mut got).await.unwrap();
        assert_eq!(got[4], 7);
        assert_eq!(got[13..], data[(32 << 10) + 4096..(32 << 10) + 8192]);

        let mut lost = TcpStream::connect(b.addr).await.unwrap();
        lost.write_all(&hello([9; 20])).await.unwrap();
        assert_eq!(lost.read(&mut [0; 8]).await.unwrap_or(0), 0);
    }
}
