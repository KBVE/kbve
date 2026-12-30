//! Conversation memory in one local file: BM25 and vector recall, deduplicated, never expired.

use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use embeddb::{
    EmbedConfig, EmbedDb, EmbedError, EmbedValue, Embedder, Result, VECTOR_TABLE, VectorFilter,
    fts_terms, normalize, params_from_values,
};

/// The store's file in its directory, `memory.fts.db`.
pub const MEMORY_STEM: &str = "memory";

const MIGRATIONS: &[&str] = &[
    "CREATE TABLE IF NOT EXISTS memories (id INTEGER PRIMARY KEY, speaker TEXT NOT NULL, \
     content TEXT NOT NULL, key TEXT NOT NULL, is_bot INTEGER NOT NULL, at INTEGER NOT NULL, \
     uses INTEGER NOT NULL DEFAULT 0, superseded_by INTEGER, model TEXT)",
    "CREATE INDEX IF NOT EXISTS memories_key ON memories (speaker, is_bot, key)",
    "CREATE INDEX IF NOT EXISTS memories_at ON memories (at)",
];

/// Cosine below this is a coincidence, not a memory (the sidecar's 0.5 on `1/(1+L2)`).
const MIN_SIMILARITY: f32 = 0.5;
const RECENCY_WEIGHT: f32 = 0.3;
const RECENCY_HALF_LIFE_SECS: f64 = 7.0 * 24.0 * 60.0 * 60.0;
const NEAR_DUPLICATE: f32 = 0.85;
const RRF_K: f32 = 60.0;
const MIN_CHARS: usize = 10;
const MIN_WORDS: usize = 3;

#[derive(Debug, Clone, PartialEq)]
pub struct Memory {
    pub id: i64,
    pub speaker: String,
    pub content: String,
    pub is_bot: bool,
    /// Unix seconds it was last said.
    pub at: i64,
    pub uses: i64,
    /// Relevance in 0..=1, for a recalled memory.
    pub score: Option<f32>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Remembered {
    pub id: i64,
    /// False when the same words were already held and only their time moved.
    pub new: bool,
}

pub struct MemoryStore {
    db: EmbedDb,
}

fn now_secs() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

/// What makes two memories the same: case, spacing and closing punctuation aside.
fn key(content: &str) -> String {
    let words: Vec<String> = content
        .split_whitespace()
        .map(|w| w.to_lowercase())
        .collect();
    words
        .join(" ")
        .trim_end_matches(|c: char| c.is_ascii_punctuation() || c == ' ')
        .to_string()
}

fn meaningful(content: &str) -> bool {
    let t = content.trim();
    t.len() >= MIN_CHARS && t.split_whitespace().count() >= MIN_WORDS
}

// A negative SQL LIMIT means unlimited rows.
fn sql_limit(limit: usize) -> Result<i64> {
    i64::try_from(limit).map_err(|_| EmbedError::Other("memory limit exceeds SQL range".into()))
}

fn recency(at: i64, now: i64) -> f32 {
    let age = now.saturating_sub(at).max(0) as f64;
    (-age / RECENCY_HALF_LIFE_SECS).exp() as f32
}

fn words(s: &str) -> HashSet<String> {
    s.split_whitespace()
        .map(|w| {
            w.trim_matches(|c: char| c.is_ascii_punctuation())
                .to_lowercase()
        })
        .filter(|w| !w.is_empty())
        .collect()
}

fn word_overlap(a: &str, b: &str) -> f32 {
    let (a, b) = (words(a), words(b));
    let union = a.union(&b).count();
    if union == 0 {
        0.0
    } else {
        a.intersection(&b).count() as f32 / union as f32
    }
}

fn row_memory(r: &embeddb::EmbedRow) -> Option<Memory> {
    Some(Memory {
        id: r.as_i64(0)?,
        speaker: r.as_str(1)?.to_string(),
        content: r.as_str(2)?.to_string(),
        is_bot: r.as_i64(3)? != 0,
        at: r.as_i64(4)?,
        uses: r.as_i64(5).unwrap_or(0),
        score: None,
    })
}

/// Vectors made before a write starts, so a model that fails or panics is never inside one.
struct Embedded<'a> {
    by: &'a dyn Embedder,
    vectors: Vec<Vec<f32>>,
}

