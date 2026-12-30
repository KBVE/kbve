use crate::Result;
use std::path::{Path, PathBuf};
#[cfg(feature = "analytics")]
use std::sync::Arc;

pub struct EmbedDb {
    path: PathBuf,
    conn: turso::Connection,
    config: crate::EmbedConfig,
    #[cfg(feature = "analytics")]
    reader: Arc<crate::pool::LazyReaderPool>,
}

impl std::fmt::Debug for EmbedDb {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("EmbedDb")
            .field("path", &self.path)
            .field("config", &self.config)
            .finish()
    }
}

pub(crate) fn path_str(path: &Path) -> Result<&str> {
    path.to_str()
        .ok_or_else(|| crate::EmbedError::NonUtf8Path(path.to_path_buf()))
}

impl EmbedDb {
    pub async fn open(path: impl AsRef<Path>) -> Result<EmbedDb> {
        EmbedDb::open_with(path, crate::EmbedConfig::default()).await
    }

    pub async fn open_with(path: impl AsRef<Path>, config: crate::EmbedConfig) -> Result<EmbedDb> {
        if config.full_text && !cfg!(feature = "full-text") {
            return Err(crate::EmbedError::FullTextMissing);
        }
        let path = path.as_ref().to_path_buf();
        let db = turso::Builder::new_local(path_str(&path)?)
            .experimental_index_method(config.full_text)
            .build()
            .await?;
        let conn = db.connect()?;
        let pragma = format!("PRAGMA journal_mode={}", config.journal_mode);
        conn.execute(&pragma, ()).await.ok();
        #[cfg(feature = "analytics")]
        let reader = Arc::new(crate::pool::LazyReaderPool::new(
            config.reader_pool_size,
            config.duckdb_extension_dir.clone(),
            config.full_text,
        ));
        Ok(EmbedDb {
            path,
            conn,
            config,
            #[cfg(feature = "analytics")]
            reader,
        })
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub(crate) fn conn(&self) -> &turso::Connection {
        &self.conn
    }

    pub async fn execute(&self, sql: &str, params: impl turso::IntoParams) -> Result<u64> {
        let affected = self.conn.execute(sql, params).await?;
        Ok(affected)
    }

    pub async fn checkpoint(&self) -> Result<()> {
        for _ in 0..=self.config.checkpoint_max_retries {
            let mut rows = self
                .conn
                .query("PRAGMA wal_checkpoint(TRUNCATE)", ())
                .await?;
            let mut busy = 0_i64;
            if let Some(row) = rows.next().await? {
                busy = row.get::<i64>(0).unwrap_or(0);
            }
            while rows.next().await?.is_some() {}
            if busy == 0 {
                return Ok(());
            }
            tokio::task::yield_now().await;
        }
        Err(crate::EmbedError::CheckpointBusy)
    }

    pub async fn checkpoint_passive(&self) -> Result<()> {
        let mut rows = self
            .conn
            .query("PRAGMA wal_checkpoint(PASSIVE)", ())
            .await?;
        while rows.next().await?.is_some() {}
        Ok(())
    }
}

#[cfg(feature = "analytics")]
impl EmbedDb {
    pub async fn analytics_scalar_i64(&self, sql: &str) -> Result<i64> {
        let path = self.path.clone();
        let sql = sql.to_string();
        let reader = self.reader.clone();
        tokio::task::spawn_blocking(move || {
            let pool = reader.get()?;
            let guard = pool.checkout();
            crate::analytics::scalar_i64(&guard, &path, &sql)
        })
        .await
        .map_err(|e| crate::EmbedError::Other(e.to_string()))?
    }

    pub async fn analytics_scalar_f64(&self, sql: &str) -> Result<f64> {
        let path = self.path.clone();
        let sql = sql.to_string();
        let reader = self.reader.clone();
        tokio::task::spawn_blocking(move || {
            let pool = reader.get()?;
            let guard = pool.checkout();
            crate::analytics::scalar_f64(&guard, &path, &sql)
        })
        .await
        .map_err(|e| crate::EmbedError::Other(e.to_string()))?
    }

    pub async fn analytics_rows(&self, sql: &str) -> Result<Vec<crate::EmbedRow>> {
        let path = self.path.clone();
        let sql = sql.to_string();
        let reader = self.reader.clone();
        tokio::task::spawn_blocking(move || {
            let pool = reader.get()?;
            let guard = pool.checkout();
            crate::analytics::rows(&guard, &path, &sql)
        })
        .await
        .map_err(|e| crate::EmbedError::Other(e.to_string()))?
    }

    pub async fn analytics_query(&self, sql: &str) -> Result<crate::QueryResult> {
        let path = self.path.clone();
        let sql = sql.to_string();
        let reader = self.reader.clone();
        tokio::task::spawn_blocking(move || {
            let pool = reader.get()?;
            let guard = pool.checkout();
            crate::analytics::query(&guard, &path, &sql)
        })
        .await
        .map_err(|e| crate::EmbedError::Other(e.to_string()))?
    }

    pub async fn analytics_one(&self, sql: &str) -> Result<Option<crate::EmbedRow>> {
        Ok(self.analytics_query(sql).await?.rows.into_iter().next())
    }

    pub async fn analytics_scalar_string(&self, sql: &str) -> Result<String> {
        let path = self.path.clone();
        let sql = sql.to_string();
        let reader = self.reader.clone();
        tokio::task::spawn_blocking(move || {
            let pool = reader.get()?;
            let guard = pool.checkout();
            crate::analytics::scalar_string(&guard, &path, &sql)
        })
        .await
        .map_err(|e| crate::EmbedError::Other(e.to_string()))?
    }

    pub async fn analytics_query_as<T: crate::FromEmbedRow>(&self, sql: &str) -> Result<Vec<T>> {
        let q = self.analytics_query(sql).await?;
        let mut out = Vec::with_capacity(q.rows.len());
        for row in &q.rows {
            out.push(T::from_row(row, &q.columns)?);
        }
        Ok(out)
    }

    pub async fn analytics_for_each<F>(&self, sql: &str, mut f: F) -> Result<u64>
    where
        F: FnMut(&crate::EmbedRow) + Send + 'static,
    {
        let path = self.path.clone();
        let sql = sql.to_string();
        let reader = self.reader.clone();
        tokio::task::spawn_blocking(move || {
            let pool = reader.get()?;
            let guard = pool.checkout();
            crate::analytics::for_each(&guard, &path, &sql, &mut f)
        })
        .await
        .map_err(|e| crate::EmbedError::Other(e.to_string()))?
    }
}

impl EmbedDb {
    pub async fn execute_batch<I, P>(&self, sql: &str, params: I) -> Result<u64>
    where
        I: IntoIterator<Item = P>,
        P: turso::IntoParams,
    {
        let tx = self.begin().await?;
        let mut total = 0_u64;
        for p in params {
            total += tx.execute(sql, p).await?;
        }
        tx.commit().await?;
        Ok(total)
    }

