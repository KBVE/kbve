//! One store per repo: chunks in `<repo>.fts.db`, journal and byte counts in `<repo>.db`.

use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use embeddb::{EmbedConfig, EmbedDb, EmbedValue, Result, fts_terms, params_from_values};

use crate::chunk::{Chunk, chunk};
use crate::journal::{Entry, EntryKind, MAX_ENTRY, clip, summarize};

const TEXT_MIGRATIONS: &[&str] = &[
    "CREATE TABLE IF NOT EXISTS chunks (id INTEGER PRIMARY KEY, session TEXT NOT NULL, \
     worktree TEXT NOT NULL, source TEXT NOT NULL, title TEXT NOT NULL, body TEXT NOT NULL, \
     at INTEGER NOT NULL)",
    "CREATE TABLE IF NOT EXISTS outputs (session TEXT NOT NULL, worktree TEXT NOT NULL, \
     source TEXT NOT NULL, digest TEXT NOT NULL, at INTEGER NOT NULL)",
    "CREATE UNIQUE INDEX IF NOT EXISTS outputs_key ON outputs (session, worktree, source, digest)",
    "ALTER TABLE chunks ADD COLUMN output TEXT",
    "UPDATE chunks SET output = (SELECT o.digest FROM outputs o WHERE o.session = chunks.session \
     AND o.worktree = chunks.worktree AND o.source = chunks.source AND o.at = chunks.at LIMIT 1)",
    "ALTER TABLE outputs ADD COLUMN traffic INTEGER",
    "CREATE INDEX IF NOT EXISTS chunks_at ON chunks (session, worktree, at)",
];

const META_MIGRATIONS: &[&str] = &[
    "CREATE TABLE IF NOT EXISTS journal (id INTEGER PRIMARY KEY, session TEXT NOT NULL, \
     worktree TEXT NOT NULL, kind TEXT NOT NULL, text TEXT NOT NULL, at INTEGER NOT NULL)",
    "CREATE TABLE IF NOT EXISTS traffic (id INTEGER PRIMARY KEY, session TEXT NOT NULL, \
     worktree TEXT NOT NULL, indexed INTEGER NOT NULL, served INTEGER NOT NULL, \
     at INTEGER NOT NULL)",
    "CREATE INDEX IF NOT EXISTS journal_session ON journal (session, id)",
    "ALTER TABLE traffic ADD COLUMN source TEXT",
    "ALTER TABLE traffic ADD COLUMN digest TEXT",
    "CREATE UNIQUE INDEX IF NOT EXISTS traffic_key ON traffic (session, worktree, source, digest)",
    "ALTER TABLE traffic ADD COLUMN legacy INTEGER NOT NULL DEFAULT 0",
    "UPDATE traffic SET legacy = 1 WHERE digest IS NULL AND indexed > 0",
    "CREATE INDEX IF NOT EXISTS traffic_legacy ON traffic (session, worktree, legacy, indexed)",
];

const FTS_COLUMNS: &str = "source, title, body";

/// Where a piece of output or a journal line came from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Origin {
    pub session: String,
    pub worktree: String,
}

/// Narrows a search or a count within the store's repo; `None` matches all.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Filter {
    pub session: Option<String>,
    pub worktree: Option<String>,
    /// Narrows a search to one source, matched then in title and body only; byte
    /// counts ignore it.
    pub source: Option<String>,
}

impl Filter {
    pub fn session(session: &str) -> Filter {
        Filter {
            session: Some(session.into()),
            ..Filter::default()
        }
    }

    pub fn worktree(worktree: &str) -> Filter {
        Filter {
            worktree: Some(worktree.into()),
            ..Filter::default()
        }
    }

