//! Contracts: the `wallet.service_contract_*` functions and the arbiter grants,
//! each called with the acting user's id. The functions decide who may act.

use crate::timestamptz::to_pg;
use diesel::QueryableByName;
use diesel::sql_query;
use diesel::sql_types::{BigInt, Integer, Jsonb, Nullable, Text, Timestamptz};
use diesel_async::{AsyncConnection, AsyncPgConnection, RunQueryDsl};
use jiff::Timestamp;
use uuid::Uuid;

use super::client::WalletClient;
use super::error::{Result, WalletError};

type SqlUuid = diesel::sql_types::Uuid;

#[derive(QueryableByName)]
struct UuidRow {
    #[diesel(sql_type = SqlUuid)]
    value: Uuid,
}

#[derive(QueryableByName)]
struct IntRow {
    #[diesel(sql_type = Integer)]
    value: i32,
}

#[derive(QueryableByName)]
struct BigIntRow {
    #[diesel(sql_type = BigInt)]
    value: i64,
}

#[derive(QueryableByName)]
struct TextRow {
    #[diesel(sql_type = Text)]
    value: String,
}

#[derive(QueryableByName)]
struct JsonRow {
    #[diesel(sql_type = Jsonb)]
    value: serde_json::Value,
}

/// The contract's newest event, with the contract locked for the rest of the
/// transaction; `None` when the caller asks for no check.
async fn lock_newest_event(
    conn: &mut AsyncPgConnection,
    contract_id: Uuid,
    last_event_id: Option<i64>,
) -> Result<Option<i64>> {
    if last_event_id.is_none() {
        return Ok(None);
    }
    sql_query("SELECT wallet.contract_lock($1)")
        .bind::<SqlUuid, _>(contract_id)
        .execute(conn)
        .await
        .map_err(WalletError::from_diesel)?;
    // Its own statement: one that waited on the lock would miss the event written meanwhile.
    let newest: BigIntRow = sql_query(
        "SELECT COALESCE(MAX(id), 0) AS value FROM wallet.contract_event WHERE contract_id = $1",
    )
    .bind::<SqlUuid, _>(contract_id)
    .get_result(conn)
    .await
    .map_err(WalletError::from_diesel)?;
    Ok(Some(newest.value))
}

/// Called after the SQL function, whose refusal of a stranger must come first;
/// the error rolls the function's work back.
fn refuse_moved(last_event_id: Option<i64>, newest: Option<i64>) -> Result<()> {
    if last_event_id == newest {
        return Ok(());
    }
    Err(WalletError::Conflict(format!(
        "contract moved on: event {last_event_id:?} was read, {newest:?} is the newest"
    )))
}

/// `milestones` is a JSON array of `{title, amount}`, as the SQL reads it.
#[derive(Debug, Clone)]
pub struct ContractProposal {
    pub as_role: String,
    pub counterparty_id: Uuid,
    pub arbiter_id: Uuid,
    pub currency: String,
    pub milestones: serde_json::Value,
    pub arbiter_fee: i64,
    pub deadline: Option<Timestamp>,
    pub gig_id: Option<Uuid>,
    pub application_id: Option<Uuid>,
    pub idempotency_key: Uuid,
}

/// `None` keeps the current value.
#[derive(Debug, Clone)]
pub struct ContractTermsChange {
    pub terms_version: i32,
    pub arbiter_id: Option<Uuid>,
    pub milestones: Option<serde_json::Value>,
    pub arbiter_fee: Option<i64>,
    pub deadline: Option<Timestamp>,
}

#[derive(Debug, Clone, Default)]
pub struct ContractListFilter {
    pub role: Option<String>,
    pub status: Option<String>,
    pub limit: i32,
    pub before_created_at: Option<Timestamp>,
    pub before_id: Option<Uuid>,
}

impl WalletClient {
    pub async fn contract_propose(&self, actor: Uuid, p: ContractProposal) -> Result<Uuid> {
        let mut conn = self.write().await?;
        let row: UuidRow = sql_query(
            "SELECT wallet.service_contract_propose($1, $2::wallet.contract_role, $3, $4, \
             $5::wallet.currency_kind, $6, $7, $8, $9, $10, $11) AS value",
        )
        .bind::<SqlUuid, _>(actor)
        .bind::<Text, _>(p.as_role)
        .bind::<SqlUuid, _>(p.counterparty_id)
        .bind::<SqlUuid, _>(p.arbiter_id)
        .bind::<Text, _>(p.currency)
        .bind::<Jsonb, _>(p.milestones)
        .bind::<BigInt, _>(p.arbiter_fee)
        .bind::<Nullable<Timestamptz>, _>(p.deadline.map(to_pg))
        .bind::<Nullable<SqlUuid>, _>(p.gig_id)
        .bind::<Nullable<SqlUuid>, _>(p.application_id)
        .bind::<SqlUuid, _>(p.idempotency_key)
        .get_result(&mut conn)
        .await
        .map_err(WalletError::from_diesel)?;
        Ok(row.value)
    }

