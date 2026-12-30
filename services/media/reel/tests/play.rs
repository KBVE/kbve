//! Real ffmpeg, awkward files: what is served must be the same whether it was
//! reached by watching or by skipping, and in step with the sound.

use reel::play::plan::{Plan, Rendition};
use reel::play::probe::{probe, scan_keyframes};
use reel::play::session::{Job, SegmentError, Sessions, Tools};
use reel::play::source::Breaks;
use reel::play::{index, ts};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

const FRAMES: &str = "testsrc2=duration=60:size=640x360:rate=24000/1001";
const KEYS: &str = "1.3,7.7,8.1,19.9,20.4,33.3,47.01";

fn ffmpeg(args: &[&str], out: &Path) {
    let status = Command::new("ffmpeg")
        .args(["-y", "-v", "error"])
        .args(args)
        .arg(out)
        .status()
        .unwrap();
    assert!(status.success(), "{args:?}");
}

/// Irregular keyframes, B-frames across them, 5.1 and a second language.
fn awkward(dir: &Path) -> PathBuf {
    let out = dir.join("a.mkv");
    std::fs::write(
        dir.join("s.srt"),
        "1\n00:00:01,000 --> 00:00:03,000\nOne\n\n2\n00:00:35,500 --> 00:00:42,000\nTwo\n",
    )
    .unwrap();
    ffmpeg(
        &[
            "-f",
            "lavfi",
            "-i",
            FRAMES,
            "-f",
            "lavfi",
            "-i",
            "sine=f=440:duration=60",
            "-f",
            "lavfi",
            "-i",
            "sine=f=880:duration=60",
            "-i",
            dir.join("s.srt").to_str().unwrap(),
            "-map",
            "0",
            "-map",
            "1",
            "-map",
            "2",
            "-map",
            "3",
            "-c:v",
            "libx264",
            "-preset",
            "veryfast",
            "-bf",
            "3",
            "-x264-params",
            "open-gop=1:keyint=170:min-keyint=20:scenecut=60",
            "-force_key_frames",
            KEYS,
            "-pix_fmt",
            "yuv420p",
            "-c:a:0",
            "ac3",
            "-ac:a:0",
            "6",
            "-c:a:1",
            "aac",
            "-c:s",
            "srt",
            "-metadata:s:a:0",
            "language=eng",
            "-metadata:s:a:1",
            "language=fra",
        ],
        &out,
    );
    out
}

fn sessions(encoders: usize) -> Sessions {
    Sessions::new(
        Tools {
            ffmpeg: "ffmpeg".into(),
            threads: 0,
            preset: "ultrafast".into(),
        },
        encoders,
        Breaks::default(),
    )
}

async fn planned(file: &Path) -> Plan {
    let input = format!("file:{}", file.display());
    let info = probe("ffprobe", &input).await.unwrap();
    let mut f = tokio::fs::File::open(file).await.unwrap();
    let keys = match index::keyframes(&mut f).await.unwrap() {
        Some(k) => Some(k),
        None => scan_keyframes("ffprobe", &input).await.ok(),
    };
    let start = info.start;
    Plan::new(
        info,
        keys.map(|k| k.into_iter().map(|t| t - start).collect()),
    )
}

/// Presentation times in a segment, from the beginning of the file.
fn times(seg: &Path) -> Vec<f64> {
    let out = Command::new("ffprobe")
        .args([
            "-v",
            "quiet",
            "-show_entries",
            "packet=pts_time",
            "-of",
            "csv=p=0",
        ])
        .arg(seg)
        .output()
        .unwrap();
    let mut t: Vec<f64> = String::from_utf8(out.stdout)
        .unwrap()
        .lines()
        .filter_map(|l| l.trim_end_matches(',').parse::<f64>().ok())
        .map(|t| t - ts::OFFSET_SECS)
        .collect();
    t.sort_by(f64::total_cmp);
    t
}

fn first_frame_decodes(seg: &Path) {
    let out = Command::new("ffmpeg")
        .args(["-v", "error", "-i"])
        .arg(seg)
        .args(["-frames:v", "1", "-f", "null", "-"])
        .output()
        .unwrap();
    assert!(out.status.success(), "{}", seg.display());
}

async fn get(
    s: &Sessions,
    dir: &Path,
    plan: &Plan,
    file: &Path,
    r: Rendition,
    n: usize,
) -> PathBuf {
    let input = format!("file:{}", file.display());
    let job = Job {
        dir,
        plan,
        input: &input,
    };
    match s.segment(job, r, n).await {
        Ok(p) => p,
        Err(e) => panic!("{r} {n}: {e:?}"),
    }
}

