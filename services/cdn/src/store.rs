//! The bundle store: content-hashed files written once and never replaced.
//!
//! A hashed name is a promise that its bytes never change, so a file is fetched
//! from the site once and kept for good. That is what lets a page rendered from
//! any past site release -- the forum's, the profile's, one a browser cached a
//! month ago -- keep finding the bundles it links.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use anyhow::{Context, bail};
use tokio::io::AsyncWriteExt;
use tokio::sync::{Semaphore, watch};
use tracing::{info, warn};

/// The list each site build writes beside its bundles: one name per line.
pub const RELEASE_LIST: &str = ".release";

/// Larger than any bundle the site ships; a response past it is not one.
const MAX_FILE_BYTES: usize = 32 * 1024 * 1024;

/// Precompressed copies the site stores beside a bundle, and that the server
/// hands a browser that accepts them.
const VARIANTS: [&str; 2] = [".br", ".gz"];

#[derive(Clone)]
pub struct Store {
    dir: Arc<PathBuf>,
    origin: Arc<String>,
    http: reqwest::Client,
    tag: Arc<String>,
    seq: Arc<AtomicU64>,
    inflight: Arc<Mutex<HashMap<String, Pull>>>,
    fetches: Arc<Semaphore>,
    max_bytes: usize,
}

/// Origin fetches in flight at once, across every name and the mirror.
const MAX_FETCHES: usize = 8;

/// Pulls held at once, waiting or fetching; a miss past it is turned away.
const MAX_PULLS: usize = 256;

/// One name's pull: its callers subscribe, and it sends whether the name is held.
type Pull = Arc<watch::Sender<Option<bool>>>;

/// Takes a pull's entry out of the map however its task ends, panics included.
struct Leave<'a> {
    store: &'a Store,
    name: &'a str,
    pull: &'a Pull,
}

impl Drop for Leave<'_> {
    fn drop(&mut self) {
        let mut inflight = self
            .store
            .inflight
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        if inflight
            .get(self.name)
            .is_some_and(|p| Arc::ptr_eq(p, self.pull))
        {
            inflight.remove(self.name);
        }
    }
}

/// A temp file removed when dropped unless it was renamed into place, so a
/// refused or abandoned fetch leaves nothing behind.
struct Temp(Option<PathBuf>);

impl Drop for Temp {
    fn drop(&mut self) {
        if let Some(path) = self.0.take() {
            let _ = std::fs::remove_file(path);
        }
    }
}

/// Names this process's temp files apart from the other replica's, which shares
/// the volume, the pid and the sequence.
fn writer_tag() -> String {
    use std::hash::{BuildHasher, Hasher};
    let host = std::env::var("HOSTNAME").unwrap_or_default();
    let host: String = host
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-')
        .take(63)
        .collect();
    let mut h = std::collections::hash_map::RandomState::new().build_hasher();
    h.write_u32(std::process::id());
    format!("{host}-{:016x}", h.finish())
}

/// A name the store will hold: a single path segment of the characters the
/// site's hashed filenames use. Anything else is refused before it can name a
/// path outside the store or reach the origin.
pub fn valid_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 200
        && !name.starts_with('.')
        && !name.contains("..")
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_'))
}

/// Subdirectories of `_kbve` the build writes into; Astro puts fonts one level
/// down. Each is fixed here so a request can never pick its own directory.
pub const SUBDIRS: [&str; 1] = ["fonts"];

/// A stored path: a valid name, or one inside a known subdirectory.
pub fn valid_path(path: &str) -> bool {
    match path.split_once('/') {
        None => valid_name(path),
        Some((dir, name)) => SUBDIRS.contains(&dir) && valid_name(name),
    }
}