    /// The new terms_version.
    pub async fn contract_change_terms(
        &self,
        actor: Uuid,
        contract_id: Uuid,
        c: ContractTermsChange,
    ) -> Result<i32> {
        let mut conn = self.write().await?;
        let row: IntRow = sql_query(
            "SELECT wallet.service_contract_change_terms($1, $2, $3, $4, $5, $6, $7) AS value",
        )
        .bind::<SqlUuid, _>(actor)
        .bind::<SqlUuid, _>(contract_id)
        .bind::<Integer, _>(c.terms_version)
        .bind::<Nullable<SqlUuid>, _>(c.arbiter_id)
        .bind::<Nullable<Jsonb>, _>(c.milestones)
        .bind::<Nullable<BigInt>, _>(c.arbiter_fee)
        .bind::<Nullable<Timestamptz>, _>(c.deadline.map(to_pg))
        .get_result(&mut conn)
        .await
        .map_err(WalletError::from_diesel)?;
        Ok(row.value)
    }

    /// The contract's status after the acceptance.
    pub async fn contract_accept(
        &self,
        actor: Uuid,
        contract_id: Uuid,
        terms_version: i32,
        idempotency_key: Uuid,
    ) -> Result<String> {
        let mut conn = self.write().await?;
        let row: TextRow =
            sql_query("SELECT wallet.service_contract_accept($1, $2, $3, $4)::text AS value")
                .bind::<SqlUuid, _>(actor)
                .bind::<SqlUuid, _>(contract_id)
                .bind::<Integer, _>(terms_version)
                .bind::<SqlUuid, _>(idempotency_key)
                .get_result(&mut conn)
                .await
                .map_err(WalletError::from_diesel)?;
        Ok(row.value)
    }

    pub async fn contract_submit(
        &self,
        actor: Uuid,
        contract_id: Uuid,
        seq: i32,
        note: Option<String>,
    ) -> Result<()> {
        let mut conn = self.write().await?;
        sql_query("SELECT wallet.service_contract_submit($1, $2, $3, $4)")
            .bind::<SqlUuid, _>(actor)
            .bind::<SqlUuid, _>(contract_id)
            .bind::<Integer, _>(seq)
            .bind::<Nullable<Text>, _>(note)
            .execute(&mut conn)
            .await
            .map_err(WalletError::from_diesel)?;
        Ok(())
    }

    /// The milestone's status after the release.
    pub async fn contract_release(
        &self,
        actor: Uuid,
        contract_id: Uuid,
        seq: i32,
        idempotency_key: Uuid,
    ) -> Result<String> {
        let mut conn = self.write().await?;
        let row: TextRow =
            sql_query("SELECT wallet.service_contract_release($1, $2, $3, $4)::text AS value")
                .bind::<SqlUuid, _>(actor)
                .bind::<SqlUuid, _>(contract_id)
                .bind::<Integer, _>(seq)
                .bind::<SqlUuid, _>(idempotency_key)
                .get_result(&mut conn)
                .await
                .map_err(WalletError::from_diesel)?;
        Ok(row.value)
    }

    pub async fn contract_dispute(
        &self,
        actor: Uuid,
        contract_id: Uuid,
        reason: String,
    ) -> Result<()> {
        let mut conn = self.write().await?;
        sql_query("SELECT wallet.service_contract_dispute($1, $2, $3)")
            .bind::<SqlUuid, _>(actor)
            .bind::<SqlUuid, _>(contract_id)
            .bind::<Text, _>(reason)
            .execute(&mut conn)
            .await
            .map_err(WalletError::from_diesel)?;
        Ok(())
    }

    /// The milestone's status after the decision.
    pub async fn contract_decide(
        &self,
        actor: Uuid,
        contract_id: Uuid,
        seq: i32,
        to_taker: i64,
        reason: String,
        idempotency_key: Uuid,
    ) -> Result<String> {
        let mut conn = self.write().await?;
        let row: TextRow = sql_query(
            "SELECT wallet.service_contract_decide($1, $2, $3, $4, $5, $6)::text AS value",
        )
        .bind::<SqlUuid, _>(actor)
        .bind::<SqlUuid, _>(contract_id)
        .bind::<Integer, _>(seq)
        .bind::<BigInt, _>(to_taker)
        .bind::<Text, _>(reason)
        .bind::<SqlUuid, _>(idempotency_key)
        .get_result(&mut conn)
        .await
        .map_err(WalletError::from_diesel)?;
        Ok(row.value)
    }

