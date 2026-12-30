//! Streaming: every rendition of a file as VOD HLS, its segments made when asked
//! for, from the original.

pub mod clip;
pub mod index;
pub mod plan;
pub mod probe;
pub mod session;
pub mod source;
pub mod ts;
pub mod vtt;

use crate::engine::{Engine, MediaSource};
use crate::state::{Metadata, StateStore, TorrentState};
use plan::{Plan, Rendition};
use session::{Job, SegmentError, Sessions, Tools};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime};
use tokio::sync::OnceCell;

const VIDEO: &[&str] = &[
    "mp4", "mkv", "webm", "avi", "mov", "m4v", "ts", "m2ts", "mts", "flv", "wmv", "mpg", "mpeg",
    "3gp", "ogv", "vob", "rmvb", "rm", "asf", "divx", "m2v", "f4v",
];
const AUDIO: &[&str] = &[
    "flac", "mp3", "m4a", "m4b", "aac", "ogg", "oga", "opus", "wav", "wma", "aiff", "aif", "ape",
    "wv",
];

fn extension(name: &str) -> String {
    name.rsplit('/')
        .next()
        .and_then(|n| n.rsplit_once('.'))
        .map(|(_, e)| e.to_ascii_lowercase())
        .unwrap_or_default()
}

pub fn is_video(name: &str) -> bool {
    VIDEO.contains(&extension(name).as_str())
}

pub fn is_playable(name: &str) -> bool {
    is_video(name) || AUDIO.contains(&extension(name).as_str())
}

/// A file's name within its torrent, hashed: the same while it downloads and
/// after it lands, and safe in a path. FNV-1a.
pub fn file_key(name: &str) -> String {
    let hash = name.bytes().fold(0xcbf2_9ce4_8422_2325_u64, |h, b| {
        (h ^ u64::from(b)).wrapping_mul(0x100_0000_01b3)
    });
    format!("{hash:016x}")
}

/// A key or a grid, which name directories.
fn is_key(s: &str) -> bool {
    s.len() == 16 && s.bytes().all(|b| b.is_ascii_hexdigit())
}

#[derive(Clone, Debug, PartialEq, serde::Serialize)]
pub struct Playable {
    pub key: String,
    pub name: String,
    pub size: u64,
    pub default: bool,
}

/// Video before audio, the largest of them first choice.
pub fn playables(files: impl Iterator<Item = (String, u64)>) -> Vec<Playable> {
    let mut all: Vec<Playable> = files
        .filter(|(name, _)| is_playable(name))
        .map(|(name, size)| Playable {
            key: file_key(&name),
            name,
            size,
            default: false,
        })
        .collect();
    all.sort_by_key(|p| natural(&p.name));
    if let Some(i) = (0..all.len()).max_by_key(|i| (is_video(&all[*i].name), all[*i].size)) {
        all[i].default = true;
    }
    all
}

/// Episode 2 before episode 10.
fn natural(name: &str) -> Vec<(u64, String)> {
    let mut out = Vec::new();
    let mut rest = name.to_lowercase();
    while !rest.is_empty() {
        let digits = rest.bytes().take_while(u8::is_ascii_digit).count();
        let n = rest[..digits].parse().unwrap_or(0);
        let tail = rest[digits..]
            .find(|c: char| c.is_ascii_digit())
            .map_or(rest.len(), |i| digits + i);
        out.push((n, rest[digits..tail].to_string()));
        rest = rest.split_off(tail);
    }
    out
}

async fn read_plan(path: &Path) -> Option<Plan> {
    serde_json::from_slice(&tokio::fs::read(path).await.ok()?).ok()
}

#[derive(Debug, PartialEq)]
pub enum PlayError {
    NotFound,
    /// Not yet: no metadata, or the first pieces are still coming.
    Preparing,
    Busy,
    /// Never: the file cannot be played.
    Unplayable(String),
    Failed(String),
    /// Asked for something that cannot be.
    Bad(String),
}

