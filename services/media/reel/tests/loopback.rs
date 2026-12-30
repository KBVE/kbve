use librqbit::{AddTorrent, AddTorrentOptions, Session, SessionOptions};
use reel::engine::{Engine, Removal};
use reel::state::{StateStore, TorrentState};
use std::net::Ipv4Addr;
use std::path::{Path, PathBuf};
use std::time::Duration;

// SAFETY: the only test in its binary.
fn set_env(k: &str, v: impl AsRef<std::ffi::OsStr>) {
    unsafe { std::env::set_var(k, v) }
}

fn payload(seed: u32, mib: u32) -> Vec<u8> {
    (0..mib * 1024 * 1024)
        .map(|i| ((i ^ seed).wrapping_mul(2654435761) >> 13) as u8)
        .collect()
}

async fn seed(session: &std::sync::Arc<Session>, dir: &Path, name: &str, data: &[u8]) -> String {
    std::fs::write(dir.join(name), data).unwrap();
    let t = librqbit::create_torrent(
        &dir.join(name),
        librqbit::CreateTorrentOptions {
            name: Some(name),
            trackers: vec![],
            piece_length: Some(262144),
        },
        &librqbit::spawn_utils::BlockingSpawner::new(2),
    )
    .await
    .unwrap();
    let hash = t.info_hash().as_string();
    let opts = AddTorrentOptions {
        overwrite: true,
        output_folder: Some(dir.to_string_lossy().into()),
        ..Default::default()
    };
    session
        .add_torrent(AddTorrent::from_bytes(t.as_bytes().unwrap()), Some(opts))
        .await
        .unwrap()
        .into_handle()
        .unwrap()
        .wait_until_completed()
        .await
        .unwrap();
    hash
}

fn only_file(dir: &Path) -> Option<PathBuf> {
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        for e in std::fs::read_dir(d).ok()?.flatten() {
            if e.path().is_dir() {
                stack.push(e.path());
            } else {
                return Some(e.path());
            }
        }
    }
    None
}