    pub async fn begin(&self) -> Result<crate::EmbedTx<'_>> {
        let tx = self.conn.unchecked_transaction().await?;
        Ok(crate::EmbedTx::new(tx))
    }

    pub async fn close(self) -> Result<()> {
        drop(self.conn);
        Ok(())
    }

    pub(crate) async fn max_migration_version(&self) -> Result<i64> {
        let mut rows = self
            .conn
            .query(
                "SELECT COALESCE(MAX(version), -1) FROM _embeddb_migrations",
                (),
            )
            .await?;
        let mut v = -1_i64;
        if let Some(row) = rows.next().await? {
            v = row.get::<i64>(0).unwrap_or(-1);
        }
        while rows.next().await?.is_some() {}
        Ok(v)
    }

    pub async fn migrate(&self, migrations: &[&str]) -> Result<()> {
        crate::migrate::run(self, migrations).await
    }
}

#[cfg(all(test, feature = "analytics"))]
mod tests {
    use super::*;

    #[cfg(unix)]
    #[tokio::test]
    async fn open_non_utf8_path_errors() {
        use std::ffi::OsStr;
        use std::os::unix::ffi::OsStrExt;
        let dir = tempfile::tempdir().unwrap();
        let bad = dir.path().join(OsStr::from_bytes(b"bad\xFFname.db"));
        let err = EmbedDb::open(&bad).await.unwrap_err();
        assert!(matches!(err, crate::EmbedError::NonUtf8Path(_)));
    }