async fn same_either_way(file: &Path, want_copy: bool) {
    let plan = planned(file).await;
    assert_eq!(plan.copy, want_copy, "{}", file.display());
    let tmp = tempfile::tempdir().unwrap();
    let (watched, skipped) = (tmp.path().join("w"), tmp.path().join("s"));
    let mut renditions: Vec<Rendition> = plan.video().into_iter().take(2).collect();
    renditions.extend((0..plan.info.audio.len()).map(Rendition::Audio));
    let count = plan.starts.len();
    for r in renditions {
        let s = sessions(4);
        for n in 0..count {
            let seg = get(&s, &watched, &plan, file, r, n).await;
            let t = times(&seg);
            let (from, to) = plan.span(r, n).unwrap();
            assert!(!t.is_empty(), "{r} {n} is empty");
            let slack = if matches!(r, Rendition::Audio(_)) {
                0.06
            } else {
                0.3
            };
            assert!(
                t[0] > from - slack && t[0] < from + 0.1,
                "{r} {n} starts {} not {from}",
                t[0]
            );
            assert!(*t.last().unwrap() < to + 0.1, "{r} {n} runs past {to}");
            if !matches!(r, Rendition::Audio(_)) {
                first_frame_decodes(&seg);
            }
        }
        // Skip about, each from a session of its own.
        for n in [count - 1, count / 2, 1, count / 2 + 1] {
            let fresh = sessions(4);
            let dir = skipped.join(format!("{n}"));
            let a = times(&get(&s, &watched, &plan, file, r, n).await);
            let b = times(&get(&fresh, &dir, &plan, file, r, n).await);
            let near = matches!(r, Rendition::Audio(_));
            assert!(
                a.len().abs_diff(b.len()) <= usize::from(near) * 2 && (a[0] - b[0]).abs() < 0.03,
                "{r} {n}: watched {} from {}, skipped {} from {}",
                a.len(),
                a[0],
                b.len(),
                b[0]
            );
        }
    }
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "requires ffmpeg/ffprobe"]
async fn matroska_mp4_and_transport_streams_cut_the_same_either_way() {
    let tmp = tempfile::tempdir().unwrap();
    let mkv = awkward(tmp.path());
    let src = mkv.to_str().unwrap();
    same_either_way(&mkv, true).await;
    let mp4 = tmp.path().join("a.mp4");
    ffmpeg(
        &["-i", src, "-map", "0:v", "-map", "0:a:1", "-c", "copy"],
        &mp4,
    );
    same_either_way(&mp4, true).await;
    // A clock that starts elsewhere.
    let ts = tmp.path().join("a.ts");
    ffmpeg(
        &[
            "-itsoffset",
            "100",
            "-i",
            src,
            "-map",
            "0:v",
            "-map",
            "0:a:0",
            "-c",
            "copy",
        ],
        &ts,
    );
    same_either_way(&ts, true).await;
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "requires ffmpeg/ffprobe"]
async fn what_browsers_cannot_decode_is_encoded() {
    let tmp = tempfile::tempdir().unwrap();
    let hevc = tmp.path().join("h.mkv");
    ffmpeg(
        &[
            "-f",
            "lavfi",
            "-i",
            "testsrc2=duration=30:size=426x240:rate=30",
            "-f",
            "lavfi",
            "-i",
            "sine=duration=24",
            "-c:v",
            "libx265",
            "-preset",
            "ultrafast",
            "-pix_fmt",
            "yuv420p10le",
            "-x265-params",
            "log-level=none",
            "-c:a",
            "ac3",
        ],
        &hevc,
    );
    // The sound ends six seconds early; its segments must still be there.
    same_either_way(&hevc, false).await;
    let plan = planned(&hevc).await;
    let s = sessions(2);
    let seg = get(&s, &tmp.path().join("c"), &plan, &hevc, plan.video()[0], 3).await;
    let out = Command::new("ffprobe")
        .args([
            "-v",
            "quiet",
            "-show_entries",
            "stream=codec_name,pix_fmt",
            "-of",
            "csv=p=0",
        ])
        .arg(seg)
        .output()
        .unwrap();
    assert!(String::from_utf8_lossy(&out.stdout).starts_with("h264,yuv420p"));
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "requires ffmpeg/ffprobe"]
async fn a_variable_frame_rate_and_a_clock_below_zero_still_cut() {
    let tmp = tempfile::tempdir().unwrap();
    let vfr = tmp.path().join("v.mkv");
    ffmpeg(
        &[
            "-f",
            "lavfi",
            "-i",
            "testsrc2=duration=40:size=320x180:rate=30",
            "-vf",
            "select='not(between(t,10,21))+eq(mod(n,29),0)'",
            "-fps_mode",
            "vfr",
            "-c:v",
            "mpeg4",
            "-q:v",
            "5",
        ],
        &vfr,
    );
    same_either_way(&vfr, false).await;
    let early = tmp.path().join("e.mp4");
    ffmpeg(
        &[
            "-f",
            "lavfi",
            "-i",
            "testsrc2=duration=30:size=320x180:rate=25",
            "-f",
            "lavfi",
            "-i",
            "sine=duration=30",
            "-c:v",
            "libx264",
            "-g",
            "50",
            "-pix_fmt",
            "yuv420p",
            "-c:a",
            "aac",
            "-movflags",
            "+faststart",
        ],
        &early,
    );
    same_either_way(&early, true).await;
}