async fn until(what: &str, mut done: impl FnMut() -> bool) {
    for _ in 0..300 {
        if done() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    panic!("timed out: {what}");
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "opens sockets and joins the DHT"]
async fn fetch_delete_retry_and_restart() {
    let tmp = tempfile::tempdir().unwrap();
    let seed_dir = tmp.path().join("seed");
    std::fs::create_dir_all(&seed_dir).unwrap();
    let seeder = Session::new_with_opts(
        seed_dir.clone(),
        SessionOptions {
            dht: None,
            listen: Some(librqbit::ListenerOptions {
                listen_addr: (Ipv4Addr::LOCALHOST, 0).into(),
                ..Default::default()
            }),
            ..Default::default()
        },
    )
    .await
    .unwrap();
    let movie = payload(1, 24);
    let movie_hash = seed(&seeder, &seed_dir, "movie.mp4", &movie).await;
    let retry = payload(2, 8);
    let retry_hash = seed(&seeder, &seed_dir, "retry.mp4", &retry).await;

    let torrent_file = librqbit::create_torrent(
        &seed_dir.join("movie.mp4"),
        librqbit::CreateTorrentOptions {
            name: Some("movie.mp4"),
            trackers: vec![],
            piece_length: Some(262144),
        },
        &librqbit::spawn_utils::BlockingSpawner::new(2),
    )
    .await
    .unwrap()
    .as_bytes()
    .unwrap();
    let stale_file = torrent_file.clone();

    let port = seeder.listen_addr().unwrap().port();
    let tracker = axum::Router::new()
        .route("/ip", axum::routing::get(|| async { "1.1.1.1" }))
        .route(
            "/movie.torrent",
            axum::routing::get(move || async move { torrent_file }),
        )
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
    let magnet = |h: &str| format!("magnet:?xt=urn:btih:{h}&tr={base}/announce");

    set_env("HOME", tmp.path());
    set_env("REEL_ACTIVE_DIR", tmp.path().join("active"));
    set_env("REEL_LIBRARY_DIR", tmp.path().join("library"));
    set_env("REEL_SESSION_DIR", tmp.path().join("session"));
    set_env("REEL_STATE_FILE", tmp.path().join("state.json"));
    set_env("REEL_TRACKERS_CACHE", tmp.path().join("trackers.txt"));
    set_env("REEL_TRACKERS_URLS", "none");
    set_env("REEL_TRACKERS", format!("{base}/announce"));
    set_env("REEL_VPN_CHECK_URLS", format!("{base}/ip"));
    let cfg = reel::config::load_from_env().unwrap();

    // A previous run's session still holds a torrent no entry knows about.
    let stale = Session::new_with_opts(
        cfg.active_dir.clone(),
        SessionOptions {
            dht: None,
            persistence: Some(librqbit::SessionPersistenceConfig::Json {
                folder: Some(cfg.session_dir.clone()),
            }),
            ..Default::default()
        },
    )
    .await
    .unwrap();
    stale
        .add_torrent(AddTorrent::from_bytes(stale_file), None)
        .await
        .unwrap();
    stale.stop().await;
    drop(stale);

    let store = StateStore::load(cfg.state_file.clone()).unwrap();
    let eng = Engine::start(&cfg, store.clone()).await.unwrap();
    let state = |id: &str| store.get(id).map(|m| m.state);
    assert!(eng.live_stats().is_empty(), "the stale torrent is dropped");

    // Deleted before its metadata arrives: it must not come back on its own.
    let id = eng.add(&magnet(&movie_hash), None).await.unwrap();
    assert_eq!(eng.delete(&id).await.unwrap(), Removal::Removed);
    tokio::time::sleep(Duration::from_secs(3)).await;
    assert_eq!(state(&id), None);
    assert!(eng.live_stats().is_empty(), "nothing downloads unowned");

    // Added twice: one fetch, which lands.
    eng.add(&magnet(&movie_hash), None).await.unwrap();
    eng.add(&magnet(&movie_hash), None).await.unwrap();
    until("movie", || state(&id) == Some(TorrentState::Seeding)).await;
    let landed = PathBuf::from(store.get(&id).unwrap().path);
    assert!(std::fs::read(only_file(&landed).unwrap()).unwrap() == movie);
    until("session drained", || eng.live_stats().is_empty()).await;

    // A retry goes on from the failed attempt's directory.
    let partial = tmp.path().join("active/partial");
    std::fs::create_dir_all(&partial).unwrap();
    let mut half = retry.clone();
    half[4 * 1024 * 1024..].fill(0);
    std::fs::write(partial.join("retry.mp4"), half).unwrap();
    let mut failed = store.get(&id).unwrap();
    failed.id = retry_hash.clone();
    failed.path = String::new();
    failed.state = TorrentState::Failed;
    failed.active_path = Some(partial.display().to_string());
    store.upsert(failed).unwrap();
    eng.add(&magnet(&retry_hash), None).await.unwrap();
    assert_eq!(
        store.get(&retry_hash).unwrap().active_path,
        Some(partial.display().to_string())
    );
    until("retry", || {
        state(&retry_hash) == Some(TorrentState::Seeding)
    })
    .await;
    let landed = PathBuf::from(store.get(&retry_hash).unwrap().path);
    assert!(std::fs::read(only_file(&landed).unwrap()).unwrap() == retry);
    until("session drained", || eng.live_stats().is_empty()).await;

    // A .torrent URL for something already in the library starts nothing, and
    // two at once start one fetch.
    let url = format!("{base}/movie.torrent");
    assert_eq!(eng.add(&url, None).await.unwrap(), id);
    assert!(eng.live_stats().is_empty());
    assert_eq!(eng.delete(&id).await.unwrap(), Removal::Removed);
    let (a, b) = tokio::join!(eng.add(&url, None), eng.add(&url, None));
    assert_eq!((a.unwrap(), b.unwrap()), (id.clone(), id.clone()));
    until("url", || state(&id) == Some(TorrentState::Seeding)).await;

    assert_eq!(eng.delete(&id).await.unwrap(), Removal::Removed);
    assert_eq!(eng.delete(&retry_hash).await.unwrap(), Removal::Removed);
    assert!(only_file(&tmp.path().join("library")).is_none());
}