async fn embed<'a>(by: Option<&'a dyn Embedder>, texts: &[String]) -> Result<Option<Embedded<'a>>> {
    let Some(by) = by else { return Ok(None) };
    let vectors = by.embed(texts).await?;
    if vectors.len() != texts.len() {
        return Err(EmbedError::Embedder(format!(
            "{} vectors for {} texts",
            vectors.len(),
            texts.len()
        )));
    }
    for v in &vectors {
        if v.len() != by.dim() {
            return Err(EmbedError::VectorDim {
                expected: by.dim(),
                actual: v.len(),
            });
        }
        normalize(v)?;
    }
    Ok(Some(Embedded { by, vectors }))
}

const COLS: &str = "id, speaker, content, is_bot, at, uses";

impl MemoryStore {
    /// Opens or creates `memory.fts.db` in `dir`.
    pub async fn open(dir: impl AsRef<Path>) -> Result<MemoryStore> {
        let dir = dir.as_ref();
        std::fs::create_dir_all(dir)?;
        let db = EmbedDb::open_with(
            dir.join(format!("{MEMORY_STEM}.fts.db")),
            EmbedConfig {
                full_text: true,
                ..Default::default()
            },
        )
        .await?;
        db.migrate(MIGRATIONS).await?;
        db.fts_index("memories", &["content"]).await?;
        db.vector_init().await?;
        Ok(MemoryStore { db })
    }

    /// Keeps `content` said by `speaker` now, embedding it when `embedder` is given.
    /// The words are kept when only embedding them fails.
    pub async fn remember(
        &self,
        speaker: &str,
        content: &str,
        is_bot: bool,
        embedder: Option<&dyn Embedder>,
    ) -> Result<Remembered> {
        let embedded = embed(embedder, &[content.to_string()]).await;
        let tx = self.db.begin().await?;
        let kept = self
            .keep(speaker, content, is_bot, now_secs(), None)
            .await?;
        if let Ok(Some(e)) = &embedded {
            self.save_vectors(e, &[(kept.id, speaker)]).await?;
        }
        tx.commit().await?;
        embedded.map(|_| kept)
    }

    /// Keeps `content` as said at `at`. The same words from the same side keep
    /// one row, whose time is the latest of the two.
    pub async fn remember_at(
        &self,
        speaker: &str,
        content: &str,
        is_bot: bool,
        at: i64,
    ) -> Result<Remembered> {
        let tx = self.db.begin().await?;
        let kept = self.keep(speaker, content, is_bot, at, None).await?;
        tx.commit().await?;
        Ok(kept)
    }

    async fn keep(
        &self,
        speaker: &str,
        content: &str,
        is_bot: bool,
        at: i64,
        replacing: Option<i64>,
    ) -> Result<Remembered> {
        let content = content.trim();
        let key = key(content);
        let is_bot = i64::from(is_bot);
        let replacing = replacing.unwrap_or(0);
        let held = self
            .db
            .query_one(
                "SELECT id FROM memories WHERE speaker = ?1 AND is_bot = ?2 AND key = ?3 \
                 AND superseded_by IS NULL AND id != ?4 LIMIT 1",
                (speaker, is_bot, key.as_str(), replacing),
            )
            .await?
            .and_then(|r| r.as_i64(0));
        if let Some(id) = held {
            self.db
                .execute(
                    "UPDATE memories SET at = MAX(at, ?1) WHERE id = ?2",
                    (at, id),
                )
                .await?;
            return Ok(Remembered { id, new: false });
        }
        self.db
            .execute(
                "INSERT INTO memories (speaker, content, key, is_bot, at) \
                 VALUES (?1, ?2, ?3, ?4, ?5)",
                (speaker, content, key.as_str(), is_bot, at),
            )
            .await?;
        let id = self
            .db
            .query_scalar_i64(
                "SELECT id FROM memories WHERE speaker = ?1 AND is_bot = ?2 AND key = ?3 \
                 AND superseded_by IS NULL AND id != ?4 ORDER BY id DESC LIMIT 1",
                (speaker, is_bot, key.as_str(), replacing),
            )
            .await?;
        Ok(Remembered { id, new: true })
    }

