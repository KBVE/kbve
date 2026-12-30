use crate::vpn::http_client;
use crate::{config, mover, state, vpn, webseed};
use std::collections::HashMap;
use std::net::IpAddr;
use std::path::PathBuf;
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use librqbit::api::TorrentIdOrHash;
use librqbit::{
    AddTorrent, AddTorrentOptions, AddTorrentResponse, ManagedTorrent, Session,
    SessionPersistenceConfig,
};
use tokio::io::{AsyncRead, AsyncSeek};
use tokio::sync::Notify;
use tokio::task::JoinHandle;

pub fn parse_forwarded_port(raw: &str) -> Option<u16> {
    match raw.trim().parse::<u16>() {
        Ok(p) if p != 0 => Some(p),
        _ => None,
    }
}

async fn await_forwarded_port(
    path: &std::path::Path,
    wait_secs: u64,
    stable_secs: u64,
) -> Option<u16> {
    let mut waited = 0u64;
    let mut current = loop {
        if let Ok(raw) = std::fs::read_to_string(path)
            && let Some(port) = parse_forwarded_port(&raw)
        {
            break port;
        }
        if waited >= wait_secs {
            return None;
        }
        tokio::time::sleep(Duration::from_secs(1)).await;
        waited += 1;
    };
    let mut steady = 0u64;
    let cap = stable_secs.saturating_mul(2);
    let mut elapsed = 0u64;
    while steady < stable_secs && elapsed < cap {
        tokio::time::sleep(Duration::from_secs(1)).await;
        elapsed += 1;
        match std::fs::read_to_string(path)
            .ok()
            .and_then(|r| parse_forwarded_port(&r))
        {
            Some(p) if p == current => steady += 1,
            Some(p) => {
                tracing::info!(
                    from = current,
                    to = p,
                    "forwarded port changed during startup; re-stabilizing"
                );
                current = p;
                steady = 0;
            }
            None => steady = 0,
        }
    }
    Some(current)
}

pub async fn forwarded_port_watch_loop(
    engine: Engine,
    interval_secs: u64,
    restart: Arc<Notify>,
    restart_on_change: bool,
) {
    if engine.bt_port_file.is_none() {
        return;
    }
    let interval = Duration::from_secs(interval_secs.max(5));
    let started = now_secs();
    let mut last_forwarded: Option<u16> = engine.forwarded_port();
    let mut mismatches = 0u32;
    tracing::info!(
        initial = ?last_forwarded,
        restart_on_change,
        "forwarded-port watcher started (observe mode: logs rotation rate without tearing down the session)"
    );
    loop {
        tokio::time::sleep(interval).await;
        let forwarded = engine.forwarded_port();
        if forwarded != last_forwarded {
            let rotations = engine.port_rotations.fetch_add(1, Ordering::Relaxed) + 1;
            let elapsed = now_secs().saturating_sub(started).max(1);
            let per_hour = (rotations as f64) * 3600.0 / (elapsed as f64);
            tracing::warn!(
                from = ?last_forwarded,
                to = ?forwarded,
                rotations,
                elapsed_secs = elapsed,
                rotations_per_hour = per_hour,
                "vpn_forwarded_port_rotated: Proton changed the NAT-PMP forwarded port"
            );
            last_forwarded = forwarded;
        }
        if !restart_on_change {
            continue;
        }
        match (forwarded, engine.bt_listen_port()) {
            (Some(f), Some(listen)) if f != listen => {
                mismatches += 1;
                tracing::warn!(
                    forwarded = f,
                    listen,
                    mismatches,
                    "VPN forwarded port no longer matches BitTorrent listener"
                );
                if mismatches >= 2 {
                    tracing::warn!(
                        forwarded = f,
                        listen,
                        "vpn_forwarded_port_changed: restarting to rebind listener to the forwarded port"
                    );
                    restart.notify_one();
                    return;
                }
            }
            _ => mismatches = 0,
        }
    }
}

use crate::util::now_secs;

static ADD_COUNTER: AtomicU64 = AtomicU64::new(0);

enum Source {
    Magnet(String),
    File(Vec<u8>),
}

impl Source {
    /// The info hash and name are read before anything enters the session, so
    /// every fetch is claimed first.
    async fn read(source: &str, trackers: &[String]) -> anyhow::Result<(String, String, Self)> {
        let bare = source.len() == 40 && source.bytes().all(|b| b.is_ascii_hexdigit());
        let magnet = if bare {
            format!("magnet:?xt=urn:btih:{source}")
        } else {
            source.to_string()
        };
        if let Some((id, name)) = librqbit::Magnet::parse(&magnet)
            .ok()
            .and_then(|m| m.as_id20().map(|h| (h.as_string(), m.name.clone())))
        {
            let name = name.unwrap_or_else(|| id.clone());
            let source = Self::Magnet(magnet_with_trackers(&magnet, trackers));
            return Ok((id, name, source));
        }
        if !(source.starts_with("http://") || source.starts_with("https://")) {
            anyhow::bail!("not a magnet link or a .torrent URL");
        }
        let bytes = fetch_torrent_file(source).await?;
        let (id, name) = {
            let t = librqbit::torrent_from_bytes(&bytes)
                .map_err(|e| anyhow::anyhow!("not a torrent file: {e}"))?;
            let name = t.info.data.name.as_ref();
            (
                t.info_hash.as_string(),
                name.map(|n| String::from_utf8_lossy(n.as_ref()).into_owned()),
            )
        };
        let name = name.unwrap_or_else(|| id.clone());
        Ok((id, name, Self::File(bytes)))
    }

    fn kind(&self) -> &'static str {
        match self {
            Self::Magnet(_) => "magnet",
            Self::File(_) => "url",
        }
    }

    fn torrent(&self) -> AddTorrent<'_> {
        match self {
            Self::Magnet(m) => AddTorrent::from_url(m.as_str()),
            Self::File(b) => AddTorrent::from_bytes(b.clone()),
        }
    }
}

const MAX_TORRENT_FILE: usize = 16 * 1024 * 1024;

async fn fetch_torrent_file(url: &str) -> anyhow::Result<Vec<u8>> {
    let mut resp = http_client()
        .get(url)
        .timeout(Duration::from_secs(60))
        .send()
        .await?
        .error_for_status()?;
    let mut bytes = Vec::new();
    while let Some(chunk) = resp.chunk().await? {
        if bytes.len() + chunk.len() > MAX_TORRENT_FILE {
            anyhow::bail!("the .torrent file is over {MAX_TORRENT_FILE} bytes");
        }
        bytes.extend_from_slice(&chunk);
    }
    Ok(bytes)
}

/// The size of what is fetched. Until a torrent is checked the session counts all
/// of it, and a fetch is charged by this.
fn fetched_total(handle: &ManagedTorrent, s: &librqbit::TorrentStats) -> u64 {
    use librqbit::TorrentStatsState as S;
    match (s.state, handle.only_files()) {
        (S::Initializing { .. } | S::Error, Some(only)) => handle
            .with_metadata(|m| {
                only.iter()
                    .filter_map(|&i| m.file_infos.get(i))
                    .map(|f| f.len)
                    .sum()
            })
            .unwrap_or(0),
        _ => s.total_bytes,
    }
}

