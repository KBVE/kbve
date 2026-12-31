//! Each route calls one `wallet.service_contract_*` function as the signed-in
//! user; the functions decide who may act, staff included.

use std::sync::Arc;

use axum::{
    Json,
    extract::{Path, Query, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
};
use jedi::entity::error::JediError;
use kbve::wallet::{ContractListFilter, ContractProposal, ContractTermsChange, WalletError};
use kbve_proto::enum_text::{contract_role, contract_status, currency_kind};
use kbve_proto::kbve::wallet::v1 as wire;
use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use uuid::Uuid;

use crate::auth::{require_staff, resolve_reader, resolve_user};
use crate::market::clamp_limit;
use crate::proto_json::{answer, from_json, named, parse_cursor, parse_time, parse_uuid};
use crate::state::AppState;
use crate::wallet::{invalidate_caller_cache, service_unavailable, wallet_error_response};

type AppStateRef = Arc<AppState>;

fn drop_nulls(v: Value) -> Value {
    match v {
        Value::Array(items) => items.into_iter().map(drop_nulls).collect(),
        Value::Object(fields) => fields
            .into_iter()
            .filter(|(_, v)| !v.is_null())
            .map(|(k, v)| (k, drop_nulls(v)))
            .collect(),
        v => v,
    }
}

/// Unset fields are left out: the generated schemas read a missing one but not a
/// null. Keys beside the proto's (the cancel requests) stay.
fn checked<T: DeserializeOwned>(what: &str, v: Value) -> Result<Value, JediError> {
    let v = drop_nulls(v);
    from_json::<T>(what, v.clone())?;
    Ok(v)
}

fn contract_list(rows: Vec<Value>) -> Response {
    answer(
        rows.into_iter()
            .map(|r| checked::<wire::Contract>("contract", r))
            .collect::<Result<Vec<_>, _>>()
            .map(|contracts| json!({ "contracts": contracts })),
    )
}

fn done(result: Result<(), WalletError>) -> Response {
    match result {
        Ok(()) => StatusCode::NO_CONTENT.into_response(),
        Err(e) => wallet_error_response(e),
    }
}

/// For a write that can move escrow, which pays any of the three.
async fn settled<T>(state: &AppState, id: Uuid, result: Result<T, WalletError>) -> Response {
    if result.is_ok() {
        invalidate_parties(state, id).await;
    }
    done(result.map(|_| ()))
}

/// From the primary, since a replica can trail the write.
async fn invalidate_parties(state: &AppState, id: Uuid) {
    let (Some(_), Some(cluster)) = (&state.kv, &state.pg) else {
        return;
    };
    let conn = match cluster.write().await {
        Ok(c) => c,
        Err(e) => {
            tracing::warn!(error = %e, %id, "[contracts] parties: no connection");
            return;
        }
    };
    let row = match conn
        .query_opt(
            "SELECT poster_id, taker_id, arbiter_id FROM wallet.contract WHERE id = $1",
            &[&id],
        )
        .await
    {
        Ok(Some(row)) => row,
        Ok(None) => return,
        Err(e) => {
            tracing::warn!(error = %e, %id, "[contracts] parties lookup failed");
            return;
        }
    };
    for user in [row.get(0), row.get(1), row.get::<_, Option<Uuid>>(2)]
        .into_iter()
        .flatten()
    {
        invalidate_caller_cache(state, user).await;
    }
}

#[allow(clippy::result_large_err)]
fn optional_uuid(field: &str, text: Option<&str>) -> Result<Option<Uuid>, Response> {
    text.map(|t| parse_uuid(field, t)).transpose()
}

#[allow(clippy::result_large_err)]
fn proposal_of(body: wire::ContractProposeRequest) -> Result<ContractProposal, Response> {
    Ok(ContractProposal {
        as_role: named("as_role", body.as_role, contract_role::name, None)?,
        counterparty_id: parse_uuid("counterparty_id", &body.counterparty_id)?,
        arbiter_id: parse_uuid("arbiter_id", &body.arbiter_id)?,
        currency: named(
            "currency",
            body.currency,
            currency_kind::name,
            Some("credits"),
        )?,
        milestones: json!(body.milestones),
        arbiter_fee: body.arbiter_fee,
        deadline: body
            .deadline
            .map(|t| parse_time("deadline", &t))
            .transpose()?,
        gig_id: optional_uuid("gig_id", body.gig_id.as_deref())?,
        application_id: optional_uuid("application_id", body.application_id.as_deref())?,
        idempotency_key: parse_uuid("idempotency_key", &body.idempotency_key)?,
    })
}

#[allow(clippy::result_large_err)]
fn terms_of(body: wire::ContractChangeTermsRequest) -> Result<ContractTermsChange, Response> {
    Ok(ContractTermsChange {
        terms_version: body.terms_version,
        arbiter_id: optional_uuid("arbiter_id", body.arbiter_id.as_deref())?,
        milestones: (!body.milestones.is_empty()).then(|| json!(body.milestones)),
        arbiter_fee: body.arbiter_fee,
        deadline: body
            .deadline
            .map(|t| parse_time("deadline", &t))
            .transpose()?,
    })
}

#[allow(clippy::result_large_err)]
fn filter_of(q: wire::ContractListRequest) -> Result<ContractListFilter, Response> {
    Ok(ContractListFilter {
        role: q
            .role
            .map(|v| named("role", v, contract_role::name, None))
            .transpose()?,
        status: q
            .status
            .map(|v| named("status", v, contract_status::name, None))
            .transpose()?,
        limit: clamp_limit(q.limit),
        before_created_at: parse_cursor("before_created_at", q.before_created_at.as_deref())?,
        before_id: optional_uuid("before_id", q.before_id.as_deref())?,
    })
}

pub async fn propose(
    State(state): State<AppStateRef>,
    headers: HeaderMap,
    Json(body): Json<wire::ContractProposeRequest>,
) -> Response {
    let proposal = match proposal_of(body) {
        Ok(p) => p,
        Err(resp) => return resp,
    };
    let user_id = match resolve_user(&state, &headers).await {
        Ok(id) => id,
        Err(resp) => return resp,
    };
    let Some(client) = &state.wallet else {
        return service_unavailable();
    };
    match client.contract_propose(user_id, proposal).await {
        Ok(id) => Json(wire::ContractId { id: id.to_string() }).into_response(),
        Err(e) => wallet_error_response(e),
    }
}

pub async fn list_mine(
    State(state): State<AppStateRef>,
    headers: HeaderMap,
    Query(q): Query<wire::ContractListRequest>,
) -> Response {
    let filter = match filter_of(q) {
        Ok(f) => f,
        Err(resp) => return resp,
    };
    let user_id = match resolve_reader(&state, &headers).await {
        Ok(id) => id,
        Err(resp) => return resp,
    };
    let Some(client) = &state.wallet else {
        return service_unavailable();
    };
    match client.contract_list_mine(user_id, filter).await {
        Ok(rows) => contract_list(rows),
        Err(e) => wallet_error_response(e),
    }
}

pub async fn detail(
    State(state): State<AppStateRef>,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
) -> Response {
    let user_id = match resolve_reader(&state, &headers).await {
        Ok(id) => id,
        Err(resp) => return resp,
    };
    let Some(client) = &state.wallet else {
        return service_unavailable();
    };
    match client.contract_detail(user_id, id).await {
        Ok(d) => answer(checked::<wire::ContractDetail>("contract detail", d)),
        Err(e) => wallet_error_response(e),
    }
}

pub async fn change_terms(
    State(state): State<AppStateRef>,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
    Json(body): Json<wire::ContractChangeTermsRequest>,
) -> Response {
    let change = match terms_of(body) {
        Ok(c) => c,
        Err(resp) => return resp,
    };
    let user_id = match resolve_user(&state, &headers).await {
        Ok(id) => id,
        Err(resp) => return resp,
    };
    let Some(client) = &state.wallet else {
        return service_unavailable();
    };
    done(
        client
            .contract_change_terms(user_id, id, change)
            .await
            .map(|_| ()),
    )
}

pub async fn accept(
    State(state): State<AppStateRef>,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
    Json(body): Json<wire::ContractAcceptRequest>,
) -> Response {
    let key = match parse_uuid("idempotency_key", &body.idempotency_key) {
        Ok(k) => k,
        Err(resp) => return resp,
    };
    let user_id = match resolve_user(&state, &headers).await {
        Ok(id) => id,
        Err(resp) => return resp,
    };
    let Some(client) = &state.wallet else {
        return service_unavailable();
    };
    let result = client
        .contract_accept(user_id, id, body.terms_version, key)
        .await;
    settled(&state, id, result).await
}

pub async fn dispute(
    State(state): State<AppStateRef>,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
    Json(body): Json<wire::ContractDisputeRequest>,
) -> Response {
    let user_id = match resolve_user(&state, &headers).await {
        Ok(id) => id,
        Err(resp) => return resp,
    };
    let Some(client) = &state.wallet else {
        return service_unavailable();
    };
    done(client.contract_dispute(user_id, id, body.reason).await)
}

pub async fn decline(
    State(state): State<AppStateRef>,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
    Json(body): Json<wire::ContractDeclineRequest>,
) -> Response {
    let user_id = match resolve_user(&state, &headers).await {
        Ok(id) => id,
        Err(resp) => return resp,
    };
    let Some(client) = &state.wallet else {
        return service_unavailable();
    };
    done(
        client
            .contract_decline(user_id, id, body.reason, body.last_event_id)
            .await,
    )
}

pub async fn cancel(
    State(state): State<AppStateRef>,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
    Json(body): Json<wire::ContractCancelRequest>,
) -> Response {
    let user_id = match resolve_user(&state, &headers).await {
        Ok(id) => id,
        Err(resp) => return resp,
    };
    let Some(client) = &state.wallet else {
        return service_unavailable();
    };
    let result = client
        .contract_cancel(user_id, id, body.reason, body.last_event_id)
        .await;
    settled(&state, id, result).await
}

pub async fn submit(
    State(state): State<AppStateRef>,
    headers: HeaderMap,
    Path((id, seq)): Path<(Uuid, i32)>,
    Json(body): Json<wire::ContractSubmitMilestoneRequest>,
) -> Response {
    let user_id = match resolve_user(&state, &headers).await {
        Ok(id) => id,
        Err(resp) => return resp,
    };
    let Some(client) = &state.wallet else {
        return service_unavailable();
    };
    done(client.contract_submit(user_id, id, seq, body.note).await)
}

pub async fn release(
    State(state): State<AppStateRef>,
    headers: HeaderMap,
    Path((id, seq)): Path<(Uuid, i32)>,
    Json(body): Json<wire::ContractReleaseMilestoneRequest>,
) -> Response {
    let key = match parse_uuid("idempotency_key", &body.idempotency_key) {
        Ok(k) => k,
        Err(resp) => return resp,
    };
    let user_id = match resolve_user(&state, &headers).await {
        Ok(id) => id,
        Err(resp) => return resp,
    };
    let Some(client) = &state.wallet else {
        return service_unavailable();
    };
    let result = client.contract_release(user_id, id, seq, key).await;
    settled(&state, id, result).await
}

/// The arbiter's route and staff's: the function tells them apart.
pub async fn decide(
    State(state): State<AppStateRef>,
    headers: HeaderMap,
    Path((id, seq)): Path<(Uuid, i32)>,
    Json(body): Json<wire::ContractDecideRequest>,
) -> Response {
    let key = match parse_uuid("idempotency_key", &body.idempotency_key) {
        Ok(k) => k,
        Err(resp) => return resp,
    };
    let user_id = match resolve_user(&state, &headers).await {
        Ok(id) => id,
        Err(resp) => return resp,
    };
    let Some(client) = &state.wallet else {
        return service_unavailable();
    };
    let result = client
        .contract_decide(user_id, id, seq, body.to_taker, body.reason, key)
        .await;
    settled(&state, id, result).await
}

pub mod staff {
    use super::*;

    #[derive(Deserialize)]
    pub struct QueueQuery {
        limit: Option<i32>,
    }

    #[derive(Deserialize)]
    pub struct ArbiterChange {
        reason: Option<String>,
    }

    #[allow(clippy::result_large_err)]
    async fn staff_id(state: &AppState, headers: &HeaderMap) -> Result<Uuid, Response> {
        parse_uuid("user id", &require_staff(state, headers).await?)
    }

    pub async fn disputes(
        State(state): State<AppStateRef>,
        headers: HeaderMap,
        Query(q): Query<QueueQuery>,
    ) -> Response {
        let actor = match staff_id(&state, &headers).await {
            Ok(id) => id,
            Err(resp) => return resp,
        };
        let Some(client) = &state.wallet else {
            return service_unavailable();
        };
        match client
            .contract_dispute_queue(actor, clamp_limit(q.limit))
            .await
        {
            Ok(rows) => contract_list(rows),
            Err(e) => wallet_error_response(e),
        }
    }

    pub async fn grant_arbiter(
        State(state): State<AppStateRef>,
        headers: HeaderMap,
        Path(user): Path<Uuid>,
        Json(body): Json<ArbiterChange>,
    ) -> Response {
        let actor = match staff_id(&state, &headers).await {
            Ok(id) => id,
            Err(resp) => return resp,
        };
        let Some(client) = &state.wallet else {
            return service_unavailable();
        };
        done(
            client
                .contract_grant_arbiter(actor, user, body.reason)
                .await,
        )
    }

    pub async fn revoke_arbiter(
        State(state): State<AppStateRef>,
        headers: HeaderMap,
        Path(user): Path<Uuid>,
        Json(body): Json<ArbiterChange>,
    ) -> Response {
        let actor = match staff_id(&state, &headers).await {
            Ok(id) => id,
            Err(resp) => return resp,
        };
        let Some(client) = &state.wallet else {
            return service_unavailable();
        };
        done(
            client
                .contract_revoke_arbiter(actor, user, body.reason)
                .await,
        )
    }
}

#[cfg(test)]
#[path = "contracts_tests.rs"]
mod tests;