    #[tokio::test]
    async fn open_creates_file() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("t.db");
        let db = EmbedDb::open(&p).await.unwrap();
        assert_eq!(db.path(), p.as_path());
        assert!(p.exists());
    }

    #[tokio::test]
    async fn execute_creates_and_inserts() {
        let dir = tempfile::tempdir().unwrap();
        let db = EmbedDb::open(dir.path().join("w.db")).await.unwrap();
        db.execute("CREATE TABLE t (id INTEGER, v REAL)", ())
            .await
            .unwrap();
        db.execute("INSERT INTO t VALUES (1, 10.0)", ())
            .await
            .unwrap();
        let n = db
            .execute("INSERT INTO t VALUES (?, ?)", (2_i64, 20.0_f64))
            .await
            .unwrap();
        assert_eq!(n, 1);
    }

    #[tokio::test]
    async fn execute_bound_param_preserves_quote() {
        let dir = tempfile::tempdir().unwrap();
        let db = EmbedDb::open(dir.path().join("q.db")).await.unwrap();
        db.execute("CREATE TABLE t (name TEXT)", ()).await.unwrap();
        db.execute("INSERT INTO t VALUES (?)", ("o'brien",))
            .await
            .unwrap();
        db.checkpoint().await.unwrap();
        let n = db
            .analytics_scalar_i64("SELECT count(*) FROM t WHERE name = 'o''brien'")
            .await
            .unwrap();
        assert_eq!(n, 1);
    }

    #[tokio::test]
    async fn checkpoint_after_write_ok() {
        let dir = tempfile::tempdir().unwrap();
        let db = EmbedDb::open(dir.path().join("c.db")).await.unwrap();
        db.execute("CREATE TABLE t (id INTEGER)", ()).await.unwrap();
        db.execute("INSERT INTO t VALUES (1)", ()).await.unwrap();
        db.checkpoint().await.unwrap();
    }

    #[tokio::test]
    async fn checkpoint_reports_success_on_idle_db() {
        let dir = tempfile::tempdir().unwrap();
        let db = EmbedDb::open(dir.path().join("cp.db")).await.unwrap();
        db.execute("CREATE TABLE t (id INTEGER)", ()).await.unwrap();
        db.execute("INSERT INTO t VALUES (1)", ()).await.unwrap();
        db.checkpoint().await.unwrap();
        assert_eq!(
            db.analytics_scalar_i64("SELECT count(*) FROM t")
                .await
                .unwrap(),
            1
        );
    }

    #[tokio::test]
    async fn duckdb_reads_turso_written_file() {
        let dir = tempfile::tempdir().unwrap();
        let db = EmbedDb::open(dir.path().join("x.db")).await.unwrap();
        db.execute("CREATE TABLE t (id INTEGER, v REAL)", ())
            .await
            .unwrap();
        for i in 1..=5 {
            db.execute(&format!("INSERT INTO t VALUES ({}, {}.0)", i, i * 10), ())
                .await
                .unwrap();
        }
        db.checkpoint().await.unwrap();

        let count = db
            .analytics_scalar_i64("SELECT count(*) FROM t")
            .await
            .unwrap();
        assert_eq!(count, 5);
    }

    #[tokio::test]
    async fn analytics_handles_quoted_path() {
        let dir = tempfile::tempdir().unwrap();
        let quoted_dir = dir.path().join("o'brien");
        std::fs::create_dir_all(&quoted_dir).unwrap();
        let db = EmbedDb::open(quoted_dir.join("q.db")).await.unwrap();
        db.execute("CREATE TABLE t (id INTEGER, v REAL)", ())
            .await
            .unwrap();
        for i in 1..=3 {
            db.execute(&format!("INSERT INTO t VALUES ({}, {}.0)", i, i * 10), ())
                .await
                .unwrap();
        }
        db.checkpoint().await.unwrap();

        let count = db
            .analytics_scalar_i64("SELECT count(*) FROM t")
            .await
            .unwrap();
        assert_eq!(count, 3);
    }

    #[tokio::test]
    async fn duckdb_avg_matches() {
        let dir = tempfile::tempdir().unwrap();
        let db = EmbedDb::open(dir.path().join("a.db")).await.unwrap();
        db.execute("CREATE TABLE t (v REAL)", ()).await.unwrap();
        db.execute("INSERT INTO t VALUES (10.0), (20.0), (30.0)", ())
            .await
            .unwrap();
        db.checkpoint().await.unwrap();
        let avg = db
            .analytics_scalar_f64("SELECT avg(v) FROM t")
            .await
            .unwrap();
        assert!((avg - 20.0).abs() < 1e-9);
        db.close().await.unwrap();
    }

    #[tokio::test]
    async fn tx_commit_persists() {
        let dir = tempfile::tempdir().unwrap();
        let db = EmbedDb::open(dir.path().join("c.db")).await.unwrap();
        db.execute("CREATE TABLE t (id INTEGER)", ()).await.unwrap();
        let tx = db.begin().await.unwrap();
        tx.execute("INSERT INTO t VALUES (?)", (1_i64,))
            .await
            .unwrap();
        tx.execute("INSERT INTO t VALUES (?)", (2_i64,))
            .await
            .unwrap();
        tx.commit().await.unwrap();
        db.checkpoint().await.unwrap();
        assert_eq!(
            db.analytics_scalar_i64("SELECT count(*) FROM t")
                .await
                .unwrap(),
            2
        );
    }

    #[tokio::test]
    async fn tx_rollback_discards() {
        let dir = tempfile::tempdir().unwrap();
        let db = EmbedDb::open(dir.path().join("r.db")).await.unwrap();
        db.execute("CREATE TABLE t (id INTEGER)", ()).await.unwrap();
        let tx = db.begin().await.unwrap();
        let n = tx
            .execute("INSERT INTO t VALUES (?)", (1_i64,))
            .await
            .unwrap();
        assert_eq!(n, 1);
        tx.rollback().await.unwrap();
        db.checkpoint().await.unwrap();
        assert_eq!(
            db.analytics_scalar_i64("SELECT count(*) FROM t")
                .await
                .unwrap(),
            0
        );

        let tx2 = db.begin().await.unwrap();
        let n2 = tx2
            .execute("INSERT INTO t VALUES (?)", (2_i64,))
            .await
            .unwrap();
        assert_eq!(n2, 1);
        tx2.commit().await.unwrap();
        db.checkpoint().await.unwrap();
        assert_eq!(
            db.analytics_scalar_i64("SELECT count(*) FROM t")
                .await
                .unwrap(),
            1
        );
    }

    #[tokio::test]
    async fn analytics_rows_mixed_types() {
        let dir = tempfile::tempdir().unwrap();
        let db = EmbedDb::open(dir.path().join("rows.db")).await.unwrap();
        db.execute("CREATE TABLE t (id INTEGER, v REAL, name TEXT)", ())
            .await
            .unwrap();
        db.execute("INSERT INTO t VALUES (?, ?, ?)", (1_i64, 1.5_f64, "a"))
            .await
            .unwrap();
        db.execute("INSERT INTO t VALUES (?, ?, ?)", (2_i64, 2.5_f64, "b"))
            .await
            .unwrap();
        db.checkpoint().await.unwrap();
        let rows = db
            .analytics_rows("SELECT id, v, name FROM t ORDER BY id")
            .await
            .unwrap();
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].as_i64(0), Some(1));
        assert_eq!(rows[0].as_f64(1), Some(1.5));
        assert_eq!(rows[0].as_str(2), Some("a"));
        assert_eq!(rows[1].as_str(2), Some("b"));
    }

    #[tokio::test]
    async fn analytics_rows_handles_null() {
        let dir = tempfile::tempdir().unwrap();
        let db = EmbedDb::open(dir.path().join("null.db")).await.unwrap();
        db.execute("CREATE TABLE t (a INTEGER, b TEXT)", ())
            .await
            .unwrap();
        db.execute("INSERT INTO t VALUES (1, NULL)", ())
            .await
            .unwrap();
        db.checkpoint().await.unwrap();
        let rows = db.analytics_rows("SELECT a, b FROM t").await.unwrap();
        assert_eq!(rows[0].get(1), Some(&crate::EmbedValue::Null));
    }

    #[tokio::test]
    async fn analytics_scalar_string_reads_text() {
        let dir = tempfile::tempdir().unwrap();
        let db = EmbedDb::open(dir.path().join("s.db")).await.unwrap();
        db.execute("CREATE TABLE t (name TEXT)", ()).await.unwrap();
        db.execute("INSERT INTO t VALUES (?)", ("hello",))
            .await
            .unwrap();
        db.checkpoint().await.unwrap();
        assert_eq!(
            db.analytics_scalar_string("SELECT name FROM t")
                .await
                .unwrap(),
            "hello"
        );
    }

    #[tokio::test]
    async fn open_with_custom_config() {
        let dir = tempfile::tempdir().unwrap();
        let cfg = crate::EmbedConfig {
            journal_mode: "WAL".into(),
            duckdb_extension_dir: None,
            checkpoint_max_retries: 1,
            reader_pool_size: 2,
            full_text: false,
        };
        let db = EmbedDb::open_with(dir.path().join("cfg.db"), cfg)
            .await
            .unwrap();
        db.execute("CREATE TABLE t (id INTEGER)", ()).await.unwrap();
        db.execute("INSERT INTO t VALUES (1)", ()).await.unwrap();
        db.checkpoint().await.unwrap();
        assert_eq!(
            db.analytics_scalar_i64("SELECT count(*) FROM t")
                .await
                .unwrap(),
            1
        );
    }

    #[tokio::test]
    async fn tx_drop_without_commit_rolls_back() {
        let dir = tempfile::tempdir().unwrap();
        let db = EmbedDb::open(dir.path().join("d.db")).await.unwrap();
        db.execute("CREATE TABLE t (id INTEGER)", ()).await.unwrap();
        {
            let tx = db.begin().await.unwrap();
            tx.execute("INSERT INTO t VALUES (?)", (1_i64,))
                .await
                .unwrap();
        }
        db.checkpoint().await.unwrap();
        assert_eq!(
            db.analytics_scalar_i64("SELECT count(*) FROM t")
                .await
                .unwrap(),
            0
        );
    }

    #[tokio::test]
    async fn migrate_applies_and_is_idempotent() {
        let dir = tempfile::tempdir().unwrap();
        let db = EmbedDb::open(dir.path().join("m.db")).await.unwrap();
        let m = ["CREATE TABLE a (id INTEGER)", "CREATE TABLE b (id INTEGER)"];
        db.migrate(&m).await.unwrap();
        db.migrate(&m).await.unwrap();
        db.execute("INSERT INTO a VALUES (1)", ()).await.unwrap();
        db.execute("INSERT INTO b VALUES (1)", ()).await.unwrap();
        db.checkpoint().await.unwrap();
        assert_eq!(
            db.analytics_scalar_i64("SELECT count(*) FROM a")
                .await
                .unwrap(),
            1
        );
    }

    #[tokio::test]
    async fn migrate_appended_applies_only_new() {
        let dir = tempfile::tempdir().unwrap();
        let db = EmbedDb::open(dir.path().join("m2.db")).await.unwrap();
        db.migrate(&["CREATE TABLE a (id INTEGER)"]).await.unwrap();
        db.migrate(&["CREATE TABLE a (id INTEGER)", "CREATE TABLE c (id INTEGER)"])
            .await
            .unwrap();
        db.execute("INSERT INTO c VALUES (1)", ()).await.unwrap();
        db.checkpoint().await.unwrap();
        assert_eq!(
            db.analytics_scalar_i64("SELECT count(*) FROM c")
                .await
                .unwrap(),
            1
        );
    }

    #[tokio::test]
    async fn analytics_rows_empty_table_returns_empty_vec() {
        let dir = tempfile::tempdir().unwrap();
        let db = EmbedDb::open(dir.path().join("empty.db")).await.unwrap();
        db.execute("CREATE TABLE t (id INTEGER)", ()).await.unwrap();
        db.checkpoint().await.unwrap();
        let rows = db.analytics_rows("SELECT id FROM t").await.unwrap();
        assert_eq!(rows, Vec::<crate::EmbedRow>::new());
    }

    #[tokio::test]
    async fn analytics_scalar_string_round_trips_quote() {
        let dir = tempfile::tempdir().unwrap();
        let db = EmbedDb::open(dir.path().join("quote_string.db"))
            .await
            .unwrap();
        db.execute("CREATE TABLE t (name TEXT)", ()).await.unwrap();
        db.execute("INSERT INTO t VALUES (?)", ("o'brien",))
            .await
            .unwrap();
        db.checkpoint().await.unwrap();
        let name = db
            .analytics_scalar_string("SELECT name FROM t")
            .await
            .unwrap();
        assert_eq!(name, "o'brien");
    }

    #[tokio::test]
    async fn analytics_rows_blob_round_trips() {
        let dir = tempfile::tempdir().unwrap();
        let db = EmbedDb::open(dir.path().join("blob.db")).await.unwrap();
        db.execute("CREATE TABLE t (b BLOB)", ()).await.unwrap();
        db.execute("INSERT INTO t VALUES (X'00FF')", ())
            .await
            .unwrap();
        db.checkpoint().await.unwrap();
        let rows = db.analytics_rows("SELECT b FROM t").await.unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(
            rows[0].get(0),
            Some(&crate::EmbedValue::Blob(vec![0x00, 0xFF]))
        );
    }

    #[tokio::test]
    async fn analytics_rows_multi_row_ordering() {
        let dir = tempfile::tempdir().unwrap();
        let db = EmbedDb::open(dir.path().join("order.db")).await.unwrap();
        db.execute("CREATE TABLE t (id INTEGER, v REAL, name TEXT)", ())
            .await
            .unwrap();
        db.execute("INSERT INTO t VALUES (?, ?, ?)", (3_i64, 30.0_f64, "c"))
            .await
            .unwrap();
        db.execute("INSERT INTO t VALUES (?, ?, ?)", (1_i64, 10.0_f64, "a"))
            .await
            .unwrap();
        db.execute("INSERT INTO t VALUES (?, ?, ?)", (2_i64, 20.0_f64, "b"))
            .await
            .unwrap();
        db.checkpoint().await.unwrap();
        let rows = db
            .analytics_rows("SELECT id, v, name FROM t ORDER BY id")
            .await
            .unwrap();
        assert_eq!(
            rows,
            vec![
                crate::EmbedRow(vec![
                    crate::EmbedValue::Int(1),
                    crate::EmbedValue::Float(10.0),
                    crate::EmbedValue::Text("a".into()),
                ]),
                crate::EmbedRow(vec![
                    crate::EmbedValue::Int(2),
                    crate::EmbedValue::Float(20.0),
                    crate::EmbedValue::Text("b".into()),
                ]),
                crate::EmbedRow(vec![
                    crate::EmbedValue::Int(3),
                    crate::EmbedValue::Float(30.0),
                    crate::EmbedValue::Text("c".into()),
                ]),
            ]
        );
    }

    #[tokio::test]
    async fn analytics_rows_large_int_in_range() {
        let dir = tempfile::tempdir().unwrap();
        let db = EmbedDb::open(dir.path().join("bigint.db")).await.unwrap();
        db.execute("CREATE TABLE t (v INTEGER)", ()).await.unwrap();
        db.execute("INSERT INTO t VALUES (?)", (i64::MAX,))
            .await
            .unwrap();
        db.checkpoint().await.unwrap();
        let rows = db.analytics_rows("SELECT v FROM t").await.unwrap();
        assert_eq!(rows[0].get(0), Some(&crate::EmbedValue::Int(i64::MAX)));
    }

    #[tokio::test]
    async fn analytics_rows_maps_bool_and_types() {
        let dir = tempfile::tempdir().unwrap();
        let db = EmbedDb::open(dir.path().join("v.db")).await.unwrap();
        db.execute("CREATE TABLE t (b INTEGER)", ()).await.unwrap();
        db.execute("INSERT INTO t VALUES (1)", ()).await.unwrap();
        db.checkpoint().await.unwrap();
        let rows = db
            .analytics_rows("SELECT CAST(b AS BOOLEAN) FROM t")
            .await
            .unwrap();
        assert_eq!(rows[0].as_bool(0), Some(true));
    }

    #[tokio::test]
    async fn analytics_rows_maps_ubigint_over_i64() {
        let dir = tempfile::tempdir().unwrap();
        let db = EmbedDb::open(dir.path().join("u.db")).await.unwrap();
        db.execute("CREATE TABLE t (x INTEGER)", ()).await.unwrap();
        db.execute("INSERT INTO t VALUES (1)", ()).await.unwrap();
        db.checkpoint().await.unwrap();
        let rows = db
            .analytics_rows("SELECT 18446744073709551615::UBIGINT FROM t")
            .await
            .unwrap();
        assert_eq!(rows[0].as_i128(0), Some(18446744073709551615_i128));
    }

    #[tokio::test]
    async fn analytics_rows_maps_timestamp_and_date() {
        let dir = tempfile::tempdir().unwrap();
        let db = EmbedDb::open(dir.path().join("ts.db")).await.unwrap();
        db.execute("CREATE TABLE t (x INTEGER)", ()).await.unwrap();
        db.execute("INSERT INTO t VALUES (1)", ()).await.unwrap();
        db.checkpoint().await.unwrap();
        let rows = db.analytics_rows("SELECT TIMESTAMP '2021-01-01 00:00:00' AT TIME ZONE 'UTC', DATE '2021-01-01' FROM t").await.unwrap();
        assert!(matches!(
            rows[0].get(0),
            Some(crate::EmbedValue::Timestamp(_))
        ));
        assert!(matches!(rows[0].get(1), Some(crate::EmbedValue::Date(_))));
        assert_eq!(rows[0].as_timestamp(0), Some(1_609_459_200_000_000));
        assert_eq!(rows[0].as_date(1), Some(18628));
    }

    #[tokio::test]
    async fn analytics_query_columns_and_get() {
        let dir = tempfile::tempdir().unwrap();
        let db = EmbedDb::open(dir.path().join("q.db")).await.unwrap();
        db.execute("CREATE TABLE t (id INTEGER, name TEXT)", ())
            .await
            .unwrap();
        db.execute("INSERT INTO t VALUES (1, 'a')", ())
            .await
            .unwrap();
        db.checkpoint().await.unwrap();
        let q = db.analytics_query("SELECT id, name FROM t").await.unwrap();
        assert_eq!(q.columns, vec!["id".to_string(), "name".to_string()]);
        assert_eq!(q.column_index("name"), Some(1));
        assert_eq!(q.get(0, "name"), Some(&crate::EmbedValue::Text("a".into())));
        assert_eq!(q.get(0, "missing"), None);
        assert_eq!(q.len(), 1);
    }

    #[tokio::test]
    async fn analytics_one_first_or_none() {
        let dir = tempfile::tempdir().unwrap();
        let db = EmbedDb::open(dir.path().join("o.db")).await.unwrap();
        db.execute("CREATE TABLE t (id INTEGER)", ()).await.unwrap();
        db.checkpoint().await.unwrap();
        assert!(
            db.analytics_one("SELECT id FROM t")
                .await
                .unwrap()
                .is_none()
        );
        db.execute("INSERT INTO t VALUES (5)", ()).await.unwrap();
        db.checkpoint().await.unwrap();
        assert_eq!(
            db.analytics_one("SELECT id FROM t")
                .await
                .unwrap()
                .unwrap()
                .as_i64(0),
            Some(5)
        );
    }

    #[tokio::test]
    async fn analytics_query_as_maps_struct() {
        #[derive(Debug, PartialEq)]
        struct Rowt {
            id: i64,
            name: String,
        }
        impl crate::FromEmbedRow for Rowt {
            fn from_row(row: &crate::EmbedRow, cols: &[String]) -> crate::Result<Self> {
                let ci = |n: &str| {
                    cols.iter()
                        .position(|c| c == n)
                        .ok_or_else(|| crate::EmbedError::Other(format!("missing col {n}")))
                };
                let id = row
                    .as_i64(ci("id")?)
                    .ok_or_else(|| crate::EmbedError::Other("id".into()))?;
                let name = row
                    .as_str(ci("name")?)
                    .ok_or_else(|| crate::EmbedError::Other("name".into()))?
                    .to_string();
                Ok(Rowt { id, name })
            }
        }
        let dir = tempfile::tempdir().unwrap();
        let db = EmbedDb::open(dir.path().join("as.db")).await.unwrap();
        db.execute("CREATE TABLE t (id INTEGER, name TEXT)", ())
            .await
            .unwrap();
        db.execute("INSERT INTO t VALUES (1, 'a'), (2, 'b')", ())
            .await
            .unwrap();
        db.checkpoint().await.unwrap();
        let got: Vec<Rowt> = db
            .analytics_query_as("SELECT id, name FROM t ORDER BY id")
            .await
            .unwrap();
        assert_eq!(
            got,
            vec![
                Rowt {
                    id: 1,
                    name: "a".into()
                },
                Rowt {
                    id: 2,
                    name: "b".into()
                }
            ]
        );
    }

    #[tokio::test]
    async fn migrate_failure_rolls_back_that_migration() {
        let dir = tempfile::tempdir().unwrap();
        let db = EmbedDb::open(dir.path().join("m3.db")).await.unwrap();
        let err = db
            .migrate(&["CREATE TABLE a (id INTEGER)", "NOT VALID SQL"])
            .await;
        assert!(err.is_err());
        db.migrate(&["CREATE TABLE a (id INTEGER)"]).await.unwrap();
        db.execute("INSERT INTO a VALUES (1)", ()).await.unwrap();
        db.checkpoint().await.unwrap();
        assert_eq!(
            db.analytics_scalar_i64("SELECT count(*) FROM a")
                .await
                .unwrap(),
            1
        );
    }

    #[tokio::test]
    async fn analytics_query_empty_table_has_columns_no_rows() {
        let dir = tempfile::tempdir().unwrap();
        let db = EmbedDb::open(dir.path().join("empty_q.db")).await.unwrap();
        db.execute("CREATE TABLE t (id INTEGER, name TEXT)", ())
            .await
            .unwrap();
        db.checkpoint().await.unwrap();
        let q = db.analytics_query("SELECT id, name FROM t").await.unwrap();
        assert_eq!(q.columns, vec!["id".to_string(), "name".to_string()]);
        assert!(q.rows.is_empty());
        assert_eq!(q.len(), 0);
    }

    #[tokio::test]
    async fn analytics_query_as_empty_returns_empty_vec() {
        struct Rowt;
        impl crate::FromEmbedRow for Rowt {
            fn from_row(_row: &crate::EmbedRow, _cols: &[String]) -> crate::Result<Self> {
                Ok(Rowt)
            }
        }
        let dir = tempfile::tempdir().unwrap();
        let db = EmbedDb::open(dir.path().join("empty_as.db")).await.unwrap();
        db.execute("CREATE TABLE t (id INTEGER)", ()).await.unwrap();
        db.checkpoint().await.unwrap();
        let got: Vec<Rowt> = db.analytics_query_as("SELECT id FROM t").await.unwrap();
        assert_eq!(got.len(), 0);
    }

    #[tokio::test]
    async fn analytics_rows_decimal_maps_to_text() {
        let dir = tempfile::tempdir().unwrap();
        let db = EmbedDb::open(dir.path().join("decimal.db")).await.unwrap();
        db.execute("CREATE TABLE t (id INTEGER)", ()).await.unwrap();
        db.execute("INSERT INTO t VALUES (1)", ()).await.unwrap();
        db.checkpoint().await.unwrap();
        let rows = db
            .analytics_rows("SELECT CAST(1.5 AS DECIMAL(4,2)) FROM t")
            .await
            .unwrap();
        assert_eq!(
            rows[0].get(0),
            Some(&crate::EmbedValue::Text("1.50".to_string()))
        );
    }

    #[tokio::test]
    async fn analytics_rows_unmapped_type_errors_with_cast_hint() {
        let dir = tempfile::tempdir().unwrap();
        let db = EmbedDb::open(dir.path().join("interval.db")).await.unwrap();
        db.execute("CREATE TABLE t (id INTEGER)", ()).await.unwrap();
        db.execute("INSERT INTO t VALUES (1)", ()).await.unwrap();
        db.checkpoint().await.unwrap();
        let err = db
            .analytics_rows("SELECT INTERVAL '1' DAY FROM t")
            .await
            .unwrap_err();
        let msg = format!("{err}");
        assert!(
            msg.contains("cast to VARCHAR"),
            "unexpected error message: {msg}"
        );
    }

    #[tokio::test]
    async fn analytics_query_sequential_reads_reflect_checkpoints() {
        let dir = tempfile::tempdir().unwrap();
        let db = EmbedDb::open(dir.path().join("seq.db")).await.unwrap();
        db.execute("CREATE TABLE t (id INTEGER)", ()).await.unwrap();
        db.execute("INSERT INTO t VALUES (1)", ()).await.unwrap();
        db.checkpoint().await.unwrap();
        let q1 = db.analytics_query("SELECT id FROM t").await.unwrap();
        assert_eq!(q1.len(), 1);

        db.execute("INSERT INTO t VALUES (2)", ()).await.unwrap();
        db.execute("INSERT INTO t VALUES (3)", ()).await.unwrap();
        db.checkpoint().await.unwrap();
        let q2 = db.analytics_query("SELECT id FROM t").await.unwrap();
        assert_eq!(q2.len(), 3);
    }

    #[tokio::test]
    async fn reused_reader_sees_fresh_data() {
        let dir = tempfile::tempdir().unwrap();
        let db = EmbedDb::open(dir.path().join("fresh.db")).await.unwrap();
        db.execute("CREATE TABLE t (id INTEGER)", ()).await.unwrap();
        db.execute("INSERT INTO t VALUES (1)", ()).await.unwrap();
        db.checkpoint().await.unwrap();
        assert_eq!(
            db.analytics_scalar_i64("SELECT count(*) FROM t")
                .await
                .unwrap(),
            1
        );
        db.execute("INSERT INTO t VALUES (2)", ()).await.unwrap();
        db.execute("INSERT INTO t VALUES (3)", ()).await.unwrap();
        db.checkpoint().await.unwrap();
        assert_eq!(
            db.analytics_scalar_i64("SELECT count(*) FROM t")
                .await
                .unwrap(),
            3
        );
    }

    #[tokio::test]
    async fn pool_concurrent_reads_all_correct() {
        let dir = tempfile::tempdir().unwrap();
        let db = std::sync::Arc::new(EmbedDb::open(dir.path().join("pool.db")).await.unwrap());
        db.execute("CREATE TABLE t (id INTEGER)", ()).await.unwrap();
        for i in 1..=10 {
            db.execute(&format!("INSERT INTO t VALUES ({i})"), ())
                .await
                .unwrap();
        }
        db.checkpoint().await.unwrap();
        let mut handles = Vec::new();
        for _ in 0..12 {
            let db = db.clone();
            handles.push(tokio::spawn(async move {
                db.analytics_scalar_i64("SELECT count(*) FROM t")
                    .await
                    .unwrap()
            }));
        }
        for h in handles {
            assert_eq!(h.await.unwrap(), 10);
        }
    }

    #[tokio::test]
    async fn pool_exhaustion_recovers() {
        let dir = tempfile::tempdir().unwrap();
        let cfg = crate::EmbedConfig {
            reader_pool_size: 2,
            ..Default::default()
        };
        let db = std::sync::Arc::new(
            EmbedDb::open_with(dir.path().join("ex.db"), cfg)
                .await
                .unwrap(),
        );
        db.execute("CREATE TABLE t (id INTEGER)", ()).await.unwrap();
        db.execute("INSERT INTO t VALUES (1)", ()).await.unwrap();
        db.checkpoint().await.unwrap();
        let mut handles = Vec::new();
        for _ in 0..6 {
            let db = db.clone();
            handles.push(tokio::spawn(async move {
                db.analytics_scalar_i64("SELECT count(*) FROM t")
                    .await
                    .unwrap()
            }));
        }
        for h in handles {
            assert_eq!(h.await.unwrap(), 1);
        }
    }

    #[tokio::test]
    async fn pool_cross_connection_freshness() {
        let dir = tempfile::tempdir().unwrap();
        let cfg = crate::EmbedConfig {
            reader_pool_size: 3,
            ..Default::default()
        };
        let db = EmbedDb::open_with(dir.path().join("cf.db"), cfg)
            .await
            .unwrap();
        db.execute("CREATE TABLE t (id INTEGER)", ()).await.unwrap();
        db.execute("INSERT INTO t VALUES (1)", ()).await.unwrap();
        db.checkpoint().await.unwrap();
        for _ in 0..5 {
            assert_eq!(
                db.analytics_scalar_i64("SELECT count(*) FROM t")
                    .await
                    .unwrap(),
                1
            );
        }
        db.execute("INSERT INTO t VALUES (2)", ()).await.unwrap();
        db.execute("INSERT INTO t VALUES (3)", ()).await.unwrap();
        db.checkpoint().await.unwrap();
        for _ in 0..5 {
            assert_eq!(
                db.analytics_scalar_i64("SELECT count(*) FROM t")
                    .await
                    .unwrap(),
                3
            );
        }
    }

    #[tokio::test]
    async fn for_each_visits_all_rows() {
        let dir = tempfile::tempdir().unwrap();
        let db = EmbedDb::open(dir.path().join("fe.db")).await.unwrap();
        db.execute("CREATE TABLE t (v INTEGER)", ()).await.unwrap();
        db.execute("INSERT INTO t VALUES (1), (2), (3), (4)", ())
            .await
            .unwrap();
        db.checkpoint().await.unwrap();
        let sum = std::sync::Arc::new(std::sync::atomic::AtomicI64::new(0));
        let s2 = sum.clone();
        let n = db
            .analytics_for_each("SELECT v FROM t ORDER BY v", move |row| {
                s2.fetch_add(row.as_i64(0).unwrap(), std::sync::atomic::Ordering::SeqCst);
            })
            .await
            .unwrap();
        assert_eq!(n, 4);
        assert_eq!(sum.load(std::sync::atomic::Ordering::SeqCst), 10);
    }

    #[tokio::test]
    async fn for_each_empty_calls_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let db = EmbedDb::open(dir.path().join("fee.db")).await.unwrap();
        db.execute("CREATE TABLE t (v INTEGER)", ()).await.unwrap();
        db.checkpoint().await.unwrap();
        let calls = std::sync::Arc::new(std::sync::atomic::AtomicU64::new(0));
        let c2 = calls.clone();
        let n = db
            .analytics_for_each("SELECT v FROM t", move |_| {
                c2.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            })
            .await
            .unwrap();
        assert_eq!(n, 0);
        assert_eq!(calls.load(std::sync::atomic::Ordering::SeqCst), 0);
    }

    #[tokio::test]
    async fn execute_batch_inserts_all() {
        let dir = tempfile::tempdir().unwrap();
        let db = EmbedDb::open(dir.path().join("eb.db")).await.unwrap();
        db.execute("CREATE TABLE t (id INTEGER)", ()).await.unwrap();
        let params: Vec<(i64,)> = (1..=5).map(|i| (i,)).collect();
        let n = db
            .execute_batch("INSERT INTO t VALUES (?)", params)
            .await
            .unwrap();
        assert_eq!(n, 5);
        db.checkpoint().await.unwrap();
        assert_eq!(
            db.analytics_scalar_i64("SELECT count(*) FROM t")
                .await
                .unwrap(),
            5
        );
    }

    #[tokio::test]
    async fn execute_batch_rolls_back_atomically() {
        let dir = tempfile::tempdir().unwrap();
        let db = EmbedDb::open(dir.path().join("ebr.db")).await.unwrap();
        db.execute("CREATE TABLE t (id INTEGER PRIMARY KEY)", ())
            .await
            .unwrap();
        let params: Vec<(i64,)> = vec![(1,), (2,), (2,), (3,)];
        let res = db.execute_batch("INSERT INTO t VALUES (?)", params).await;
        assert!(res.is_err());
        db.checkpoint().await.unwrap();
        assert_eq!(
            db.analytics_scalar_i64("SELECT count(*) FROM t")
                .await
                .unwrap(),
            0
        );
    }

    #[tokio::test]
    async fn checkpoint_passive_makes_writes_visible() {
        let dir = tempfile::tempdir().unwrap();
        let db = EmbedDb::open(dir.path().join("cpp.db")).await.unwrap();
        db.execute("CREATE TABLE t (id INTEGER)", ()).await.unwrap();
        db.execute("INSERT INTO t VALUES (1), (2)", ())
            .await
            .unwrap();
        db.checkpoint_passive().await.unwrap();
        assert_eq!(
            db.analytics_scalar_i64("SELECT count(*) FROM t")
                .await
                .unwrap(),
            2
        );
    }

    #[tokio::test]
    async fn wal_visibility_uncheckpointed_is_consistent() {
        let dir = tempfile::tempdir().unwrap();
        let db = EmbedDb::open(dir.path().join("wal.db")).await.unwrap();
        db.execute("CREATE TABLE t (id INTEGER)", ()).await.unwrap();
        db.execute("INSERT INTO t VALUES (1), (2), (3)", ())
            .await
            .unwrap();
        db.checkpoint().await.unwrap();
        db.execute("INSERT INTO t VALUES (4), (5)", ())
            .await
            .unwrap();
        let seen = db
            .analytics_scalar_i64("SELECT count(*) FROM t")
            .await
            .unwrap();
        assert!(
            seen == 3 || seen == 5,
            "expected consistent snapshot (3 or 5), got {seen}"
        );
    }

    #[tokio::test]
    async fn uncheckpointed_writes_are_visible_to_reads() {
        let dir = tempfile::tempdir().unwrap();
        let db = EmbedDb::open(dir.path().join("walvis.db")).await.unwrap();
        db.execute("CREATE TABLE t (id INTEGER)", ()).await.unwrap();
        db.execute("INSERT INTO t VALUES (1), (2), (3)", ())
            .await
            .unwrap();
        db.checkpoint().await.unwrap();
        db.execute("INSERT INTO t VALUES (4), (5)", ())
            .await
            .unwrap();
        let seen = db
            .analytics_scalar_i64("SELECT count(*) FROM t")
            .await
            .unwrap();
        assert_eq!(
            seen, 5,
            "DuckDB must reflect committed-but-uncheckpointed writes (v5 freshness contract)"
        );
    }

    #[tokio::test]
    async fn concurrent_writer_reader_never_torn() {
        let dir = tempfile::tempdir().unwrap();
        let db = std::sync::Arc::new(EmbedDb::open(dir.path().join("conc.db")).await.unwrap());
        db.execute("CREATE TABLE t (id INTEGER)", ()).await.unwrap();
        db.checkpoint().await.unwrap();
        let writer = {
            let db = db.clone();
            tokio::spawn(async move {
                for i in 0..50_i64 {
                    db.execute("INSERT INTO t VALUES (?)", (i,)).await.unwrap();
                    if i % 10 == 0 {
                        db.checkpoint_passive().await.unwrap();
                    }
                }
                db.checkpoint().await.unwrap();
            })
        };
        let reader = {
            let db = db.clone();
            tokio::spawn(async move {
                let mut last = 0_i64;
                for _ in 0..20 {
                    let n = db
                        .analytics_scalar_i64("SELECT count(*) FROM t")
                        .await
                        .unwrap();
                    assert!(n >= last, "count went backwards: {last} -> {n}");
                    assert!((0..=50).contains(&n), "count out of range: {n}");
                    last = n;
                    tokio::task::yield_now().await;
                }
            })
        };
        writer.await.unwrap();
        reader.await.unwrap();
        assert_eq!(
            db.analytics_scalar_i64("SELECT count(*) FROM t")
                .await
                .unwrap(),
            50
        );
    }

    #[tokio::test]
    async fn derive_from_embed_row_round_trips() {
        #[derive(Debug, PartialEq, crate::FromEmbedRow)]
        struct Rec {
            id: i64,
            name: String,
            note: Option<String>,
        }
        let dir = tempfile::tempdir().unwrap();
        let db = EmbedDb::open(dir.path().join("derive.db")).await.unwrap();
        db.execute("CREATE TABLE t (id INTEGER, name TEXT, note TEXT)", ())
            .await
            .unwrap();
        db.execute("INSERT INTO t VALUES (1, 'a', NULL), (2, 'b', 'hi')", ())
            .await
            .unwrap();
        db.checkpoint().await.unwrap();
        let got: Vec<Rec> = db
            .analytics_query_as("SELECT id, name, note FROM t ORDER BY id")
            .await
            .unwrap();
        assert_eq!(
            got,
            vec![
                Rec {
                    id: 1,
                    name: "a".into(),
                    note: None
                },
                Rec {
                    id: 2,
                    name: "b".into(),
                    note: Some("hi".into())
                },
            ]
        );
    }

    #[tokio::test]
    async fn derive_missing_column_errors() {
        // The fields are here so the derive generates a read for a column the
        // table does not have, which is what this test asserts fails. Nothing
        // reads them, and that is the point.
        #[derive(Debug, crate::FromEmbedRow)]
        #[expect(dead_code, reason = "the derive consumes these, the test does not")]
        struct Rec {
            id: i64,
            missing: i64,
        }
        let dir = tempfile::tempdir().unwrap();
        let db = EmbedDb::open(dir.path().join("derive_err.db"))
            .await
            .unwrap();
        db.execute("CREATE TABLE t (id INTEGER)", ()).await.unwrap();
        db.execute("INSERT INTO t VALUES (1)", ()).await.unwrap();
        db.checkpoint().await.unwrap();
        let res: Result<Vec<Rec>> = db.analytics_query_as("SELECT id FROM t").await;
        assert!(res.is_err());
        assert!(format!("{}", res.unwrap_err()).contains("missing"));
    }

    #[tokio::test]
    async fn reader_builds_lazily_on_first_analytics() {
        let dir = tempfile::tempdir().unwrap();
        let bogus = dir.path().join("not-a-real-extension-dir-file");
        std::fs::write(&bogus, b"x").unwrap();
        let cfg = crate::EmbedConfig {
            duckdb_extension_dir: Some(bogus),
            ..Default::default()
        };
        let db = EmbedDb::open_with(dir.path().join("lazy.db"), cfg)
            .await
            .unwrap();
        db.execute("CREATE TABLE t (id INTEGER)", ()).await.unwrap();
        db.execute("INSERT INTO t VALUES (1)", ()).await.unwrap();
        db.checkpoint().await.unwrap();
        let res = db.analytics_scalar_i64("SELECT count(*) FROM t").await;
        assert!(
            res.is_err(),
            "expected lazy reader build to fail on bogus extension dir"
        );
    }

    #[tokio::test]
    async fn lazy_reader_reused_across_calls() {
        let dir = tempfile::tempdir().unwrap();
        let db = EmbedDb::open(dir.path().join("reuse.db")).await.unwrap();
        db.execute("CREATE TABLE t (id INTEGER)", ()).await.unwrap();
        db.execute("INSERT INTO t VALUES (1), (2)", ())
            .await
            .unwrap();
        db.checkpoint().await.unwrap();
        assert_eq!(
            db.analytics_scalar_i64("SELECT count(*) FROM t")
                .await
                .unwrap(),
            2
        );
        assert_eq!(
            db.analytics_scalar_i64("SELECT count(*) FROM t")
                .await
                .unwrap(),
            2
        );
    }
}