#[tokio::test]
#[ignore = "requires ffmpeg/ffprobe"]
async fn the_containers_index_agrees_with_reading_every_packet() {
    let tmp = tempfile::tempdir().unwrap();
    let mkv = awkward(tmp.path());
    let src = mkv.to_str().unwrap();
    let mp4 = tmp.path().join("a.mp4");
    ffmpeg(
        &["-i", src, "-map", "0:v", "-map", "0:a:1", "-c", "copy"],
        &mp4,
    );
    let fast = tmp.path().join("f.mp4");
    ffmpeg(
        &[
            "-i",
            src,
            "-map",
            "0:v",
            "-map",
            "0:a:1",
            "-c",
            "copy",
            "-movflags",
            "+faststart",
        ],
        &fast,
    );
    for f in [&mkv, &mp4, &fast] {
        let mut file = tokio::fs::File::open(f).await.unwrap();
        let got = index::keyframes(&mut file).await.unwrap().unwrap();
        let want = scan_keyframes("ffprobe", f.to_str().unwrap())
            .await
            .unwrap();
        assert_eq!(got.len(), want.len(), "{}", f.display());
        for (a, b) in got.iter().zip(&want) {
            assert!((a - b).abs() < 0.002, "{}: {a} {b}", f.display());
        }
    }
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "requires ffmpeg/ffprobe"]
async fn subtitles_come_in_windows_on_the_streams_clock() {
    let tmp = tempfile::tempdir().unwrap();
    let mkv = awkward(tmp.path());
    let plan = planned(&mkv).await;
    let s = sessions(1);
    let seg = get(
        &s,
        &tmp.path().join("c"),
        &plan,
        &mkv,
        Rendition::Subtitle(0),
        0,
    )
    .await;
    let vtt = std::fs::read_to_string(seg).unwrap();
    assert!(vtt.contains("MPEGTS:900000"));
    // The file may begin a few milliseconds before its own zero.
    assert!(vtt.contains("00:00:35.5") && vtt.contains("\nTwo"), "{vtt}");
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "requires ffmpeg/ffprobe"]
async fn a_skip_far_in_does_not_pay_for_what_it_skipped() {
    let tmp = tempfile::tempdir().unwrap();
    let long = tmp.path().join("l.mkv");
    ffmpeg(
        &[
            "-f",
            "lavfi",
            "-i",
            "testsrc2=duration=3600:size=320x180:rate=24",
            "-f",
            "lavfi",
            "-i",
            "sine=duration=3600",
            "-c:v",
            "mpeg4",
            "-q:v",
            "9",
            "-c:a",
            "ac3",
        ],
        &long,
    );
    let plan = planned(&long).await;
    let dir = tmp.path().join("c");
    for r in [plan.video()[0], Rendition::Audio(0)] {
        let at = Instant::now();
        get(&sessions(2), &dir, &plan, &long, r, 850).await;
        assert!(
            at.elapsed() < Duration::from_secs(3),
            "{r} took {:?}",
            at.elapsed()
        );
    }
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "requires ffmpeg/ffprobe"]
async fn a_session_waits_for_its_viewer_and_encoders_are_capped() {
    let tmp = tempfile::tempdir().unwrap();
    let long = tmp.path().join("l.mkv");
    ffmpeg(
        &[
            "-f",
            "lavfi",
            "-i",
            "testsrc2=duration=600:size=320x180:rate=10",
            "-c:v",
            "mpeg4",
            "-q:v",
            "9",
        ],
        &long,
    );
    let plan = planned(&long).await;
    let s = sessions(1);
    let dir = tmp.path().join("c");
    let r = plan.video()[0];
    get(&s, &dir, &plan, &long, r, 0).await;
    tokio::time::sleep(Duration::from_secs(4)).await;
    let made = std::fs::read_dir(dir.join(r.to_string()))
        .unwrap()
        .flatten()
        .filter(|e| e.file_name().to_string_lossy().ends_with(".ts"))
        .count();
    assert!((5..=20).contains(&made), "{made} made for one asked");

    // The far end is a new session, which takes its turn on the one encoder.
    let input = format!("file:{}", long.display());
    let job = || Job {
        dir: &dir,
        plan: &plan,
        input: &input,
    };
    assert_eq!(s.segment(job(), r, 9999).await, Err(SegmentError::NotFound));
    for n in [140, 60, 141, 61] {
        let asked = Instant::now();
        while s.segment(job(), r, n).await.is_err() {
            assert!(asked.elapsed() < Duration::from_secs(10), "{n} never came");
            tokio::time::sleep(Duration::from_millis(250)).await;
        }
        assert!(s.running() <= 1, "one encoder, one session");
    }
    s.forget(&dir);
    assert_eq!(s.running(), 0);
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "requires ffmpeg/ffprobe"]
async fn a_broken_file_fails_and_says_why() {
    let tmp = tempfile::tempdir().unwrap();
    let mkv = awkward(tmp.path());
    let plan = planned(&mkv).await;
    std::fs::write(&mkv, b"not a video any more").unwrap();
    let input = format!("file:{}", mkv.display());
    let dir = tmp.path().join("c");
    let job = Job {
        dir: &dir,
        plan: &plan,
        input: &input,
    };
    let got = sessions(1).segment(job, Rendition::Source, 0).await;
    assert!(matches!(got, Err(SegmentError::Failed(_))), "{got:?}");
}

