//! One ffmpeg per rendition and viewing position. It runs only as far ahead of
//! the viewer as they need: reel stops reading its output and it blocks.

use super::plan::{self, Plan, Rendition};
use super::source::{Breaks, Watched};
use super::ts::{Event, OFFSET_SECS, Splitter};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, BufReader};
use tokio::process::Command;
use tokio::sync::{Notify, OwnedSemaphorePermit, Semaphore, watch};

/// How far a request may be ahead of a session and still be worth waiting for.
const REACH: usize = 6;
/// How far a session runs ahead of the last request.
const AHEAD: usize = 12;
const IDLE: Duration = Duration::from_secs(60);
const WAIT: Duration = Duration::from_secs(25);
/// Half a minute at 130 Mbit/s.
const MAX_SEGMENT: usize = 512 << 20;
/// Forced keyframes are one argument, and an argument has a length limit.
const MAX_KEYS: usize = 2000;
/// How far the player lets subtitles be moved.
const SHIFT: f64 = 30.0;
const PER_RENDITION: usize = 3;
const STUCK: Duration = Duration::from_secs(20);
const MIN_TURN: Duration = Duration::from_millis(1500);
const TURN_WAIT: Duration = Duration::from_secs(3);

#[derive(Debug, PartialEq)]
pub enum SegmentError {
    NotFound,
    /// Still being made, or every encoder is taken.
    Busy,
    Failed(String),
}

#[derive(Clone, Debug)]
pub struct Tools {
    pub ffmpeg: String,
    pub threads: usize,
    pub preset: String,
}

#[derive(Clone, Debug, Default)]
struct Progress {
    /// Segments from the session's first up to this one have been written.
    next: usize,
    end: Option<Result<Outcome, String>>,
}

struct Session {
    first: usize,
    progress: watch::Receiver<Progress>,
    wanted: Arc<AtomicUsize>,
    poke: Arc<Notify>,
    used: Arc<Mutex<Instant>>,
    born: Instant,
    encodes: bool,
    task: tokio::task::JoinHandle<()>,
}

impl Session {
    /// Whether it will get to `n` soon. What it has already passed may have been
    /// trimmed since, and it will not go back.
    fn reaches(&self, n: usize) -> bool {
        let p = self.progress.borrow();
        p.end.is_none() && p.next <= n && n < p.next + REACH
    }

    /// An encoder taken from a session before it made anything is wasted.
    fn had_a_turn(&self) -> bool {
        let made = self.progress.borrow().next > self.first;
        self.idle() > MIN_TURN && (made || self.born.elapsed() > STUCK)
    }

    fn idle(&self) -> Duration {
        self.used.lock().unwrap().elapsed()
    }

    fn stop(&self) {
        self.task.abort();
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        self.stop();
    }
}

/// What a session needs to know about the file it plays.
pub struct Job<'a> {
    /// Unique per file, and where its segments are kept.
    pub dir: &'a Path,
    pub plan: &'a Plan,
    /// A path, or a URL for a file still downloading.
    pub input: &'a str,
}

type Key = (PathBuf, Rendition);
pub(super) type ClipTurn = (OwnedSemaphorePermit, OwnedSemaphorePermit);

#[derive(Clone)]
pub struct Sessions {
    tools: Arc<Tools>,
    encoders: Arc<Semaphore>,
    /// Fewer than the encoders, so clips leave viewers some.
    clips: Arc<Semaphore>,
    subtitles: Arc<Semaphore>,
    live: Arc<Mutex<HashMap<Key, Vec<Arc<Session>>>>>,
    failed: Arc<Mutex<HashMap<Key, (Instant, String)>>>,
    count: Arc<AtomicU64>,
    breaks: Breaks,
}

impl Sessions {
    pub fn new(tools: Tools, encoders: usize, breaks: Breaks) -> Self {
        Self {
            tools: Arc::new(tools),
            encoders: Arc::new(Semaphore::new(encoders.max(1))),
            clips: Arc::new(Semaphore::new((encoders / 2).max(1))),
            subtitles: Arc::new(Semaphore::new(4)),
            live: Arc::default(),
            failed: Arc::default(),
            count: Arc::default(),
            breaks,
        }
    }