    /// Replaces memory `id` with corrected `content`; the old row stays, marked, and
    /// is no longer recalled. The correction is kept when only embedding it fails.
    pub async fn supersede(
        &self,
        id: i64,
        content: &str,
        embedder: Option<&dyn Embedder>,
    ) -> Result<Option<Remembered>> {
        let Some(old) = self
            .db
            .query_one(
                &format!("SELECT {COLS} FROM memories WHERE id = ?1 AND superseded_by IS NULL"),
                (id,),
            )
            .await?
            .as_ref()
            .and_then(row_memory)
        else {
            return Ok(None);
        };
        let embedded = embed(embedder, &[content.trim().to_string()]).await;
        let tx = self.db.begin().await?;
        let kept = self
            .keep(&old.speaker, content, old.is_bot, now_secs(), Some(id))
            .await?;
        self.db
            .execute(
                "UPDATE memories SET superseded_by = ?1 WHERE id = ?2",
                (kept.id, id),
            )
            .await?;
        self.db
            .execute(
                &format!("DELETE FROM {VECTOR_TABLE} WHERE ref_kind = ?1 AND ref_id = ?2"),
                (old.speaker.as_str(), id.to_string()),
            )
            .await?;
        if let Ok(Some(e)) = &embedded {
            self.save_vectors(e, &[(kept.id, &old.speaker)]).await?;
        }
        tx.commit().await?;
        embedded.map(|_| Some(kept))
    }

    /// Up to `limit` memories relevant to `query`, from `speaker` or from anyone.
    /// Words rank by BM25 and meaning by `embedder`; the two are fused and weighed
    /// for recency. Each memory returned counts one use.
    pub async fn recall(
        &self,
        query: &str,
        speaker: Option<&str>,
        limit: usize,
        embedder: Option<&dyn Embedder>,
    ) -> Result<Vec<Memory>> {
        if limit == 0 {
            return Ok(Vec::new());
        }
        let pool = limit
            .checked_mul(3)
            .ok_or_else(|| EmbedError::Other("memory recall limit is too large".into()))?
            .max(10);
        let pool_limit = sql_limit(pool)?;
        let mut fused: HashMap<i64, f32> = HashMap::new();
        let mut lists = 0.0_f32;

        if let Some(terms) = fts_terms(query) {
            let mut sql = String::from(
                "SELECT id, fts_score(content, ?1) AS score FROM memories \
                 WHERE fts_match(content, ?1) AND superseded_by IS NULL",
            );
            let mut params = vec![EmbedValue::Text(terms), EmbedValue::Int(pool_limit)];
            if let Some(s) = speaker {
                sql.push_str(" AND speaker = ?3");
                params.push(EmbedValue::Text(s.to_string()));
            }
            sql.push_str(" ORDER BY score DESC LIMIT ?2");
            let rows = self.db.query(&sql, params_from_values(params)).await?;
            lists += 1.0;
            for (rank, id) in rows.rows.iter().filter_map(|r| r.as_i64(0)).enumerate() {
                *fused.entry(id).or_default() += 1.0 / (RRF_K + 1.0 + rank as f32);
            }
        }

        if let Some(e) = embedder {
            let filter = speaker.map(VectorFilter::kind);
            let hits = self
                .db
                .vector_search_text(e, query, pool, filter.as_ref())
                .await?;
            lists += 1.0;
            let close = hits.iter().filter(|h| h.score >= MIN_SIMILARITY);
            for (rank, h) in close.enumerate() {
                if let Ok(id) = h.ref_id.parse::<i64>() {
                    *fused.entry(id).or_default() += 1.0 / (RRF_K + 1.0 + rank as f32);
                }
            }
        }

        if fused.is_empty() {
            return Ok(Vec::new());
        }
        let best = lists / (RRF_K + 1.0);
        let ids: Vec<String> = fused.keys().map(|id| id.to_string()).collect();
        let rows = self
            .db
            .query(
                &format!(
                    "SELECT {COLS} FROM memories WHERE superseded_by IS NULL AND id IN ({})",
                    ids.join(",")
                ),
                (),
            )
            .await?;
        let now = now_secs();
        let mut found: Vec<(f32, Memory)> = rows
            .rows
            .iter()
            .filter_map(row_memory)
            .filter(|m| meaningful(&m.content))
            .map(|mut m| {
                let relevance = (fused[&m.id] / best).min(1.0);
                m.score = Some(relevance);
                let rank = relevance * (1.0 - RECENCY_WEIGHT) + recency(m.at, now) * RECENCY_WEIGHT;
                (rank, m)
            })
            .collect();
        found.sort_by(|a, b| b.0.total_cmp(&a.0).then(b.1.at.cmp(&a.1.at)));

        let mut kept: Vec<Memory> = Vec::new();
        for (_, m) in found {
            if kept
                .iter()
                .any(|k| word_overlap(&k.content, &m.content) >= NEAR_DUPLICATE)
            {
                continue;
            }
            kept.push(m);
            if kept.len() == limit {
                break;
            }
        }
        if !kept.is_empty() {
            let ids: Vec<String> = kept.iter().map(|m| m.id.to_string()).collect();
            self.db
                .execute(
                    &format!(
                        "UPDATE memories SET uses = uses + 1 WHERE id IN ({})",
                        ids.join(",")
                    ),
                    (),
                )
                .await?;
            for m in &mut kept {
                m.uses += 1;
            }
        }
        Ok(kept)
    }

