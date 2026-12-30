#![cfg(feature = "memory")]

use embeddb::{BoxFuture, EmbedError, Embedder, Result};
use kbve_context::MemoryStore;

/// Words hashed into buckets: texts sharing words point the same way.
struct Words;

impl Embedder for Words {
    fn provider(&self) -> &str {
        "test"
    }
    fn model(&self) -> &str {
        "words"
    }
    fn dim(&self) -> usize {
        64
    }
    fn embed<'a>(&'a self, texts: &'a [String]) -> BoxFuture<'a, Result<Vec<Vec<f32>>>> {
        Box::pin(async move {
            Ok(texts
                .iter()
                .map(|t| {
                    let mut v = vec![0.0_f32; 64];
                    for w in t
                        .split(|c: char| !c.is_alphanumeric())
                        .filter(|w| w.len() > 2)
                    {
                        let h = w
                            .to_lowercase()
                            .bytes()
                            .fold(7_usize, |h, b| h.wrapping_mul(31).wrapping_add(b as usize));
                        v[h % 64] += 1.0;
                    }
                    if v.iter().all(|x| *x == 0.0) {
                        v[0] = 1.0;
                    }
                    v
                })
                .collect())
        })
    }
}

struct Broken;

impl Embedder for Broken {
    fn provider(&self) -> &str {
        "test"
    }
    fn model(&self) -> &str {
        "broken"
    }
    fn dim(&self) -> usize {
        64
    }
    fn embed<'a>(&'a self, _: &'a [String]) -> BoxFuture<'a, Result<Vec<Vec<f32>>>> {
        Box::pin(async { Err(EmbedError::Embedder("down".into())) })
    }
}

#[tokio::test]
async fn the_same_words_are_kept_once() {
    let dir = tempfile::tempdir().unwrap();
    let store = MemoryStore::open(dir.path()).await.unwrap();
    let a = store
        .remember("alice", "My cat is called Biscuit", false, None)
        .await
        .unwrap();
    let b = store
        .remember("alice", "my cat is called biscuit.", false, None)
        .await
        .unwrap();
    assert!(a.new);
    assert!(!b.new);
    assert_eq!(a.id, b.id);
    let c = store
        .remember("bob", "My cat is called Biscuit", false, None)
        .await
        .unwrap();
    assert!(c.new);
    assert_eq!(store.count().await.unwrap(), 2);
}

#[tokio::test]
async fn recall_finds_by_words_without_a_model_and_counts_uses() {
    let dir = tempfile::tempdir().unwrap();
    let store = MemoryStore::open(dir.path()).await.unwrap();
    store
        .remember(
            "alice",
            "My cat is called Biscuit and she sleeps all day",
            false,
            None,
        )
        .await
        .unwrap();
    store
        .remember(
            "alice",
            "I am deploying the cluster on Friday night",
            false,
            None,
        )
        .await
        .unwrap();
    store
        .remember(
            "bob",
            "Biscuit is also the name of my dog here",
            false,
            None,
        )
        .await
        .unwrap();

    let hits = store
        .recall("what is Biscuit", Some("alice"), 3, None)
        .await
        .unwrap();
    assert_eq!(hits.len(), 1);
    assert!(hits[0].content.contains("cat"));
    assert_eq!(hits[0].uses, 1);

    let all = store.recall("biscuit", None, 3, None).await.unwrap();
    assert_eq!(all.len(), 2);
    let again = store
        .recall("Biscuit sleeps", Some("alice"), 3, None)
        .await
        .unwrap();
    assert_eq!(again[0].uses, 3);
}