    /// SQL conditions numbered from `?{first}`, and their values.
    fn sql(&self, first: usize) -> (String, Vec<EmbedValue>) {
        let mut cond = String::new();
        let mut vals = Vec::new();
        for (col, v) in [
            ("session", &self.session),
            ("worktree", &self.worktree),
            ("source", &self.source),
        ] {
            if let Some(v) = v {
                cond.push_str(&format!(" AND {col} = ?{}", first + vals.len()));
                vals.push(EmbedValue::Text(v.clone()));
            }
        }
        (cond, vals)
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Hit {
    pub id: i64,
    pub session: String,
    pub worktree: String,
    pub source: String,
    pub title: String,
    pub body: String,
    /// BM25 score; 0 for a hit found only by substring.
    pub score: f64,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Indexed {
    pub chunks: usize,
    pub bytes: u64,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Savings {
    /// Bytes of raw output put in the store.
    pub indexed: u64,
    /// Bytes handed back out of it by searches.
    pub served: u64,
}

impl Savings {
    /// Bytes that stayed out of the context window.
    pub fn kept_out(&self) -> u64 {
        self.indexed.saturating_sub(self.served)
    }
}

pub struct ContextStore {
    repo: String,
    text: EmbedDb,
    meta: EmbedDb,
}

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

fn like_pattern(text: &str) -> String {
    let mut out = String::from("%");
    for c in text.chars() {
        if matches!(c, '%' | '_' | '\\') {
            out.push('\\');
        }
        out.push(c);
    }
    out.push('%');
    out
}

/// `~/.kbve/context`.
pub fn default_dir() -> Option<PathBuf> {
    std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".kbve").join("context"))
}

/// Longest cleaned name whose stem, hash and `.fts.db-wal` fit a 255-byte file name.
/// Only names that could never have opened are cut, so no existing store moves.
const MAX_STEM_NAME: usize = 255 - ".fts.db-wal".len() - "-0123456789abcdef".len();

/// A file name for `repo`: `kbve/workspace` becomes `kbve-workspace-` and a hash of
/// the name, so names that read alike once cleaned stay apart.
pub fn file_stem(repo: &str) -> String {
    let repo = repo.trim();
    let stem: String = repo
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' || c == '.' {
                c.to_ascii_lowercase()
            } else {
                '-'
            }
        })
        .collect();
    let stem = stem.trim_matches(|c| c == '-' || c == '.');
    let stem = if stem.is_empty() { "default" } else { stem };
    let stem = &stem[..stem.len().min(MAX_STEM_NAME)];
    format!("{stem}-{:016x}", fnv1a(repo.as_bytes()))
}

/// FNV-1a: stable across Rust releases, unlike `DefaultHasher`.
fn fnv1a(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325, |h, b| {
        (h ^ u64::from(*b)).wrapping_mul(0x0000_0100_0000_01b3)
    })
}

impl ContextStore {
    /// Opens or creates the store for `repo` in `dir`.
    pub async fn open(dir: impl AsRef<Path>, repo: &str) -> Result<ContextStore> {
        let dir = dir.as_ref();
        std::fs::create_dir_all(dir)?;
        let stem = file_stem(repo);
        let text = EmbedDb::open_with(
            dir.join(format!("{stem}.fts.db")),
            EmbedConfig {
                full_text: true,
                ..Default::default()
            },
        )
        .await?;
        text.migrate(TEXT_MIGRATIONS).await?;
        text.fts_index("chunks", &["source", "title", "body"])
            .await?;
        let meta = EmbedDb::open(dir.join(format!("{stem}.db"))).await?;
        meta.migrate(META_MIGRATIONS).await?;
        Ok(ContextStore {
            repo: repo.to_string(),
            text,
            meta,
        })
    }

    pub fn repo(&self) -> &str {
        &self.repo
    }

    /// Chunks `output` and stores it under `source`, such as the command that
    /// printed it. Counts its bytes as kept out of context. The same output again
    /// from the same origin and source stores and counts nothing, so a retry after
    /// any failure is safe.
    pub async fn index(&self, origin: &Origin, source: &str, output: &str) -> Result<Indexed> {
        let chunks = chunk(output);
        let bytes = output.len() as u64;
        let digest = format!("{bytes}-{:016x}", fnv1a(output.as_bytes()));
        self.adopt(origin, source, &digest, bytes, &chunks).await?;
        let stored = self.insert(origin, source, &digest, &chunks).await?;
        self.settle(origin, source, &digest).await?;
        let counted = self
            .meta
            .execute(
                "INSERT OR IGNORE INTO traffic \
                 (session, worktree, source, digest, indexed, served, at) \
                 VALUES (?1, ?2, ?3, ?4, ?5, 0, ?6)",
                (
                    origin.session.as_str(),
                    origin.worktree.as_str(),
                    source,
                    digest.as_str(),
                    bytes as i64,
                    now_ms(),
                ),
            )
            .await?;
        Ok(Indexed {
            chunks: stored,
            bytes: if counted == 0 { 0 } else { bytes },
        })
    }

