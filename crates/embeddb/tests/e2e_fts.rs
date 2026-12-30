use embeddb::{EmbedConfig, EmbedDb, EmbedError};

const COLS: &[&str] = &["title", "body"];

async fn open(dir: &tempfile::TempDir) -> EmbedDb {
    let config = EmbedConfig {
        full_text: true,
        ..Default::default()
    };
    let db = EmbedDb::open_with(dir.path().join("ctx.db"), config)
        .await
        .unwrap();
    db.execute(
        "CREATE TABLE IF NOT EXISTS chunks (id INTEGER PRIMARY KEY, title TEXT, body TEXT)",
        (),
    )
    .await
    .unwrap();
    db.fts_index("chunks", COLS).await.unwrap();
    db
}

async fn seed(db: &EmbedDb) {
    for (id, title, body) in [
        (
            1,
            "npm install",
            "cache miss on @esbuild/darwin-arm64 took 99ms",
        ),
        (
            2,
            "git log",
            "feat(rareicon): a long walk is routed rather than pointed at",
        ),
        (
            3,
            "cargo test",
            "test result: FAILED. 3 passed; 1 failed; panicked at src/lib.rs:42",
        ),
        (
            4,
            "clippy",
            "error: trait `Pipe` is never used, implied by -D warnings",
        ),
    ] {
        db.execute(
            "INSERT INTO chunks (id, title, body) VALUES (?1, ?2, ?3)",
            (id, title, body),
        )
        .await
        .unwrap();
    }
}

fn ids(hits: &[embeddb::FtsHit]) -> Vec<i64> {
    hits.iter().map(|h| h.rowid).collect()
}

#[tokio::test]
async fn search_ranks_survives_syntax_and_follows_writes() {
    let dir = tempfile::tempdir().unwrap();
    let db = open(&dir).await;
    seed(&db).await;

    let hits = db
        .fts_search("chunks", COLS, "panicked failed", 5)
        .await
        .unwrap();
    assert_eq!(ids(&hits), vec![3]);
    assert!(hits[0].score > 0.0);

    for (query, want) in [
        ("src/lib.rs:42", 3),
        ("feat(rareicon)", 2),
        ("@esbuild/darwin-arm64", 1),
        ("AND", 0),
        ("-D warnings", 4),
    ] {
        let got = ids(&db.fts_search("chunks", COLS, query, 5).await.unwrap());
        if want == 0 {
            assert!(got.is_empty(), "{query}: {got:?}");
        } else {
            assert_eq!(got.first(), Some(&want), "{query}: {got:?}");
        }
    }

    let part = db.fts_search("chunks", COLS, "esbui", 5).await.unwrap();
    assert_eq!(ids(&part), vec![1]);
    assert_eq!(part[0].score, 0.0);
    assert!(
        db.fts_search("chunks", COLS, "100%", 5)
            .await
            .unwrap()
            .is_empty()
    );
    assert!(
        db.fts_search("chunks", COLS, "   ", 5)
            .await
            .unwrap()
            .is_empty()
    );

    db.execute(
        "UPDATE chunks SET body = 'walking somewhere else' WHERE id = 2",
        (),
    )
    .await
    .unwrap();
    db.execute("DELETE FROM chunks WHERE id = 4", ())
        .await
        .unwrap();
    assert_eq!(
        ids(&db.fts_search("chunks", COLS, "walking", 5).await.unwrap()),
        vec![2]
    );
    assert!(
        db.fts_search("chunks", COLS, "rareicon", 5)
            .await
            .unwrap()
            .is_empty()
    );
    assert!(
        db.fts_search("chunks", COLS, "Pipe", 5)
            .await
            .unwrap()
            .is_empty()
    );

    assert!(matches!(
        db.fts_search("chunks; drop", COLS, "x", 5).await,
        Err(EmbedError::Identifier(_))
    ));
}

#[tokio::test]
async fn index_persists_and_is_idempotent() {
    let dir = tempfile::tempdir().unwrap();
    {
        let db = open(&dir).await;
        seed(&db).await;
    }
    let db = open(&dir).await;
    assert_eq!(
        ids(&db.fts_search("chunks", COLS, "esbuild", 5).await.unwrap()),
        vec![1]
    );
}

#[tokio::test]
async fn full_text_is_opt_in() {
    let dir = tempfile::tempdir().unwrap();
    let db = EmbedDb::open(dir.path().join("plain.db")).await.unwrap();
    db.execute("CREATE TABLE t (id INTEGER PRIMARY KEY, body TEXT)", ())
        .await
        .unwrap();
    assert!(db.fts_index("t", &["body"]).await.is_err());
}

#[cfg(feature = "analytics")]
#[tokio::test]
async fn analytics_refuses_a_full_text_file() {
    let dir = tempfile::tempdir().unwrap();
    let db = open(&dir).await;
    assert!(matches!(
        db.analytics_query("SELECT count(*) FROM chunks").await,
        Err(EmbedError::FullTextAnalytics)
    ));
}