    /// The latest `limit` memories, newest first.
    pub async fn recent(
        &self,
        limit: usize,
        speaker: Option<&str>,
        is_bot: Option<bool>,
    ) -> Result<Vec<Memory>> {
        let mut sql = format!("SELECT {COLS} FROM memories WHERE superseded_by IS NULL");
        let mut params = vec![EmbedValue::Int(sql_limit(limit)?)];
        if let Some(s) = speaker {
            params.push(EmbedValue::Text(s.to_string()));
            sql.push_str(&format!(" AND speaker = ?{}", params.len()));
        }
        if let Some(b) = is_bot {
            params.push(EmbedValue::Int(i64::from(b)));
            sql.push_str(&format!(" AND is_bot = ?{}", params.len()));
        }
        sql.push_str(" ORDER BY at DESC, id DESC LIMIT ?1");
        let rows = self.db.query(&sql, params_from_values(params)).await?;
        Ok(rows.rows.iter().filter_map(row_memory).collect())
    }

    /// Each speaker with the memories held for them, most first.
    pub async fn speakers(&self) -> Result<Vec<(String, usize)>> {
        let rows = self
            .db
            .query(
                "SELECT speaker, COUNT(*) AS n FROM memories WHERE superseded_by IS NULL \
                 GROUP BY speaker ORDER BY n DESC, speaker",
                (),
            )
            .await?;
        Ok(rows
            .rows
            .iter()
            .filter_map(|r| Some((r.as_str(0)?.to_string(), r.as_i64(1)?.max(0) as usize)))
            .collect())
    }

    pub async fn count(&self) -> Result<usize> {
        let n = self
            .db
            .query_scalar_i64(
                "SELECT COUNT(*) FROM memories WHERE superseded_by IS NULL",
                (),
            )
            .await?;
        Ok(n.max(0) as usize)
    }

    /// Forgets everything; returns how many memories there were.
    pub async fn clear(&self) -> Result<u64> {
        let n = self.count().await? as u64;
        let tx = self.db.begin().await?;
        tx.execute("DELETE FROM memories", ()).await?;
        tx.execute(&format!("DELETE FROM {VECTOR_TABLE}"), ())
            .await?;
        tx.commit().await?;
        Ok(n)
    }