impl From<SegmentError> for PlayError {
    fn from(e: SegmentError) -> Self {
        match e {
            SegmentError::NotFound => Self::NotFound,
            SegmentError::Busy => Self::Busy,
            SegmentError::Failed(why) => Self::Failed(why),
        }
    }
}

/// Entry, file, grid.
type GridKey = (String, String, String);
type Planned = Arc<OnceCell<Result<Arc<Plan>, PlanError>>>;

#[derive(Clone, Debug)]
enum PlanError {
    /// The file is still coming, or moved while it was read.
    Later,
    Never(String),
}

/// A subtitle file is text; this is a season of it.
const MAX_SIDECAR: u64 = 8 << 20;
const MAX_PREPARED: usize = 200;

#[derive(Clone)]
pub struct Player {
    engine: Engine,
    store: StateStore,
    loopback: source::Loopback,
    sessions: Sessions,
    breaks: source::Breaks,
    ffmpeg: String,
    ffprobe: String,
    cache: PathBuf,
    cache_max: u64,
    plans: Arc<Mutex<HashMap<(String, String), Planned>>>,
    /// Plans some player may hold a playlist of, by their grid.
    grids: Arc<Mutex<HashMap<GridKey, Arc<Plan>>>>,
    count: Arc<AtomicU64>,
    marks: bool,
}

impl Player {
    pub async fn start(
        cfg: &crate::config::Config,
        engine: Engine,
        store: StateStore,
    ) -> anyhow::Result<Self> {
        std::fs::create_dir_all(&cfg.cache_dir)?;
        let breaks = source::Breaks::default();
        let loopback = source::Loopback::start(engine.clone(), breaks.clone()).await?;
        let tools = Tools {
            ffmpeg: cfg.ffmpeg_bin.clone(),
            threads: cfg.encode_threads,
            preset: cfg.encode_preset.clone(),
        };
        let this = Self {
            engine,
            store,
            loopback,
            sessions: Sessions::new(tools, cfg.stream_encodes, breaks.clone()),
            breaks,
            ffmpeg: cfg.ffmpeg_bin.clone(),
            ffprobe: cfg.ffprobe_bin.clone(),
            cache: cfg.cache_dir.clone(),
            cache_max: cfg.cache_max_bytes,
            plans: Arc::default(),
            grids: Arc::default(),
            count: Arc::default(),
            marks: clip::draws_text(&cfg.ffmpeg_bin).await,
        };
        if !this.marks {
            tracing::warn!("ffmpeg cannot draw text, so clips go out unmarked");
        }
        tokio::spawn(this.clone().prepare_loop());
        let trimmer = this.clone();
        tokio::spawn(async move {
            let mut every = tokio::time::interval(Duration::from_secs(60));
            loop {
                every.tick().await;
                let t = trimmer.clone();
                let _ = tokio::task::spawn_blocking(move || t.trim()).await;
            }
        });
        Ok(this)
    }

    pub fn running(&self) -> usize {
        self.sessions.running()
    }

    pub fn stop_all(&self) {
        self.sessions.stop_all();
    }

    pub async fn files(&self, id: &str) -> Result<Vec<Playable>, PlayError> {
        let meta = self.store.get(id).ok_or(PlayError::NotFound)?;
        let all = self.all_files(&meta).await?;
        Ok(playables(all.into_iter()))
    }

    async fn all_files(&self, meta: &Metadata) -> Result<Vec<(String, u64)>, PlayError> {
        match meta.state {
            TorrentState::Leeching => match self.engine.entries(&meta.id) {
                Ok(Some(f)) => Ok(f.into_iter().map(|f| (f.name, f.len)).collect()),
                _ => Err(PlayError::Preparing),
            },
            TorrentState::Seeding => {
                let dir = PathBuf::from(&meta.path);
                tokio::task::spawn_blocking(move || crate::files::list_files(&dir))
                    .await
                    .map_err(|e| PlayError::Failed(e.to_string()))?
                    .map(|f| f.into_iter().map(|f| (f.name, f.size)).collect())
                    .map_err(|e| PlayError::Failed(e.to_string()))
            }
            TorrentState::Failed | TorrentState::Reaped => Err(PlayError::Unplayable(
                meta.error.clone().unwrap_or_else(|| "expired".into()),
            )),
        }
    }

