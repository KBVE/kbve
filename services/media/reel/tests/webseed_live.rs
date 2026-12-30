//! A public-domain film from the Internet Archive, which has no peers: every
//! byte comes from its web seeds, through the engine, a restart in the middle.

use reel::engine::{Engine, Removal};
use reel::play::plan::Rendition;
use reel::play::{PlayError, Player};
use reel::search::{Kind, Query, Search, sources};
use reel::state::{StateStore, TorrentState};
use std::collections::BTreeSet;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

// SAFETY: the only test in its binary.
fn set_env(k: &str, v: impl AsRef<std::ffi::OsStr>) {
    unsafe { std::env::set_var(k, v) }
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "reads from archive.org and joins the DHT"]
async fn an_archive_film_is_found_fetched_and_played() {
    let found = Search::new(sources(), &[])
        .run(&Query {
            text: "time saver 1936".into(),
            kind: Some(Kind::Movies),
        })
        .await;
    println!("{:?}", found.sources);
    assert!(found.sources["archive"].ok);
    let add = found
        .results
        .iter()
        .find(|f| f.page.ends_with("/TimeSave1936"))
        .expect("the film is found")
        .add
        .clone();
    println!("found {} rows, adding {add}", found.count);

    let tmp = tempfile::tempdir().unwrap();
    set_env("HOME", tmp.path());
    for d in ["active", "library", "session", "cache"] {
        set_env(
            &format!("REEL_{}_DIR", d.to_uppercase()),
            tmp.path().join(d),
        );
    }
    set_env("REEL_STATE_FILE", tmp.path().join("state.json"));
    set_env("REEL_TRACKERS_CACHE", tmp.path().join("trackers.txt"));
    set_env("REEL_TRACKERS_URLS", "none");
    set_env("REEL_TRACKERS", "udp://127.0.0.1:1/announce");
    let app = axum::Router::new().route("/ip", axum::routing::get(|| async { "1.1.1.1" }));
    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    set_env(
        "REEL_VPN_CHECK_URLS",
        format!("http://{}/ip", l.local_addr().unwrap()),
    );
    tokio::spawn(async move { axum::serve(l, app).await.unwrap() });
    let cfg = reel::config::load_from_env().unwrap();
    let store = StateStore::load(cfg.state_file.clone()).unwrap();
    let eng = Engine::start(&cfg, store.clone()).await.unwrap();
    let player = Player::start(&cfg, eng.clone(), store.clone())
        .await
        .unwrap();
    let (watched, stop) = (eng.clone(), Arc::new(AtomicBool::new(false)));
    let stopped = stop.clone();
    let sizes = std::thread::spawn(move || {
        let mut sizes = BTreeSet::new();
        while !stopped.load(Ordering::Relaxed) {
            sizes.extend(watched.live_stats().iter().map(|t| t.total_bytes));
            std::thread::sleep(Duration::from_micros(200));
        }
        sizes
    });
    let id = eng.add(&add, None).await.unwrap();

    let started = Instant::now();
    let files = loop {
        match player.files(&id).await {
            Ok(f) => break f,
            Err(PlayError::Preparing) => {}
            Err(e) => panic!("{e:?}"),
        }
        assert!(started.elapsed() < Duration::from_secs(60), "no files");
        tokio::time::sleep(Duration::from_millis(300)).await;
    };
    println!(
        "files {:?}",
        files.iter().map(|f| (&f.name, f.size)).collect::<Vec<_>>()
    );
    stop.store(true, Ordering::Relaxed);
    let sizes = sizes.join().unwrap();
    println!("sizes it would be charged by {sizes:?}");
    assert!(
        sizes.iter().all(|s| *s < 40 << 20),
        "only what is fetched is charged, and all of it is 81 MB"
    );
    assert!(
        cfg.active_dir
            .join(".web")
            .join(format!("{id}.torrent"))
            .exists()
    );
    let master = loop {
        match player.master(&id, &files[0].key).await {
            Ok(m) => break m,
            Err(PlayError::Preparing | PlayError::Busy) => {}
            Err(e) => panic!("{e:?}"),
        }
        assert!(started.elapsed() < Duration::from_secs(120), "no master");
        tokio::time::sleep(Duration::from_millis(300)).await;
    };
    println!(
        "playable after {:?}, state {:?}",
        started.elapsed(),
        store.get(&id).unwrap().state
    );
    let grid = master
        .lines()
        .find_map(|l| {
            l.split_once("/a0/")
                .or(l.split_once("/source/"))?
                .0
                .rsplit(['"', '\n'])
                .next()
        })
        .unwrap()
        .to_string();
    let r = if master.contains("/source/") {
        Rendition::Source
    } else {
        Rendition::Encoded(480)
    };
    let _ = player.segment(&id, &files[0].key, &grid, r, 10).await;

    while store.get(&id).unwrap().state != TorrentState::Seeding {
        let m = store.get(&id).unwrap();
        assert_eq!(m.state, TorrentState::Leeching, "{:?}", m.error);
        assert!(
            started.elapsed() < Duration::from_secs(420),
            "never landed: {:?}",
            eng.live_stats_map()
                .get(&id)
                .map(|l| (l.progress_bytes, l.total_bytes))
        );
        tokio::time::sleep(Duration::from_millis(500)).await;
    }
    println!("landed after {:?}", started.elapsed());
    assert!(
        !cfg.active_dir
            .join(".web")
            .join(format!("{id}.torrent"))
            .exists()
    );
    let root = std::path::PathBuf::from(store.get(&id).unwrap().path);
    let names: Vec<String> = reel::files::list_files(&root)
        .unwrap()
        .into_iter()
        .map(|f| f.name)
        .collect();
    println!("library {names:?}");
    assert!(
        names
            .iter()
            .all(|n| !n.ends_with("_meta.xml") && !n.contains(".thumbs/")),
        "{names:?}"
    );
    assert_eq!(
        names.iter().filter(|n| reel::play::is_video(n)).count(),
        files
            .iter()
            .filter(|f| reel::play::is_video(&f.name))
            .count()
    );
    assert_eq!(eng.delete(&id).await.unwrap(), Removal::Removed);
    player.forget(&id);

    // As a restart finds it: an entry still leeching, and the torrent kept for it.
    let out = cfg.active_dir.join("resumed");
    std::fs::create_dir_all(&out).unwrap();
    let web = cfg.active_dir.join(".web");
    std::fs::create_dir_all(&web).unwrap();
    let bytes = reqwest::get(&add).await.unwrap().bytes().await.unwrap();
    std::fs::write(web.join(format!("{id}.torrent")), bytes).unwrap();
    let entry = serde_json::from_value(serde_json::json!({
        "id": id, "name": "n", "path": "", "size": 0, "completed_at": null, "last_access": 1,
        "state": "Leeching", "active_path": out,
    }))
    .unwrap();
    store.upsert(entry).unwrap();
    set_env("REEL_SESSION_DIR", tmp.path().join("session2"));
    let cfg = reel::config::load_from_env().unwrap();
    let again = Engine::start(&cfg, store.clone()).await.unwrap();
    let started = Instant::now();
    while store.get(&id).unwrap().state != TorrentState::Seeding {
        let m = store.get(&id).unwrap();
        assert_eq!(m.state, TorrentState::Leeching, "{:?}", m.error);
        assert!(
            started.elapsed() < Duration::from_secs(240),
            "never resumed"
        );
        tokio::time::sleep(Duration::from_millis(500)).await;
    }
    println!("resumed and landed after {:?}", started.elapsed());
    assert_eq!(again.delete(&id).await.unwrap(), Removal::Removed);
}