    /// Chunks stored; 0 when this output was already stored for the key.
    async fn insert(
        &self,
        origin: &Origin,
        source: &str,
        digest: &str,
        chunks: &[Chunk],
    ) -> Result<usize> {
        let at = now_ms();
        let tx = self.text.begin().await?;
        let claimed = tx
            .execute(
                "INSERT OR IGNORE INTO outputs (session, worktree, source, digest, at) \
                 VALUES (?1, ?2, ?3, ?4, ?5)",
                (
                    origin.session.as_str(),
                    origin.worktree.as_str(),
                    source,
                    digest,
                    at,
                ),
            )
            .await?;
        if claimed == 0 {
            tx.rollback().await?;
            return Ok(0);
        }
        for c in chunks {
            tx.execute(
                "INSERT INTO chunks (session, worktree, source, title, body, at, output) \
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                (
                    origin.session.as_str(),
                    origin.worktree.as_str(),
                    source,
                    c.title.as_str(),
                    c.body.as_str(),
                    at,
                    digest,
                ),
            )
            .await?;
        }
        tx.commit().await?;
        Ok(chunks.len())
    }

    /// Claims, for an output not yet keyed, the rows an earlier version stored for it
    /// without a key: its run of chunks and the traffic row counted after them.
    async fn adopt(
        &self,
        origin: &Origin,
        source: &str,
        digest: &str,
        bytes: u64,
        chunks: &[Chunk],
    ) -> Result<()> {
        let (session, worktree) = (origin.session.as_str(), origin.worktree.as_str());
        let keyed = self
            .text
            .query_one(
                "SELECT 1 FROM outputs WHERE session = ?1 AND worktree = ?2 AND source = ?3 \
                 AND digest = ?4",
                (session, worktree, source, digest),
            )
            .await?;
        if keyed.is_some() || bytes == 0 {
            return Ok(());
        }
        let counts: Vec<(i64, i64)> = self
            .meta
            .query(
                "SELECT id, at FROM traffic WHERE session = ?1 AND worktree = ?2 AND legacy = 1 \
                 AND indexed = ?3 AND digest IS NULL ORDER BY at, id",
                (session, worktree, bytes as i64),
            )
            .await?
            .rows
            .iter()
            .filter_map(|r| Some((r.as_i64(0)?, r.as_i64(1)?)))
            .collect();
        if counts.is_empty() {
            return Ok(());
        }
        let (run, count) = match chunks.first() {
            None => match self.chunkless_count(origin, &counts).await? {
                Some(id) => (None, id),
                None => return Ok(()),
            },
            Some(first) => match self.legacy_run(origin, source, first, chunks).await? {
                Some((start, at)) => {
                    let next = self
                        .text
                        .query_one(
                            "SELECT MIN(at) FROM chunks WHERE session = ?1 AND worktree = ?2 \
                             AND at > ?3",
                            (session, worktree, at),
                        )
                        .await?
                        .and_then(|r| r.as_i64(0));
                    match counts
                        .iter()
                        .find(|(_, t)| *t >= at && next.is_none_or(|n| *t < n))
                    {
                        Some((id, _)) => (Some(start), *id),
                        None => return Ok(()),
                    }
                }
                None => return Ok(()),
            },
        };
        let tx = self.text.begin().await?;
        let claimed = tx
            .execute(
                "INSERT OR IGNORE INTO outputs (session, worktree, source, digest, at, traffic) \
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                (session, worktree, source, digest, now_ms(), count),
            )
            .await?;
        if claimed == 0 {
            tx.rollback().await?;
            return Ok(());
        }
        if let Some(start) = run {
            let end = start + chunks.len() as i64 - 1;
            let took = tx
                .execute(
                    "UPDATE chunks SET output = ?1 WHERE id >= ?2 AND id <= ?3 \
                     AND output IS NULL",
                    (digest, start, end),
                )
                .await?;
            if took != chunks.len() as u64 {
                tx.rollback().await?;
                return Ok(());
            }
        }
        tx.commit().await
    }

    /// The first id of an unkeyed run of chunks equal to `chunks`, all written at
    /// once under `origin` and `source`, and the time they were written.
    async fn legacy_run(
        &self,
        origin: &Origin,
        source: &str,
        first: &Chunk,
        chunks: &[Chunk],
    ) -> Result<Option<(i64, i64)>> {
        let (session, worktree) = (origin.session.as_str(), origin.worktree.as_str());
        let starts = self
            .text
            .query(
                "SELECT id, at FROM chunks WHERE session = ?1 AND worktree = ?2 AND source = ?3 \
                 AND title = ?4 AND body = ?5 AND output IS NULL ORDER BY id",
                (
                    session,
                    worktree,
                    source,
                    first.title.as_str(),
                    first.body.as_str(),
                ),
            )
            .await?;
        for r in &starts.rows {
            let (Some(start), Some(at)) = (r.as_i64(0), r.as_i64(1)) else {
                continue;
            };
            let run = self
                .text
                .query(
                    "SELECT id, session, worktree, source, title, body, at, output FROM chunks \
                     WHERE id >= ?1 AND id < ?2 ORDER BY id",
                    (start, start + chunks.len() as i64),
                )
                .await?;
            let same = run.rows.len() == chunks.len()
                && run.rows.iter().zip(chunks).enumerate().all(|(i, (r, c))| {
                    r.as_i64(0) == Some(start + i as i64)
                        && r.as_str(1) == Some(session)
                        && r.as_str(2) == Some(worktree)
                        && r.as_str(3) == Some(source)
                        && r.as_str(4) == Some(c.title.as_str())
                        && r.as_str(5) == Some(c.body.as_str())
                        && r.as_i64(6) == Some(at)
                        && r.as_str(7).is_none()
                });
            if same {
                return Ok(Some((start, at)));
            }
        }
        Ok(None)
    }

    /// An unkeyed traffic row among `counts` for an output that stored no chunks:
    /// one that is not the first count after a write of chunks.
    async fn chunkless_count(&self, origin: &Origin, counts: &[(i64, i64)]) -> Result<Option<i64>> {
        let (session, worktree) = (origin.session.as_str(), origin.worktree.as_str());
        for (id, at) in counts {
            let written = self
                .text
                .query_one(
                    "SELECT MAX(at) FROM chunks WHERE session = ?1 AND worktree = ?2 AND at <= ?3",
                    (session, worktree, *at),
                )
                .await?
                .and_then(|r| r.as_i64(0));
            let Some(written) = written else {
                return Ok(Some(*id));
            };
            let earlier = self
                .meta
                .query_one(
                    "SELECT 1 FROM traffic WHERE session = ?1 AND worktree = ?2 AND legacy = 1 \
                     AND at >= ?3 AND (at < ?4 OR (at = ?4 AND id < ?5)) LIMIT 1",
                    (session, worktree, written, *at, *id),
                )
                .await?;
            if earlier.is_some() {
                return Ok(Some(*id));
            }
        }
        Ok(None)
    }

    /// Gives the unkeyed traffic row an adopted output claimed its key, so the
    /// count that follows finds it.
    async fn settle(&self, origin: &Origin, source: &str, digest: &str) -> Result<()> {
        let row = self
            .text
            .query_one(
                "SELECT traffic FROM outputs WHERE session = ?1 AND worktree = ?2 \
                 AND source = ?3 AND digest = ?4",
                (
                    origin.session.as_str(),
                    origin.worktree.as_str(),
                    source,
                    digest,
                ),
            )
            .await?;
        let Some(id) = row.and_then(|r| r.as_i64(0)) else {
            return Ok(());
        };
        self.meta
            .execute(
                "UPDATE OR IGNORE traffic SET source = ?1, digest = ?2 \
                 WHERE id = ?3 AND digest IS NULL",
                (source, digest, id),
            )
            .await
            .map(|_| ())
    }

    /// The chunks best matching `query`, by BM25, within `filter`. Falls back to
    /// a substring match when no word matches. Counts what it returns as served.
    pub async fn search(
        &self,
        origin: &Origin,
        query: &str,
        filter: &Filter,
        limit: u32,
    ) -> Result<Vec<Hit>> {
        if limit == 0 {
            return Ok(Vec::new());
        }
        let limit = i64::from(limit);
        let cols = "id, session, worktree, source, title, body";
        let (cond, vals) = filter.sql(3);
        let fts = if filter.source.is_some() {
            "title, body"
        } else {
            FTS_COLUMNS
        };
        let mut hits = Vec::new();
        if let Some(terms) = fts_terms(query) {
            let sql = format!(
                "SELECT {cols}, fts_score({fts}, ?1) AS score FROM chunks \
                 WHERE fts_match({fts}, ?1){cond} ORDER BY score DESC LIMIT ?2"
            );
            let mut params = vec![EmbedValue::Text(terms), EmbedValue::Int(limit)];
            params.extend(vals.iter().cloned());
            hits = self.hits(&sql, params).await?;
        }
        let needle = query.trim();
        if hits.is_empty() && !needle.is_empty() {
            let source = if filter.source.is_some() {
                ""
            } else {
                "source LIKE ?1 ESCAPE '\\' OR "
            };
            let sql = format!(
                "SELECT {cols}, 0.0 FROM chunks WHERE ({source}title LIKE ?1 ESCAPE '\\' \
                 OR body LIKE ?1 ESCAPE '\\'){cond} ORDER BY id DESC LIMIT ?2"
            );
            let mut params = vec![
                EmbedValue::Text(like_pattern(needle)),
                EmbedValue::Int(limit),
            ];
            params.extend(vals);
            hits = self.hits(&sql, params).await?;
        }
        let served: u64 = hits.iter().map(|h| h.body.len() as u64).sum();
        if served > 0 {
            self.count(origin, 0, served).await?;
        }
        Ok(hits)
    }

    async fn hits(&self, sql: &str, params: Vec<EmbedValue>) -> Result<Vec<Hit>> {
        let rows = self.text.query(sql, params_from_values(params)).await?;
        Ok(rows
            .rows
            .iter()
            .filter_map(|r| {
                Some(Hit {
                    id: r.as_i64(0)?,
                    session: r.as_str(1)?.to_string(),
                    worktree: r.as_str(2)?.to_string(),
                    source: r.as_str(3)?.to_string(),
                    title: r.as_str(4)?.to_string(),
                    body: r.as_str(5)?.to_string(),
                    score: r.as_f64(6).unwrap_or(0.0),
                })
            })
            .collect())
    }

    async fn count(&self, origin: &Origin, indexed: u64, served: u64) -> Result<()> {
        self.meta
            .execute(
                "INSERT INTO traffic (session, worktree, indexed, served, at) \
                 VALUES (?1, ?2, ?3, ?4, ?5)",
                (
                    origin.session.as_str(),
                    origin.worktree.as_str(),
                    indexed as i64,
                    served as i64,
                    now_ms(),
                ),
            )
            .await
            .map(|_| ())
    }

    /// Bytes indexed and served within `filter`.
    pub async fn savings(&self, filter: &Filter) -> Result<Savings> {
        let filter = Filter {
            source: None,
            ..filter.clone()
        };
        let (cond, vals) = filter.sql(1);
        let sql = format!(
            "SELECT COALESCE(SUM(indexed), 0), COALESCE(SUM(served), 0) FROM traffic \
             WHERE 1 = 1{cond}"
        );
        let row = self.meta.query_one(&sql, params_from_values(vals)).await?;
        let get = |i| row.as_ref().and_then(|r| r.as_i64(i)).unwrap_or(0).max(0) as u64;
        Ok(Savings {
            indexed: get(0),
            served: get(1),
        })
    }

    /// Adds a line to the session's journal, clipped to [`MAX_ENTRY`] bytes.
    pub async fn record(&self, origin: &Origin, kind: EntryKind, text: &str) -> Result<()> {
        let text = clip(text, MAX_ENTRY);
        if text.is_empty() {
            return Ok(());
        }
        self.meta
            .execute(
                "INSERT INTO journal (session, worktree, kind, text, at) \
                 VALUES (?1, ?2, ?3, ?4, ?5)",
                (
                    origin.session.as_str(),
                    origin.worktree.as_str(),
                    kind.as_str(),
                    text,
                    now_ms(),
                ),
            )
            .await
            .map(|_| ())
    }

    /// Newest first, with row ids; `only` narrows by kind in SQL.
    async fn entries(&self, session: &str, only: &str, limit: u32) -> Result<Vec<(i64, Entry)>> {
        if limit == 0 {
            return Ok(Vec::new());
        }
        let rows = self
            .meta
            .query(
                &format!(
                    "SELECT id, kind, text, worktree, at FROM journal WHERE session = ?1 {only} \
                     ORDER BY id DESC LIMIT ?2"
                ),
                (session, i64::from(limit)),
            )
            .await?;
        Ok(rows
            .rows
            .iter()
            .filter_map(|r| {
                Some((
                    r.as_i64(0)?,
                    Entry {
                        kind: EntryKind::parse(r.as_str(1)?)?,
                        text: r.as_str(2)?.to_string(),
                        worktree: r.as_str(3)?.to_string(),
                        at_ms: r.as_i64(4).unwrap_or(0),
                    },
                ))
            })
            .collect())
    }

    /// The session's latest `limit` journal lines, oldest first.
    pub async fn journal(&self, session: &str, limit: u32) -> Result<Vec<Entry>> {
        let mut out = self.entries(session, "", limit).await?;
        out.reverse();
        Ok(out.into_iter().map(|(_, e)| e).collect())
    }

    /// The session in at most [`crate::MAX_SUMMARY`] bytes, for after compaction.
    /// Asks are read apart from the rest, so a long run of commands cannot push them out.
    pub async fn summary(&self, session: &str) -> Result<String> {
        let mut rows = self.entries(session, "AND kind = 'prompt'", 8).await?;
        rows.extend(self.entries(session, "AND kind <> 'prompt'", 400).await?);
        rows.sort_by_key(|(id, _)| *id);
        let entries: Vec<Entry> = rows.into_iter().map(|(_, e)| e).collect();
        let saved = self.savings(&Filter::session(session)).await?;
        Ok(summarize(&entries, saved.kept_out()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn origin() -> Origin {
        Origin {
            session: "s".into(),
            worktree: "w".into(),
        }
    }

    #[tokio::test]
    async fn a_long_repo_name_still_opens() {
        let dir = tempfile::tempdir().unwrap();
        for n in [MAX_STEM_NAME, 240] {
            let store = ContextStore::open(dir.path(), &"a".repeat(n))
                .await
                .unwrap();
            store.index(&origin(), "cmd", "long name").await.unwrap();
        }
        assert_ne!(file_stem(&"a".repeat(240)), file_stem(&"a".repeat(241)));
    }

    #[test]
    fn a_name_that_already_fit_keeps_its_stem() {
        for n in [201, MAX_STEM_NAME] {
            let repo = format!("/{}", "a".repeat(n));
            let old = format!("{}-{:016x}", "a".repeat(n), fnv1a(repo.as_bytes()));
            assert_eq!(file_stem(&repo), old);
        }
        let cut = format!("{}.fts.db-wal", file_stem(&"a".repeat(MAX_STEM_NAME + 1)));
        assert_eq!(cut.len(), 255);
    }

    async fn chunk_rows(store: &ContextStore) -> i64 {
        store
            .text
            .query_one("SELECT COUNT(*) FROM chunks", ())
            .await
            .unwrap()
            .and_then(|r| r.as_i64(0))
            .unwrap()
    }

    #[tokio::test]
    async fn the_same_output_from_another_source_or_worktree_is_kept_and_credited() {
        let dir = tempfile::tempdir().unwrap();
        let store = ContextStore::open(dir.path(), "kbve/workspace")
            .await
            .unwrap();
        let other = Origin {
            session: "s".into(),
            worktree: "elsewhere".into(),
        };
        store.index(&origin(), "cmd", "same text").await.unwrap();
        store
            .index(&origin(), "other cmd", "same text")
            .await
            .unwrap();
        store.index(&other, "cmd", "same text").await.unwrap();
        assert_eq!(chunk_rows(&store).await, 3);
        let saved = store.savings(&Filter::default()).await.unwrap();
        assert_eq!(saved.indexed, 3 * "same text".len() as u64);
    }

    #[tokio::test]
    async fn a_repeated_index_reports_nothing_added() {
        let dir = tempfile::tempdir().unwrap();
        let store = ContextStore::open(dir.path(), "kbve/workspace")
            .await
            .unwrap();
        let first = store.index(&origin(), "cmd", "same text").await.unwrap();
        assert_eq!((first.chunks, first.bytes), (1, 9));
        let again = store.index(&origin(), "cmd", "same text").await.unwrap();
        assert_eq!(again, Indexed::default());
    }

    #[tokio::test]
    async fn two_handles_storing_the_same_output_keep_one_copy() {
        let dir = tempfile::tempdir().unwrap();
        let a = ContextStore::open(dir.path(), "kbve/workspace")
            .await
            .unwrap();
        let b = ContextStore::open(dir.path(), "kbve/workspace")
            .await
            .unwrap();
        let o = origin();
        let chunks = chunk("raced output");
        a.insert(&o, "cmd", "d", &chunks).await.unwrap();
        b.insert(&o, "cmd", "d", &chunks).await.unwrap();
        assert_eq!(chunk_rows(&a).await, 1);

        let (x, y) = tokio::join!(
            a.index(&o, "cmd", "both at once"),
            b.index(&o, "cmd", "both at once")
        );
        assert!(x.is_ok() || y.is_ok());
        a.index(&o, "cmd", "both at once").await.unwrap();
        assert_eq!(chunk_rows(&a).await, 2);
        let saved = a.savings(&Filter::default()).await.unwrap();
        assert_eq!(saved.indexed, "both at once".len() as u64);
    }

    #[tokio::test]
    async fn a_retry_after_the_count_fails_stores_and_counts_once() {
        let dir = tempfile::tempdir().unwrap();
        let store = ContextStore::open(dir.path(), "kbve/workspace")
            .await
            .unwrap();
        let o = origin();
        store
            .meta
            .execute("ALTER TABLE traffic RENAME TO held", ())
            .await
            .unwrap();
        assert!(store.index(&o, "cmd", "retried output").await.is_err());
        store
            .meta
            .execute("ALTER TABLE held RENAME TO traffic", ())
            .await
            .unwrap();
        store.index(&o, "cmd", "retried output").await.unwrap();
        store.index(&o, "cmd", "retried output").await.unwrap();
        let rows = store
            .text
            .query_one("SELECT COUNT(*) FROM chunks", ())
            .await
            .unwrap()
            .and_then(|r| r.as_i64(0));
        assert_eq!(rows, Some(1));
        let saved = store.savings(&Filter::default()).await.unwrap();
        assert_eq!(saved.indexed, "retried output".len() as u64);
    }

    #[tokio::test]
    async fn an_index_that_dies_before_its_chunks_commit_is_not_counted() {
        let dir = tempfile::tempdir().unwrap();
        let store = ContextStore::open(dir.path(), "kbve/workspace")
            .await
            .unwrap();
        let o = origin();
        store
            .meta
            .execute(
                "CREATE TRIGGER no_undo BEFORE DELETE ON traffic \
                 BEGIN SELECT RAISE(ABORT, 'killed'); END",
                (),
            )
            .await
            .unwrap();
        store
            .text
            .execute("ALTER TABLE chunks RENAME TO held", ())
            .await
            .unwrap();
        assert!(store.index(&o, "cmd", "output").await.is_err());
        store
            .text
            .execute("ALTER TABLE held RENAME TO chunks", ())
            .await
            .unwrap();
        store.index(&o, "cmd", "output").await.unwrap();
        let saved = store.savings(&Filter::default()).await.unwrap();
        assert_eq!(saved.indexed, "output".len() as u64);
    }

    /// A store as the version before keys left it: `outputs` as (source, output,
    /// time written), `served` as (bytes, time).
    async fn legacy_store(
        dir: &Path,
        outputs: &[(&str, &str, i64)],
        served: &[(i64, i64)],
    ) -> ContextStore {
        let stem = file_stem("kbve/workspace");
        let text = EmbedDb::open_with(
            dir.join(format!("{stem}.fts.db")),
            EmbedConfig {
                full_text: true,
                ..Default::default()
            },
        )
        .await
        .unwrap();
        text.migrate(&TEXT_MIGRATIONS[..1]).await.unwrap();
        text.fts_index("chunks", &["source", "title", "body"])
            .await
            .unwrap();
        let meta = EmbedDb::open(dir.join(format!("{stem}.db"))).await.unwrap();
        meta.migrate(&META_MIGRATIONS[..3]).await.unwrap();
        for (source, output, at) in outputs {
            for c in chunk(output) {
                text.execute(
                    "INSERT INTO chunks (session, worktree, source, title, body, at) \
                     VALUES ('s', 'w', ?1, ?2, ?3, ?4)",
                    (*source, c.title.as_str(), c.body.as_str(), *at),
                )
                .await
                .unwrap();
            }
            meta.execute(
                "INSERT INTO traffic (session, worktree, indexed, served, at) \
                 VALUES ('s', 'w', ?1, 0, ?2)",
                (output.len() as i64, *at),
            )
            .await
            .unwrap();
        }
        for (bytes, at) in served {
            meta.execute(
                "INSERT INTO traffic (session, worktree, indexed, served, at) \
                 VALUES ('s', 'w', 0, ?1, ?2)",
                (*bytes, *at),
            )
            .await
            .unwrap();
        }
        drop((text, meta));
        ContextStore::open(dir, "kbve/workspace").await.unwrap()
    }

    #[tokio::test]
    async fn chunks_stored_under_a_key_keep_it_on_upgrade() {
        let dir = tempfile::tempdir().unwrap();
        let stem = file_stem("kbve/workspace");
        let text = EmbedDb::open_with(
            dir.path().join(format!("{stem}.fts.db")),
            EmbedConfig {
                full_text: true,
                ..Default::default()
            },
        )
        .await
        .unwrap();
        text.migrate(&TEXT_MIGRATIONS[..3]).await.unwrap();
        text.execute(
            "INSERT INTO chunks (session, worktree, source, title, body, at) \
             VALUES ('s', 'w', 'cmd', '', 'keyed', 1), ('s', 'w', 'cmd', '', 'bare', 2)",
            (),
        )
        .await
        .unwrap();
        text.execute(
            "INSERT INTO outputs (session, worktree, source, digest, at) \
             VALUES ('s', 'w', 'cmd', 'd', 1)",
            (),
        )
        .await
        .unwrap();
        drop(text);
        let store = ContextStore::open(dir.path(), "kbve/workspace")
            .await
            .unwrap();
        let rows = store
            .text
            .query("SELECT body, output FROM chunks ORDER BY id", ())
            .await
            .unwrap();
        let got: Vec<_> = rows
            .rows
            .iter()
            .map(|r| {
                (
                    r.as_str(0).unwrap().to_string(),
                    r.as_str(1).map(String::from),
                )
            })
            .collect();
        assert_eq!(
            got,
            [("keyed".into(), Some("d".into())), ("bare".into(), None)]
        );
    }

    #[tokio::test]
    async fn a_retry_across_an_upgrade_is_stored_and_counted_once() {
        let dir = tempfile::tempdir().unwrap();
        let store = legacy_store(dir.path(), &[("cmd", "same text", 1)], &[(4, 2)]).await;
        let before = Savings {
            indexed: 9,
            served: 4,
        };
        assert_eq!(chunk_rows(&store).await, 1);
        assert_eq!(store.savings(&Filter::default()).await.unwrap(), before);
        for _ in 0..2 {
            let again = store.index(&origin(), "cmd", "same text").await.unwrap();
            assert_eq!(again, Indexed::default());
        }
        assert_eq!(chunk_rows(&store).await, 1);
        assert_eq!(store.savings(&Filter::default()).await.unwrap(), before);
    }

    #[tokio::test]
    async fn an_upgraded_store_keeps_outputs_never_retried() {
        let dir = tempfile::tempdir().unwrap();
        let store = legacy_store(dir.path(), &[("cmd", "alpha", 1), ("cmd", "beta", 2)], &[]).await;
        store.index(&origin(), "cmd", "alpha").await.unwrap();
        let hits = store
            .search(&origin(), "beta", &Filter::default(), 5)
            .await
            .unwrap();
        assert_eq!(hits.len(), 1);
        assert_eq!(chunk_rows(&store).await, 2);
    }

    #[tokio::test]
    async fn a_chunkless_output_retried_across_an_upgrade_is_counted_once() {
        let dir = tempfile::tempdir().unwrap();
        let store = legacy_store(
            dir.path(),
            &[("cmd", "\n\n", 1), ("cmd", "alpha", 2), ("cmd", "\n\n", 3)],
            &[],
        )
        .await;
        for _ in 0..3 {
            store.index(&origin(), "cmd", "\n\n").await.unwrap();
        }
        let saved = store.savings(&Filter::default()).await.unwrap();
        assert_eq!(saved.indexed, 2 + 5 + 2);
        store.index(&origin(), "cmd", "alpha").await.unwrap();
        let saved = store.savings(&Filter::default()).await.unwrap();
        assert_eq!(saved.indexed, 2 + 5 + 2);
    }

    #[tokio::test]
    async fn outputs_written_in_one_millisecond_are_each_recognised() {
        let dir = tempfile::tempdir().unwrap();
        let store = legacy_store(dir.path(), &[("cmd", "alpha", 1), ("cmd", "beta", 1)], &[]).await;
        for output in ["alpha", "beta", "alpha"] {
            let again = store.index(&origin(), "cmd", output).await.unwrap();
            assert_eq!(again, Indexed::default());
        }
        assert_eq!(chunk_rows(&store).await, 2);
        let saved = store.savings(&Filter::default()).await.unwrap();
        assert_eq!(saved.indexed, 9);
    }

    #[tokio::test]
    async fn a_new_output_does_not_claim_an_unrelated_count_of_its_size() {
        let dir = tempfile::tempdir().unwrap();
        let store = legacy_store(dir.path(), &[("a", "abc\n", 1), ("b", "xyz", 2)], &[]).await;
        let fresh = store.index(&origin(), "a", "abc").await.unwrap();
        assert_eq!((fresh.chunks, fresh.bytes), (1, 3));
        let again = store.index(&origin(), "b", "xyz").await.unwrap();
        assert_eq!(again, Indexed::default());
        assert_eq!(chunk_rows(&store).await, 3);
        let saved = store.savings(&Filter::default()).await.unwrap();
        assert_eq!(saved.indexed, 4 + 3 + 3);
    }

    #[tokio::test]
    async fn a_search_with_limit_zero_returns_and_charges_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let store = ContextStore::open(dir.path(), "kbve/workspace")
            .await
            .unwrap();
        let o = origin();
        store.index(&o, "cmd", "unique output").await.unwrap();
        let f = Filter::default();
        assert!(store.search(&o, "unique", &f, 0).await.unwrap().is_empty());
        assert!(
            store
                .search(&o, "nique out", &f, 0)
                .await
                .unwrap()
                .is_empty()
        );
        assert_eq!(store.savings(&f).await.unwrap().served, 0);
    }

    #[tokio::test]
    async fn a_journal_with_limit_zero_is_empty() {
        let dir = tempfile::tempdir().unwrap();
        let store = ContextStore::open(dir.path(), "kbve/workspace")
            .await
            .unwrap();
        store
            .record(&origin(), EntryKind::Prompt, "an ask")
            .await
            .unwrap();
        assert!(store.journal("s", 0).await.unwrap().is_empty());
        assert_eq!(store.journal("s", 1).await.unwrap().len(), 1);
    }

    #[tokio::test]
    async fn a_failed_index_is_not_counted_and_a_retry_stores_once() {
        let dir = tempfile::tempdir().unwrap();
        let store = ContextStore::open(dir.path(), "kbve/workspace")
            .await
            .unwrap();
        let o = Origin {
            session: "s".into(),
            worktree: "w".into(),
        };
        store
            .text
            .execute("ALTER TABLE chunks RENAME TO held", ())
            .await
            .unwrap();
        assert!(store.index(&o, "cmd", "unique output").await.is_err());
        assert_eq!(store.savings(&Filter::default()).await.unwrap().indexed, 0);

        store
            .text
            .execute("ALTER TABLE held RENAME TO chunks", ())
            .await
            .unwrap();
        store.index(&o, "cmd", "unique output").await.unwrap();
        let hits = store
            .search(&o, "unique", &Filter::default(), 10)
            .await
            .unwrap();
        assert_eq!(hits.len(), 1);
        let saved = store.savings(&Filter::default()).await.unwrap();
        assert_eq!(saved.indexed, "unique output".len() as u64);
    }
}