    /// The file's name, and what ffmpeg reads it from right now.
    async fn input(&self, id: &str, key: &str) -> Result<(String, String), PlayError> {
        let meta = self.store.get(id).ok_or(PlayError::NotFound)?;
        let all = self.all_files(&meta).await?;
        let (name, _) = all
            .into_iter()
            .find(|(n, _)| is_playable(n) && file_key(n) == key)
            .ok_or(PlayError::NotFound)?;
        let input = if meta.state == TorrentState::Seeding {
            let root = Path::new(&meta.path);
            let path = if root.is_file() {
                root.to_path_buf()
            } else {
                root.join(&name)
            };
            // An absolute path, so a name can be neither an option nor a protocol.
            format!("file:{}", path.display())
        } else {
            self.loopback.url(id, key)
        };
        Ok((name, input))
    }

    fn dir(&self, id: &str, key: &str) -> PathBuf {
        self.cache.join(id).join(key)
    }

    async fn plan(&self, id: &str, key: &str) -> Result<(Arc<Plan>, String), PlayError> {
        let (name, input) = self.input(id, key).await?;
        let landed = input.starts_with("file:");
        let cell = self
            .plans
            .lock()
            .unwrap()
            .entry((id.to_string(), key.to_string()))
            .and_modify(|c| {
                // Whole now, so it can be planned properly.
                if landed && matches!(c.get(), Some(Ok(p)) if p.provisional) {
                    *c = Planned::default();
                }
            })
            .or_default()
            .clone();
        if cell.get().is_none() {
            // Goes on past this request: a torrent may take minutes to give up
            // the pieces the index is in.
            let (this, cell) = (self.clone(), cell.clone());
            let (id, key, input) = (id.to_string(), key.to_string(), input.clone());
            let task = tokio::spawn(async move {
                cell.get_or_init(|| async { this.make_plan(&id, &key, &name, &input).await })
                    .await;
            });
            let _ = tokio::time::timeout(Duration::from_secs(12), task).await;
        }
        match cell.get() {
            Some(Ok(plan)) => Ok((plan.clone(), input)),
            Some(Err(why)) => {
                let why = why.clone();
                let mut plans = self.plans.lock().unwrap();
                let at = (id.to_string(), key.to_string());
                // Asked again, it is tried again.
                if plans.get(&at).is_some_and(|c| Arc::ptr_eq(c, &cell)) {
                    plans.remove(&at);
                }
                Err(match why {
                    PlanError::Later => PlayError::Preparing,
                    PlanError::Never(why) => PlayError::Unplayable(why),
                })
            }
            None => Err(PlayError::Preparing),
        }
    }

    async fn make_plan(
        &self,
        id: &str,
        key: &str,
        name: &str,
        input: &str,
    ) -> Result<Arc<Plan>, PlanError> {
        let dir = self.dir(id, key);
        let landed = input.starts_with("file:");
        if let Some(p) = read_plan(&dir.join("plan.json")).await {
            return Ok(self.hold(id, key, p));
        }
        let (watched_input, watched) = self.breaks.watch(input);
        let info = probe::probe(&self.ffprobe, &watched_input)
            .await
            .map_err(|e| {
                if landed && Path::new(&input[5..]).exists() {
                    PlanError::Never(e.to_string())
                } else {
                    tracing::info!(id, file = name, error = %e, "not readable yet");
                    PlanError::Later
                }
            })?;
        if watched.broke() {
            return Err(PlanError::Later);
        }
        let copyable = info.video.as_ref().is_some_and(|v| v.copyable());
        let keys = if copyable {
            self.keyframes(id, key, input, info.start).await
        } else {
            None
        };
        let provisional = copyable && keys.is_none() && !landed;
        let mut plan = Plan::new(info, keys);
        plan.provisional = provisional;
        tracing::info!(
            event = "play_planned",
            id,
            file = name,
            copy = plan.copy,
            segments = plan.starts.len(),
            "stream planned"
        );
        let json = serde_json::to_vec(&plan).map_err(|e| PlanError::Never(e.to_string()))?;
        // Beside its segments, for a player that outlives a restart; and as the
        // file's own plan once it is final.
        let grid = dir.join(plan.grid());
        let mut places = vec![grid.clone()];
        if !provisional {
            places.push(dir.clone());
        }
        for place in places {
            let save = async {
                tokio::fs::create_dir_all(&grid).await?;
                let tmp = place.join(self.part());
                tokio::fs::write(&tmp, &json).await?;
                tokio::fs::rename(&tmp, place.join("plan.json")).await
            };
            if let Err(e) = save.await {
                tracing::warn!(id, error = %e, "the plan could not be saved");
                return Err(PlanError::Later);
            }
        }
        // Deleted while it was being made.
        if self.store.get(id).is_none() {
            self.forget(id);
        }
        Ok(self.hold(id, key, plan))
    }

