//! Watching, and skipping ahead, while the torrent is still coming in.

use librqbit::{AddTorrent, AddTorrentOptions, Session, SessionOptions};
use reel::engine::{Engine, Removal};
use reel::play::plan::Rendition;
use reel::play::{PlayError, Player};
use reel::state::{StateStore, TorrentState};
use std::net::Ipv4Addr;
use std::time::{Duration, Instant};

// SAFETY: the only test in its binary.
fn set_env(k: &str, v: impl AsRef<std::ffi::OsStr>) {
    unsafe { std::env::set_var(k, v) }
}

fn walk(dir: &std::path::Path) -> Vec<std::path::PathBuf> {
    let mut out = Vec::new();
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        if e.path().is_dir() {
            out.extend(walk(&e.path()));
        } else {
            out.push(e.path());
        }
    }
    out
}

async fn ready<T, F, Fut>(what: &str, mut f: F) -> T
where
    F: FnMut() -> Fut,
    Fut: Future<Output = Result<T, PlayError>>,
{
    let start = Instant::now();
    loop {
        match f().await {
            Ok(v) => return v,
            Err(PlayError::Preparing | PlayError::Busy) => {}
            Err(e) => panic!("{what}: {e:?}"),
        }
        assert!(
            start.elapsed() < Duration::from_secs(60),
            "{what}: too long"
        );
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "requires ffmpeg, opens sockets and joins the DHT"]
async fn plays_and_skips_before_the_download_is_done() {
    let tmp = tempfile::tempdir().unwrap();
    let seed = tmp.path().join("seed/show");
    std::fs::create_dir_all(&seed).unwrap();
    // The index at the end of the file, which a pipe could not have played.
    let status = std::process::Command::new("ffmpeg")
        .args(["-y", "-v", "error", "-f", "lavfi", "-i"])
        .args([
            "testsrc2=duration=120:size=640x360:rate=24",
            "-f",
            "lavfi",
            "-i",
            "sine=d=120",
        ])
        .args([
            "-c:v", "libx264", "-g", "48", "-pix_fmt", "yuv420p", "-b:v", "2M", "-c:a", "aac",
        ])
        .arg(seed.join("E2.mp4"))
        .status()
        .unwrap();
    assert!(status.success());
    std::fs::copy(seed.join("E2.mp4"), seed.join("E10.mp4")).unwrap();
    std::fs::write(seed.join("notes.txt"), "n").unwrap();
    std::fs::create_dir(seed.join("Subs")).unwrap();
    let srt = "1\r\n00:00:01,000 --> 00:00:03,000\r\n{\\an8}Caf\u{e9} <i>one</i>\r\n";
    let latin: Vec<u8> = srt.chars().map(|c| c as u8).collect();
    std::fs::create_dir(seed.join("Subs/E10")).unwrap();
    std::fs::write(seed.join("Subs/E10/2_French.srt"), latin).unwrap();
    std::fs::write(
        seed.join("E10.en.ass"),
        "[Script Info]\nScriptType: v4.00+\n\n[Events]\nFormat: Layer, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text\nDialogue: 0,0:00:02.00,0:00:04.00,Default,,0,0,0,,Drawn {\\b1}words\n",
    )
    .unwrap();
    std::fs::write(
        seed.join("E2.en.srt"),
        "1\n00:00:01,000 --> 00:00:02,000\nTwo\n",
    )
    .unwrap();

    let seeder = Session::new_with_opts(
        tmp.path().join("seed"),
        SessionOptions {
            dht: None,
            listen: Some(librqbit::ListenerOptions {
                listen_addr: (Ipv4Addr::LOCALHOST, 0).into(),
                ..Default::default()
            }),
            ratelimits: librqbit::limits::LimitsConfig {
                upload_bps: std::num::NonZeroU32::new(4 * 1024 * 1024),
                download_bps: None,
            },
            ..Default::default()
        },
    )
    .await
    .unwrap();
    let torrent = librqbit::create_torrent(
        &seed,
        librqbit::CreateTorrentOptions {
            name: Some("show"),
            trackers: vec![],
            piece_length: Some(262_144),
        },
        &librqbit::spawn_utils::BlockingSpawner::new(2),
    )
    .await
    .unwrap();
    let hash = torrent.info_hash().as_string();
    seeder
        .add_torrent(
            AddTorrent::from_bytes(torrent.as_bytes().unwrap()),
            Some(AddTorrentOptions {
                overwrite: true,
                output_folder: Some(seed.to_string_lossy().into()),
                ..Default::default()
            }),
        )
        .await
        .unwrap()
        .into_handle()
        .unwrap()
        .wait_until_completed()
        .await
        .unwrap();

    let port = seeder.listen_addr().unwrap().port();
    let tracker = axum::Router::new()
        .route("/ip", axum::routing::get(|| async { "1.1.1.1" }))
        .route(
            "/announce",
            axum::routing::get(move || async move {
                let mut b = b"d8:intervali5e5:peers6:".to_vec();
                b.extend([127, 0, 0, 1]);
                b.extend(port.to_be_bytes());
                b.push(b'e');
                b
            }),
        );
    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", l.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(l, tracker).await.unwrap() });

    set_env("HOME", tmp.path());
    for (k, d) in [
        ("ACTIVE", "active"),
        ("LIBRARY", "library"),
        ("SESSION", "session"),
        ("CACHE", "cache"),
    ] {
        set_env(&format!("REEL_{k}_DIR"), tmp.path().join(d));
    }
    set_env("REEL_STATE_FILE", tmp.path().join("state.json"));
    set_env("REEL_TRACKERS_CACHE", tmp.path().join("trackers.txt"));
    set_env("REEL_TRACKERS_URLS", "none");
    set_env("REEL_TRACKERS", format!("{base}/announce"));
    set_env("REEL_VPN_CHECK_URLS", format!("{base}/ip"));
    let cfg = reel::config::load_from_env().unwrap();
    let store = StateStore::load(cfg.state_file.clone()).unwrap();
    let eng = Engine::start(&cfg, store.clone()).await.unwrap();
    let player = Player::start(&cfg, eng.clone(), store.clone())
        .await
        .unwrap();
    let id = eng
        .add(
            &format!("magnet:?xt=urn:btih:{hash}&tr={base}/announce"),
            None,
        )
        .await
        .unwrap();

    let files = ready("files", || player.files(&id)).await;
    let names: Vec<&str> = files.iter().map(|f| f.name.as_str()).collect();
    assert_eq!(names, ["E2.mp4", "E10.mp4"]);
    let key = files[1].key.clone();
    let master = ready("master", || player.master(&id, &key)).await;
    assert!(master.contains("source/index.m3u8"), "{master}");
    let grid = master
        .lines()
        .find_map(|l| l.strip_suffix("/source/index.m3u8"))
        .unwrap()
        .to_string();
    let at = |r: Rendition, n: usize| player.segment(&id, &key, &grid, r, n);
    // Its own subtitle files, and they come before the rest of the download.
    assert!(
        master.contains("NAME=\"1 · English\",LANGUAGE=\"en\""),
        "{master}"
    );
    assert!(
        master.contains("NAME=\"2 · French\",LANGUAGE=\"fr\""),
        "{master}"
    );
    assert_eq!(master.matches("TYPE=SUBTITLES").count(), 2);
    let ass = ready("ass", || at(Rendition::Sidecar(0), 0)).await;
    let ass = std::fs::read_to_string(ass).unwrap();
    assert!(
        ass.contains("00:00:02.000 --> 00:00:04.000") && ass.contains("words"),
        "{ass}"
    );
    let srt = ready("srt", || at(Rendition::Sidecar(1), 0)).await;
    let srt = std::fs::read_to_string(srt).unwrap();
    assert!(srt.contains("\nCafé <i>one</i>\n"), "{srt}");
    // Skip straight to the end of the last episode.
    let seg = ready("skip", || at(Rendition::Source, 25)).await;
    assert!(std::fs::metadata(seg).unwrap().len() > 100_000);
    ready("sound", || at(Rendition::Audio(0), 25)).await;
    assert_eq!(
        store.get(&id).unwrap().state,
        TorrentState::Leeching,
        "it was all played before the download was done"
    );

    // Landing changes where the file is, not how it is played.
    let start = Instant::now();
    while store.get(&id).unwrap().state != TorrentState::Seeding {
        assert!(start.elapsed() < Duration::from_secs(120), "never landed");
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
    // Prepared by itself: the other episode, which nobody has opened.
    let other = cfg.cache_dir.join(&id).join(&files[0].key);
    let start = Instant::now();
    loop {
        let plan = other.join("plan.json").exists();
        let track = walk(&other)
            .iter()
            .any(|p| p.parent().unwrap().ends_with("x"));
        if plan && track {
            break;
        }
        assert!(start.elapsed() < Duration::from_secs(30), "never prepared");
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
    let after: Vec<String> = player
        .files(&id)
        .await
        .unwrap()
        .into_iter()
        .map(|f| f.key)
        .collect();
    assert_eq!(
        after,
        files.iter().map(|f| f.key.clone()).collect::<Vec<_>>()
    );
    ready("later", || at(Rendition::Source, 3)).await;
    ready("lower", || at(Rendition::Source, 4)).await;
    let library = std::path::PathBuf::from(store.get(&id).unwrap().path);
    assert!(library.join("E10.mp4").exists(), "the original stays");

    let start = Instant::now();
    while !eng.live_stats().is_empty() {
        assert!(
            start.elapsed() < Duration::from_secs(90),
            "session never drained"
        );
        tokio::time::sleep(Duration::from_millis(500)).await;
    }
    assert_eq!(eng.delete(&id).await.unwrap(), Removal::Removed);
    player.forget(&id);
    assert_eq!(player.running(), 0);
    assert!(std::fs::read_dir(&cfg.cache_dir).unwrap().next().is_none());
    assert!(matches!(player.files(&id).await, Err(PlayError::NotFound)));
}
