use kbve_context::{ContextStore, EntryKind, Filter, MAX_CHUNK, MAX_SUMMARY, Origin};

fn origin(session: &str, worktree: &str) -> Origin {
    Origin {
        session: session.into(),
        worktree: worktree.into(),
    }
}

fn sources(hits: &[kbve_context::Hit]) -> Vec<&str> {
    hits.iter().map(|h| h.source.as_str()).collect()
}

#[tokio::test]
async fn output_is_chunked_searched_and_scoped() {
    let dir = tempfile::tempdir().unwrap();
    let store = ContextStore::open(dir.path(), "kbve/workspace")
        .await
        .unwrap();
    let master = origin("master", "~/workspace");
    let worker = origin("issue-366", "~/workspace-issue-366");

    let log = format!(
        "{}\ntest result: FAILED. 3 passed; 1 failed; panicked at src/lib.rs:42\n",
        "   Compiling crate v0.1.0\n".repeat(400)
    );
    let indexed = store.index(&worker, "cargo test", &log).await.unwrap();
    assert!(indexed.chunks > 1);
    assert_eq!(indexed.bytes, log.len() as u64);
    store
        .index(
            &master,
            "git log",
            "feat(rareicon): a long walk is routed rather than pointed at",
        )
        .await
        .unwrap();

    let hits = store
        .search(&master, "panicked failed", &Filter::default(), 5)
        .await
        .unwrap();
    assert_eq!(sources(&hits), vec!["cargo test"]);
    assert!(hits[0].score > 0.0 && hits[0].body.len() <= MAX_CHUNK);
    assert!(hits[0].body.contains("src/lib.rs:42"));

    assert_eq!(
        sources(
            &store
                .search(&master, "rareicon", &Filter::default(), 5)
                .await
                .unwrap()
        ),
        vec!["git log"]
    );
    assert!(
        store
            .search(&master, "rareicon", &Filter::session("issue-366"), 5)
            .await
            .unwrap()
            .is_empty()
    );
    assert!(
        store
            .search(&master, "panicked", &Filter::worktree("~/workspace"), 5)
            .await
            .unwrap()
            .is_empty()
    );
    let both = Filter {
        session: Some("issue-366".into()),
        worktree: Some("~/workspace-issue-366".into()),
        source: None,
    };
    assert_eq!(
        sources(&store.search(&master, "panicked", &both, 5).await.unwrap()),
        vec!["cargo test"]
    );

    let only_log = Filter {
        source: Some("git log".into()),
        ..Filter::default()
    };
    assert!(
        store
            .search(&master, "panicked", &only_log, 5)
            .await
            .unwrap()
            .is_empty()
    );
    assert!(
        store
            .search(&master, "log", &only_log, 5)
            .await
            .unwrap()
            .is_empty(),
        "a source's own name matches every chunk of it"
    );
    assert_eq!(
        store.savings(&only_log).await.unwrap(),
        store.savings(&Filter::default()).await.unwrap()
    );

    let part = store
        .search(&master, "rarei", &Filter::default(), 5)
        .await
        .unwrap();
    assert_eq!(sources(&part), vec!["git log"]);
    assert_eq!(part[0].score, 0.0);
    assert!(
        store
            .search(&master, "rarei", &Filter::session("issue-366"), 5)
            .await
            .unwrap()
            .is_empty()
    );
    assert!(
        store
            .search(&master, "   ", &Filter::default(), 5)
            .await
            .unwrap()
            .is_empty()
    );

    let other = ContextStore::open(dir.path(), "kbve/other").await.unwrap();
    assert!(
        other
            .search(&master, "rareicon", &Filter::default(), 5)
            .await
            .unwrap()
            .is_empty()
    );
}