    fn hold(&self, id: &str, key: &str, plan: Plan) -> Arc<Plan> {
        let plan = Arc::new(plan);
        let at = (id.to_string(), key.to_string(), plan.grid());
        self.grids.lock().unwrap().insert(at, plan.clone());
        plan
    }

    /// The plan whose playlist the player holds.
    async fn plan_at(&self, id: &str, key: &str, grid: &str) -> Result<Arc<Plan>, PlayError> {
        if !is_key(key) || !is_key(grid) {
            return Err(PlayError::NotFound);
        }
        let at = (id.to_string(), key.to_string(), grid.to_string());
        if let Some(p) = self.grids.lock().unwrap().get(&at) {
            return Ok(p.clone());
        }
        if self.store.get(id).is_none() {
            return Err(PlayError::NotFound);
        }
        let saved = self.dir(id, key).join(grid).join("plan.json");
        match read_plan(&saved).await {
            Some(p) if p.grid() == grid => Ok(self.hold(id, key, p)),
            _ => Err(PlayError::NotFound),
        }
    }

    fn part(&self) -> String {
        format!(".{}.part", self.count.fetch_add(1, Ordering::Relaxed))
    }

    async fn keyframes(&self, id: &str, key: &str, input: &str, start: f64) -> Option<Vec<f64>> {
        let read = async {
            if let Some(path) = input.strip_prefix("file:") {
                let mut f = tokio::fs::File::open(path).await.ok()?;
                index::keyframes(&mut f).await.ok()?
            } else {
                let files = self.engine.entries(id).ok()??;
                let f = files.into_iter().find(|f| file_key(&f.name) == key)?;
                let mut r = self.engine.open(id, f.index).await.ok()?;
                index::keyframes(&mut r).await.ok()?
            }
        };
        let found = match tokio::time::timeout(Duration::from_secs(120), read).await {
            Ok(Some(k)) => Some(k),
            Ok(None) if input.starts_with("file:") => {
                probe::scan_keyframes(&self.ffprobe, input).await.ok()
            }
            _ => None,
        };
        found.map(|k| k.into_iter().map(|t| t - start).collect())
    }

    /// Subtitle files that go with a video, as tracks and by name.
    async fn sidecars(&self, id: &str, key: &str) -> Vec<(probe::Track, String)> {
        let Some(meta) = self.store.get(id) else {
            return Vec::new();
        };
        let Ok(all) = self.all_files(&meta).await else {
            return Vec::new();
        };
        let Some((video, _)) = all.iter().find(|(n, _)| file_key(n) == key) else {
            return Vec::new();
        };
        crate::subtitles::sidecars(&all, video)
            .into_iter()
            .map(|n| {
                let label = crate::subtitles::label(n, video);
                let language = label.lang.and_then(crate::subtitles::name);
                let extra = match label {
                    crate::subtitles::Label { forced: true, .. } => Some("forced"),
                    crate::subtitles::Label { sdh: true, .. } => Some("SDH"),
                    crate::subtitles::Label {
                        automatic: true, ..
                    } => Some("auto-generated"),
                    _ => None,
                };
                let track = probe::Track {
                    index: 0,
                    codec: extension(n),
                    lang: label.lang.map(String::from),
                    title: extra.map(|e| format!("{} ({e})", language.unwrap_or("Subtitles"))),
                    default: false,
                    forced: label.forced,
                    channels: 0,
                };
                (track, n.to_string())
            })
            .collect()
    }

