//! A span of a file encoded once into an MP4 that is sent as it is made.

use super::probe::MediaInfo;
use super::session::{Tools, look};
use super::source::Watched;
use std::io;
use std::pin::Pin;
use std::process::Stdio;
use std::task::{Context, Poll, ready};
use std::time::Duration;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWriteExt, DuplexStream, ReadBuf};
use tokio::process::{Child, ChildStdout, Command};
use tokio::task::JoinHandle;

pub const MAX_SECS: f64 = 180.0;
const MAX_HEIGHT: u32 = 1080;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Span {
    pub from: f64,
    pub to: f64,
}

impl Span {
    /// Within the file, forward, and no longer than [`MAX_SECS`].
    pub fn new(from: f64, to: f64, duration: f64) -> Result<Self, String> {
        if !from.is_finite() || !to.is_finite() || from < 0.0 {
            return Err("a clip needs a start and an end".into());
        }
        let to = if duration > 0.0 { to.min(duration) } else { to };
        if to - from < 0.5 {
            return Err("a clip ends after it starts".into());
        }
        if to - from > MAX_SECS + 0.5 {
            return Err(format!("a clip is at most {} minutes", MAX_SECS / 60.0));
        }
        Ok(Self { from, to })
    }

    pub fn secs(&self) -> f64 {
        self.to - self.from
    }
}

fn stamp(t: f64) -> String {
    let s = t.max(0.0).round() as u64;
    match s / 3600 {
        0 => format!("{}m{:02}s", s / 60, s % 60),
        h => format!("{h}h{:02}m{:02}s", s / 60 % 60, s % 60),
    }
}

/// The source's name with the span, and a container for what is in it.
pub fn file_name(source: &str, span: Span, video: bool) -> String {
    let base = source.rsplit('/').next().unwrap_or(source);
    let stem = base.rsplit_once('.').map_or(base, |(s, _)| s);
    let ext = if video { "mp4" } else { "m4a" };
    format!("{stem} {}-{}.{ext}", stamp(span.from), stamp(span.to))
}

/// The track asked for, else the one marked default, else the first.
fn audio_track(info: &MediaInfo, asked: Option<usize>) -> Option<u32> {
    asked
        .and_then(|n| info.audio.get(n))
        .or_else(|| info.audio.iter().find(|t| t.default))
        .or_else(|| info.audio.first())
        .map(|t| t.index)
}

/// Whether this ffmpeg can put the mark on: builds without freetype cannot.
pub async fn draws_text(ffmpeg: &str) -> bool {
    Command::new(ffmpeg)
        .args(["-hide_banner", "-filters"])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .await
        .is_ok_and(|o| {
            String::from_utf8_lossy(&o.stdout)
                .split_whitespace()
                .any(|w| w == "drawtext")
        })
}

const MARK: &str = "drawtext=text=kbve:fontcolor=white@0.55:shadowcolor=black@0.4:\
                    shadowx=1:shadowy=1:fontsize=h/22:x=w-tw-h/30:y=h-th-h/30";

pub fn args(
    tools: &Tools,
    info: &MediaInfo,
    input: &str,
    span: Span,
    audio: Option<usize>,
    mark: bool,
) -> Vec<String> {
    let mut a: Vec<String> = Vec::new();
    let mut add = |s: &[&str]| a.extend(s.iter().map(|s| s.to_string()));
    add(&["-v", "error", "-nostdin"]);
    add(&super::probe::guard(input));
    if input.starts_with("http://") {
        add(&["-seekable", "1"]);
    }
    add(&["-ss", &format!("{:.3}", span.from), "-i", input]);
    add(&["-t", &format!("{:.3}", span.secs())]);
    if let Some(v) = &info.video {
        let mut f = look(v, v.height.min(MAX_HEIGHT) / 2 * 2);
        if mark {
            f.push(MARK.into());
        }
        f.push("format=yuv420p".into());
        add(&["-map", &format!("0:{}", v.index), "-vf", &f.join(",")]);
        add(&["-c:v", "libx264", "-preset", &tools.preset]);
        add(&["-profile:v", "high", "-crf", "21"]);
        if tools.threads > 0 {
            add(&["-threads", &tools.threads.to_string()]);
        }
    }
    if let Some(n) = audio_track(info, audio) {
        add(&["-map", &format!("0:{n}")]);
        add(&["-c:a", "aac", "-ac", "2", "-ar", "48000", "-b:a", "192k"]);
    }
    add(&["-sn", "-dn", "-map_metadata", "-1", "-map_chapters", "-1"]);
    add(&["-movflags", "frag_keyframe+empty_moov+default_base_moof"]);
    add(&["-f", "mp4", "pipe:1"]);
    a
}

/// How long an encoder is kept for a download.
#[derive(Clone, Copy)]
pub struct Patience {
    /// With nothing made or nothing taken.
    pub stall: Duration,
    pub whole: Duration,
}

impl Default for Patience {
    fn default() -> Self {
        Self {
            stall: Duration::from_secs(60),
            whole: Duration::from_secs(30 * 60),
        }
    }
}

