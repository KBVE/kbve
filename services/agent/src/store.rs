//! The service's one file, through embeddb: the ledger's and the task store's
//! tables, each call one transaction under a lock, since embeddb keeps one connection.

use std::path::Path;
use std::sync::Arc;

use embeddb::{EmbedDb, EmbedRow, Result};
use tokio::sync::{Mutex, MutexGuard};

pub struct Store {
    db: Mutex<EmbedDb>,
}

impl Store {
    pub async fn open(path: &Path) -> Result<Arc<Self>> {
        let db = EmbedDb::open(path).await?;
        let shape: Vec<&str> = statements(crate::ledger::TABLES)
            .chain(statements(crate::tasks::TABLES))
            .collect();
        db.migrate(&shape).await?;
        Ok(Arc::new(Self { db: Mutex::new(db) }))
    }

    /// Runs `f` in one transaction, committed only when it returns Ok.
    pub async fn tx<T>(&self, f: impl AsyncFnOnce(&EmbedDb) -> Result<T>) -> Result<T> {
        let db = self.db.lock().await;
        // A request dropped mid-call leaves its transaction open on the connection.
        db.execute("ROLLBACK", ()).await.ok();
        db.execute("BEGIN IMMEDIATE", ()).await?;
        match f(&db).await {
            Ok(out) => {
                db.execute("COMMIT", ()).await?;
                Ok(out)
            }
            Err(e) => {
                db.execute("ROLLBACK", ()).await.ok();
                Err(e)
            }
        }
    }

    pub async fn read(&self) -> MutexGuard<'_, EmbedDb> {
        self.db.lock().await
    }
}

/// One migration a statement: embeddb runs each through a single execute.
fn statements(sql: &str) -> impl Iterator<Item = &str> {
    sql.split(';').map(str::trim).filter(|s| !s.is_empty())
}

pub fn int(row: &EmbedRow, i: usize) -> i64 {
    row.as_i64(i).unwrap_or_default()
}

pub fn text(row: &EmbedRow, i: usize) -> String {
    row.as_str(i).unwrap_or_default().to_string()
}

pub fn opt_text(row: &EmbedRow, i: usize) -> Option<String> {
    row.as_str(i).map(str::to_string)
}

pub fn opt_int(row: &EmbedRow, i: usize) -> Option<i64> {
    row.as_i64(i)
}

pub async fn exists(db: &EmbedDb, sql: &str, params: impl embeddb::IntoParams) -> Result<bool> {
    Ok(db
        .query_one(sql, params)
        .await?
        .is_some_and(|r| int(&r, 0) != 0))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    async fn count(store: &Store) -> i64 {
        let db = store.read().await;
        db.query_scalar_i64("SELECT count(*) FROM hold", ())
            .await
            .unwrap()
    }

    #[tokio::test]
    async fn a_failed_call_leaves_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(&dir.path().join("agent.db")).await.unwrap();
        let failed = store
            .tx(async |db| {
                db.execute("INSERT INTO hold (amount) VALUES (5)", ())
                    .await?;
                db.execute("INSERT INTO hold (amount) VALUES (0)", ()).await
            })
            .await;
        assert!(failed.is_err());
        assert_eq!(count(&store).await, 0);
    }

    #[tokio::test]
    async fn a_call_dropped_halfway_leaves_nothing_and_the_next_one_runs() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(&dir.path().join("agent.db")).await.unwrap();
        let dropped = tokio::time::timeout(
            Duration::from_millis(50),
            store.tx(async |db| {
                db.execute("INSERT INTO hold (amount) VALUES (5)", ())
                    .await?;
                std::future::pending::<Result<()>>().await
            }),
        )
        .await;
        assert!(dropped.is_err());
        store
            .tx(async |db| db.execute("INSERT INTO hold (amount) VALUES (7)", ()).await)
            .await
            .unwrap();
        assert_eq!(count(&store).await, 1);
    }

    #[tokio::test]
    async fn reopening_runs_no_migration_twice() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("agent.db");
        drop(Store::open(&path).await.unwrap());
        let store = Store::open(&path).await.unwrap();
        let db = store.read().await;
        let budgets = db.query_scalar_i64("SELECT count(*) FROM budget", ()).await;
        assert_eq!(budgets.unwrap(), 1);
    }
}