    async fn sidecar(
        &self,
        id: &str,
        key: &str,
        n: usize,
        plan: &Plan,
    ) -> Result<PathBuf, PlayError> {
        let (_, name) = self
            .sidecars(id, key)
            .await
            .into_iter()
            .nth(n)
            .ok_or(PlayError::NotFound)?;
        // By the file it came from, which a number need not mean for ever.
        let dir = self.dir(id, key).join(plan.grid()).join("x");
        let file = dir.join(format!("{}.vtt", file_key(&name)));
        if file.exists() {
            return Ok(file);
        }
        let fail = |e: std::io::Error| PlayError::Failed(e.to_string());
        let read = self.read_small(id, &name);
        let bytes = match tokio::time::timeout(Duration::from_secs(20), read).await {
            Ok(b) => b?,
            Err(_) => return Err(PlayError::Busy),
        };
        let mut text = crate::subtitles::decode(&bytes);
        if crate::subtitles::is_ass(&name) {
            text = session::ass_to_vtt(&self.ffmpeg, text)
                .await
                .map_err(PlayError::Unplayable)?;
        }
        let out = vtt::segment(&text, 0.0, 0.0, plan.info.duration, ts::OFFSET_SECS);
        tokio::fs::create_dir_all(&dir).await.map_err(fail)?;
        let tmp = dir.join(self.part());
        tokio::fs::write(&tmp, out).await.map_err(fail)?;
        tokio::fs::rename(&tmp, &file).await.map_err(fail)?;
        Ok(file)
    }

    /// A subtitle file whole, from the library or as the torrent delivers it.
    async fn read_small(&self, id: &str, name: &str) -> Result<Vec<u8>, PlayError> {
        use tokio::io::AsyncReadExt;
        let fail = |e: std::io::Error| PlayError::Failed(e.to_string());
        let meta = self.store.get(id).ok_or(PlayError::NotFound)?;
        let mut bytes = Vec::new();
        if meta.state == TorrentState::Seeding {
            let f = tokio::fs::File::open(Path::new(&meta.path).join(name));
            let mut f = f.await.map_err(fail)?.take(MAX_SIDECAR + 1);
            f.read_to_end(&mut bytes).await.map_err(fail)?;
        } else {
            let files = self.engine.entries(id).ok().flatten();
            let f = files
                .and_then(|f| f.into_iter().find(|f| f.name == name))
                .ok_or(PlayError::NotFound)?;
            let r = self.engine.open(id, f.index).await;
            // It lands, or fails, and is asked for again.
            let mut r = r.map_err(|_| PlayError::Busy)?.take(MAX_SIDECAR + 1);
            r.read_to_end(&mut bytes)
                .await
                .map_err(|_| PlayError::Busy)?;
        }
        if bytes.len() as u64 > MAX_SIDECAR {
            return Err(PlayError::Unplayable("not a subtitle file".into()));
        }
        Ok(bytes)
    }