    /// Embeds up to `batch` memories `embedder` has not embedded yet, newest first.
    /// Returns how many it embedded; 0 when none are left.
    pub async fn embed_pending(&self, embedder: &dyn Embedder, batch: usize) -> Result<usize> {
        let rows = self
            .db
            .query(
                "SELECT id, speaker, content FROM memories WHERE superseded_by IS NULL \
                 AND (model IS NULL OR model != ?1) ORDER BY at DESC LIMIT ?2",
                (embedder.model(), sql_limit(batch)?),
            )
            .await?;
        let mut items = Vec::new();
        let mut texts = Vec::new();
        for r in &rows.rows {
            if let (Some(id), Some(speaker), Some(content)) =
                (r.as_i64(0), r.as_str(1), r.as_str(2))
            {
                items.push((id, speaker));
                texts.push(content.to_string());
            }
        }
        if items.is_empty() {
            return Ok(0);
        }
        if let Some(e) = embed(Some(embedder), &texts).await? {
            let tx = self.db.begin().await?;
            self.save_vectors(&e, &items).await?;
            tx.commit().await?;
        }
        Ok(items.len())
    }

    /// Writes one vector per item and marks its row; the caller holds the transaction.
    async fn save_vectors(&self, embedded: &Embedded<'_>, items: &[(i64, &str)]) -> Result<()> {
        let space = embedded.by.space();
        for ((id, speaker), vector) in items.iter().zip(&embedded.vectors) {
            self.db
                .vector_upsert(&space, speaker, &id.to_string(), vector)
                .await?;
        }
        let ids: Vec<String> = items.iter().map(|(id, _)| id.to_string()).collect();
        self.db
            .execute(
                &format!(
                    "UPDATE memories SET model = ?1 WHERE id IN ({})",
                    ids.join(",")
                ),
                (embedded.by.model(),),
            )
            .await?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn key_ignores_case_spacing_and_closing_punctuation() {
        assert_eq!(key("  I like  Rust!! "), key("i like rust"));
        assert_eq!(key("i like rust !"), key("i like rust"));
        assert_ne!(key("i like rust"), key("i like go"));
    }

    #[test]
    fn unrelated_pangrams_are_not_near_duplicates() {
        let a = "The quick brown fox jumps over the lazy dog today";
        let b = "Pack my box with five dozen liquor jugs please";
        assert!(word_overlap(a, b) < NEAR_DUPLICATE);
        assert!(word_overlap("I like Rust.", "i like rust") >= NEAR_DUPLICATE);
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
            4
        }
        fn embed<'a>(&'a self, _: &'a [String]) -> embeddb::BoxFuture<'a, Result<Vec<Vec<f32>>>> {
            Box::pin(async { Err(embeddb::EmbedError::Embedder("down".into())) })
        }
    }

    #[tokio::test]
    async fn a_failed_embedding_leaves_the_correction_linked() {
        let dir = tempfile::tempdir().unwrap();
        let store = MemoryStore::open(dir.path()).await.unwrap();
        let old = store
            .remember("alice", "My birthday is on the third of May", false, None)
            .await
            .unwrap();
        assert!(
            store
                .supersede(old.id, "my birthday is on the third of may!", Some(&Broken))
                .await
                .is_err()
        );
        let by = store
            .db
            .query_scalar_i64(
                "SELECT superseded_by FROM memories WHERE id = ?1",
                (old.id,),
            )
            .await
            .unwrap();
        assert!(by > 0 && by != old.id);
        assert_eq!(store.count().await.unwrap(), 1);
    }

    #[tokio::test]
    async fn oversized_limits_are_rejected_before_querying() {
        let dir = tempfile::tempdir().unwrap();
        let store = MemoryStore::open(dir.path()).await.unwrap();
        assert!(store.recall("tea", None, usize::MAX, None).await.is_err());
        #[cfg(target_pointer_width = "64")]
        {
            assert!(
                store
                    .recall("tea", None, usize::MAX / 3, None)
                    .await
                    .is_err()
            );
            assert!(store.recent(usize::MAX, None, None).await.is_err());
            assert!(store.embed_pending(&Broken, usize::MAX).await.is_err());
        }
    }

    #[test]
    fn extreme_import_times_keep_recency_bounded() {
        assert_eq!(recency(i64::MIN, 1), 0.0);
        assert_eq!(recency(i64::MAX, 1), 1.0);
    }

    #[test]
    fn recency_falls_by_e_each_week() {
        let now = 1_000_000_000;
        assert!((recency(now, now) - 1.0).abs() < 1e-6);
        let week = RECENCY_HALF_LIFE_SECS as i64;
        assert!((recency(now - week, now) - (-1.0_f32).exp()).abs() < 1e-4);
    }
}