/// Seconds from the beginning of the file at which the sound starts in a segment.
fn onset(seg: &Path) -> f64 {
    let out = Command::new("ffmpeg")
        .args(["-hide_banner", "-copyts", "-i"])
        .arg(seg)
        .args(["-af", "silencedetect=n=-30dB:d=0.2", "-f", "null", "-"])
        .output()
        .unwrap();
    let text = String::from_utf8_lossy(&out.stderr).into_owned();
    let at = text
        .lines()
        .find_map(|l| {
            l.split("silence_end: ")
                .nth(1)?
                .split(' ')
                .next()?
                .parse::<f64>()
                .ok()
        })
        .unwrap_or_else(|| panic!("no onset: {text}"));
    at - ts::OFFSET_SECS
}

/// And at which the picture turns white.
fn flash(seg: &Path) -> f64 {
    let out = Command::new("ffmpeg")
        .args(["-hide_banner", "-copyts", "-i"])
        .arg(seg)
        .args(["-vf", "blackdetect=d=0.2:pix_th=0.2", "-f", "null", "-"])
        .output()
        .unwrap();
    let text = String::from_utf8_lossy(&out.stderr).into_owned();
    let at = text
        .lines()
        .find_map(|l| {
            l.split("black_end:")
                .nth(1)?
                .split(' ')
                .next()?
                .parse::<f64>()
                .ok()
        })
        .unwrap_or_else(|| panic!("no flash: {text}"));
    at - ts::OFFSET_SECS
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "requires ffmpeg/ffprobe"]
async fn picture_and_sound_stay_together_after_a_skip() {
    let tmp = tempfile::tempdir().unwrap();
    // Black and silent, white and loud from 50.5 s to the end.
    for (name, video) in [
        (
            "copy.mkv",
            &["-c:v", "libx264", "-g", "48", "-pix_fmt", "yuv420p"][..],
        ),
        (
            "encode.mkv",
            &["-c:v", "libx265", "-x265-params", "log-level=none"][..],
        ),
    ] {
        let file = tmp.path().join(name);
        let args = [
            &[
                "-f",
                "lavfi",
                "-i",
                "color=black:s=320x180:r=24:d=60,drawbox=c=white:t=fill:enable='gte(t,50.5)'",
                "-f",
                "lavfi",
                "-i",
                "sine=d=60,volume='gte(t,50.5)':eval=frame",
                "-c:a",
                "ac3",
            ],
            video,
        ]
        .concat();
        ffmpeg(&args, &file);
        let plan = planned(&file).await;
        let s = sessions(2);
        let dir = tmp.path().join(format!("{name}-c"));
        let n = plan.starts.iter().rposition(|s| *s < 50.0).unwrap();
        let v = get(&s, &dir, &plan, &file, plan.video()[0], n).await;
        let a = get(&s, &dir, &plan, &file, Rendition::Audio(0), n).await;
        let (flash, onset) = (flash(&v), onset(&a));
        assert!((flash - 50.5).abs() < 0.05, "{name}: picture at {flash}");
        assert!((onset - 50.5).abs() < 0.06, "{name}: sound at {onset}");
    }
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "requires ffmpeg/ffprobe"]
async fn hdr_is_brought_into_range_even_half_labelled() {
    let filters = Command::new("ffmpeg")
        .args(["-v", "quiet", "-filters"])
        .output()
        .unwrap();
    if !String::from_utf8_lossy(&filters.stdout).contains(" zscale ") {
        eprintln!("skipped: this ffmpeg has no zscale");
        return;
    }
    let tmp = tempfile::tempdir().unwrap();
    for (name, primaries) in [("full.mkv", "bt2020"), ("half.mkv", "unknown")] {
        let file = tmp.path().join(name);
        let space = if primaries == "bt2020" {
            "bt2020nc"
        } else {
            "unknown"
        };
        let set = format!(
            "format=yuv420p10le,setparams=color_primaries={primaries}:color_trc=smpte2084:colorspace={space}:range=tv"
        );
        ffmpeg(
            &[
                "-f",
                "lavfi",
                "-i",
                "testsrc2=d=10:s=640x360:r=24",
                "-vf",
                &set,
                "-c:v",
                "libx265",
                "-x265-params",
                "log-level=none",
                "-color_trc",
                "smpte2084",
            ],
            &file,
        );
        let plan = planned(&file).await;
        assert!(plan.info.video.as_ref().unwrap().hdr.is_some(), "{name}");
        let dir = tmp.path().join(format!("{name}-c"));
        let seg = get(&sessions(1), &dir, &plan, &file, plan.video()[0], 1).await;
        first_frame_decodes(&seg);
    }
}