    /// A conflict when the contract has an event after `last_event_id`.
    pub async fn contract_decline(
        &self,
        actor: Uuid,
        contract_id: Uuid,
        reason: Option<String>,
        last_event_id: Option<i64>,
    ) -> Result<()> {
        let mut conn = self.write().await?;
        let conn: &mut AsyncPgConnection = &mut conn;
        conn.transaction::<(), WalletError, _>(async |c| {
            let newest = lock_newest_event(c, contract_id, last_event_id).await?;
            sql_query("SELECT wallet.service_contract_decline($1, $2, $3)")
                .bind::<SqlUuid, _>(actor)
                .bind::<SqlUuid, _>(contract_id)
                .bind::<Nullable<Text>, _>(reason)
                .execute(c)
                .await
                .map_err(WalletError::from_diesel)?;
            refuse_moved(last_event_id, newest)
        })
        .await
    }

    /// The contract's status after the request; a conflict as for a decline.
    pub async fn contract_cancel(
        &self,
        actor: Uuid,
        contract_id: Uuid,
        reason: Option<String>,
        last_event_id: Option<i64>,
    ) -> Result<String> {
        let mut conn = self.write().await?;
        let conn: &mut AsyncPgConnection = &mut conn;
        conn.transaction::<String, WalletError, _>(async |c| {
            let newest = lock_newest_event(c, contract_id, last_event_id).await?;
            let row: TextRow =
                sql_query("SELECT wallet.service_contract_cancel($1, $2, $3)::text AS value")
                    .bind::<SqlUuid, _>(actor)
                    .bind::<SqlUuid, _>(contract_id)
                    .bind::<Nullable<Text>, _>(reason)
                    .get_result(c)
                    .await
                    .map_err(WalletError::from_diesel)?;
            refuse_moved(last_event_id, newest)?;
            Ok(row.value)
        })
        .await
    }

    /// `wallet.contract_json` rows, newest first.
    pub async fn contract_list_mine(
        &self,
        user: Uuid,
        f: ContractListFilter,
    ) -> Result<Vec<serde_json::Value>> {
        let mut conn = self.read().await?;
        let rows: Vec<JsonRow> = sql_query(
            "SELECT j AS value FROM wallet.service_contract_list_mine($1, \
             $2::wallet.contract_role, $3::wallet.contract_status, $4, $5, $6) AS j",
        )
        .bind::<SqlUuid, _>(user)
        .bind::<Nullable<Text>, _>(f.role)
        .bind::<Nullable<Text>, _>(f.status)
        .bind::<Integer, _>(f.limit)
        .bind::<Nullable<Timestamptz>, _>(f.before_created_at.map(to_pg))
        .bind::<Nullable<SqlUuid>, _>(f.before_id)
        .get_results(&mut conn)
        .await
        .map_err(WalletError::from_diesel)?;
        Ok(rows.into_iter().map(|r| r.value).collect())
    }

    /// `{contract, events}`, for a party, the arbiter or staff.
    pub async fn contract_detail(
        &self,
        user: Uuid,
        contract_id: Uuid,
    ) -> Result<serde_json::Value> {
        let mut conn = self.read().await?;
        let row: JsonRow = sql_query("SELECT wallet.service_contract_detail($1, $2) AS value")
            .bind::<SqlUuid, _>(user)
            .bind::<SqlUuid, _>(contract_id)
            .get_result(&mut conn)
            .await
            .map_err(WalletError::from_diesel)?;
        Ok(row.value)
    }

    /// Disputes staff may decide, oldest first.
    pub async fn contract_dispute_queue(
        &self,
        actor: Uuid,
        limit: i32,
    ) -> Result<Vec<serde_json::Value>> {
        let mut conn = self.read().await?;
        let rows: Vec<JsonRow> =
            sql_query("SELECT j AS value FROM wallet.service_contract_dispute_queue($1, $2) AS j")
                .bind::<SqlUuid, _>(actor)
                .bind::<Integer, _>(limit)
                .get_results(&mut conn)
                .await
                .map_err(WalletError::from_diesel)?;
        Ok(rows.into_iter().map(|r| r.value).collect())
    }

    pub async fn contract_grant_arbiter(
        &self,
        actor: Uuid,
        user: Uuid,
        reason: Option<String>,
    ) -> Result<()> {
        let mut conn = self.write().await?;
        sql_query("SELECT wallet.service_grant_arbiter($1, $2, $3)")
            .bind::<SqlUuid, _>(actor)
            .bind::<SqlUuid, _>(user)
            .bind::<Nullable<Text>, _>(reason)
            .execute(&mut conn)
            .await
            .map_err(WalletError::from_diesel)?;
        Ok(())
    }

    pub async fn contract_revoke_arbiter(
        &self,
        actor: Uuid,
        user: Uuid,
        reason: Option<String>,
    ) -> Result<()> {
        let mut conn = self.write().await?;
        sql_query("SELECT wallet.service_revoke_arbiter($1, $2, $3)")
            .bind::<SqlUuid, _>(actor)
            .bind::<SqlUuid, _>(user)
            .bind::<Nullable<Text>, _>(reason)
            .execute(&mut conn)
            .await
            .map_err(WalletError::from_diesel)?;
        Ok(())
    }
}
