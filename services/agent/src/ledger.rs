//! Spend in micro-USD: a task's hold is reserved before it runs and settled at
//! its cost after.

use std::sync::Arc;

use embeddb::{EmbedError, Result};
use serde::Serialize;

use crate::store::{Store, int};

pub const TABLES: &str = "
CREATE TABLE budget (
    id    INTEGER PRIMARY KEY CHECK (id = 1),
    cap   INTEGER NOT NULL CHECK (cap >= 0),
    spent INTEGER NOT NULL CHECK (spent >= 0),
    held  INTEGER NOT NULL CHECK (held >= 0)
);
INSERT INTO budget (id, cap, spent, held) VALUES (1, 0, 0, 0);
CREATE TABLE hold (
    id     INTEGER PRIMARY KEY,
    amount INTEGER NOT NULL CHECK (amount > 0)
);
";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct Spend {
    pub cap: i64,
    pub spent: i64,
    pub held: i64,
}

pub struct Ledger {
    store: Arc<Store>,
}

impl Ledger {
    pub async fn new(store: Arc<Store>, cap: u64) -> Result<Self> {
        let cap = sql(cap)?;
        store
            .tx(async |db| db.execute("UPDATE budget SET cap = ?1", (cap,)).await)
            .await?;
        Ok(Self { store })
    }

    /// The hold's id, or `None` when it would take spend and holds past the cap.
    #[cfg_attr(not(test), expect(dead_code, reason = "the task API is the caller"))]
    pub async fn reserve(&self, amount: u64) -> Result<Option<i64>> {
        let amount = sql(amount)?;
        self.store
            .tx(async |db| {
                let won = db
                    .execute(
                        "UPDATE budget SET held = held + ?1 WHERE spent + held + ?1 <= cap",
                        (amount,),
                    )
                    .await?;
                if won == 0 {
                    return Ok(None);
                }
                let row = db
                    .query_one(
                        "INSERT INTO hold (amount) VALUES (?1) RETURNING id",
                        (amount,),
                    )
                    .await?;
                Ok(row.map(|r| int(&r, 0)))
            })
            .await
    }

    /// Frees the hold and charges `cost`; false for a hold already closed.
    #[cfg_attr(not(test), expect(dead_code, reason = "the task API is the caller"))]
    pub async fn settle(&self, hold: i64, cost: u64) -> Result<bool> {
        let cost = sql(cost)?;
        self.store
            .tx(async |db| {
                let Some(row) = db
                    .query_one("DELETE FROM hold WHERE id = ?1 RETURNING amount", (hold,))
                    .await?
                else {
                    return Ok(false);
                };
                db.execute(
                    "UPDATE budget SET held = held - ?1, spent = spent + ?2",
                    (int(&row, 0), cost),
                )
                .await?;
                Ok(true)
            })
            .await
    }

    #[cfg_attr(not(test), expect(dead_code, reason = "the task API is the caller"))]
    pub async fn release(&self, hold: i64) -> Result<bool> {
        self.settle(hold, 0).await
    }

    pub async fn spend(&self) -> Result<Spend> {
        let db = self.store.read().await;
        let row = db
            .query_one("SELECT cap, spent, held FROM budget", ())
            .await?
            .ok_or_else(|| EmbedError::Other("the budget row is missing".into()))?;
        Ok(Spend {
            cap: int(&row, 0),
            spent: int(&row, 1),
            held: int(&row, 2),
        })
    }
}

fn sql(n: u64) -> Result<i64> {
    i64::try_from(n).map_err(|_| EmbedError::Other(format!("{n} does not fit a column")))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    const CAP: u64 = 8_000_000;

    async fn ledger(path: &Path, cap: u64) -> Ledger {
        Ledger::new(Store::open(path).await.unwrap(), cap)
            .await
            .unwrap()
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn concurrent_reserves_past_the_cap_cannot_all_win() {
        let dir = tempfile::tempdir().unwrap();
        let ledger = Arc::new(ledger(&dir.path().join("agent.db"), CAP).await);

        let tries: Vec<_> = (0..16)
            .map(|_| {
                let ledger = ledger.clone();
                tokio::spawn(async move { ledger.reserve(CAP / 8).await.unwrap() })
            })
            .collect();
        let mut won = 0;
        for t in tries {
            won += t.await.unwrap().is_some() as usize;
        }

        assert_eq!(won, 8);
        let spend = ledger.spend().await.unwrap();
        assert_eq!(spend.held, CAP as i64);
        assert!(spend.spent + spend.held <= spend.cap);
    }

    #[tokio::test]
    async fn settle_charges_the_cost_and_frees_the_rest() {
        let dir = tempfile::tempdir().unwrap();
        let ledger = ledger(&dir.path().join("agent.db"), CAP).await;

        let hold = ledger.reserve(CAP).await.unwrap().unwrap();
        assert_eq!(ledger.reserve(1).await.unwrap(), None);

        assert!(ledger.settle(hold, 3_000_000).await.unwrap());
        assert!(!ledger.settle(hold, 3_000_000).await.unwrap());
        assert_eq!(
            ledger.spend().await.unwrap(),
            Spend {
                cap: CAP as i64,
                spent: 3_000_000,
                held: 0
            }
        );
        assert!(ledger.reserve(5_000_000).await.unwrap().is_some());
        assert_eq!(ledger.reserve(1).await.unwrap(), None);
    }

    #[tokio::test]
    async fn release_charges_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let ledger = ledger(&dir.path().join("agent.db"), CAP).await;

        let hold = ledger.reserve(CAP / 2).await.unwrap().unwrap();
        assert!(ledger.release(hold).await.unwrap());
        assert_eq!(ledger.spend().await.unwrap().spent, 0);
        assert_eq!(ledger.spend().await.unwrap().held, 0);
    }

    #[tokio::test]
    async fn reopening_keeps_spend_and_takes_the_new_cap() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("agent.db");
        {
            let first = ledger(&path, CAP).await;
            let hold = first.reserve(CAP).await.unwrap().unwrap();
            first.settle(hold, 1_000_000).await.unwrap();
        }
        let raised = ledger(&path, 2 * CAP).await;
        assert_eq!(
            raised.spend().await.unwrap(),
            Spend {
                cap: 2 * CAP as i64,
                spent: 1_000_000,
                held: 0
            }
        );
    }
}