impl Store {
    pub fn new(dir: PathBuf, origin: String) -> anyhow::Result<Self> {
        std::fs::create_dir_all(&dir).with_context(|| format!("creating {}", dir.display()))?;
        let http = reqwest::Client::builder()
            .timeout(Duration::from_secs(30))
            .build()?;
        Ok(Self {
            dir: Arc::new(dir),
            origin: Arc::new(origin.trim_end_matches('/').to_string()),
            http,
            tag: Arc::new(writer_tag()),
            seq: Arc::new(AtomicU64::new(0)),
            inflight: Arc::default(),
            fetches: Arc::new(Semaphore::new(MAX_FETCHES)),
            max_bytes: MAX_FILE_BYTES,
        })
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    pub fn has(&self, name: &str) -> bool {
        self.dir.join(name).is_file()
    }

    #[cfg(test)]
    pub async fn ensure(&self, name: &str) -> bool {
        self.ask(name).await == Some(true)
    }

    /// Fetches `name` from the site if the store lacks it, and its precompressed
    /// copies after. Some(true) when the plain file is held, None when too many
    /// pulls are in flight to start one. Misses for one name share a single
    /// pull, which runs on after its callers leave unless it is still waiting
    /// for a fetch slot.
    pub async fn ask(&self, name: &str) -> Option<bool> {
        if !valid_path(name) {
            return Some(false);
        }
        if self.has(name) {
            return Some(true);
        }
        let mut done = {
            let mut inflight = self.inflight.lock().unwrap_or_else(|e| e.into_inner());
            match inflight.get(name) {
                Some(pull) => pull.subscribe(),
                None => {
                    if inflight.len() >= MAX_PULLS {
                        return None;
                    }
                    let pull: Pull = Arc::new(watch::channel(None).0);
                    let rx = pull.subscribe();
                    inflight.insert(name.to_string(), pull.clone());
                    let store = self.clone();
                    let name = name.to_string();
                    tokio::spawn(async move {
                        let leave = Leave {
                            store: &store,
                            name: &name,
                            pull: &pull,
                        };
                        let held = store.pull(&name, &pull).await;
                        drop(leave);
                        let _ = pull.send(Some(held));
                        if held {
                            store.variants(&name).await;
                        }
                    });
                    rx
                }
            }
        };
        Some(matches!(
            done.wait_for(Option::is_some).await.as_deref(),
            Ok(Some(true))
        ))
    }

    async fn pull(&self, name: &str, pull: &Pull) -> bool {
        if self.has(name) {
            return true;
        }
        let permit = loop {
            tokio::select! {
                permit = self.fetches.acquire() => break permit,
                _ = pull.closed() => {
                    let mut inflight = self.inflight.lock().unwrap_or_else(|e| e.into_inner());
                    if pull.receiver_count() == 0 {
                        inflight.remove(name);
                        return false;
                    }
                }
            }
        };
        let Ok(_permit) = permit else {
            return false;
        };
        self.fetch(name).await.unwrap_or_else(|e| {
            warn!(%name, "fetch failed: {e:#}");
            false
        })
    }

    /// The precompressed copies, fetched after the plain file's callers are
    /// answered, each under its own fetch slot.
    async fn variants(&self, name: &str) {
        for v in VARIANTS {
            let variant = format!("{name}{v}");
            if self.has(&variant) {
                continue;
            }
            let Ok(_permit) = self.fetches.acquire().await else {
                return;
            };
            // The mirror may have fetched it while this waited for a slot.
            if self.has(&variant) {
                continue;
            }
            if let Err(e) = self.fetch(&variant).await {
                warn!(%variant, "variant not fetched: {e:#}");
            }
        }
    }

    /// Ok(false) when the site does not have it. The body is streamed to disk
    /// and refused as soon as it passes the cap.
    async fn fetch(&self, name: &str) -> anyhow::Result<bool> {
        let url = format!("{}/_kbve/{name}", self.origin);
        let mut res = self
            .http
            .get(&url)
            .header("accept-encoding", "identity")
            .send()
            .await?;
        if res.status() == reqwest::StatusCode::NOT_FOUND {
            return Ok(false);
        }
        if !res.status().is_success() {
            bail!("{url}: {}", res.status());
        }
        let max = self.max_bytes;
        if res.content_length().unwrap_or(0) > max as u64 {
            bail!("{url}: larger than {max} bytes");
        }
        let (mut file, tmp) = self.temp(name).await?;
        let mut len = 0;
        while let Some(chunk) = res.chunk().await? {
            len += chunk.len();
            if len > max {
                bail!("{url}: larger than {max} bytes");
            }
            file.write_all(&chunk).await?;
        }
        file.sync_all().await?;
        drop(file);
        self.settle(tmp, name).await?;
        Ok(true)
    }

    /// Opens a temp file beside `name` that no other writer, in this pod or the
    /// other replica, can share: `create_new` refuses any name already taken.
    async fn temp(&self, name: &str) -> anyhow::Result<(tokio::fs::File, Temp)> {
        let target = self.dir.join(name);
        let parent = target.parent().unwrap_or(&self.dir);
        tokio::fs::create_dir_all(parent).await?;
        let file = target.file_name().unwrap_or_default().to_string_lossy();
        loop {
            let tmp = parent.join(format!(
                ".tmp-{}-{}-{file}",
                self.tag,
                self.seq.fetch_add(1, Ordering::Relaxed)
            ));
            match tokio::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&tmp)
                .await
            {
                Ok(f) => return Ok((f, Temp(Some(tmp)))),
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(e) => return Err(e.into()),
            }
        }
    }