#[tokio::test]
async fn bytes_kept_out_are_counted() {
    let dir = tempfile::tempdir().unwrap();
    let store = ContextStore::open(dir.path(), "kbve/workspace")
        .await
        .unwrap();
    let a = origin("a", "w1");
    let b = origin("b", "w2");
    let big = "needle in a haystack\n\n".repeat(1000);
    store.index(&a, "dump", &big).await.unwrap();
    store.index(&b, "dump", "small output").await.unwrap();

    let hits = store
        .search(&a, "needle", &Filter::default(), 1)
        .await
        .unwrap();
    let served = hits[0].body.len() as u64;

    let sa = store.savings(&Filter::session("a")).await.unwrap();
    assert_eq!(sa.indexed, big.len() as u64);
    assert_eq!(sa.served, served);
    assert_eq!(sa.kept_out(), big.len() as u64 - served);

    let all = store.savings(&Filter::default()).await.unwrap();
    assert_eq!(all.indexed, big.len() as u64 + 12);
    assert_eq!(
        store
            .savings(&Filter::worktree("w2"))
            .await
            .unwrap()
            .indexed,
        12
    );
}

#[tokio::test]
async fn journal_and_summary_survive_reopen() {
    let dir = tempfile::tempdir().unwrap();
    let w = origin("s1", "wt");
    {
        let store = ContextStore::open(dir.path(), "kbve/workspace")
            .await
            .unwrap();
        store
            .record(&w, EntryKind::Prompt, "add the context crate")
            .await
            .unwrap();
        store
            .record(&w, EntryKind::Edit, "crates/kbve-context/src/lib.rs")
            .await
            .unwrap();
        store
            .record(&w, EntryKind::Command, "cargo test -p kbve-context")
            .await
            .unwrap();
        store
            .record(&w, EntryKind::Error, "error[E0425]: cannot find value")
            .await
            .unwrap();
        store
            .record(&origin("s2", "wt"), EntryKind::Prompt, "someone else")
            .await
            .unwrap();
        store
            .record(&w, EntryKind::Command, &"x".repeat(10_000))
            .await
            .unwrap();
        store.record(&w, EntryKind::Edit, "   ").await.unwrap();
        store.index(&w, "dump", &"y".repeat(5000)).await.unwrap();
    }
    let store = ContextStore::open(dir.path(), "kbve/workspace")
        .await
        .unwrap();

    let j = store.journal("s1", 100).await.unwrap();
    let kinds: Vec<_> = j.iter().map(|e| e.kind).collect();
    assert_eq!(
        kinds,
        vec![
            EntryKind::Prompt,
            EntryKind::Edit,
            EntryKind::Command,
            EntryKind::Error,
            EntryKind::Command
        ]
    );
    assert!(j[4].text.len() <= kbve_context::MAX_ENTRY);
    assert_eq!(
        store.journal("s1", 2).await.unwrap()[0].kind,
        EntryKind::Error
    );

    for i in 0..450 {
        store
            .record(
                &w,
                EntryKind::Command,
                &format!("cargo build {i} {}", "z".repeat(300)),
            )
            .await
            .unwrap();
    }
    let s = store.summary("s1").await.unwrap();
    assert!(s.len() <= MAX_SUMMARY, "{}", s.len());
    assert!(s.starts_with("Task: add the context crate"), "{s}");
    assert!(s.contains("cargo build 449"));
    assert!(!s.contains("someone else"));
    assert!(s.ends_with("Kept out of context: 5000 bytes"), "{s}");
}

#[test]
fn repos_that_clean_alike_get_their_own_files() {
    let a = kbve_context::file_stem("foo-bar/baz");
    let b = kbve_context::file_stem("foo/bar-baz");
    assert_ne!(a, b);
    assert!(a.starts_with("foo-bar-baz-"), "{a}");
    assert_eq!(a, kbve_context::file_stem(" foo-bar/baz "));
}

#[test]
fn repos_whose_short_hashes_collide_still_get_their_own_files() {
    let a = kbve_context::file_stem("org/a-a-a-a/a-a/a-a/a/a-a/a-a/a/a-a-a/a-a-repo");
    let b = kbve_context::file_stem("org/a-a-a-a-a-a/a/a/a/a/a-a/a/a/a/a-a/a/a/repo");
    assert_ne!(a, b);
    assert_eq!(a.rsplit('-').next().map(str::len), Some(16), "{a}");
}