#[tokio::test]
#[ignore = "requires ffmpeg/ffprobe"]
async fn a_playlist_posing_as_a_video_is_not_opened() {
    let tmp = tempfile::tempdir().unwrap();
    let real = tmp.path().join("secret.ts");
    ffmpeg(
        &[
            "-f",
            "lavfi",
            "-i",
            "testsrc2=d=5:s=320x180",
            "-c:v",
            "mpeg2video",
        ],
        &real,
    );
    let posing = [
        (
            "hls.mp4",
            format!(
                "#EXTM3U\n#EXT-X-TARGETDURATION:5\n#EXTINF:5,\n{}\n#EXT-X-ENDLIST\n",
                real.display()
            ),
        ),
        (
            "concat.mkv",
            format!("ffconcat version 1.0\nfile {}\n", real.display()),
        ),
    ];
    for (name, body) in posing {
        let file = tmp.path().join(name);
        std::fs::write(&file, body).unwrap();
        let got = probe("ffprobe", &format!("file:{}", file.display())).await;
        assert!(got.is_err(), "{name}: {got:?}");
    }
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "requires ffmpeg/ffprobe"]
async fn what_was_trimmed_is_made_again_while_its_session_lives() {
    let tmp = tempfile::tempdir().unwrap();
    let mkv = awkward(tmp.path());
    let plan = planned(&mkv).await;
    let s = sessions(2);
    let dir = tmp.path().join("c");
    for n in 0..4 {
        get(&s, &dir, &plan, &mkv, Rendition::Source, n).await;
    }
    std::fs::remove_file(dir.join("source/1.ts")).unwrap();
    let at = Instant::now();
    get(&s, &dir, &plan, &mkv, Rendition::Source, 1).await;
    assert!(at.elapsed() < Duration::from_secs(3));
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "requires ffmpeg/ffprobe"]
async fn sparse_subtitles_do_not_read_the_rest_of_the_file() {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};
    let tmp = tempfile::tempdir().unwrap();
    let srt = tmp.path().join("s.srt");
    std::fs::write(
        &srt,
        "1\n00:00:05,000 --> 00:00:07,000\nEarly\n\n2\n00:09:50,000 --> 00:09:55,000\nLate\n",
    )
    .unwrap();
    let file = tmp.path().join("m.mkv");
    ffmpeg(
        &[
            "-f",
            "lavfi",
            "-i",
            "testsrc2=duration=600:size=640x360:rate=24",
            "-f",
            "lavfi",
            "-i",
            "sine=duration=600",
            "-i",
            srt.to_str().unwrap(),
            "-map",
            "0",
            "-map",
            "1",
            "-map",
            "2",
            "-c:v",
            "mpeg4",
            "-q:v",
            "4",
            "-c:a",
            "ac3",
            "-c:s",
            "srt",
        ],
        &file,
    );
    let plan = planned(&file).await;
    let total = std::fs::metadata(&file).unwrap().len() as usize;
    let sent = Arc::new(AtomicUsize::new(0));
    let (path, count) = (file.clone(), sent.clone());
    let app = axum::Router::new().route(
        "/m",
        axum::routing::get(move |headers: axum::http::HeaderMap| async move {
            use futures_util::StreamExt;
            let f = tokio::fs::File::open(&path).await.unwrap();
            let len = f.metadata().await.unwrap().len();
            let range = headers.get("range").and_then(|h| h.to_str().ok());
            let resp = reel::stream::serve_range(f, len, range, "video/x-matroska").await;
            let (head, body) = resp.into_parts();
            let counted = body.into_data_stream().inspect(move |c| {
                if let Ok(c) = c {
                    count.fetch_add(c.len(), Ordering::Relaxed);
                }
            });
            axum::response::Response::from_parts(head, axum::body::Body::from_stream(counted))
        }),
    );
    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let input = format!("http://{}/m", l.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(l, app).await.unwrap() });
    let dir = tmp.path().join("c");
    let s = sessions(1);
    for (n, text) in [(0, Some("Early")), (4, None), (9, Some("Late"))] {
        sent.store(0, Ordering::Relaxed);
        let job = Job {
            dir: &dir,
            plan: &plan,
            input: &input,
        };
        let seg = s.segment(job, Rendition::Subtitle(0), n).await.unwrap();
        let vtt = std::fs::read_to_string(seg).unwrap();
        assert_eq!(vtt.contains("-->"), text.is_some(), "{n}: {vtt}");
        assert!(text.is_none_or(|t| vtt.contains(t)), "{n}: {vtt}");
        let read = sent.load(Ordering::Relaxed);
        assert!(read < total / 2, "{n} read {read} of {total}");
    }
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "requires ffmpeg/ffprobe"]
async fn a_clip_is_the_span_asked_for_with_the_sound_picked() {
    use reel::play::clip::{Clip, Patience, Span, args, draws_text};
    use tokio::io::AsyncReadExt;
    let tmp = tempfile::tempdir().unwrap();
    let file = awkward(tmp.path());
    let input = format!("file:{}", file.display());
    let info = probe("ffprobe", &input).await.unwrap();
    let tools = Tools {
        ffmpeg: "ffmpeg".into(),
        threads: 0,
        preset: "ultrafast".into(),
    };
    let span = Span::new(12.5, 22.5, info.duration).unwrap();
    let (_, watched) = Breaks::default().watch(&input);
    let mark = draws_text("ffmpeg").await;
    let mut clip = Clip::start(
        "ffmpeg",
        args(&tools, &info, &input, span, Some(1), mark),
        watched,
        (),
        Patience::default(),
    )
    .await
    .unwrap();
    let mut bytes = Vec::new();
    clip.read_to_end(&mut bytes).await.unwrap();
    let out = tmp.path().join("clip.mp4");
    std::fs::write(&out, &bytes).unwrap();
    let probed = Command::new("ffprobe")
        .args([
            "-v",
            "quiet",
            "-show_entries",
            "stream=codec_name,channels:format=duration",
        ])
        .args(["-of", "csv=p=0"])
        .arg(&out)
        .output()
        .unwrap();
    let text = String::from_utf8_lossy(&probed.stdout);
    let lines: Vec<&str> = text.lines().collect();
    assert_eq!(lines[0].split(',').next(), Some("h264"), "{text}");
    assert_eq!(lines[1], "aac,2", "{text}");
    let secs: f64 = lines[2].parse().unwrap();
    assert!((secs - 10.0).abs() < 0.2, "{text}");

    let (_, watched) = Breaks::default().watch(&input);
    let missing = format!("file:{}", tmp.path().join("gone.mkv").display());
    assert!(
        Clip::start(
            "ffmpeg",
            args(&tools, &info, &missing, span, None, mark),
            watched,
            (),
            Patience::default(),
        )
        .await
        .is_err()
    );
}