#[tokio::test]
async fn recall_fuses_words_and_vectors() {
    let dir = tempfile::tempdir().unwrap();
    let store = MemoryStore::open(dir.path()).await.unwrap();
    let e = Words;
    store
        .remember(
            "alice",
            "The deploy pipeline failed on the cluster",
            false,
            Some(&e),
        )
        .await
        .unwrap();
    store
        .remember(
            "alice",
            "We had pizza for lunch at noon today",
            false,
            Some(&e),
        )
        .await
        .unwrap();

    let hits = store
        .recall("cluster deploy pipeline", Some("alice"), 3, Some(&e))
        .await
        .unwrap();
    assert_eq!(hits.len(), 1);
    assert!(hits[0].content.contains("pipeline"));
    assert!(hits[0].score.unwrap() > 0.9);
}

#[tokio::test]
async fn short_and_near_duplicate_memories_are_not_recalled_twice() {
    let dir = tempfile::tempdir().unwrap();
    let store = MemoryStore::open(dir.path()).await.unwrap();
    store.remember("alice", "rust", false, None).await.unwrap();
    store
        .remember("alice", "I really like writing rust code", false, None)
        .await
        .unwrap();
    store
        .remember("alice", "I really like writing rust code!!", true, None)
        .await
        .unwrap();
    let hits = store.recall("rust", None, 5, None).await.unwrap();
    assert_eq!(hits.len(), 1);
}

#[tokio::test]
async fn a_correction_replaces_what_it_corrects() {
    let dir = tempfile::tempdir().unwrap();
    let store = MemoryStore::open(dir.path()).await.unwrap();
    let e = Words;
    let old = store
        .remember(
            "alice",
            "My birthday is on the third of May",
            false,
            Some(&e),
        )
        .await
        .unwrap();
    let new = store
        .supersede(old.id, "My birthday is on the fifth of June", Some(&e))
        .await
        .unwrap()
        .unwrap();
    assert_ne!(old.id, new.id);
    assert!(
        store
            .supersede(old.id, "again", None)
            .await
            .unwrap()
            .is_none()
    );

    let hits = store
        .recall("when is my birthday", Some("alice"), 5, Some(&e))
        .await
        .unwrap();
    assert_eq!(hits.len(), 1);
    assert!(hits[0].content.contains("June"));
    assert_eq!(store.count().await.unwrap(), 1);
}

#[tokio::test]
async fn imported_memories_keep_their_time_and_are_embedded_later() {
    let dir = tempfile::tempdir().unwrap();
    let store = MemoryStore::open(dir.path()).await.unwrap();
    store
        .remember_at("alice", "The old deploy note from last year", false, 1_000)
        .await
        .unwrap();
    store
        .remember_at("bob", "Bob prefers tea over coffee always", false, 2_000)
        .await
        .unwrap();
    store
        .remember_at("alice", "the old deploy note from last year", false, 500)
        .await
        .unwrap();

    let recent = store.recent(10, None, None).await.unwrap();
    assert_eq!(recent.len(), 2);
    assert_eq!(recent[0].speaker, "bob");
    assert_eq!(recent[1].at, 1_000);
    assert_eq!(
        store.speakers().await.unwrap(),
        vec![("alice".to_string(), 1), ("bob".to_string(), 1)]
    );

    let e = Words;
    assert_eq!(store.embed_pending(&e, 1).await.unwrap(), 1);
    assert_eq!(store.embed_pending(&e, 10).await.unwrap(), 1);
    assert_eq!(store.embed_pending(&e, 10).await.unwrap(), 0);
    let hits = store.recall("tea coffee", None, 3, Some(&e)).await.unwrap();
    assert_eq!(hits[0].speaker, "bob");

    assert_eq!(store.clear().await.unwrap(), 2);
    assert_eq!(store.count().await.unwrap(), 0);
}

#[tokio::test]
async fn memories_outlive_reopening() {
    let dir = tempfile::tempdir().unwrap();
    {
        let store = MemoryStore::open(dir.path()).await.unwrap();
        store
            .remember("alice", "Remember the milk on the way home", false, None)
            .await
            .unwrap();
    }
    let store = MemoryStore::open(dir.path()).await.unwrap();
    let hits = store.recall("milk", None, 3, None).await.unwrap();
    assert_eq!(hits.len(), 1);
}