    /// Renames a finished temp file into place, so a reader never sees half a
    /// file. When the other replica got there first its copy is kept.
    async fn settle(&self, mut tmp: Temp, name: &str) -> anyhow::Result<()> {
        if self.has(name) {
            return Ok(());
        }
        if let Some(path) = &tmp.0 {
            tokio::fs::rename(path, self.dir.join(name)).await?;
            tmp.0 = None;
        }
        Ok(())
    }

    #[cfg(test)]
    async fn write_once(&self, name: &str, bytes: &[u8]) -> anyhow::Result<()> {
        let (mut file, tmp) = self.temp(name).await?;
        file.write_all(bytes).await?;
        file.sync_all().await?;
        drop(file);
        self.settle(tmp, name).await
    }

    /// Copies whatever the live site release lists that the store lacks.
    /// Pages from that release then outlive it without anyone having asked
    /// for each bundle while it was live.
    pub async fn mirror(&self) -> anyhow::Result<usize> {
        let url = format!("{}/_kbve/{RELEASE_LIST}", self.origin);
        let res = self.http.get(&url).send().await?.error_for_status()?;
        let list = res.text().await?;
        let (mut added, mut busy) = (0, 0);
        let mut pulled = std::collections::HashSet::new();
        for name in list.lines().map(str::trim).filter(|n| valid_name(n)) {
            if self.has(name) {
                continue;
            }
            // A copy comes with its plain file's pull; one whose plain file
            // was already held is fetched on its own, so old bundles heal too.
            if let Some(plain) = VARIANTS.iter().find_map(|v| name.strip_suffix(v)) {
                if self.has(plain) && !pulled.contains(plain) {
                    self.variants(plain).await;
                }
                continue;
            }
            match self.ask(name).await {
                Some(true) => {
                    pulled.insert(name);
                    added += 1;
                }
                Some(false) => warn!(%name, "listed by the site but not fetched"),
                None => busy += 1,
            }
        }
        if busy > 0 {
            warn!(busy, "pull cap reached; left for the next mirror pass");
        }
        Ok(added)
    }

    pub fn spawn_mirror(self, every: Duration) {
        tokio::spawn(async move {
            let mut tick = tokio::time::interval(every);
            loop {
                tick.tick().await;
                match self.mirror().await {
                    Ok(0) => {}
                    Ok(n) => info!(added = n, "mirrored the live site release"),
                    Err(e) => warn!("mirror pass failed: {e:#}"),
                }
            }
        });
    }
}