    pub async fn segment(
        &self,
        job: Job<'_>,
        r: Rendition,
        n: usize,
    ) -> Result<PathBuf, SegmentError> {
        if !job.plan.has(r) || job.plan.span(r, n).is_none() {
            return Err(SegmentError::NotFound);
        }
        let dir = job.dir.join(r.to_string());
        let file = dir.join(format!("{n}.{}", plan::extension(r)));
        if let Rendition::Subtitle(track) = r {
            if !file.exists() {
                self.subtitle(&job, track, n, &dir, &file).await?;
            }
            return Ok(file);
        }
        let key = (job.dir.to_path_buf(), r);
        if file.exists() {
            self.note(&key, n);
            return Ok(file);
        }
        if let Some((at, why)) = self.failed.lock().unwrap().get(&key)
            && at.elapsed() < Duration::from_secs(10)
        {
            return Err(SegmentError::Failed(why.clone()));
        }
        let session = self.session(&job, &key, n, &dir).await?;
        let deadline = tokio::time::Instant::now() + WAIT;
        let mut progress = session.progress.clone();
        loop {
            {
                let p = progress.borrow_and_update();
                if file.exists() {
                    return Ok(file);
                }
                match &p.end {
                    Some(Err(why)) => {
                        let why = why.clone();
                        self.failed
                            .lock()
                            .unwrap()
                            .insert(key, (Instant::now(), why.clone()));
                        return Err(SegmentError::Failed(why));
                    }
                    Some(Ok(Outcome::Done)) if n >= p.next => return Err(SegmentError::NotFound),
                    Some(Ok(_)) => return Err(SegmentError::Busy),
                    None => {}
                }
            }
            match tokio::time::timeout_at(deadline, progress.changed()).await {
                Ok(Ok(())) => {}
                // Stopped to make room for another viewer.
                Ok(Err(_)) if file.exists() => return Ok(file),
                Ok(Err(_)) | Err(_) => return Err(SegmentError::Busy),
            }
        }
    }

    /// Forgets a file: its sessions stop and its segments go.
    pub fn forget(&self, under: &Path) {
        self.live
            .lock()
            .unwrap()
            .retain(|(dir, _), _| !dir.starts_with(under));
        self.failed
            .lock()
            .unwrap()
            .retain(|(dir, _), _| !dir.starts_with(under));
    }

    pub fn stop_all(&self) {
        self.live.lock().unwrap().clear();
    }

    pub fn running(&self) -> usize {
        let mut live = self.live.lock().unwrap();
        live.retain(|_, s| {
            s.retain(|s| !s.task.is_finished());
            !s.is_empty()
        });
        live.values().map(Vec::len).sum()
    }

    /// A cached segment was read, so whoever is ahead of it should keep going.
    fn note(&self, key: &Key, n: usize) {
        if let Some(sessions) = self.live.lock().unwrap().get(key) {
            let near = |s: &&Arc<Session>| {
                let next = s.progress.borrow().next;
                s.first <= n && n < next && next <= n + 2 * AHEAD
            };
            for s in sessions.iter().filter(near) {
                want(s, n);
            }
        }
    }

    async fn session(
        &self,
        job: &Job<'_>,
        key: &Key,
        n: usize,
        dir: &Path,
    ) -> Result<Arc<Session>, SegmentError> {
        if let Some(s) = self.covering(key, n) {
            return Ok(s);
        }
        let permit = match key.1 {
            Rendition::Encoded(_) => Some(self.encoder().await?),
            _ => None,
        };
        // Another request may have started it meanwhile.
        if let Some(s) = self.covering(key, n) {
            return Ok(s);
        }
        let mut live = self.live.lock().unwrap();
        let sessions = live.entry(key.clone()).or_default();
        while sessions.len() >= PER_RENDITION {
            let idlest = (0..sessions.len())
                .max_by_key(|i| sessions[*i].idle())
                .expect("not empty");
            sessions.remove(idlest);
        }
        let id = self.count.fetch_add(1, Ordering::Relaxed);
        let s = Arc::new(self.spawn(job, key.1, n, dir.to_path_buf(), id, permit));
        sessions.push(s.clone());
        Ok(s)
    }