    /// Plans every file of a landed entry and makes its subtitle files into
    /// tracks, so Play has nothing to wait for.
    async fn prepare(&self, id: &str) {
        let Ok(files) = self.files(id).await else {
            return;
        };
        let mut tracks = 0;
        for f in files.iter().take(MAX_PREPARED) {
            let mut plan = self.plan(id, &f.key).await;
            for _ in 0..24 {
                if !matches!(plan, Err(PlayError::Preparing)) {
                    break;
                }
                tokio::time::sleep(Duration::from_secs(5)).await;
                plan = self.plan(id, &f.key).await;
            }
            let Ok((plan, _)) = plan else { continue };
            for (n, (_, name)) in self.sidecars(id, &f.key).await.iter().enumerate() {
                match self.sidecar(id, &f.key, n, &plan).await {
                    Ok(_) => tracks += 1,
                    Err(e) => {
                        tracing::warn!(event = "subtitle_unusable", id, file = %name, error = ?e, "subtitle file skipped");
                    }
                }
            }
        }
        tracing::info!(
            event = "play_prepared",
            id,
            files = files.len(),
            subtitles = tracks,
            "ready to play"
        );
    }

    async fn prepare_loop(self) {
        let landed = self.engine.landed();
        let mut done = std::collections::HashSet::new();
        loop {
            // With when it landed: one deleted and fetched again is new.
            let seeding: Vec<(String, Option<u64>)> = self
                .store
                .list()
                .into_iter()
                .filter(|m| m.state == TorrentState::Seeding)
                .map(|m| (m.id, m.completed_at))
                .collect();
            done.retain(|e| seeding.contains(e));
            for entry in seeding {
                if done.insert(entry.clone()) {
                    self.prepare(&entry.0).await;
                }
            }
            landed.notified().await;
        }
    }

    pub async fn master(&self, id: &str, key: &str) -> Result<String, PlayError> {
        let (plan, _) = self.plan(id, key).await?;
        let beside: Vec<probe::Track> = self
            .sidecars(id, key)
            .await
            .into_iter()
            .map(|(t, _)| t)
            .collect();
        Ok(plan.master_playlist(&beside))
    }

    pub async fn playlist(
        &self,
        id: &str,
        key: &str,
        grid: &str,
        r: Rendition,
    ) -> Result<String, PlayError> {
        let plan = self.plan_at(id, key, grid).await?;
        let there = match r {
            Rendition::Sidecar(n) => n < self.sidecars(id, key).await.len(),
            r => plan.has(r),
        };
        if !there {
            return Err(PlayError::NotFound);
        }
        Ok(plan.media_playlist(r))
    }

    pub async fn segment(
        &self,
        id: &str,
        key: &str,
        grid: &str,
        r: Rendition,
        n: usize,
    ) -> Result<PathBuf, PlayError> {
        let plan = self.plan_at(id, key, grid).await?;
        let (_, input) = self.input(id, key).await?;
        if let Rendition::Sidecar(track) = r {
            return match n {
                0 => self.sidecar(id, key, track, &plan).await,
                _ => Err(PlayError::NotFound),
            };
        }
        let dir = self.dir(id, key).join(grid);
        let job = Job {
            dir: &dir,
            plan: &plan,
            input: &input,
        };
        Ok(self.sessions.segment(job, r, n).await?)
    }

    /// The clip's name, if the span can be cut from this file and there is a turn
    /// to cut it.
    pub async fn clip_name(
        &self,
        id: &str,
        key: &str,
        from: f64,
        to: f64,
    ) -> Result<String, PlayError> {
        let (plan, _) = self.plan(id, key).await?;
        let (name, _) = self.input(id, key).await?;
        let span = clip::Span::new(from, to, plan.info.duration).map_err(PlayError::Bad)?;
        drop(self.sessions.clip_turn().await?);
        Ok(clip::file_name(&name, span, plan.info.video.is_some()))
    }

    pub async fn clip(
        &self,
        id: &str,
        key: &str,
        from: f64,
        to: f64,
        audio: Option<usize>,
    ) -> Result<(clip::Clip, String, clip::Span), PlayError> {
        let (plan, input) = self.plan(id, key).await?;
        let (name, _) = self.input(id, key).await?;
        let info = &plan.info;
        let span = clip::Span::new(from, to, info.duration).map_err(PlayError::Bad)?;
        let turn = self.sessions.clip_turn().await?;
        let (input, watched) = self.breaks.watch(&input);
        let args = clip::args(self.sessions.tools(), info, &input, span, audio, self.marks);
        let made = clip::Clip::start(&self.ffmpeg, args, watched, turn, clip::Patience::default())
            .await
            .map_err(|e| PlayError::Failed(e.to_string()))?;
        Ok((
            made,
            clip::file_name(&name, span, info.video.is_some()),
            span,
        ))
    }