/// A throwaway origin on 127.0.0.1:0 answering scripted bodies under `/_kbve/`.
#[cfg(test)]
pub(crate) mod origin {
    use std::collections::{HashMap, HashSet};
    use std::sync::{Arc, Mutex};
    use std::time::Duration;

    use axum::extract::{Path, State};
    use axum::http::StatusCode;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    #[derive(Clone, Default)]
    struct Seen {
        hits: Arc<Mutex<HashMap<String, usize>>>,
        now: Arc<Mutex<(usize, usize)>>,
        gated: Arc<Mutex<HashSet<String>>>,
        open: Arc<tokio::sync::Notify>,
    }

    pub struct Origin {
        pub url: String,
        seen: Seen,
    }

    impl Origin {
        pub fn hits(&self, path: &str) -> usize {
            self.seen
                .hits
                .lock()
                .unwrap()
                .get(path)
                .copied()
                .unwrap_or(0)
        }

        pub fn total(&self) -> usize {
            self.seen.hits.lock().unwrap().values().sum()
        }

        pub fn most_at_once(&self) -> usize {
            self.seen.now.lock().unwrap().1
        }

        /// Holds every answer for `path` until `open`.
        pub fn gate(&self, path: &str) {
            self.seen.gated.lock().unwrap().insert(path.to_string());
        }

        pub fn open(&self) {
            self.seen.gated.lock().unwrap().clear();
            self.seen.open.notify_waiters();
        }
    }

    /// Polls `cond` until it holds, failing the test after five seconds.
    pub async fn until(mut cond: impl FnMut() -> bool) {
        tokio::time::timeout(Duration::from_secs(5), async {
            while !cond() {
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
        })
        .await
        .expect("condition never held");
    }

    pub async fn spawn(routes: &[(&str, u16, &[u8])], delay: Duration) -> Origin {
        let routes: Arc<HashMap<String, (u16, Vec<u8>)>> = Arc::new(
            routes
                .iter()
                .map(|(p, s, b)| (p.to_string(), (*s, b.to_vec())))
                .collect(),
        );
        let seen = Seen::default();
        let app = axum::Router::new()
            .route(
                "/_kbve/{*path}",
                axum::routing::get(move |State(seen): State<Seen>, Path(path): Path<String>| {
                    let routes = routes.clone();
                    async move {
                        *seen.hits.lock().unwrap().entry(path.clone()).or_default() += 1;
                        {
                            let mut now = seen.now.lock().unwrap();
                            now.0 += 1;
                            now.1 = now.1.max(now.0);
                        }
                        tokio::time::sleep(delay).await;
                        loop {
                            let opened = seen.open.notified();
                            if !seen.gated.lock().unwrap().contains(&path) {
                                break;
                            }
                            opened.await;
                        }
                        seen.now.lock().unwrap().0 -= 1;
                        match routes.get(&path) {
                            Some((status, body)) => {
                                (StatusCode::from_u16(*status).unwrap(), body.clone())
                            }
                            None => (StatusCode::NOT_FOUND, b"not found".to_vec()),
                        }
                    }
                }),
            )
            .with_state(seen.clone());
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        tokio::spawn(async move { axum::serve(listener, app).await });
        Origin { url, seen }
    }

    /// An origin whose every answer is a 200 with a chunked body that never ends.
    pub async fn endless() -> String {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        tokio::spawn(async move {
            while let Ok((mut sock, _)) = listener.accept().await {
                tokio::spawn(async move {
                    let mut buf = [0u8; 4096];
                    let _ = sock.read(&mut buf).await;
                    let head = b"HTTP/1.1 200 OK\r\ntransfer-encoding: chunked\r\n\r\n";
                    if sock.write_all(head).await.is_err() {
                        return;
                    }
                    let mut chunk = b"10000\r\n".to_vec();
                    chunk.extend(std::iter::repeat_n(b'x', 0x10000));
                    chunk.extend(b"\r\n");
                    while sock.write_all(&chunk).await.is_ok() {}
                });
            }
        });
        url
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_one_safe_segment() {
        assert!(valid_name("chat.DoqJWQMx.js"));
        assert!(valid_name("ws-worker-CttsALR6.js.br"));
        assert!(!valid_name(""));
        assert!(!valid_name(".release"));
        assert!(!valid_name("../secret"));
        assert!(!valid_name("a/b.js"));
        assert!(!valid_name("a..b.js"));
        assert!(!valid_name("a%2fb.js"));
        assert!(!valid_name(&"a".repeat(201)));
    }

    #[test]
    fn paths_reach_only_known_subdirectories() {
        assert!(valid_path("a.js"));
        assert!(valid_path("fonts/ecd403dd7becb01d.woff2"));
        assert!(!valid_path("other/a.js"));
        assert!(!valid_path("fonts/../a.js"));
        assert!(!valid_path("fonts/a/b.woff2"));
        assert!(!valid_path("fonts/"));
    }

    #[tokio::test]
    async fn a_subdirectory_file_lands_in_its_directory() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(dir.path().to_path_buf(), "http://127.0.0.1:9".into()).unwrap();
        store.write_once("fonts/a.woff2", b"font").await.unwrap();
        assert!(store.has("fonts/a.woff2"));
        assert_eq!(
            std::fs::read(dir.path().join("fonts/a.woff2")).unwrap(),
            b"font"
        );
    }

    #[tokio::test]
    async fn a_written_file_is_never_replaced() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(dir.path().to_path_buf(), "http://127.0.0.1:9".into()).unwrap();
        store.write_once("a.js", b"first").await.unwrap();
        store.write_once("a.js", b"second").await.unwrap();
        assert_eq!(std::fs::read(dir.path().join("a.js")).unwrap(), b"first");
        let leftovers = std::fs::read_dir(dir.path())
            .unwrap()
            .filter(|e| {
                e.as_ref()
                    .unwrap()
                    .file_name()
                    .to_string_lossy()
                    .starts_with(".tmp-")
            })
            .count();
        assert_eq!(leftovers, 0);
    }