#[cfg(test)]
mod core_tests {
    use super::*;

    #[cfg(not(feature = "full-text"))]
    #[tokio::test]
    async fn missing_full_text_feature_leaves_no_database() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("missing-feature.db");
        let config = crate::EmbedConfig {
            full_text: true,
            ..Default::default()
        };
        let result = EmbedDb::open_with(&file, config).await;
        assert!(matches!(result, Err(crate::EmbedError::FullTextMissing)));
        assert!(!file.try_exists().unwrap());
    }

    async fn open(name: &str) -> (tempfile::TempDir, EmbedDb) {
        let dir = tempfile::tempdir().unwrap();
        let db = EmbedDb::open(dir.path().join(name)).await.unwrap();
        db.execute("CREATE TABLE t (id INTEGER)", ()).await.unwrap();
        (dir, db)
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn open_non_utf8_path_errors() {
        use std::ffi::OsStr;
        use std::os::unix::ffi::OsStrExt;
        let dir = tempfile::tempdir().unwrap();
        let bad = dir.path().join(OsStr::from_bytes(b"bad\xFFname.db"));
        let err = EmbedDb::open(&bad).await.unwrap_err();
        assert!(matches!(err, crate::EmbedError::NonUtf8Path(_)));
    }

    #[tokio::test]
    async fn open_creates_file() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("core_open.db");
        let db = EmbedDb::open(&p).await.unwrap();
        assert_eq!(db.path(), p.as_path());
        assert!(p.exists());
    }

    #[tokio::test]
    async fn execute_and_read_back() {
        let (_d, db) = open("core_exec.db").await;
        assert_eq!(
            db.execute("INSERT INTO t VALUES (?)", (1_i64,))
                .await
                .unwrap(),
            1
        );
        assert_eq!(
            db.query_scalar_i64("SELECT count(*) FROM t", ())
                .await
                .unwrap(),
            1
        );
    }

    #[tokio::test]
    async fn execute_batch_inserts_all() {
        let (_d, db) = open("core_batch.db").await;
        let n = db
            .execute_batch(
                "INSERT INTO t VALUES (?)",
                vec![(1_i64,), (2_i64,), (3_i64,)],
            )
            .await
            .unwrap();
        assert_eq!(n, 3);
        assert_eq!(
            db.query_scalar_i64("SELECT count(*) FROM t", ())
                .await
                .unwrap(),
            3
        );
    }

    #[tokio::test]
    async fn tx_commit_persists_and_rollback_discards() {
        let (_d, db) = open("core_tx.db").await;
        let tx = db.begin().await.unwrap();
        tx.execute("INSERT INTO t VALUES (?)", (1_i64,))
            .await
            .unwrap();
        tx.commit().await.unwrap();
        assert_eq!(
            db.query_scalar_i64("SELECT count(*) FROM t", ())
                .await
                .unwrap(),
            1
        );

        let tx2 = db.begin().await.unwrap();
        tx2.execute("INSERT INTO t VALUES (?)", (2_i64,))
            .await
            .unwrap();
        tx2.rollback().await.unwrap();
        assert_eq!(
            db.query_scalar_i64("SELECT count(*) FROM t", ())
                .await
                .unwrap(),
            1
        );
    }

    #[tokio::test]
    async fn checkpoint_variants_succeed() {
        let (_d, db) = open("core_cp.db").await;
        db.execute("INSERT INTO t VALUES (1)", ()).await.unwrap();
        db.checkpoint().await.unwrap();
        db.checkpoint_passive().await.unwrap();
    }

    #[tokio::test]
    async fn migrate_applies_and_is_idempotent() {
        let dir = tempfile::tempdir().unwrap();
        let db = EmbedDb::open(dir.path().join("core_mig.db")).await.unwrap();
        let m = ["CREATE TABLE a (id INTEGER)", "CREATE TABLE b (id INTEGER)"];
        db.migrate(&m).await.unwrap();
        db.migrate(&m).await.unwrap();
        assert_eq!(db.max_migration_version().await.unwrap(), 1);
        db.execute("INSERT INTO a VALUES (1)", ()).await.unwrap();
        assert_eq!(
            db.query_scalar_i64("SELECT count(*) FROM a", ())
                .await
                .unwrap(),
            1
        );
    }

    #[tokio::test]
    async fn open_with_custom_config() {
        let dir = tempfile::tempdir().unwrap();
        let cfg = crate::EmbedConfig {
            checkpoint_max_retries: 1,
            ..Default::default()
        };
        let db = EmbedDb::open_with(dir.path().join("core_cfg.db"), cfg)
            .await
            .unwrap();
        db.execute("CREATE TABLE t (id INTEGER)", ()).await.unwrap();
        db.execute("INSERT INTO t VALUES (1)", ()).await.unwrap();
        db.checkpoint().await.unwrap();
        assert_eq!(
            db.query_scalar_i64("SELECT count(*) FROM t", ())
                .await
                .unwrap(),
            1
        );
    }

    #[tokio::test]
    async fn debug_omits_connection_internals() {
        let (_d, db) = open("core_dbg.db").await;
        let s = format!("{db:?}");
        assert!(s.contains("EmbedDb"));
        assert!(s.contains("path"));
    }

    #[tokio::test]
    async fn close_consumes_db() {
        let (_d, db) = open("core_close.db").await;
        db.close().await.unwrap();
    }
}