/// What was not asked for, of which the session may have written the ends.
fn drop_unselected(handle: &ManagedTorrent, out_dir: &std::path::Path) {
    let Some(only) = handle.only_files() else {
        return;
    };
    let only: std::collections::HashSet<usize> = only.into_iter().collect();
    let rest = handle.with_metadata(|m| {
        m.file_infos
            .iter()
            .enumerate()
            // Padding is never written, and may be named like a file that is.
            .filter(|(i, f)| !only.contains(i) && !f.attrs.padding)
            .map(|(_, f)| f.relative_filename.clone())
            .collect::<Vec<_>>()
    });
    for name in rest.unwrap_or_default() {
        let _ = std::fs::remove_file(out_dir.join(&name));
        for dir in name
            .ancestors()
            .skip(1)
            .filter(|d| !d.as_os_str().is_empty())
        {
            // Only once it is empty.
            let _ = std::fs::remove_dir(out_dir.join(dir));
        }
    }
}

fn no_metadata_reason(timeout: Duration) -> String {
    format!(
        "could not resolve torrent metadata within {}s — no peers responded (dead magnet or unreachable trackers)",
        timeout.as_secs()
    )
}

fn unique_subdir() -> String {
    let n = ADD_COUNTER.fetch_add(1, Ordering::Relaxed);
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    format!("{nanos}-{n}")
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum VpnAction {
    None,
    Pause,
    Resume,
}

pub fn next_vpn_action(prev_ok: bool, now_ok: bool) -> VpnAction {
    match (prev_ok, now_ok) {
        (true, false) => VpnAction::Pause,
        (false, true) => VpnAction::Resume,
        _ => VpnAction::None,
    }
}

#[derive(Clone)]
pub struct Engine {
    session: Arc<Session>,
    store: state::StateStore,
    active_dir: PathBuf,
    library_dir: PathBuf,
    vpn_check_urls: Vec<String>,
    pod_ips: Vec<IpAddr>,
    node_ips: Vec<IpAddr>,
    gluetun_url: Option<String>,
    vpn_watch: Arc<tokio::sync::Mutex<vpn::Watch>>,
    vpn_exit: Arc<Mutex<Option<vpn::Exit>>>,
    vpn_ok: Arc<AtomicBool>,
    vpn_fail_streak: Arc<AtomicU32>,
    active_leech: Arc<Mutex<HashMap<String, u32>>>,
    drain: Arc<Notify>,
    landed: Arc<Notify>,
    /// Serialises claiming an id against deleting it.
    ops: Arc<tokio::sync::Mutex<()>>,
    resolving: Arc<Mutex<HashMap<String, JoinHandle<()>>>>,
    /// The web seeds of running fetches, and where their torrents are kept.
    bridges: Arc<Mutex<HashMap<String, webseed::Bridge>>>,
    web_dir: PathBuf,
    metadata_timeout: Duration,
    stall_timeout: Duration,
    stall_connected_timeout: Duration,
    stall_check: Duration,
    stall_recovery_attempts: u32,
    trackers: Arc<Mutex<Arc<Vec<String>>>>,
    bt_port_file: Option<PathBuf>,
    port_rotations: Arc<AtomicU64>,
}

const LEECH_DRAIN_CAP: Duration = Duration::from_secs(6 * 3600);

pub fn is_stalled(
    prev_bytes: u64,
    cur_bytes: u64,
    idle_secs: u64,
    stall_timeout_secs: u64,
) -> bool {
    cur_bytes <= prev_bytes && idle_secs >= stall_timeout_secs
}

/// Connected but silent peers are choked or dead sockets, not an empty swarm, so
/// they get the longer budget for a re-dial.
pub fn stall_budget_secs(peers_live: usize, dry_secs: u64, connected_secs: u64) -> u64 {
    if peers_live > 0 {
        connected_secs.max(dry_secs)
    } else {
        dry_secs
    }
}

#[derive(serde::Serialize)]
pub struct TorrentLive {
    pub id: String,
    pub progress_bytes: u64,
    pub total_bytes: u64,
    pub finished: bool,
    pub download_mbps: f64,
    pub upload_mbps: f64,
    pub peers_live: usize,
    pub peers_seen: usize,
    pub peers_connecting: usize,
}

fn magnet_with_trackers(source: &str, trackers: &[String]) -> String {
    if trackers.is_empty() {
        return source.to_string();
    }
    match url::Url::parse(source) {
        Ok(mut u) => {
            {
                let mut qp = u.query_pairs_mut();
                for t in trackers {
                    qp.append_pair("tr", t);
                }
            }
            u.to_string()
        }
        Err(_) => source.to_string(),
    }
}

fn leeching_meta(
    id: &str,
    name: &str,
    out_dir: &std::path::Path,
    account_id: Option<String>,
) -> state::Metadata {
    state::Metadata {
        id: id.to_string(),
        name: name.to_string(),
        path: String::new(),
        size: 0,
        completed_at: None,
        last_access: now_secs(),
        state: state::TorrentState::Leeching,
        error: None,
        active_path: Some(out_dir.to_string_lossy().into_owned()),
        added_at: now_secs(),
        account_id,
        billed_credits: None,
        billed_at: None,
        refunded_at: None,
        billing_error: None,
    }
}

impl Engine {
    pub async fn start(cfg: &config::Config, store: state::StateStore) -> anyhow::Result<Self> {
        let ip = vpn::preflight(cfg).await?;
        tracing::info!(%ip, "vpn preflight ok");
        Self::open(cfg, store, true).await
    }

    /// No VPN check, DHT or listener, so a test can hold a real engine.
    #[cfg(test)]
    pub(crate) async fn offline(
        cfg: &config::Config,
        store: state::StateStore,
    ) -> anyhow::Result<Self> {
        Self::open(cfg, store, false).await
    }

    async fn open(
        cfg: &config::Config,
        store: state::StateStore,
        online: bool,
    ) -> anyhow::Result<Self> {
        std::fs::create_dir_all(&cfg.active_dir)?;
        std::fs::create_dir_all(&cfg.library_dir)?;
        std::fs::create_dir_all(&cfg.session_dir)?;
        let forwarded_listen_port = match &cfg.bt_port_file {
            Some(path) => {
                match await_forwarded_port(path, cfg.bt_port_wait_secs, cfg.bt_port_stable_secs)
                    .await
                {
                    Some(port) => {
                        tracing::info!(port, "using VPN forwarded port for BitTorrent listener");
                        Some(port)
                    }
                    None => {
                        tracing::warn!(
                            path = %path.display(),
                            "forwarded-port file not ready; BitTorrent listener uses a random port (no inbound peers)"
                        );
                        None
                    }
                }
            }
            None => None,
        };
        // No inbound port behind the VPN, so the swarm is outbound only.
        let peer_opts = Some(librqbit::PeerConnectionOptions {
            connect_timeout: (cfg.peer_connect_timeout_secs > 0)
                .then(|| Duration::from_secs(cfg.peer_connect_timeout_secs)),
            read_write_timeout: (cfg.peer_read_write_timeout_secs > 0)
                .then(|| Duration::from_secs(cfg.peer_read_write_timeout_secs)),
            keep_alive_interval: (cfg.peer_keepalive_secs > 0)
                .then(|| Duration::from_secs(cfg.peer_keepalive_secs)),
            ..Default::default()
        });
        let connect = Some(librqbit::ConnectionOptions {
            peer_opts,
            ..Default::default()
        });
        let listen = Some(librqbit::ListenerOptions {
            listen_addr: (
                std::net::Ipv6Addr::UNSPECIFIED,
                forwarded_listen_port.unwrap_or(0),
            )
                .into(),
            enable_upnp_port_forwarding: false,
            ..Default::default()
        });
        let mut opts = librqbit::SessionOptions {
            fastresume: true,
            persistence: Some(SessionPersistenceConfig::Json {
                folder: Some(cfg.session_dir.clone()),
            }),
            ratelimits: librqbit::limits::LimitsConfig {
                upload_bps: cfg.upload_limit_bps.and_then(std::num::NonZeroU32::new),
                download_bps: None,
            },
            connect,
            listen,
            ..Default::default()
        };
        if !online {
            opts.dht = None;
            opts.listen = None;
        }
        if let Some(bps) = opts.ratelimits.upload_bps {
            tracing::info!(upload_bps = bps.get(), "seeding upload rate limit enabled");
        }
        let session = Session::new_with_opts(cfg.active_dir.clone(), opts).await?;
        let engine = Self {
            session,
            store,
            active_dir: cfg.active_dir.clone(),
            library_dir: cfg.library_dir.clone(),
            vpn_check_urls: cfg.vpn_check_urls.clone(),
            pod_ips: cfg.pod_ips.clone(),
            node_ips: cfg.node_ips.clone(),
            gluetun_url: cfg.gluetun_url.clone(),
            vpn_watch: Arc::new(tokio::sync::Mutex::new(vpn::Watch::started(
                now_secs(),
                cfg.vpn_ip_check_secs,
            ))),
            vpn_exit: Arc::new(Mutex::new(None)),
            vpn_ok: Arc::new(AtomicBool::new(true)),
            vpn_fail_streak: Arc::new(AtomicU32::new(0)),
            active_leech: Arc::new(Mutex::new(HashMap::new())),
            drain: Arc::new(Notify::new()),
            landed: Arc::new(Notify::new()),
            ops: Arc::new(tokio::sync::Mutex::new(())),
            resolving: Arc::new(Mutex::new(HashMap::new())),
            bridges: Arc::default(),
            web_dir: cfg.active_dir.join(".web"),
            metadata_timeout: Duration::from_secs(cfg.metadata_timeout_secs),
            stall_timeout: Duration::from_secs(cfg.stall_timeout_secs),
            stall_connected_timeout: Duration::from_secs(cfg.stall_connected_timeout_secs),
            stall_check: Duration::from_secs(cfg.stall_check_secs.max(1)),
            stall_recovery_attempts: cfg.stall_recovery_attempts,
            trackers: Arc::new(Mutex::new(Arc::new(seed_trackers(
                &cfg.trackers_cache,
                &cfg.extra_trackers,
            )))),
            bt_port_file: cfg.bt_port_file.clone(),
            port_rotations: Arc::new(AtomicU64::new(0)),
        };
        engine.resume_on_start().await;
        Ok(engine)
    }

    pub fn vpn_ok(&self) -> bool {
        self.vpn_ok.load(Ordering::Relaxed)
    }

    fn all_handles(&self) -> Vec<Arc<ManagedTorrent>> {
        self.session
            .with_torrents(|it| it.map(|(_, h)| h.clone()).collect())
    }

    pub async fn vpn_recheck(&self) -> bool {
        let mut watch = self.vpn_watch.lock().await;
        let now = now_secs();
        let route = vpn::settled_route(&self.pod_ips).await;
        watch.saw_route(route, now);
        if let Some(url) = &self.gluetun_url {
            let exit = vpn::gluetun_exit(url).await;
            if let Some(e) = &exit
                && !vpn::is_vpn_ip(e.public_ip, &self.node_ips)
            {
                watch.heard(vpn::Outside::Leak(e.public_ip), now);
            }
            *self.vpn_exit.lock().unwrap() = exit;
        }
        if watch.should_ask(now) {
            let answer = vpn::ask_outside(&self.vpn_check_urls, &self.node_ips).await;
            tracing::info!(?answer, ?route, "vpn exit checked from outside");
            watch.heard(answer, now);
        }
        let prev_ok = self.vpn_ok.load(Ordering::Relaxed);
        let now_ok = watch.ok();
        self.vpn_fail_streak
            .store(watch.streak(), Ordering::Relaxed);
        self.vpn_ok.store(now_ok, Ordering::Relaxed);
        match next_vpn_action(prev_ok, now_ok) {
            VpnAction::Pause => {
                crate::telemetry::vpn_leak(&format!("{route:?}"));
                for h in self.all_handles() {
                    if let Err(e) = self.session.pause(&h).await {
                        tracing::warn!(error = %e, "torrent pause failed");
                    }
                }
            }
            VpnAction::Resume => {
                crate::telemetry::vpn_restored();
                // A finished torrent was paused to stop it seeding.
                for h in self
                    .all_handles()
                    .into_iter()
                    .filter(|h| !h.stats().finished)
                {
                    if let Err(e) = self.session.unpause(&h).await {
                        tracing::warn!(error = %e, "torrent unpause failed");
                    }
                }
            }
            VpnAction::None => {}
        }
        now_ok
    }

    /// Where a failed attempt left its partial payload, so a retry resumes it.
    fn partial_dir(&self, id: &str) -> Option<PathBuf> {
        let m = self.store.get(id)?;
        let dir = PathBuf::from(m.active_path?);
        (m.state == state::TorrentState::Failed && dir.is_dir()).then_some(dir)
    }

    fn claim(&self, meta: state::Metadata) -> anyhow::Result<bool> {
        match self.store.claim(meta)? {
            state::Claim::Claimed => Ok(true),
            state::Claim::Active => Ok(false),
            state::Claim::RefundPending => anyhow::bail!(
                "the failed attempt's refund is still being settled; try again in a minute"
            ),
        }
    }

    pub async fn add(&self, source: &str, account_id: Option<String>) -> anyhow::Result<String> {
        if !self.vpn_ok() {
            anyhow::bail!("vpn egress unavailable; refusing to add torrent");
        }
        let trackers = self.trackers.lock().unwrap().clone();
        let (id, name, source) = Source::read(source, &trackers).await?;
        let _ops = self.ops.lock().await;
        let out_dir = self
            .partial_dir(&id)
            .unwrap_or_else(|| self.active_dir.join(unique_subdir()));
        if !self.claim(leeching_meta(&id, &name, &out_dir, account_id))? {
            tracing::info!(id = %id, "add ignored: torrent already active (idempotent)");
            return Ok(id);
        }
        crate::telemetry::torrent_added(&id, source.kind());
        let this = self.clone();
        let id_bg = id.clone();
        let task = tokio::spawn(async move {
            this.resolve_and_watch(source, trackers, out_dir, id_bg, name)
                .await;
        });
        self.resolving.lock().unwrap().insert(id.clone(), task);
        Ok(id)
    }

    async fn resolve_and_watch(
        &self,
        source: Source,
        trackers: Arc<Vec<String>>,
        out_dir: PathBuf,
        id: String,
        name: String,
    ) {
        let reason = match tokio::time::timeout(
            self.metadata_timeout,
            self.resolve(&source, &trackers, &out_dir, &id),
        )
        .await
        {
            Ok(Ok(handle)) => {
                self.spawn_completion_watcher(handle, out_dir, id, name);
                return;
            }
            Ok(Err(e)) => format!("could not add torrent: {e}"),
            Err(_) => no_metadata_reason(self.metadata_timeout),
        };
        self.fail_fetch(&id, &out_dir, "metadata", &reason, false)
            .await;
    }

    async fn resolve(
        &self,
        source: &Source,
        trackers: &[String],
        out_dir: &std::path::Path,
        id: &str,
    ) -> anyhow::Result<Arc<ManagedTorrent>> {
        let web = self.web_seeds(source, id).await;
        if web.is_none() {
            self.end_web_seeds(id);
        }
        for attempt in 0..3u64 {
            tokio::time::sleep(Duration::from_millis(500 * attempt)).await;
            let opts = AddTorrentOptions {
                initial_peers: web.as_ref().map(|(peers, _)| peers.clone()),
                only_files: web.as_ref().and_then(|(_, files)| files.clone()),
                output_folder: Some(out_dir.to_string_lossy().into_owned()),
                trackers: (!trackers.is_empty()).then(|| trackers.to_vec()),
                overwrite: true,
                ..Default::default()
            };
            let resp = self
                .session
                .add_torrent(source.torrent(), Some(opts))
                .await?;
            match resp {
                // Two adds racing for one session id can be answered with the
                // other's torrent.
                AddTorrentResponse::Added(_, h) if h.info_hash().as_string() == id => return Ok(h),
                // A leftover writes to some other directory.
                AddTorrentResponse::AlreadyManaged(_, h) if h.info_hash().as_string() == id => {
                    delete_from_session(&self.session, id, false).await;
                }
                _ => {}
            }
        }
        anyhow::bail!("the session kept answering with another torrent; try again")
    }

    /// A peer for the torrent's web seeds, and which of its files to take.
    async fn web_seeds(
        &self,
        source: &Source,
        id: &str,
    ) -> Option<(Vec<std::net::SocketAddr>, Option<Vec<usize>>)> {
        let Source::File(bytes) = source else {
            return None;
        };
        let seeds = webseed::Seeds::read(bytes)?;
        let files = seeds.choose().await;
        let hash = librqbit::torrent_from_bytes(bytes).ok()?.info_hash.0;
        let mut peers = Vec::new();
        match webseed::Bridge::start(seeds, files.clone(), hash).await {
            Ok(bridge) => {
                peers.push(bridge.addr);
                self.bridges.lock().unwrap().insert(id.to_string(), bridge);
            }
            Err(e) => tracing::warn!(id = %id, error = %e, "web seeds could not be served"),
        }
        // A restart has to find the web seeds again, which the session forgets.
        let kept = async {
            tokio::fs::create_dir_all(&self.web_dir).await?;
            let part = self.web_dir.join(format!("{id}.part"));
            tokio::fs::write(&part, bytes).await?;
            tokio::fs::rename(&part, self.web_torrent(id)).await
        };
        if let Err(e) = kept.await {
            tracing::warn!(id = %id, error = %e, "web seeds will not survive a restart");
        }
        tracing::info!(id = %id, "fetching from web seeds too");
        Some((peers, files))
    }

    fn web_torrent(&self, id: &str) -> PathBuf {
        self.web_dir.join(format!("{id}.torrent"))
    }

    fn end_web_seeds(&self, id: &str) {
        self.bridges.lock().unwrap().remove(id);
        let _ = std::fs::remove_file(self.web_torrent(id));
    }

    /// Whether the entry still belongs to the fetch writing to `out_dir`: it may
    /// have been deleted, or deleted and added again, since.
    fn owns(&self, id: &str, out_dir: &std::path::Path) -> bool {
        self.store
            .get(id)
            .and_then(|m| m.active_path)
            .is_some_and(|p| std::path::Path::new(&p) == out_dir)
    }

    /// Ends a fetch. The session lets go first, so a retry claiming the entry
    /// is not handed a torrent about to be deleted.
    async fn fail_fetch(
        &self,
        id: &str,
        out_dir: &std::path::Path,
        phase: &str,
        reason: &str,
        delete_files: bool,
    ) {
        let _ops = self.ops.lock().await;
        if !self.owns(id, out_dir) {
            return;
        }
        delete_from_session(&self.session, id, delete_files).await;
        self.end_web_seeds(id);
        crate::telemetry::torrent_failed(id, phase, reason);
        let _ = self.store.update(id, |m| {
            m.state = state::TorrentState::Failed;
            m.error = Some(reason.to_string());
            ((), true)
        });
    }

    fn spawn_completion_watcher(
        &self,
        handle: Arc<ManagedTorrent>,
        out_dir: PathBuf,
        id: String,
        name: String,
    ) {
        let this = self.clone();
        tokio::spawn(async move { this.watch(handle, out_dir, id, name).await });
    }

    async fn watch(&self, handle: Arc<ManagedTorrent>, out_dir: PathBuf, id: String, name: String) {
        if let Err(e) = self.wait_for_check(&handle, &out_dir, &id).await {
            self.fail_fetch(
                &id,
                &out_dir,
                "check",
                &format!("could not check the payload: {e}"),
                false,
            )
            .await;
            return;
        }

        if let Err(e) = self.wait_for_payload(&handle, &out_dir, &id).await {
            self.fail_fetch(
                &id,
                &out_dir,
                "download",
                &format!("download failed: {e}"),
                false,
            )
            .await;
            return;
        }
        if !self.owns(&id, &out_dir) {
            return;
        }
        // The move and drain below can take hours; do not seed through
        // them. Readers use the file, so a paused torrent interrupts nothing.
        if let Err(e) = self.session.pause(&handle).await {
            tracing::debug!(id = %id, error = %e, "pause after completion failed");
        }
        let moved = {
            let _ops = self.ops.lock().await;
            if !self.owns(&id, &out_dir) {
                return;
            }
            drop_unselected(&handle, &out_dir);
            mover::move_completed(&out_dir, &self.library_dir).inspect(|moved| {
                self.mark_completed(&id, &name, moved);
                self.end_web_seeds(&id);
            })
        };
        match moved {
            Ok(moved) => {
                wait_leech_drained(&self.active_leech, &self.drain, &id).await;
                let _ops = self.ops.lock().await;
                let readded = self
                    .store
                    .get(&id)
                    .is_some_and(|m| std::path::Path::new(&m.path) != moved.dest);
                if !readded {
                    delete_from_session(&self.session, &id, false).await;
                }
            }
            Err(e) => {
                self.fail_fetch(&id, &out_dir, "move", &format!("move failed: {e}"), false)
                    .await;
            }
        }
    }

    fn mark_completed(&self, id: &str, name: &str, moved: &mover::Moved) {
        crate::telemetry::torrent_completed(id, moved.size);
        let now = now_secs();
        let saved = self.store.update(id, |m| {
            m.name = name.to_string();
            m.path = moved.dest.display().to_string();
            m.size = moved.size;
            m.completed_at = Some(now);
            m.last_access = now;
            m.state = state::TorrentState::Seeding;
            m.error = None;
            m.active_path = None;
            ((), true)
        });
        if let Err(e) = saved {
            tracing::error!(id = %id, error = %e, "completed entry could not be saved");
        }
        self.landed.notify_one();
    }

    /// Notified when a download has landed in the library.
    pub fn landed(&self) -> Arc<Notify> {
        self.landed.clone()
    }

    /// Hashing a resumed payload can outlast any sensible timeout, so there is none.
    async fn wait_for_check(
        &self,
        handle: &Arc<ManagedTorrent>,
        out_dir: &std::path::Path,
        id: &str,
    ) -> anyhow::Result<()> {
        let checked = handle.wait_until_initialized();
        tokio::pin!(checked);
        loop {
            tokio::select! {
                r = &mut checked => return r,
                _ = tokio::time::sleep(self.stall_check) => {}
            }
            if !self.owns(id, out_dir) {
                anyhow::bail!("fetch was removed");
            }
            self.follow_vpn(handle).await;
        }
    }

    /// Catches what the watchdog's pass over the session missed: a torrent
    /// added during it, or restored paused.
    async fn follow_vpn(&self, handle: &Arc<ManagedTorrent>) {
        use librqbit::TorrentStatsState as S;
        let state = handle.stats().state;
        let res = match (self.vpn_ok(), state) {
            (false, S::Live) => self.session.pause(handle).await,
            (true, S::Paused | S::Initializing { paused: true }) => {
                self.session.unpause(handle).await
            }
            _ => return,
        };
        if let Err(e) = res {
            tracing::warn!(error = %e, "could not match the torrent to the vpn state");
        }
    }

    async fn wait_for_payload(
        &self,
        handle: &Arc<ManagedTorrent>,
        out_dir: &std::path::Path,
        id: &str,
    ) -> anyhow::Result<()> {
        let completed = handle.wait_until_completed();
        tokio::pin!(completed);
        self.follow_vpn(handle).await;
        let mut last_bytes = 0u64;
        let mut idle_secs = 0u64;
        let mut recoveries = 0u32;
        loop {
            tokio::select! {
                r = &mut completed => return r,
                _ = tokio::time::sleep(self.stall_check) => {}
            }
            if !self.owns(id, out_dir) {
                anyhow::bail!("fetch was removed");
            }
            self.follow_vpn(handle).await;
            let s = handle.stats();
            let (dl_mbps, peers_live, peers_seen, peers_connecting) = s
                .live
                .as_ref()
                .map(|l| {
                    (
                        l.download_speed.mbps,
                        l.snapshot.peer_stats.live as usize,
                        l.snapshot.peer_stats.seen as usize,
                        l.snapshot.peer_stats.connecting as usize,
                    )
                })
                .unwrap_or((0.0, 0, 0, 0));
            tracing::debug!(
                id = %id,
                progress_bytes = s.progress_bytes,
                total_bytes = s.total_bytes,
                peers_live,
                peers_seen,
                peers_connecting,
                dl_mbps,
                idle_secs,
                recoveries,
                "leech heartbeat"
            );
            if s.finished {
                return Ok(());
            }
            if !self.vpn_ok() {
                idle_secs = 0;
                continue;
            }
            if s.progress_bytes > last_bytes {
                last_bytes = s.progress_bytes;
                idle_secs = 0;
            } else {
                idle_secs = idle_secs.saturating_add(self.stall_check.as_secs());
            }
            let budget = stall_budget_secs(
                peers_live,
                self.stall_timeout.as_secs(),
                self.stall_connected_timeout.as_secs(),
            );
            if !is_stalled(last_bytes, s.progress_bytes, idle_secs, budget) {
                continue;
            }
            if recoveries >= self.stall_recovery_attempts {
                anyhow::bail!(
                    "no data received for {budget}s after {recoveries} re-dial attempts \
                     (peers live={peers_live} seen={peers_seen} connecting={peers_connecting}) \
                     — swarm unreachable, partial data kept for retry"
                );
            }
            recoveries += 1;
            tracing::warn!(
                id = %id,
                attempt = recoveries,
                of = self.stall_recovery_attempts,
                idle_secs,
                peers_live,
                peers_seen,
                "leech stalled; re-dialing swarm"
            );
            crate::telemetry::torrent_stall_recovery(id, recoveries);
            redial_swarm(&self.session, handle, id).await;
            idle_secs = 0;
        }
    }

    async fn resume_on_start(&self) {
        // The session restores whatever it held at exit. One that no longer
        // belongs to a running fetch would download again, unwatched.
        for h in self.all_handles() {
            let id = h.info_hash().as_string();
            if !self
                .store
                .get(&id)
                .is_some_and(|m| needs_resume_watch(&m.state))
            {
                tracing::warn!(id = %id, "dropping a restored torrent no entry is waiting on");
                delete_from_session(&self.session, &id, true).await;
            }
        }
        // Left by an exit between landing and tidying.
        if let Ok(left) = std::fs::read_dir(&self.web_dir) {
            for f in left.flatten() {
                let path = f.path();
                let id = path.file_stem().unwrap_or_default().to_string_lossy();
                let wanted = path.extension().is_some_and(|e| e == "torrent")
                    && self
                        .store
                        .get(&id)
                        .is_some_and(|m| needs_resume_watch(&m.state));
                if !wanted {
                    let _ = std::fs::remove_file(&path);
                }
            }
        }
        for m in self.store.list() {
            if !needs_resume_watch(&m.state) {
                continue;
            }
            let web = tokio::fs::read(self.web_torrent(&m.id))
                .await
                .ok()
                .filter(|b| {
                    librqbit::torrent_from_bytes(b).is_ok_and(|t| t.info_hash.as_string() == m.id)
                });
            match (self.handle(&m.id), m.active_path.clone()) {
                (restored, Some(active_path)) if web.is_some() => {
                    if restored.is_some() {
                        delete_from_session(&self.session, &m.id, false).await;
                    }
                    let source = Source::File(web.unwrap_or_default());
                    let trackers = self.trackers.lock().unwrap().clone();
                    let (this, id) = (self.clone(), m.id.clone());
                    let task = tokio::spawn(async move {
                        let out_dir = PathBuf::from(active_path);
                        this.resolve_and_watch(source, trackers, out_dir, id, m.name)
                            .await;
                    });
                    self.resolving.lock().unwrap().insert(m.id.clone(), task);
                    crate::telemetry::torrent_added(&m.id, "resume");
                }
                (Some(handle), Some(active_path)) => {
                    self.spawn_completion_watcher(
                        handle,
                        PathBuf::from(active_path),
                        m.id.clone(),
                        m.name.clone(),
                    );
                    crate::telemetry::torrent_added(&m.id, "resume");
                }
                _ => {
                    let _ = self.store.update(&m.id, |m| {
                        m.state = state::TorrentState::Failed;
                        m.error = Some("interrupted by restart; not restored".into());
                        ((), true)
                    });
                    crate::telemetry::reconcile_failed(&m.id, &m.name);
                }
            }
        }
    }

    pub async fn delete(&self, id: &str) -> anyhow::Result<Removal> {
        self.delete_if(id, |m| crate::billing::pending_refund(m).is_none())
            .await
    }

    async fn delete_if(
        &self,
        id: &str,
        allowed: impl FnOnce(&state::Metadata) -> bool,
    ) -> anyhow::Result<Removal> {
        let _ops = self.ops.lock().await;
        match self.store.get(id) {
            None => return Ok(Removal::NotFound),
            Some(m) if !allowed(&m) => return Ok(Removal::Refused),
            Some(_) => {}
        }
        let removed = self.store.remove(id)?;
        let resolving = self.resolving.lock().unwrap().remove(id);
        if let Some(task) = resolving {
            task.abort();
            let _ = task.await;
        }
        if let Ok(tid) = TorrentIdOrHash::parse(id) {
            let _ = self.session.delete(tid, true).await;
        }
        self.end_web_seeds(id);
        if let Some(m) = removed {
            let paths = [Some(m.path), m.active_path];
            let _ = tokio::task::spawn_blocking(move || {
                remove_entry_files(paths.iter().flatten().map(String::as_str))
            })
            .await;
        }
        Ok(Removal::Removed)
    }

    pub fn expired(&self, ttl_secs: u64, now: u64) -> Vec<String> {
        crate::reaper::select_expired(&self.store.list(), ttl_secs, now)
    }

    /// Whether the entry is gone.
    pub async fn reap(&self, id: &str, ttl_secs: u64, now: u64) -> bool {
        let Some(m) = self.store.get(id) else {
            return false;
        };
        match self
            .delete_if(id, |m| crate::reaper::is_expired(m, ttl_secs, now))
            .await
        {
            Ok(Removal::Removed) => {
                crate::telemetry::reaped(id, &m.name, m.size);
                return true;
            }
            Ok(_) => {}
            Err(e) => tracing::warn!(id = %id, error = %e, "reap delete failed"),
        }
        false
    }

    pub fn sweep_orphans(&self, ttl_secs: u64, now: u64) -> usize {
        let known = crate::sweeper::known_paths(self.store.list());
        crate::sweeper::sweep_orphans(
            &[self.library_dir.clone(), self.active_dir.clone()],
            &known,
            ttl_secs,
            now,
        )
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum Removal {
    Removed,
    NotFound,
    Refused,
}

#[derive(Clone, Debug, PartialEq)]
pub struct FileEntry {
    pub index: usize,
    pub name: String,
    pub len: u64,
}

/// What plays when nobody chose: the largest video, else the largest track.
pub fn primary_file_index(files: &[FileEntry]) -> Option<usize> {
    let all = crate::play::playables(files.iter().map(|f| (f.name.clone(), f.len)));
    let chosen = all.into_iter().find(|p| p.default)?;
    files
        .iter()
        .find(|f| f.name == chosen.name)
        .map(|f| f.index)
}

impl Engine {
    fn handle(&self, id: &str) -> Option<Arc<ManagedTorrent>> {
        let tid = TorrentIdOrHash::parse(id).ok()?;
        self.session.get(tid)
    }

    pub fn list_files(&self, id: &str) -> anyhow::Result<Option<Vec<FileEntry>>> {
        let handle = match self.handle(id) {
            Some(h) => h,
            None => return Ok(None),
        };
        let only = handle
            .only_files()
            .map(|o| o.into_iter().collect::<std::collections::HashSet<_>>());
        let files = handle.with_metadata(|m| {
            m.file_infos
                .iter()
                .enumerate()
                .filter(|(i, _)| only.as_ref().is_none_or(|o| o.contains(i)))
                .map(|(index, fi)| FileEntry {
                    index,
                    name: fi.relative_filename.to_string_lossy().into_owned(),
                    len: fi.len,
                })
                .collect::<Vec<_>>()
        });
        match files {
            Ok(v) => Ok(Some(v)),
            Err(_) => Ok(None),
        }
    }

    pub async fn open_stream(
        &self,
        id: &str,
        file_id: usize,
    ) -> anyhow::Result<impl AsyncRead + AsyncSeek + Send + Unpin + 'static> {
        let handle = self
            .handle(id)
            .ok_or_else(|| anyhow::anyhow!("no managed torrent for id {id}"))?;
        handle.stream(file_id).await
    }

    fn leech_enter(&self, id: &str) -> LeechGuard {
        *self
            .active_leech
            .lock()
            .unwrap()
            .entry(id.to_string())
            .or_insert(0) += 1;
        LeechGuard {
            active: self.active_leech.clone(),
            drain: self.drain.clone(),
            id: id.to_string(),
        }
    }
}

pub struct LeechGuard {
    active: Arc<Mutex<HashMap<String, u32>>>,
    drain: Arc<Notify>,
    id: String,
}

impl Drop for LeechGuard {
    fn drop(&mut self) {
        {
            let mut g = self.active.lock().unwrap();
            if let Some(n) = g.get_mut(&self.id) {
                *n = n.saturating_sub(1);
                if *n == 0 {
                    g.remove(&self.id);
                }
            }
        }
        self.drain.notify_waiters();
    }
}

struct GuardedReader<R> {
    inner: R,
    _guard: LeechGuard,
}

impl<R: AsyncRead + Unpin> AsyncRead for GuardedReader<R> {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut tokio::io::ReadBuf<'_>,
    ) -> Poll<std::io::Result<()>> {
        Pin::new(&mut self.inner).poll_read(cx, buf)
    }
}

impl<R: AsyncSeek + Unpin> AsyncSeek for GuardedReader<R> {
    fn start_seek(mut self: Pin<&mut Self>, position: std::io::SeekFrom) -> std::io::Result<()> {
        Pin::new(&mut self.inner).start_seek(position)
    }
    fn poll_complete(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<std::io::Result<u64>> {
        Pin::new(&mut self.inner).poll_complete(cx)
    }
}

async fn wait_leech_drained(
    active: &Arc<Mutex<HashMap<String, u32>>>,
    drain: &Arc<Notify>,
    id: &str,
) {
    let fut = async {
        loop {
            let notified = drain.notified();
            tokio::pin!(notified);
            notified.as_mut().enable();
            if active.lock().unwrap().get(id).copied().unwrap_or(0) == 0 {
                return;
            }
            notified.await;
        }
    };
    if tokio::time::timeout(LEECH_DRAIN_CAP, fut).await.is_err() {
        tracing::warn!(id = %id, "leech stream drain timed out; deleting torrent anyway");
    }
}

pub trait ReadSeek: AsyncRead + AsyncSeek + Send + Unpin {}
impl<T: AsyncRead + AsyncSeek + Send + Unpin> ReadSeek for T {}

pub type OpenFuture<'a> = std::pin::Pin<
    Box<dyn std::future::Future<Output = anyhow::Result<Box<dyn ReadSeek>>> + Send + 'a>,
>;

pub trait MediaSource: Send + Sync {
    fn entries(&self, id: &str) -> anyhow::Result<Option<Vec<FileEntry>>>;
    fn open<'a>(&'a self, id: &'a str, file_id: usize) -> OpenFuture<'a>;
}

impl MediaSource for Engine {
    fn entries(&self, id: &str) -> anyhow::Result<Option<Vec<FileEntry>>> {
        self.list_files(id)
    }
    fn open<'a>(&'a self, id: &'a str, file_id: usize) -> OpenFuture<'a> {
        Box::pin(async move {
            let reader = self.open_stream(id, file_id).await?;
            let guard = self.leech_enter(id);
            Ok(Box::new(GuardedReader {
                inner: reader,
                _guard: guard,
            }) as Box<dyn ReadSeek>)
        })
    }
}

pub fn needs_resume_watch(state: &state::TorrentState) -> bool {
    matches!(state, state::TorrentState::Leeching)
}

/// Sockets behind the VPN go quiet without closing; a pause drops them and the
/// unpause dials the swarm from a fresh announce.
async fn redial_swarm(session: &Arc<Session>, handle: &Arc<ManagedTorrent>, id: &str) {
    if let Err(e) = session.pause(handle).await {
        tracing::warn!(id = %id, error = %e, "stall recovery: pause failed");
    }
    if let Err(e) = session.unpause(handle).await {
        tracing::warn!(id = %id, error = %e, "stall recovery: unpause failed");
    }
}

async fn delete_from_session(session: &Session, id: &str, delete_files: bool) {
    if let Ok(tid) = TorrentIdOrHash::parse(id)
        && let Err(e) = session.delete(tid, delete_files).await
    {
        tracing::debug!(id = %id, error = %e, "session delete after terminal state failed");
    }
}

pub async fn vpn_watchdog_loop(engine: Engine, interval_secs: u64) {
    let mut ticker = tokio::time::interval(std::time::Duration::from_secs(interval_secs.max(1)));
    loop {
        ticker.tick().await;
        engine.vpn_recheck().await;
    }
}

fn seed_trackers(cache: &std::path::Path, embedded: &[String]) -> Vec<String> {
    let cached = std::fs::read_to_string(cache)
        .ok()
        .map(|t| config::parse_trackers(&t))
        .unwrap_or_default();
    let merged = config::merge_trackers(embedded.iter().cloned().chain(cached));
    tracing::info!(count = merged.len(), "tracker list seeded");
    merged
}

impl Engine {
    pub async fn refresh_trackers(
        &self,
        urls: &[String],
        cache: &std::path::Path,
        embedded: &[String],
    ) -> anyhow::Result<usize> {
        let mut fetched: Vec<String> = Vec::new();
        let mut ok = 0usize;
        for url in urls {
            match http_client()
                .get(url)
                .send()
                .await
                .and_then(|r| r.error_for_status())
            {
                Ok(resp) => match resp.text().await {
                    Ok(text) => {
                        fetched.extend(config::parse_trackers(&text));
                        ok += 1;
                    }
                    Err(e) => tracing::warn!(error = %e, %url, "tracker list read failed"),
                },
                Err(e) => tracing::warn!(error = %e, %url, "tracker list fetch failed"),
            }
        }
        if ok == 0 {
            anyhow::bail!("all {} tracker sources failed", urls.len());
        }
        let merged = config::merge_trackers(embedded.iter().cloned().chain(fetched));
        let current = self.trackers.lock().unwrap().clone();
        if merged == *current {
            return Ok(merged.len());
        }
        if let Err(e) = write_cache(cache, &merged) {
            tracing::warn!(error = %e, cache = %cache.display(), "tracker cache write failed");
        }
        let n = merged.len();
        *self.trackers.lock().unwrap() = Arc::new(merged);
        Ok(n)
    }

    pub fn live_stats(&self) -> Vec<TorrentLive> {
        self.session.with_torrents(|it| {
            it.map(|(_, h)| {
                let s = h.stats();
                let (down, up, live, seen, connecting) = match s.live.as_ref() {
                    Some(l) => (
                        l.download_speed.mbps,
                        l.upload_speed.mbps,
                        l.snapshot.peer_stats.live,
                        l.snapshot.peer_stats.seen,
                        l.snapshot.peer_stats.connecting,
                    ),
                    None => (0.0, 0.0, 0, 0, 0),
                };
                TorrentLive {
                    id: h.info_hash().as_string(),
                    progress_bytes: s.progress_bytes,
                    total_bytes: fetched_total(h, &s),
                    finished: s.finished,
                    download_mbps: down,
                    upload_mbps: up,
                    peers_live: live as usize,
                    peers_seen: seen as usize,
                    peers_connecting: connecting as usize,
                }
            })
            .collect()
        })
    }

    pub fn live_stats_map(&self) -> HashMap<String, TorrentLive> {
        self.live_stats()
            .into_iter()
            .map(|t| (t.id.clone(), t))
            .collect()
    }

    pub fn tracker_count(&self) -> usize {
        self.trackers.lock().unwrap().len()
    }

    pub fn bt_listen_port(&self) -> Option<u16> {
        self.session.listen_addr().map(|addr| addr.port())
    }

    pub fn forwarded_port(&self) -> Option<u16> {
        let path = self.bt_port_file.as_ref()?;
        parse_forwarded_port(&std::fs::read_to_string(path).ok()?)
    }

    pub fn port_rotations(&self) -> u64 {
        self.port_rotations.load(Ordering::Relaxed)
    }

    pub fn vpn_exit(&self) -> Option<vpn::Exit> {
        self.vpn_exit.lock().unwrap().clone()
    }

    pub fn vpn_fail_streak(&self) -> u32 {
        self.vpn_fail_streak.load(Ordering::Relaxed)
    }
}

fn write_cache(cache: &std::path::Path, list: &[String]) -> std::io::Result<()> {
    let tmp = cache.with_extension("tmp");
    std::fs::write(&tmp, list.join("\n"))?;
    std::fs::rename(&tmp, cache)
}

fn cache_is_fresh(cache: &std::path::Path, max_age_secs: u64) -> bool {
    std::fs::metadata(cache)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.elapsed().ok())
        .map(|age| age.as_secs() < max_age_secs)
        .unwrap_or(false)
}

pub async fn tracker_refresh_loop(
    engine: Engine,
    urls: Vec<String>,
    cache: PathBuf,
    embedded: Vec<String>,
    interval_secs: u64,
) {
    if cache_is_fresh(&cache, interval_secs.max(60)) {
        tracing::info!("tracker cache is fresh; deferring initial fetch to first interval");
    } else {
        match engine.refresh_trackers(&urls, &cache, &embedded).await {
            Ok(n) => tracing::info!(count = n, sources = urls.len(), "tracker list loaded"),
            Err(e) => {
                tracing::warn!(error = %e, "tracker fetch failed; using cache/embedded seed")
            }
        }
    }
    let mut ticker = tokio::time::interval(std::time::Duration::from_secs(interval_secs.max(60)));
    ticker.tick().await;
    loop {
        ticker.tick().await;
        match engine.refresh_trackers(&urls, &cache, &embedded).await {
            Ok(n) => tracing::info!(count = n, "tracker list refreshed"),
            Err(e) => tracing::warn!(error = %e, "tracker refresh failed; keeping previous"),
        }
    }
}

pub fn is_active_state(state: Option<state::TorrentState>) -> bool {
    matches!(
        state,
        Some(state::TorrentState::Leeching | state::TorrentState::Seeding)
    )
}

pub fn remove_entry_files<'a>(paths: impl Iterator<Item = &'a str>) {
    for p in paths {
        let pb = std::path::Path::new(p);
        let res = if pb.is_dir() {
            std::fs::remove_dir_all(pb)
        } else if pb.exists() {
            std::fs::remove_file(pb)
        } else {
            Ok(())
        };
        if let Err(e) = res {
            tracing::warn!(path = %p, error = %e, "failed to remove entry files; leaving orphan for sweeper");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn remove_entry_files_deletes_source_and_transcode() {
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("srcdir");
        std::fs::create_dir_all(&src).unwrap();
        std::fs::write(src.join("a.mkv"), b"x").unwrap();
        let tc = dir.path().join("out.reel.mp4");
        std::fs::write(&tc, b"y").unwrap();
        remove_entry_files([src.to_str().unwrap(), tc.to_str().unwrap()].into_iter());
        assert!(!src.exists());
        assert!(!tc.exists());
    }

    #[test]
    fn is_active_state_matches_leeching_and_seeding_only() {
        use state::TorrentState::*;
        assert!(is_active_state(Some(Leeching)));
        assert!(is_active_state(Some(Seeding)));
        assert!(!is_active_state(Some(Failed)));
        assert!(!is_active_state(None));
    }

    #[test]
    fn parse_forwarded_port_accepts_valid_rejects_junk() {
        assert_eq!(parse_forwarded_port("51820"), Some(51820));
        assert_eq!(parse_forwarded_port("  42069\n"), Some(42069));
        assert_eq!(parse_forwarded_port("0"), None);
        assert_eq!(parse_forwarded_port(""), None);
        assert_eq!(parse_forwarded_port("notaport"), None);
        assert_eq!(parse_forwarded_port("70000"), None);
    }

    #[tokio::test]
    async fn await_forwarded_port_returns_none_when_never_written() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("forwarded_port");
        assert_eq!(await_forwarded_port(&path, 1, 1).await, None);
    }

    #[tokio::test]
    async fn await_forwarded_port_adopts_late_settled_value() {
        use std::io::Write;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("forwarded_port");
        std::fs::File::create(&path)
            .unwrap()
            .write_all(b"33078")
            .unwrap();
        let p2 = path.clone();
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(1200)).await;
            std::fs::write(&p2, b"43287").unwrap();
        });
        assert_eq!(await_forwarded_port(&path, 2, 2).await, Some(43287));
    }

    #[test]
    fn stall_budget_extends_while_peers_connected() {
        assert_eq!(stall_budget_secs(0, 300, 900), 300);
        assert_eq!(stall_budget_secs(1, 300, 900), 900);
        assert_eq!(
            stall_budget_secs(4, 900, 300),
            900,
            "connected budget never shortens the dry budget"
        );
    }

    #[test]
    fn connected_peers_delay_stall_trip() {
        let dry = stall_budget_secs(0, 300, 900);
        let connected = stall_budget_secs(3, 300, 900);
        assert!(is_stalled(500, 500, 300, dry));
        assert!(
            !is_stalled(500, 500, 300, connected),
            "peers alive at 300s idle are choked, not gone"
        );
        assert!(is_stalled(500, 500, 900, connected));
    }

    #[test]
    fn is_stalled_detects_no_progress_past_timeout() {
        assert!(!is_stalled(0, 0, 100, 300), "under timeout not stalled");
        assert!(
            !is_stalled(100, 200, 300, 300),
            "progress resets — not stalled"
        );
        assert!(
            is_stalled(500, 500, 300, 300),
            "no progress at timeout is stalled"
        );
        assert!(
            is_stalled(500, 500, 315, 300),
            "no progress past timeout is stalled"
        );
        assert!(
            !is_stalled(0, 1, 999, 300),
            "any forward progress not stalled"
        );
    }

    #[test]
    fn needs_resume_watch_only_leeching() {
        use state::TorrentState::*;
        assert!(needs_resume_watch(&Leeching));
        assert!(!needs_resume_watch(&Seeding));
        assert!(!needs_resume_watch(&Failed));
        assert!(!needs_resume_watch(&Reaped));
    }

    fn mk_guard(
        active: &Arc<Mutex<HashMap<String, u32>>>,
        drain: &Arc<Notify>,
        id: &str,
    ) -> LeechGuard {
        *active.lock().unwrap().entry(id.to_string()).or_insert(0) += 1;
        LeechGuard {
            active: active.clone(),
            drain: drain.clone(),
            id: id.to_string(),
        }
    }

    #[tokio::test]
    async fn drain_returns_immediately_when_no_streams() {
        let active = Arc::new(Mutex::new(HashMap::new()));
        let drain = Arc::new(Notify::new());
        tokio::time::timeout(
            Duration::from_secs(1),
            wait_leech_drained(&active, &drain, "none"),
        )
        .await
        .expect("must return without waiting");
    }

    #[tokio::test]
    async fn drain_waits_until_all_guards_dropped() {
        let active = Arc::new(Mutex::new(HashMap::new()));
        let drain = Arc::new(Notify::new());
        let g1 = mk_guard(&active, &drain, "x");
        let g2 = mk_guard(&active, &drain, "x");

        let (a2, d2) = (active.clone(), drain.clone());
        let waiter = tokio::spawn(async move { wait_leech_drained(&a2, &d2, "x").await });

        tokio::time::sleep(Duration::from_millis(20)).await;
        assert!(!waiter.is_finished(), "two streams in flight");
        drop(g1);
        tokio::time::sleep(Duration::from_millis(20)).await;
        assert!(!waiter.is_finished(), "one still in flight");
        drop(g2);
        tokio::time::timeout(Duration::from_secs(1), waiter)
            .await
            .expect("drain must complete after last guard drops")
            .unwrap();
        assert!(
            active.lock().unwrap().get("x").is_none(),
            "entry cleaned up"
        );
    }

    #[test]
    fn vpn_action_transitions() {
        assert_eq!(next_vpn_action(true, true), VpnAction::None);
        assert_eq!(next_vpn_action(true, false), VpnAction::Pause);
        assert_eq!(next_vpn_action(false, true), VpnAction::Resume);
        assert_eq!(next_vpn_action(false, false), VpnAction::None);
    }

    #[test]
    fn magnet_with_trackers_appends_and_encodes() {
        let src = "magnet:?xt=urn:btih:ULA23RTI7QS33SYTPVBQMC3WZUCDU763&dn=tears";
        let out = magnet_with_trackers(
            src,
            &[
                "udp://tracker.opentrackr.org:1337/announce".to_string(),
                "https://x/announce".to_string(),
            ],
        );
        let parsed = librqbit::Magnet::parse(&out).unwrap();
        assert!(parsed.trackers.iter().any(|t| t.contains("opentrackr")));
        assert!(
            parsed
                .trackers
                .iter()
                .any(|t| t.contains("https://x/announce"))
        );
        assert_eq!(magnet_with_trackers(src, &[]), src, "empty list is a no-op");
    }

    #[test]
    fn primary_file_index_picks_largest_media() {
        let files = vec![
            FileEntry {
                index: 0,
                name: "sample.nfo".into(),
                len: 10,
            },
            FileEntry {
                index: 1,
                name: "movie.mkv".into(),
                len: 900,
            },
            FileEntry {
                index: 2,
                name: "poster.jpg".into(),
                len: 5000,
            },
            FileEntry {
                index: 3,
                name: "clip.mp4".into(),
                len: 100,
            },
        ];
        assert_eq!(primary_file_index(&files), Some(1));
    }

    #[test]
    fn primary_file_index_none_when_no_media() {
        let files = vec![FileEntry {
            index: 0,
            name: "readme.txt".into(),
            len: 10,
        }];
        assert_eq!(primary_file_index(&files), None);
    }
}