#[tokio::test]
async fn a_correction_is_kept_when_embedding_it_fails() {
    let dir = tempfile::tempdir().unwrap();
    let store = MemoryStore::open(dir.path()).await.unwrap();
    let old = store
        .remember("alice", "My birthday is on the third of May", false, None)
        .await
        .unwrap();
    assert!(
        store
            .supersede(old.id, "My birthday is on the fifth of June", Some(&Broken))
            .await
            .is_err()
    );

    let recent = store.recent(10, Some("alice"), None).await.unwrap();
    assert_eq!(recent.len(), 1);
    assert!(recent[0].content.contains("June"));
    assert_eq!(store.embed_pending(&Words, 10).await.unwrap(), 1);
    let hits = store
        .recall("when is my birthday", Some("alice"), 5, Some(&Words))
        .await
        .unwrap();
    assert_eq!(hits.len(), 1);
    assert!(hits[0].content.contains("June"));
}

#[tokio::test]
async fn sentences_sharing_letters_are_not_near_duplicates() {
    let dir = tempfile::tempdir().unwrap();
    let store = MemoryStore::open(dir.path()).await.unwrap();
    for said in [
        "The quick brown fox jumps over the lazy dog today",
        "Pack my box with five dozen liquor jugs today",
    ] {
        store.remember("alice", said, false, None).await.unwrap();
    }
    let hits = store.recall("today", Some("alice"), 5, None).await.unwrap();
    assert_eq!(hits.len(), 2);
}

/// Embeds, then panics when its vectors are about to be written.
struct PanicsWhileWriting;

impl Embedder for PanicsWhileWriting {
    fn provider(&self) -> &str {
        panic!("while writing")
    }
    fn model(&self) -> &str {
        "words"
    }
    fn dim(&self) -> usize {
        64
    }
    fn embed<'a>(&'a self, texts: &'a [String]) -> BoxFuture<'a, Result<Vec<Vec<f32>>>> {
        Words.embed(texts)
    }
}

#[test]
fn a_write_that_panics_half_way_leaves_nothing() {
    let rt = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();
    let breaks = |work: &mut dyn FnMut()| {
        let done = std::panic::catch_unwind(std::panic::AssertUnwindSafe(work));
        assert!(done.is_err());
    };
    let dir = tempfile::tempdir().unwrap();
    let store = rt.block_on(MemoryStore::open(dir.path())).unwrap();
    let tea = "Green tea is what I drink in the morning";
    let old = rt
        .block_on(store.remember("alice", tea, false, Some(&Words)))
        .unwrap();

    let lost = "The parcel comes on Thursday after lunch";
    breaks(&mut || {
        let _ = rt.block_on(store.remember("alice", lost, false, Some(&PanicsWhileWriting)));
    });
    breaks(&mut || {
        let _ = rt.block_on(store.supersede(old.id, lost, Some(&PanicsWhileWriting)));
    });

    let recalled = |store: &MemoryStore, words: &str| {
        let hits = rt
            .block_on(store.recall(words, Some("alice"), 5, None))
            .unwrap();
        hits.into_iter().map(|m| m.content).collect::<Vec<_>>()
    };
    assert_eq!(rt.block_on(store.count()).unwrap(), 1);
    assert!(recalled(&store, "parcel Thursday").is_empty());
    assert_eq!(recalled(&store, "green tea"), [tea]);

    let again = rt
        .block_on(store.remember("alice", lost, false, Some(&Words)))
        .unwrap();
    assert!(again.new);
    drop(store);
    let store = rt.block_on(MemoryStore::open(dir.path())).unwrap();
    assert_eq!(rt.block_on(store.count()).unwrap(), 2);
    assert_eq!(recalled(&store, "parcel Thursday"), [lost]);
    assert_eq!(rt.block_on(store.embed_pending(&Words, 10)).unwrap(), 0);
}
