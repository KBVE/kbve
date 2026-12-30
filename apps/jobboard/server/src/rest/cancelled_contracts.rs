//! Reopens gigs whose wallet contract was cancelled before it activated. The
//! wallet is only read; nobody tells the jobboard, so it asks.

use super::gig_applications::reopen;
use crate::error::{ApiError, pg_err};
use crate::state::AppState;
use std::sync::Arc;
use std::time::Duration;
use tokio::time::MissedTickBehavior;
use tokio_postgres::Client;
use uuid::Uuid;

const EVERY: Duration = Duration::from_secs(30);

/// `cancelled` is final, so this holds however late it is read. The second arm
/// finds a contract whose id never reached us: its key is the engagement's id.
const CANCELLED: &str = "FROM jobboard.engagements e
     JOIN wallet.contract c
       ON c.id = e.contract_id OR (c.proposed_by = e.poster_id AND c.idempotency_key = e.id)
     WHERE e.status = 0 AND c.status = 'cancelled' AND c.activated_at IS NULL";

/// Frees every gig, or just one, and counts them.
pub(super) async fn free(conn: &mut Client, gig: Option<Uuid>) -> Result<usize, ApiError> {
    let rows = conn
        .query(
            &format!("SELECT e.id {CANCELLED} AND ($1::uuid IS NULL OR e.gig_id = $1)"),
            &[&gig],
        )
        .await
        .map_err(pg_err)?;
    let mut freed = 0;
    for r in rows {
        let engagement: Uuid = r.get(0);
        match free_one(conn, engagement).await {
            Ok(true) => freed += 1,
            Ok(false) => {}
            Err(e) => tracing::error!(error = ?e, %engagement, "could not reopen a gig"),
        }
    }
    Ok(freed)
}

/// Skips an engagement that is locked: another check, or an accept waiting on the wallet.
async fn free_one(conn: &mut Client, engagement: Uuid) -> Result<bool, ApiError> {
    let tx = conn.transaction().await.map_err(pg_err)?;
    let Some(row) = tx
        .query_opt(
            &format!("SELECT e.gig_id {CANCELLED} AND e.id = $1 FOR UPDATE OF e SKIP LOCKED"),
            &[&engagement],
        )
        .await
        .map_err(pg_err)?
    else {
        return Ok(false);
    };
    let gig: Uuid = row.get(0);
    reopen(&tx, engagement, gig).await?;
    tx.commit().await.map_err(pg_err)?;
    tracing::info!(%gig, %engagement, "contract cancelled before it began; match undone");
    Ok(true)
}

pub(super) async fn free_logged(conn: &mut Client, gig: Option<Uuid>) {
    if let Err(e) = free(conn, gig).await {
        tracing::error!(error = ?e, "cancelled contract check failed");
    }
}

pub async fn watch(app: Arc<AppState>) {
    let mut ticker = tokio::time::interval(EVERY);
    ticker.set_missed_tick_behavior(MissedTickBehavior::Delay);
    loop {
        ticker.tick().await;
        match app.db.write().await {
            Ok(mut conn) => free_logged(&mut conn, None).await,
            Err(e) => tracing::error!(error = %e, "cancelled contract check: no connection"),
        }
    }
}