    #[tokio::test]
    async fn a_temp_name_another_writer_holds_is_left_alone() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(dir.path().to_path_buf(), "http://127.0.0.1:9".into()).unwrap();
        let theirs = dir.path().join(format!(".tmp-{}-0-a.js", store.tag));
        std::fs::write(&theirs, "the other replica's").unwrap();
        store.write_once("a.js", b"ours").await.unwrap();
        assert_eq!(std::fs::read(dir.path().join("a.js")).unwrap(), b"ours");
        assert_eq!(std::fs::read(&theirs).unwrap(), b"the other replica's");
    }

    #[test]
    fn replicas_name_their_temp_files_apart() {
        assert_ne!(writer_tag(), writer_tag());
    }

    #[tokio::test]
    async fn concurrent_misses_for_one_bundle_share_one_fetch() {
        let dir = tempfile::tempdir().unwrap();
        let origin = origin::spawn(
            &[
                ("x.js", 200, b"x"),
                ("x.js.br", 200, b"br"),
                ("x.js.gz", 200, b"gz"),
            ],
            Duration::from_millis(200),
        )
        .await;
        let store = Store::new(dir.path().to_path_buf(), origin.url.clone()).unwrap();
        let callers: Vec<_> = (0..50)
            .map(|_| {
                let store = store.clone();
                tokio::spawn(async move { store.ensure("x.js").await })
            })
            .collect();
        for c in callers {
            assert!(c.await.unwrap());
        }
        origin::until(|| store.has("x.js.br") && store.has("x.js.gz")).await;
        assert_eq!(origin.hits("x.js"), 1);
        assert_eq!(origin.hits("x.js.br"), 1);
        assert_eq!(origin.hits("x.js.gz"), 1);
        assert!(store.inflight.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn origin_fetches_in_flight_are_bounded() {
        let dir = tempfile::tempdir().unwrap();
        let origin = origin::spawn(&[], Duration::from_millis(100)).await;
        let store = Store::new(dir.path().to_path_buf(), origin.url.clone()).unwrap();
        let callers: Vec<_> = (0..MAX_FETCHES * 3)
            .map(|i| {
                let store = store.clone();
                tokio::spawn(async move { store.ensure(&format!("n{i}.js")).await })
            })
            .collect();
        for c in callers {
            assert!(!c.await.unwrap());
        }
        assert_eq!(origin.most_at_once(), MAX_FETCHES);
    }

    #[tokio::test]
    async fn an_endless_body_is_refused_while_it_streams() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(dir.path().to_path_buf(), origin::endless().await).unwrap();
        let held = tokio::time::timeout(Duration::from_secs(10), store.ensure("big.js"))
            .await
            .expect("the cap stops the read");
        assert!(!held);
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);
    }

    #[tokio::test]
    async fn a_200_is_stored_with_its_precompressed_copies() {
        let dir = tempfile::tempdir().unwrap();
        let origin = origin::spawn(
            &[
                ("a.js", 200, b"plain"),
                ("a.js.br", 200, b"brotli"),
                ("a.js.gz", 200, b"gzip"),
            ],
            Duration::ZERO,
        )
        .await;
        let store = Store::new(dir.path().to_path_buf(), origin.url.clone()).unwrap();
        assert!(store.ensure("a.js").await);
        origin::until(|| store.has("a.js.br") && store.has("a.js.gz")).await;
        for (file, body) in [
            ("a.js", "plain"),
            ("a.js.br", "brotli"),
            ("a.js.gz", "gzip"),
        ] {
            assert_eq!(
                std::fs::read_to_string(dir.path().join(file)).unwrap(),
                body
            );
        }
        assert!(store.ensure("a.js").await);
        assert_eq!(origin.hits("a.js"), 1);
    }

    #[tokio::test]
    async fn a_404_or_a_5xx_stores_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let origin = origin::spawn(&[("boom.js", 500, b"error page")], Duration::ZERO).await;
        let store = Store::new(dir.path().to_path_buf(), origin.url.clone()).unwrap();
        assert!(!store.ensure("gone.js").await);
        assert!(!store.ensure("boom.js").await);
        assert_eq!(origin.hits("gone.js"), 1);
        assert_eq!(origin.hits("boom.js"), 1);
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);
    }

    #[tokio::test]
    async fn a_body_past_the_cap_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let origin = origin::spawn(&[("big.js", 200, &[b'x'; 64])], Duration::ZERO).await;
        let mut store = Store::new(dir.path().to_path_buf(), origin.url.clone()).unwrap();
        store.max_bytes = 16;
        assert!(!store.ensure("big.js").await);
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);
    }

    #[tokio::test]
    async fn the_mirror_copies_only_listed_names_it_lacks() {
        let dir = tempfile::tempdir().unwrap();
        let list = b"a.js\n.hidden\n../up.js\nfonts/f.woff2\nheld.js\n  b.js  \n\n";
        let origin = origin::spawn(
            &[
                (RELEASE_LIST, 200, list),
                ("a.js", 200, b"a"),
                ("b.js", 200, b"b"),
                ("held.js", 200, b"new"),
                (".hidden", 200, b"h"),
                ("fonts/f.woff2", 200, b"f"),
            ],
            Duration::ZERO,
        )
        .await;
        let store = Store::new(dir.path().to_path_buf(), origin.url.clone()).unwrap();
        store.write_once("held.js", b"old").await.unwrap();
        assert_eq!(store.mirror().await.unwrap(), 2);
        assert_eq!(
            std::fs::read_to_string(dir.path().join("a.js")).unwrap(),
            "a"
        );
        assert_eq!(
            std::fs::read_to_string(dir.path().join("b.js")).unwrap(),
            "b"
        );
        assert_eq!(
            std::fs::read_to_string(dir.path().join("held.js")).unwrap(),
            "old"
        );
        assert_eq!(origin.hits("held.js"), 0);
        assert_eq!(origin.hits(".hidden"), 0);
        assert_eq!(origin.hits("fonts/f.woff2"), 0);
        assert!(!dir.path().join(".hidden").exists());
        assert!(!dir.path().join("fonts").exists());
    }

    #[tokio::test]
    async fn the_mirror_fetches_each_copy_once_and_heals_old_ones() {
        let dir = tempfile::tempdir().unwrap();
        let list = b"x.js\nx.js.br\nx.js.gz\nold.js.br\n";
        let origin = origin::spawn(
            &[
                (RELEASE_LIST, 200, list),
                ("x.js", 200, b"x"),
                ("x.js.br", 200, b"xb"),
                ("x.js.gz", 200, b"xg"),
                ("old.js.br", 200, b"ob"),
            ],
            Duration::ZERO,
        )
        .await;
        let store = Store::new(dir.path().to_path_buf(), origin.url.clone()).unwrap();
        store.write_once("old.js", b"o").await.unwrap();
        store.mirror().await.unwrap();
        let d = dir.path().to_path_buf();
        origin::until(|| {
            ["x.js.br", "x.js.gz", "old.js.br"]
                .iter()
                .all(|n| d.join(n).exists())
        })
        .await;
        tokio::time::sleep(Duration::from_millis(50)).await;
        for n in ["x.js", "x.js.br", "x.js.gz", "old.js.br"] {
            assert_eq!(origin.hits(n), 1, "{n}");
        }
    }

    #[tokio::test]
    async fn a_failed_rename_leaves_no_temp_file() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(dir.path().to_path_buf(), "http://127.0.0.1:9".into()).unwrap();
        std::fs::create_dir_all(dir.path().join("a.js/in")).unwrap();
        assert!(store.write_once("a.js", b"a").await.is_err());
        let names: Vec<_> = std::fs::read_dir(dir.path())
            .unwrap()
            .map(|e| e.unwrap().file_name())
            .collect();
        assert_eq!(names, ["a.js"]);
    }

    #[tokio::test]
    async fn a_pull_outlives_the_callers_who_left_it() {
        let dir = tempfile::tempdir().unwrap();
        let origin = origin::spawn(&[("x.js", 200, b"x")], Duration::from_millis(300)).await;
        let store = Store::new(dir.path().to_path_buf(), origin.url.clone()).unwrap();
        let first = {
            let store = store.clone();
            tokio::spawn(async move { store.ensure("x.js").await })
        };
        let second = {
            let store = store.clone();
            tokio::spawn(async move { store.ensure("x.js").await })
        };
        tokio::time::sleep(Duration::from_millis(100)).await;
        first.abort();
        second.abort();
        tokio::time::sleep(Duration::from_millis(50)).await;
        assert!(store.ensure("x.js").await);
        assert_eq!(origin.hits("x.js"), 1);
    }

    #[tokio::test]
    async fn a_mirror_pass_and_a_request_share_one_fetch() {
        let dir = tempfile::tempdir().unwrap();
        let origin = origin::spawn(
            &[(RELEASE_LIST, 200, b"x.js\n"), ("x.js", 200, b"x")],
            Duration::from_millis(200),
        )
        .await;
        let store = Store::new(dir.path().to_path_buf(), origin.url.clone()).unwrap();
        let request = {
            let store = store.clone();
            tokio::spawn(async move {
                tokio::time::sleep(Duration::from_millis(250)).await;
                store.ensure("x.js").await
            })
        };
        store.mirror().await.unwrap();
        assert!(request.await.unwrap());
        assert_eq!(origin.hits("x.js"), 1);
    }

    #[tokio::test]
    async fn callers_are_answered_before_the_precompressed_copies_arrive() {
        let dir = tempfile::tempdir().unwrap();
        let origin = origin::spawn(
            &[
                ("x.js", 200, b"x"),
                ("x.js.br", 200, b"br"),
                ("x.js.gz", 200, b"gz"),
            ],
            Duration::ZERO,
        )
        .await;
        origin.gate("x.js.br");
        let store = Store::new(dir.path().to_path_buf(), origin.url.clone()).unwrap();
        let held = tokio::time::timeout(Duration::from_secs(5), store.ensure("x.js"))
            .await
            .expect("answered while x.js.br is held back");
        assert!(held);
        origin::until(|| origin.hits("x.js.br") == 1).await;
        assert!(!store.has("x.js.br"));
        origin.open();
        origin::until(|| store.has("x.js.br") && store.has("x.js.gz")).await;
    }

    #[tokio::test]
    async fn a_miss_past_the_pull_cap_is_turned_away() {
        let dir = tempfile::tempdir().unwrap();
        let origin = origin::spawn(&[], Duration::ZERO).await;
        for i in 0..MAX_PULLS {
            origin.gate(&format!("n{i}.js"));
        }
        let store = Store::new(dir.path().to_path_buf(), origin.url.clone()).unwrap();
        let callers: Vec<_> = (0..MAX_PULLS)
            .map(|i| {
                let store = store.clone();
                tokio::spawn(async move { store.ask(&format!("n{i}.js")).await })
            })
            .collect();
        origin::until(|| store.inflight.lock().unwrap().len() == MAX_PULLS).await;
        let refused = tokio::time::timeout(Duration::from_secs(5), store.ask("one-more.js")).await;
        assert_eq!(refused, Ok(None));
        origin.open();
        for c in callers {
            assert_eq!(c.await.unwrap(), Some(false));
        }
        assert_eq!(origin.hits("one-more.js"), 0);
    }

    #[tokio::test]
    async fn a_pull_nobody_waits_on_gives_up_its_place_in_line() {
        let dir = tempfile::tempdir().unwrap();
        let origin = origin::spawn(&[], Duration::ZERO).await;
        let names = MAX_FETCHES * 3;
        for i in 0..names {
            origin.gate(&format!("n{i}.js"));
        }
        let store = Store::new(dir.path().to_path_buf(), origin.url.clone()).unwrap();
        let callers: Vec<_> = (0..names)
            .map(|i| {
                let store = store.clone();
                tokio::spawn(async move { store.ask(&format!("n{i}.js")).await })
            })
            .collect();
        origin::until(|| {
            origin.total() == MAX_FETCHES && store.inflight.lock().unwrap().len() == names
        })
        .await;
        for c in &callers {
            c.abort();
        }
        origin::until(|| store.inflight.lock().unwrap().len() == MAX_FETCHES).await;
        origin.open();
        origin::until(|| store.inflight.lock().unwrap().is_empty()).await;
        assert_eq!(origin.total(), MAX_FETCHES);
    }

    #[tokio::test]
    async fn a_pull_that_panics_still_leaves_the_map() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(dir.path().to_path_buf(), "http://127.0.0.1:9".into()).unwrap();
        let pull: Pull = Arc::new(watch::channel(None).0);
        let mut rx = pull.subscribe();
        store
            .inflight
            .lock()
            .unwrap()
            .insert("x.js".into(), pull.clone());
        let task = {
            let store = store.clone();
            tokio::spawn(async move {
                let _leave = Leave {
                    store: &store,
                    name: "x.js",
                    pull: &pull,
                };
                panic!("pull failed");
            })
        };
        assert!(task.await.is_err());
        assert!(store.inflight.lock().unwrap().is_empty());
        assert!(rx.wait_for(Option::is_some).await.is_err());
    }

    #[tokio::test]
    async fn an_unreachable_origin_is_a_miss_not_a_panic() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(dir.path().to_path_buf(), "http://127.0.0.1:9".into()).unwrap();
        assert!(!store.ensure("missing.js").await);
        assert!(!store.ensure("../etc/passwd").await);
    }
}