    fn covering(&self, key: &Key, n: usize) -> Option<Arc<Session>> {
        let mut live = self.live.lock().unwrap();
        for sessions in live.values_mut() {
            sessions.retain(|s| !s.task.is_finished());
        }
        let s = live.get(key)?.iter().find(|s| s.reaches(n))?;
        want(s, n);
        Some(s.clone())
    }

    pub(super) fn tools(&self) -> &Tools {
        &self.tools
    }

    /// An encoder nobody is using, and one of the few turns clips have.
    pub(super) async fn clip_turn(&self) -> Result<ClipTurn, SegmentError> {
        let slot = self.clips.clone().try_acquire_owned();
        let slot = slot.map_err(|_| SegmentError::Busy)?;
        let deadline = Instant::now() + TURN_WAIT;
        loop {
            // Tried, not queued for: a place in the queue would take the encoder
            // a viewer behind it stopped another session to get.
            if let Ok(encoder) = self.encoders.clone().try_acquire_owned() {
                return Ok((encoder, slot));
            }
            if Instant::now() >= deadline {
                return Err(SegmentError::Busy);
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    }

    /// A free encoder, or the one least recently wanted. A session makes most of
    /// a minute in a few seconds, so viewers past the limit take turns.
    async fn encoder(&self) -> Result<OwnedSemaphorePermit, SegmentError> {
        if let Ok(p) = self.encoders.clone().try_acquire_owned() {
            return Ok(p);
        }
        {
            let mut live = self.live.lock().unwrap();
            let idlest = live
                .iter()
                .flat_map(|(k, v)| v.iter().map(move |s| (k.clone(), s.clone())))
                .filter(|(_, s)| s.encodes && s.had_a_turn())
                .max_by_key(|(_, s)| s.idle());
            if let Some((k, s)) = idlest {
                s.stop();
                if let Some(v) = live.get_mut(&k) {
                    v.retain(|o| !Arc::ptr_eq(o, &s));
                }
            }
        }
        tokio::time::timeout(TURN_WAIT, self.encoders.clone().acquire_owned())
            .await
            .ok()
            .and_then(Result::ok)
            .ok_or(SegmentError::Busy)
    }

    fn spawn(
        &self,
        job: &Job<'_>,
        r: Rendition,
        first: usize,
        dir: PathBuf,
        id: u64,
        permit: Option<OwnedSemaphorePermit>,
    ) -> Session {
        let (tx, progress) = watch::channel(Progress {
            next: first,
            end: None,
        });
        let wanted = Arc::new(AtomicUsize::new(first));
        let used = Arc::new(Mutex::new(Instant::now()));
        let poke = Arc::new(Notify::new());
        let (input, watched) = self.breaks.watch(job.input);
        let run = Run {
            tools: self.tools.clone(),
            plan: job.plan.clone(),
            input,
            watched,
            r,
            first,
            dir,
            id,
            wanted: wanted.clone(),
            used: used.clone(),
            poke: poke.clone(),
        };
        let task = tokio::spawn(async move {
            let _permit = permit;
            let end = run.run(&tx).await.map_err(|e| {
                tracing::warn!(event = "play_failed", rendition = %run.r, dir = %run.dir.display(), error = %e, "stream encode failed");
                e.to_string()
            });
            run.sweep().await;
            tx.send_modify(|p| p.end = Some(end));
        });
        Session {
            first,
            progress,
            wanted,
            poke,
            used,
            born: Instant::now(),
            encodes: matches!(r, Rendition::Encoded(_)),
            task,
        }
    }

    /// Text is cheap to cut out on its own, so no session is kept for it.
    async fn subtitle(
        &self,
        job: &Job<'_>,
        track: usize,
        n: usize,
        dir: &Path,
        file: &Path,
    ) -> Result<(), SegmentError> {
        let _permit = self.subtitles.acquire().await;
        let fail = |e: std::io::Error| SegmentError::Failed(e.to_string());
        let info = &job.plan.info;
        let (from, to) = job
            .plan
            .span(Rendition::Subtitle(track), n)
            .ok_or(SegmentError::NotFound)?;
        // A viewer may shift them, so each window reaches into its neighbours; and
        // a cue on screen where it begins starts before that.
        let (from, to) = ((from - SHIFT).max(0.0), to + SHIFT);
        let seek = (from - 20.0).max(0.0);
        let (input, watched) = self.breaks.watch(job.input);
        let mut cmd = Command::new(&self.tools.ffmpeg);
        cmd.args(["-v", "quiet", "-nostdin"]);
        cmd.args(super::probe::guard(&input));
        if seek > 0.0 {
            cmd.args(["-ss", &format!("{seek:.3}")]);
        }
        // Cues may be an hour apart, and ffmpeg reads on to the next. Another
        // stream's packets are listed beside them, which shows how far it is.
        let clock = info.audio.first().map(|a| a.index);
        let clock = clock.or(info.video.as_ref().map(|v| v.index)).unwrap_or(0);
        cmd.args(["-i", &input, "-copyts"])
            .args(["-map", &format!("0:{}", info.subtitles[track].index)])
            .args(["-to", &format!("{:.3}", info.start + to)])
            .args(["-c:s", "webvtt", "-flush_packets", "1"])
            .args(["-f", "webvtt", "pipe:1"])
            .args(["-map", &format!("0:{clock}"), "-c", "copy"])
            .args(["-flush_packets", "1", "-f", "framecrc", "pipe:2"])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true);
        let mut child = cmd.spawn().map_err(fail)?;
        let mut stdout = child.stdout.take().expect("piped");
        let mut progress = BufReader::new(child.stderr.take().expect("piped")).lines();
        let until = info.start + to + 1.0;
        let passed = async {
            let mut base = 0.0;
            while let Ok(Some(line)) = progress.next_line().await {
                if let Some(tb) = line.strip_prefix("#tb 0: ") {
                    base = tb
                        .split_once('/')
                        .and_then(|(n, d)| Some(n.parse::<f64>().ok()? / d.parse::<f64>().ok()?))
                        .unwrap_or(0.0);
                } else if let Some(dts) = line.split(',').nth(1)
                    && dts.trim().parse::<f64>().is_ok_and(|t| t * base > until)
                {
                    break;
                }
            }
        };
        let mut text = Vec::new();
        let read = async {
            tokio::select! {
                _ = stdout.read_to_end(&mut text) => {}
                () = passed => {}
            }
        };
        if tokio::time::timeout(WAIT, read).await.is_err() {
            return Err(SegmentError::Busy);
        }
        let _ = child.start_kill();
        let _ = stdout.read_to_end(&mut text).await;
        if watched.broke() {
            return Err(SegmentError::Busy);
        }
        if !text.starts_with(b"WEBVTT") {
            return Err(SegmentError::Failed("subtitles could not be read".into()));
        }
        let vtt = super::vtt::segment(
            &String::from_utf8_lossy(&text),
            info.start,
            from,
            to,
            OFFSET_SECS,
        );
        tokio::fs::create_dir_all(dir).await.map_err(fail)?;
        let tmp = file.with_extension(format!("tmp{}", self.count.fetch_add(1, Ordering::Relaxed)));
        tokio::fs::write(&tmp, vtt).await.map_err(fail)?;
        tokio::fs::rename(&tmp, file).await.map_err(fail)
    }
}

/// ASS as WebVTT, which keeps its words and drops its drawing.
pub async fn ass_to_vtt(ffmpeg: &str, text: String) -> Result<String, String> {
    use tokio::io::AsyncWriteExt;
    let mut child = Command::new(ffmpeg)
        .args(["-v", "error", "-protocol_whitelist", "pipe"])
        .args(["-format_whitelist", "ass", "-f", "ass", "-i", "pipe:0"])
        .args(["-c:s", "webvtt", "-f", "webvtt", "pipe:1"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true)
        .spawn()
        .map_err(|e| e.to_string())?;
    let mut stdin = child.stdin.take().expect("piped");
    let feed = async move {
        let _ = stdin.write_all(text.as_bytes()).await;
        drop(stdin);
    };
    let both = async { tokio::join!(feed, child.wait_with_output()).1 };
    let out = tokio::time::timeout(WAIT, both)
        .await
        .map_err(|_| "took too long".to_string())?
        .map_err(|e| e.to_string())?;
    if !out.status.success() {
        return Err("not a subtitle file".into());
    }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

fn want(s: &Session, n: usize) {
    s.wanted.store(n, Ordering::Relaxed);
    *s.used.lock().unwrap() = Instant::now();
    s.poke.notify_one();
}

struct Run {
    tools: Arc<Tools>,
    plan: Plan,
    input: String,
    watched: Watched,
    r: Rendition,
    first: usize,
    dir: PathBuf,
    id: u64,
    wanted: Arc<AtomicUsize>,
    used: Arc<Mutex<Instant>>,
    poke: Arc<Notify>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Outcome {
    /// Everything the input had.
    Done,
    /// Nobody needs the rest from this session.
    Stopped,
    Late,
}

impl Run {
    fn part(&self, n: usize) -> PathBuf {
        self.dir.join(format!(".{}-{n}.part", self.id))
    }

    fn done(&self, n: usize) -> PathBuf {
        self.dir.join(format!("{n}.ts"))
    }

    async fn sweep(&self) {
        let prefix = format!(".{}-", self.id);
        if let Ok(mut rd) = tokio::fs::read_dir(&self.dir).await {
            while let Ok(Some(e)) = rd.next_entry().await {
                if e.file_name().to_string_lossy().starts_with(&prefix) {
                    let _ = tokio::fs::remove_file(e.path()).await;
                }
            }
        }
    }

    async fn run(&self, tx: &watch::Sender<Progress>) -> anyhow::Result<Outcome> {
        tokio::fs::create_dir_all(&self.dir).await?;
        let start = self.plan.starts[self.first];
        for back in [0.0, 2.0, 15.0] {
            match self.attempt(tx, (start - back).max(0.0)).await? {
                end @ (Outcome::Done | Outcome::Stopped) => return Ok(end),
                Outcome::Late => {
                    tracing::debug!(rendition = %self.r, first = self.first, back, "seek landed late");
                }
            }
        }
        anyhow::bail!("could not seek to segment {}", self.first)
    }

    async fn attempt(&self, tx: &watch::Sender<Progress>, seek: f64) -> anyhow::Result<Outcome> {
        let mut child = Command::new(&self.tools.ffmpeg)
            .args(self.args(seek))
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true)
            .spawn()?;
        let mut stdout = child.stdout.take().expect("piped");
        let mut stderr = child.stderr.take().expect("piped");
        let errors = tokio::spawn(async move {
            let mut buf = Vec::new();
            let mut chunk = [0u8; 4096];
            // Read to the end so ffmpeg never blocks on it, keep the tail.
            while let Ok(n @ 1..) = stderr.read(&mut chunk).await {
                buf.extend_from_slice(&chunk[..n]);
                if buf.len() > 16384 {
                    buf.drain(..buf.len() - 4096);
                }
            }
            String::from_utf8_lossy(&buf).into_owned()
        });
        let video = !matches!(self.r, Rendition::Audio(_));
        let mut cutter = Splitter::new(&self.plan.starts, self.first, video);
        let mut open: Option<(usize, tokio::fs::File)> = None;
        let mut size = 0;
        let mut buf = vec![0u8; 188 * 512];
        loop {
            let n = match tokio::time::timeout(IDLE, stdout.read(&mut buf)).await {
                Ok(n) => n?,
                // A torrent that has stalled, perhaps with nobody left watching.
                Err(_) if self.used.lock().unwrap().elapsed() > IDLE => {
                    return Ok(Outcome::Stopped);
                }
                Err(_) => continue,
            };
            if n == 0 {
                break;
            }
            for event in cutter.push(&buf[..n]) {
                match event {
                    Event::Late => return Ok(Outcome::Late),
                    Event::Data(seg, data) => {
                        use tokio::io::AsyncWriteExt;
                        if open.as_ref().is_none_or(|(s, _)| *s != seg) {
                            size = 0;
                            let f = tokio::fs::File::create(self.part(seg)).await?;
                            open = Some((seg, f));
                        }
                        if let Some((_, f)) = &mut open {
                            f.write_all(&data).await?;
                        }
                        size += data.len();
                        if size > MAX_SEGMENT {
                            anyhow::bail!("segment {seg} is larger than any real one");
                        }
                    }
                    Event::Done(seg) => {
                        self.publish(seg, &mut open, tx).await?;
                        let made = self.done(seg + 1).exists() && self.done(seg + 2).exists();
                        let spent = seg + 2 >= self.first + MAX_KEYS;
                        if made || spent || !self.hold(seg).await {
                            return Ok(Outcome::Stopped);
                        }
                    }
                }
            }
        }
        let status = child.wait().await?;
        let errors = errors.await.unwrap_or_default();
        match cutter.finish().filter(|_| status.success()) {
            Some(seg) => self.publish(seg, &mut open, tx).await?,
            None => {
                let last = errors.trim().lines().last().unwrap_or("no output");
                anyhow::bail!("ffmpeg {status}: {last}");
            }
        }
        Ok(Outcome::Done)
    }

    async fn publish(
        &self,
        seg: usize,
        open: &mut Option<(usize, tokio::fs::File)>,
        tx: &watch::Sender<Progress>,
    ) -> anyhow::Result<()> {
        use tokio::io::AsyncWriteExt;
        // What follows a broken read is padding.
        if self.watched.broke() {
            anyhow::bail!("the download stopped under the stream");
        }
        if let Some((_, mut f)) = open.take_if(|(s, _)| *s == seg) {
            f.flush().await?;
        }
        tokio::fs::rename(self.part(seg), self.done(seg)).await?;
        tx.send_modify(|p| p.next = p.next.max(seg + 1));
        Ok(())
    }

    /// Waits while far enough ahead. False once nobody is watching.
    async fn hold(&self, made: usize) -> bool {
        while made >= self.wanted.load(Ordering::Relaxed) + AHEAD {
            if tokio::time::timeout(IDLE, self.poke.notified())
                .await
                .is_err()
            {
                return false;
            }
        }
        true
    }

    fn args(&self, seek: f64) -> Vec<String> {
        let info = &self.plan.info;
        let mut a: Vec<String> = Vec::new();
        let mut add = |s: &[&str]| a.extend(s.iter().map(|s| s.to_string()));
        add(&["-v", "error", "-nostdin"]);
        add(&super::probe::guard(&self.input));
        if self.input.starts_with("http://") {
            add(&["-seekable", "1"]);
        }
        // Copying starts at the keyframe at or before the seek, so aim just past.
        let seek = match self.r {
            Rendition::Source if seek > 0.0 => seek + 0.002,
            Rendition::Source => 0.0,
            // Frames land on their own grid, so the wanted one may be a little
            // before; and an audio encoder needs a run-up.
            _ => (seek - 0.5).max(0.0),
        };
        if seek > 0.0 {
            add(&["-ss", &format!("{seek:.6}")]);
        }
        add(&["-i", &self.input, "-copyts"]);
        // Padded out, so every segment the playlist promises exists.
        let end = format!("{:.3}", info.start + info.duration);
        match self.r {
            Rendition::Audio(n) => {
                add(&["-map", &format!("0:{}", info.audio[n].index)]);
                add(&["-af", "aresample=async=1000,apad"]);
                add(&["-c:a", "aac", "-ac", "2", "-ar", "48000", "-b:a", "192k"]);
                add(&["-to", &end, "-pes_payload_size", "0"]);
            }
            Rendition::Encoded(h) => {
                let v = info.video.as_ref().expect("a video rendition");
                let bits = plan::bitrate(h);
                add(&["-map", &format!("0:{}", v.index)]);
                add(&["-vf", &filters(v, h, info.start + seek)]);
                add(&["-c:v", "libx264", "-preset", &self.tools.preset]);
                add(&["-profile:v", "high", "-level:v", plan::encoded_level(h)]);
                add(&["-crf", "22", "-maxrate", &bits.to_string()]);
                add(&["-bufsize", &(bits * 2).to_string()]);
                add(&[
                    "-to",
                    &end,
                    "-g",
                    "9999",
                    "-sc_threshold",
                    "0",
                    "-fps_mode",
                    "passthrough",
                ]);
                if self.tools.threads > 0 {
                    add(&["-threads", &self.tools.threads.to_string()]);
                }
                let keys: Vec<String> = self.plan.starts[self.first..]
                    .iter()
                    .take(MAX_KEYS)
                    .map(|s| format!("{:.3}", info.start + s - 0.002))
                    .collect();
                add(&["-force_key_frames", &keys.join(",")]);
            }
            _ => {
                let v = info.video.as_ref().expect("a video rendition");
                add(&["-map", &format!("0:{}", v.index), "-c:v", "copy"]);
                add(&["-bsf:v", "h264_mp4toannexb,dump_extra=freq=keyframe"]);
            }
        }
        add(&["-sn", "-dn", "-map_metadata", "-1", "-map_chapters", "-1"]);
        add(&["-avoid_negative_ts", "disabled"]);
        add(&[
            "-output_ts_offset",
            &format!("{:.6}", OFFSET_SECS - info.start),
        ]);
        add(&[
            "-muxdelay",
            "0",
            "-muxpreload",
            "0",
            "-f",
            "mpegts",
            "pipe:1",
        ]);
        a
    }
}

fn filters(v: &super::probe::Video, height: u32, from: f64) -> String {
    let mut f = look(v, height);
    // A skip into a gap has no frame to start with; the next one stands in.
    f.push(format!(
        "fps={:.5}:start_time={from:.6}",
        v.fps.clamp(5.0, 60.0)
    ));
    f.push("tpad=stop=-1:stop_mode=clone".into());
    f.push("format=yuv420p".into());
    f.join(",")
}

/// What a browser needs done to the picture: whole frames, its size, no HDR.
pub(super) fn look(v: &super::probe::Video, height: u32) -> Vec<String> {
    let mut f = Vec::new();
    if v.interlaced {
        f.push("yadif".to_string());
    }
    if v.height != height || v.width % 2 == 1 {
        f.push(format!("scale=-2:{height}"));
    }
    if let Some(curve) = &v.hdr {
        // Files often leave out the primaries, without which zscale gives up.
        f.push(format!(
            "setparams=color_primaries=bt2020:color_trc={curve}:colorspace=bt2020nc,\
             zscale=t=linear:npl=100,format=gbrpf32le,zscale=p=bt709,tonemap=hable:desat=0,\
             zscale=t=bt709:m=bt709:r=tv"
        ));
    }
    f
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sessions(encoders: usize) -> Sessions {
        let tools = Tools {
            ffmpeg: "ffmpeg".into(),
            threads: 0,
            preset: "ultrafast".into(),
        };
        Sessions::new(tools, encoders, Breaks::default())
    }

    /// A viewer's encode that may be stopped for another viewer.
    fn watch_something(s: &Sessions, permit: OwnedSemaphorePermit) {
        let (tx, progress) = watch::channel(Progress { next: 1, end: None });
        let ago = Instant::now().checked_sub(MIN_TURN * 2).unwrap();
        let session = Session {
            first: 0,
            progress,
            wanted: Arc::default(),
            poke: Arc::default(),
            used: Arc::new(Mutex::new(ago)),
            born: ago,
            encodes: true,
            task: tokio::spawn(async move {
                let _held = (permit, tx);
                std::future::pending::<()>().await
            }),
        };
        let key = ("f".into(), Rendition::Encoded(480));
        s.live.lock().unwrap().insert(key, vec![Arc::new(session)]);
    }

    #[tokio::test]
    async fn a_clip_waits_and_never_stops_a_viewer() {
        let s = sessions(1);
        watch_something(&s, s.encoder().await.unwrap());
        assert_eq!(s.clip_turn().await.err(), Some(SegmentError::Busy));
        assert_eq!(s.running(), 1);
        assert!(s.encoder().await.is_ok(), "another viewer may");
        assert_eq!(s.running(), 0);
    }

    #[tokio::test]
    async fn clips_are_capped_below_the_encoders() {
        let s = sessions(3);
        let turn = s.clip_turn().await.unwrap();
        assert_eq!(s.encoders.available_permits(), 2);
        assert_eq!(s.clip_turn().await.err(), Some(SegmentError::Busy));
        drop(turn);
        assert!(s.clip_turn().await.is_ok());
    }
}