const CHUNK: usize = 64 << 10;

/// The encoder's output, which ends in an error unless the encoder finished. The
/// encoder and its turn go when this is dropped.
pub struct Clip {
    out: DuplexStream,
    pump: Option<JoinHandle<io::Result<()>>>,
}

impl Clip {
    /// Waits for the first bytes, so a file ffmpeg cannot read is an error and
    /// not an empty download.
    pub async fn start<T: Send + 'static>(
        ffmpeg: &str,
        args: Vec<String>,
        watched: Watched,
        turn: T,
        patience: Patience,
    ) -> anyhow::Result<Self> {
        let mut child = Command::new(ffmpeg)
            .args(args)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .kill_on_drop(true)
            .spawn()?;
        let mut made = child.stdout.take().expect("piped");
        let mut head = vec![0; CHUNK];
        let n = tokio::time::timeout(patience.stall, made.read(&mut head))
            .await
            .map_err(|_| anyhow::anyhow!("nothing came out in time"))??;
        if n == 0 {
            let status = child.wait().await?;
            anyhow::bail!("ffmpeg {status} before any of the clip");
        }
        head.truncate(n);
        let (to, out) = tokio::io::duplex(CHUNK);
        let pump = tokio::spawn(async move {
            let _turn = turn;
            let end = tokio::time::timeout(
                patience.whole,
                pump(child, made, head, to, watched, patience.stall),
            );
            let end = end.await.unwrap_or_else(|_| Err(late()));
            if let Err(e) = &end {
                tracing::warn!(event = "clip_failed", error = %e, "clip cut short");
            }
            end
        });
        Ok(Self {
            out,
            pump: Some(pump),
        })
    }
}

fn late() -> io::Error {
    io::Error::new(io::ErrorKind::TimedOut, "the clip stalled")
}

async fn pump(
    mut child: Child,
    mut made: ChildStdout,
    mut buf: Vec<u8>,
    mut to: DuplexStream,
    watched: Watched,
    stall: Duration,
) -> io::Result<()> {
    let mut n = buf.len();
    buf.resize(CHUNK, 0);
    while n > 0 {
        let sent = tokio::time::timeout(stall, to.write_all(&buf[..n]));
        sent.await.map_err(|_| late())??;
        let read = tokio::time::timeout(stall, made.read(&mut buf));
        n = read.await.map_err(|_| late())??;
    }
    let status = child.wait().await?;
    // ffmpeg takes a broken read for the end and reports success.
    if watched.broke() || !status.success() {
        return Err(io::Error::other(format!("ffmpeg {status} during the clip")));
    }
    Ok(())
}

impl AsyncRead for Clip {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        let before = buf.filled().len();
        ready!(Pin::new(&mut self.out).poll_read(cx, buf))?;
        if buf.filled().len() > before || buf.remaining() == 0 {
            return Poll::Ready(Ok(()));
        }
        let Some(pump) = &mut self.pump else {
            return Poll::Ready(Ok(()));
        };
        let end = ready!(Pin::new(pump).poll(cx));
        self.pump = None;
        Poll::Ready(end.unwrap_or_else(|e| Err(io::Error::other(e))))
    }
}