    /// Stops and drops everything made for an entry.
    pub fn forget(&self, id: &str) {
        self.plans.lock().unwrap().retain(|(i, _), _| i != id);
        self.grids.lock().unwrap().retain(|(i, _, _), _| i != id);
        let dir = self.cache.join(id);
        self.sessions.forget(&dir);
        let _ = std::fs::remove_dir_all(dir);
    }

    /// Drops what belongs to no entry, what a stopped session left, and the
    /// segments longest unused once the cache is over its size.
    fn trim(&self) {
        let now = SystemTime::now();
        let mut kept: Vec<(SystemTime, u64, PathBuf)> = Vec::new();
        for entry in std::fs::read_dir(&self.cache)
            .into_iter()
            .flatten()
            .flatten()
        {
            let id = entry.file_name().to_string_lossy().into_owned();
            if self.store.get(&id).is_none() {
                self.forget(&id);
                continue;
            }
            let mut stack = vec![entry.path()];
            while let Some(d) = stack.pop() {
                for e in std::fs::read_dir(d).into_iter().flatten().flatten() {
                    let path = e.path();
                    let Ok(m) = e.metadata() else { continue };
                    if m.is_dir() {
                        stack.push(path);
                        continue;
                    }
                    let used = m.accessed().or_else(|_| m.modified()).unwrap_or(now);
                    let written = m.modified().unwrap_or(now);
                    let age = now.duration_since(written).unwrap_or_default();
                    match path.extension().and_then(|e| e.to_str()) {
                        Some("ts" | "vtt") => kept.push((used.max(written), m.len(), path)),
                        Some("json") => {}
                        _ if age > Duration::from_secs(600) => {
                            let _ = std::fs::remove_file(path);
                        }
                        _ => {}
                    }
                }
            }
        }
        let mut total: u64 = kept.iter().map(|(_, n, _)| n).sum();
        if total <= self.cache_max {
            return;
        }
        kept.sort_by_key(|(used, _, _)| *used);
        for (_, n, path) in kept {
            if total <= self.cache_max {
                break;
            }
            if std::fs::remove_file(path).is_ok() {
                total = total.saturating_sub(n);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn episodes_are_in_order_and_the_feature_is_the_default() {
        let f = |n: &str, s| (n.to_string(), s);
        let p = playables(
            [
                f("S1/E10.mkv", 5),
                f("S1/E2.mkv", 9),
                f("Sample/sample.mkv", 1),
                f("cover.jpg", 99),
                f("theme.flac", 50),
            ]
            .into_iter(),
        );
        let names: Vec<&str> = p.iter().map(|p| p.name.as_str()).collect();
        assert_eq!(
            names,
            ["S1/E2.mkv", "S1/E10.mkv", "Sample/sample.mkv", "theme.flac"]
        );
        assert!(p[0].default && p.iter().filter(|p| p.default).count() == 1);
    }

    #[test]
    fn an_album_plays_and_a_picture_does_not() {
        let f = |n: &str| (n.to_string(), 1);
        let p = playables([f("01.flac"), f("art.png"), f("notes")].into_iter());
        assert_eq!(p.len(), 1);
        assert!(p[0].default);
        assert!(playables(std::iter::empty()).is_empty());
    }

    #[test]
    fn a_key_is_safe_in_a_path_and_stable() {
        assert_eq!(file_key("a"), "af63dc4c8601ec8c");
        assert_ne!(file_key("../x"), file_key("x"));
        assert!(is_key(&file_key("../x")));
        for bad in [
            "",
            "..",
            "../../library/a",
            "./af63dc4c8601ec8c",
            "af63dc4c8601ec8g",
        ] {
            assert!(!is_key(bad), "{bad}");
        }
    }
}