impl Drop for Clip {
    fn drop(&mut self) {
        if let Some(pump) = &self.pump {
            pump.abort();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::play::probe::{Track, Video};
    use crate::play::source::Breaks;
    use std::sync::Arc;
    use tokio::sync::Semaphore;

    fn info(video: bool) -> MediaInfo {
        let t = |index, default| Track {
            index,
            codec: "aac".into(),
            lang: None,
            title: None,
            default,
            forced: false,
            channels: 2,
        };
        MediaInfo {
            start: 0.0,
            duration: 600.0,
            bit_rate: 0,
            video: video.then(|| Video {
                index: 0,
                codec: "hevc".into(),
                profile: "Main".into(),
                level: 120,
                pix_fmt: "yuv420p".into(),
                width: 3840,
                height: 2160,
                fps: 24.0,
                hdr: None,
                interlaced: false,
            }),
            audio: vec![t(1, false), t(2, true)],
            subtitles: vec![],
        }
    }

    #[test]
    fn a_span_stays_in_the_file_and_short() {
        let ok = Span::new(10.0, 40.0, 600.0).unwrap();
        assert_eq!((ok.from, ok.to, ok.secs()), (10.0, 40.0, 30.0));
        assert_eq!(Span::new(590.0, 640.0, 600.0).unwrap().to, 600.0);
        assert!(
            Span::new(10.0, 200.0, 600.0)
                .unwrap_err()
                .contains("at most")
        );
        assert!(Span::new(40.0, 10.0, 600.0).is_err());
        assert!(Span::new(-1.0, 10.0, 600.0).is_err());
        assert!(Span::new(f64::NAN, 10.0, 600.0).is_err());
        assert!(Span::new(700.0, 710.0, 600.0).is_err());
    }

    #[test]
    fn a_clip_is_named_for_its_source_and_span() {
        let s = Span::new(75.0, 125.0, 0.0).unwrap();
        assert_eq!(file_name("Show/Ep 1.mkv", s, true), "Ep 1 1m15s-2m05s.mp4");
        let late = Span {
            from: 3661.0,
            to: 3700.0,
        };
        assert_eq!(
            file_name("song.flac", late, false),
            "song 1h01m01s-1h01m40s.m4a"
        );
    }

    #[test]
    fn a_4k_hevc_file_becomes_1080p_h264_with_the_chosen_sound() {
        let tools = Tools {
            ffmpeg: "ffmpeg".into(),
            threads: 2,
            preset: "veryfast".into(),
        };
        let span = Span::new(12.5, 42.5, 600.0).unwrap();
        let a = args(&tools, &info(true), "file:/lib/x.mkv", span, None, false).join(" ");
        assert!(a.contains("-ss 12.500 -i file:/lib/x.mkv -t 30.000"), "{a}");
        assert!(a.contains("scale=-2:1080,format=yuv420p"), "{a}");
        assert!(a.contains("-c:v libx264 -preset veryfast"), "{a}");
        assert!(a.contains("-map 0:2 -c:a aac"), "the default track: {a}");
        let picked = args(&tools, &info(true), "file:/x", span, Some(0), true).join(" ");
        assert!(picked.contains(",drawtext=text=kbve:"), "{picked}");
        assert!(picked.contains("-map 0:1 -c:a"), "{picked}");
        let sound = args(&tools, &info(false), "file:/x", span, None, true).join(" ");
        assert!(!sound.contains("drawtext"), "{sound}");
        assert!(!sound.contains("libx264"), "{sound}");
        assert!(sound.ends_with("-f mp4 pipe:1"), "{sound}");
    }
    /// A clip of what a shell script puts out, and where its turn came from.
    async fn scripted(script: &str, patience: Patience) -> (anyhow::Result<Clip>, Arc<Semaphore>) {
        let turns = Arc::new(Semaphore::new(1));
        let turn = turns.clone().try_acquire_owned().unwrap();
        let args = vec!["-c".into(), script.into()];
        let (_, watched) = Breaks::default().watch("file:/x");
        let clip = Clip::start("sh", args, watched, turn, patience).await;
        (clip, turns)
    }

    async fn freed(turns: &Semaphore) {
        let turn = tokio::time::timeout(Duration::from_secs(10), turns.acquire()).await;
        turn.expect("the turn is given back").unwrap().forget();
    }

    #[tokio::test]
    async fn a_clip_ends_cleanly_only_if_the_encoder_did() {
        let mut got = Vec::new();
        let (clip, turns) = scripted("printf abc", Patience::default()).await;
        clip.unwrap().read_to_end(&mut got).await.unwrap();
        assert_eq!(got, b"abc");
        freed(&turns).await;

        got.clear();
        let (clip, _) = scripted("printf abc; exit 3", Patience::default()).await;
        let end = clip.unwrap().read_to_end(&mut got).await;
        assert!(end.is_err(), "not a short clip");
        assert_eq!(got, b"abc");

        let (clip, _) = scripted("exit 3", Patience::default()).await;
        assert!(clip.is_err());
    }

    #[tokio::test]
    async fn a_broken_source_is_not_a_whole_clip() {
        let breaks = Breaks::default();
        let (_, watched) = breaks.watch("http://127.0.0.1:1/x");
        breaks.mark(Some(0));
        let args = vec!["-c".into(), "printf abc".into()];
        let clip = Clip::start("sh", args, watched, (), Patience::default()).await;
        let end = clip.unwrap().read_to_end(&mut Vec::new()).await;
        assert!(end.is_err());
    }

    #[tokio::test]
    async fn a_download_left_hanging_gives_its_turn_back() {
        let brief = Duration::from_millis(300);
        let stalls = Patience {
            stall: brief,
            ..Patience::default()
        };
        let (clip, turns) = scripted("exec cat /dev/zero", stalls).await;
        let mut clip = clip.unwrap();
        freed(&turns).await;
        assert!(clip.read_to_end(&mut Vec::new()).await.is_err());

        let runs_on = Patience {
            whole: brief,
            ..Patience::default()
        };
        let (clip, turns) = scripted("exec cat /dev/zero", runs_on).await;
        freed(&turns).await;
        drop(clip);

        let (clip, turns) = scripted("exec cat /dev/zero", Patience::default()).await;
        drop(clip);
        freed(&turns).await;
    }

    #[tokio::test]
    async fn a_slow_download_is_not_a_stalled_one() {
        let stalls = Patience {
            stall: Duration::from_secs(2),
            ..Patience::default()
        };
        let (clip, _) = scripted("head -c 600000 /dev/zero", stalls).await;
        let mut clip = clip.unwrap();
        let mut all = 0;
        let mut buf = vec![0; CHUNK];
        loop {
            let n = clip.read(&mut buf).await.unwrap();
            if n == 0 {
                break;
            }
            all += n;
            tokio::time::sleep(Duration::from_millis(300)).await;
        }
        assert_eq!(all, 600_000);
    }
}
