//! `/api/v1/wallet/me/*` resolve the caller from the session token;
//! `/api/v1/wallet/service/*` require a `service_role` JWT. Each handler
//! delegates to `WalletClient`, which sets `request.jwt.claims` inside the txn
//! so `auth.uid()` resolves on the SQL side.

use std::sync::Arc;

use axum::{
    Json,
    extract::{Path, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
};
use jedi::entity::error::JediError;
use jedi::state::pg::PgCallerReadFut;
use kbve::wallet::{
    CreditRequest, CurrencyKind, DebitRequest, RedeemResult, SourceKind, TransferRequest,
    WalletError,
};
use kbve_proto::enum_text::{coupon_status, currency_kind, reward_kind, source_kind};
use kbve_proto::kbve::wallet::v1 as wire;
use serde_json::json;
use uuid::Uuid;

use crate::auth::{require_service_role, resolve_reader, resolve_user};
use crate::ledger::enum_value;
use crate::proto_json::{invalid_argument, named, parse_uuid};
use crate::state::AppState;
use crate::time::{PgTs, rfc3339};

type AppStateRef = Arc<AppState>;

const BALANCE_SQL: &str = "
    SELECT account_id, credits, khash, updated_at
      FROM public.proxy_wallet_get_balance_readonly()
";

const COUPONS_SQL: &str = "
    SELECT coupon_id, template_code, template_label,
           reward_kind::text, reward_payload,
           status::text, granted_at, expires_at, redeemed_at
      FROM public.proxy_wallet_list_coupons_readonly()
";

/// A request's currency, or `default` when unset.
#[allow(clippy::result_large_err)]
fn currency_of(value: i32, default: Option<&str>) -> Result<CurrencyKind, Response> {
    let text = named("currency", value, currency_kind::name, default)?;
    CurrencyKind::from_pg(&text)
        .ok_or_else(|| invalid_argument(format!("currency {text} is unknown")))
}

#[allow(clippy::result_large_err)]
fn source_kind_of(value: i32, default: Option<&str>) -> Result<SourceKind, Response> {
    let text = named("source_kind", value, source_kind::name, default)?;
    SourceKind::from_pg(&text)
        .ok_or_else(|| invalid_argument(format!("source_kind {text} is unknown")))
}

fn discord_not_linked() -> Response {
    (
        StatusCode::NOT_FOUND,
        Json(json!({
            "error": "discord_not_linked",
            "message": "No KBVE account is linked to this Discord user",
        })),
    )
        .into_response()
}

/// PgCluster first, so the read is cached and tagged for invalidation; the
/// wallet client's ro-then-rw path when there is no cluster.
pub async fn me_balance(State(state): State<AppStateRef>, headers: HeaderMap) -> Response {
    let user_id = match resolve_reader(&state, &headers).await {
        Ok(id) => id,
        Err(resp) => return resp,
    };

    if let Some(cluster) = &state.pg {
        let result = match &state.kv {
            Some(cache) => {
                let key = format!("caller:{user_id}:balance");
                cluster
                    .cached_caller_read_tagged(
                        cache,
                        &key,
                        None,
                        user_id,
                        None,
                        |tx| -> PgCallerReadFut<'_, wire::GetBalanceResponse> {
                            Box::pin(balance_query(tx))
                        },
                        move |b: &wire::GetBalanceResponse| {
                            vec![
                                format!("wallet:caller:{user_id}"),
                                format!("wallet:account:{}", b.account_id),
                            ]
                        },
                    )
                    .await
            }
            None => {
                cluster
                    .with_caller_read(
                        user_id,
                        None,
                        |tx| -> PgCallerReadFut<'_, wire::GetBalanceResponse> {
                            Box::pin(balance_query(tx))
                        },
                    )
                    .await
            }
        };
        return match result {
            Ok(b) => Json(b).into_response(),
            Err(e) => jedi_error_response(e),
        };
    }

    let Some(client) = &state.wallet else {
        return service_unavailable();
    };
    match client.user_balance(user_id).await {
        Ok(b) => Json(wire::GetBalanceResponse {
            account_id: b.account_id.to_string(),
            credits: b.credits,
            khash: b.khash,
            updated_at: rfc3339(b.updated_at),
        })
        .into_response(),
        Err(e) => wallet_error_response(e),
    }
}

async fn balance_query(
    tx: &jedi::state::pg::tokio_postgres::Transaction<'_>,
) -> Result<wire::GetBalanceResponse, JediError> {
    let row = tx
        .query_one(BALANCE_SQL, &[])
        .await
        .map_err(JediError::from)?;
    let updated_at: PgTs = row.get(3);
    Ok(wire::GetBalanceResponse {
        account_id: row.get::<_, Uuid>(0).to_string(),
        credits: row.get(1),
        khash: row.get(2),
        updated_at: rfc3339(updated_at.0),
    })
}

async fn coupons_query(
    tx: &jedi::state::pg::tokio_postgres::Transaction<'_>,
) -> Result<Vec<wire::ListCouponsItem>, JediError> {
    let rows = tx.query(COUPONS_SQL, &[]).await.map_err(JediError::from)?;
    rows.iter()
        .map(|r| {
            let granted_at: PgTs = r.get(6);
            let expires_at: Option<PgTs> = r.get(7);
            let redeemed_at: Option<PgTs> = r.get(8);
            Ok(wire::ListCouponsItem {
                coupon_id: r.get(0),
                template_code: r.get(1),
                template_label: r.get(2),
                reward_kind: enum_value("reward_kind", r.get(3), reward_kind::value)?,
                status: enum_value("coupon_status", r.get(5), coupon_status::value)?,
                reward_payload: Some(reward_payload(r.get(4))?),
                granted_at: rfc3339(granted_at.0),
                expires_at: expires_at.map(|t| rfc3339(t.0)),
                redeemed_at: redeemed_at.map(|t| rfc3339(t.0)),
            })
        })
        .collect()
}

/// A template's reward_payload as the proto names it; an unnamed key is drift.
fn reward_payload(v: serde_json::Value) -> Result<wire::RewardPayload, JediError> {
    serde_json::from_value(v).map_err(|e| {
        JediError::Internal(std::borrow::Cow::Owned(format!(
            "reward_payload is not kbve.wallet.v1.RewardPayload: {e}"
        )))
    })
}

fn redeem_response(r: RedeemResult) -> Result<wire::RedeemCouponResponse, JediError> {
    Ok(wire::RedeemCouponResponse {
        success: r.success,
        reward_kind: enum_value(
            "reward_kind",
            r.reward_kind.as_pg().into(),
            reward_kind::value,
        )?,
        reward_payload: Some(reward_payload(r.reward_payload)?),
        ledger_id: r.ledger_id,
    })
}

/// Postgres and pool errors name tables, constraints and hosts; they go to the
/// log, never to the caller.
pub const INTERNAL_MESSAGE: &str = "internal error";

pub fn jedi_error_response(err: JediError) -> Response {
    let mut msg = err.to_string();
    let (status, code) = match &err {
        JediError::Timeout => (StatusCode::REQUEST_TIMEOUT, "timeout"),
        JediError::Unauthorized => (StatusCode::UNAUTHORIZED, "unauthorized"),
        JediError::Forbidden => (StatusCode::FORBIDDEN, "forbidden"),
        JediError::NotFound => (StatusCode::NOT_FOUND, "not_found"),
        JediError::BadRequest(_) => (StatusCode::BAD_REQUEST, "invalid_argument"),
        _ => {
            tracing::error!(error = %err, "wallet PgCluster path failed");
            msg = INTERNAL_MESSAGE.to_string();
            (StatusCode::INTERNAL_SERVER_ERROR, "internal")
        }
    };
    (status, Json(json!({ "error": code, "message": msg }))).into_response()
}

pub async fn me_coupons(State(state): State<AppStateRef>, headers: HeaderMap) -> Response {
    let user_id = match resolve_reader(&state, &headers).await {
        Ok(id) => id,
        Err(resp) => return resp,
    };

    if let Some(cluster) = &state.pg {
        let result = match &state.kv {
            Some(cache) => {
                let key = format!("caller:{user_id}:coupons");
                cluster
                    .cached_caller_read_tagged(
                        cache,
                        &key,
                        None,
                        user_id,
                        None,
                        |tx| -> PgCallerReadFut<'_, Vec<wire::ListCouponsItem>> {
                            Box::pin(coupons_query(tx))
                        },
                        move |_: &Vec<wire::ListCouponsItem>| {
                            vec![format!("wallet:caller:{user_id}")]
                        },
                    )
                    .await
            }
            None => {
                cluster
                    .with_caller_read(
                        user_id,
                        None,
                        |tx| -> PgCallerReadFut<'_, Vec<wire::ListCouponsItem>> {
                            Box::pin(coupons_query(tx))
                        },
                    )
                    .await
            }
        };
        return match result {
            Ok(rows) => Json(rows).into_response(),
            Err(e) => jedi_error_response(e),
        };
    }

    let Some(client) = &state.wallet else {
        return service_unavailable();
    };
    let rows = match client.user_coupons(user_id).await {
        Ok(rows) => rows,
        Err(e) => return wallet_error_response(e),
    };
    let items: Result<Vec<_>, JediError> = rows
        .into_iter()
        .map(|c| {
            Ok(wire::ListCouponsItem {
                coupon_id: c.coupon_id,
                template_code: c.template_code,
                template_label: c.template_label,
                reward_kind: enum_value(
                    "reward_kind",
                    c.reward_kind.as_pg().into(),
                    reward_kind::value,
                )?,
                status: enum_value(
                    "coupon_status",
                    c.status.as_pg().into(),
                    coupon_status::value,
                )?,
                reward_payload: Some(reward_payload(c.reward_payload)?),
                granted_at: rfc3339(c.granted_at),
                expires_at: c.expires_at.map(rfc3339),
                redeemed_at: c.redeemed_at.map(rfc3339),
            })
        })
        .collect();
    match items {
        Ok(items) => Json(items).into_response(),
        Err(e) => jedi_error_response(e),
    }
}

pub async fn me_redeem_coupon(
    State(state): State<AppStateRef>,
    headers: HeaderMap,
    Json(body): Json<wire::RedeemCouponRequest>,
) -> Response {
    let idempotency_key = match parse_uuid("idempotency_key", &body.idempotency_key) {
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
    match client
        .user_redeem_coupon(user_id, body.coupon_id, idempotency_key)
        .await
    {
        Ok(r) => {
            invalidate_caller_cache(&state, user_id).await;
            match redeem_response(r) {
                Ok(body) => Json(body).into_response(),
                Err(e) => jedi_error_response(e),
            }
        }
        Err(e) => wallet_error_response(e),
    }
}

/// Run after a commit, so the next balance/coupons read cannot be served
/// stale for the cache TTL. The tag strings are shared with every other pod
/// reading the same namespace, axum-kbve included. Best-effort: a failure is
/// logged and the response stands.
pub async fn invalidate_caller_cache(state: &AppState, user_id: Uuid) {
    let Some(cache) = &state.kv else { return };
    let tag = format!("wallet:caller:{user_id}");
    if let Err(e) = cache.invalidate_tag(&tag).await {
        tracing::warn!(error = %e, user_id = %user_id, "[wallet] invalidate_tag(caller) failed");
    }
}

/// For account-keyed writes, where the caller's user id is not at hand.
pub async fn invalidate_account_cache(state: &AppState, account_id: Uuid) {
    let Some(cache) = &state.kv else { return };
    let tag = format!("wallet:account:{account_id}");
    if let Err(e) = cache.invalidate_tag(&tag).await {
        tracing::warn!(error = %e, account_id = %account_id, "[wallet] invalidate_tag(account) failed");
    }
}

/// A coupon never changes owner, so this read can follow the redemption
/// from the replica.
async fn coupon_account(state: &AppState, coupon_id: i64) -> Option<Uuid> {
    let cluster = state.pg.as_ref()?;
    let conn = match cluster.read().await {
        Ok(c) => c,
        Err(e) => {
            tracing::warn!(error = %e, coupon_id, "[wallet] coupon account lookup: no connection");
            return None;
        }
    };
    match conn
        .query_opt(
            "SELECT account_id FROM wallet.coupon WHERE id = $1",
            &[&coupon_id],
        )
        .await
    {
        Ok(row) => row.map(|r| r.get(0)),
        Err(e) => {
            tracing::warn!(error = %e, coupon_id, "[wallet] coupon account lookup failed");
            None
        }
    }
}

pub fn service_unavailable() -> Response {
    (
        StatusCode::SERVICE_UNAVAILABLE,
        Json(json!({"error": "Wallet service unavailable"})),
    )
        .into_response()
}

/// The account (or user) and idempotency key a ledger request names.
#[allow(clippy::result_large_err)]
fn ledger_ids(id: &str, key: &str) -> Result<(Uuid, Uuid), Response> {
    Ok((
        parse_uuid("account", id)?,
        parse_uuid("idempotency_key", key)?,
    ))
}

/// The SQL refuses these too, but a negative credit is a disguised debit and
/// must not reach it.
#[allow(clippy::result_large_err)]
fn require_positive_amount(amount: i64) -> Result<(), Response> {
    if amount > 0 {
        return Ok(());
    }
    Err((
        StatusCode::BAD_REQUEST,
        Json(json!({"error": "invalid amount", "message": "amount must be > 0"})),
    )
        .into_response())
}

/// The message is fixed per variant: a variant's own text is the database's,
/// which can name constraints or other accounts, so it is only logged.
pub fn wallet_error_response(err: WalletError) -> Response {
    let (status, code, message) = match &err {
        WalletError::InsufficientFunds => (
            StatusCode::PAYMENT_REQUIRED,
            "insufficient_funds",
            "insufficient funds",
        ),
        WalletError::ReplayMismatch => (
            StatusCode::CONFLICT,
            "replay_mismatch",
            "idempotency_key reused with different payload",
        ),
        WalletError::Overflow => (
            StatusCode::UNPROCESSABLE_ENTITY,
            "overflow",
            "balance overflow",
        ),
        WalletError::NotAuthorized => (StatusCode::FORBIDDEN, "not_authorized", "not authorized"),
        WalletError::NotAuthenticated => (
            StatusCode::UNAUTHORIZED,
            "not_authenticated",
            "not authenticated",
        ),
        WalletError::AccountMissing => (
            StatusCode::NOT_FOUND,
            "account_missing",
            "wallet account missing for caller",
        ),
        WalletError::NullArgument(_) => (
            StatusCode::UNPROCESSABLE_ENTITY,
            "null_argument",
            "a required argument is missing",
        ),
        WalletError::InvalidArgument(_) => (
            StatusCode::BAD_REQUEST,
            "invalid_argument",
            "invalid argument",
        ),
        WalletError::NotFound(_) => (StatusCode::NOT_FOUND, "not_found", "not found"),
        WalletError::Conflict(_) => (
            StatusCode::CONFLICT,
            "conflict",
            "the resource changed or is no longer available",
        ),
        WalletError::CouponNotRedeemable(_) => (
            StatusCode::FORBIDDEN,
            "coupon_not_redeemable",
            "coupon not redeemable",
        ),
        WalletError::PriceChanged { .. } => (
            StatusCode::UNPROCESSABLE_ENTITY,
            "price_changed",
            "the price is not the one shown",
        ),
        WalletError::CouponExpired => (StatusCode::FORBIDDEN, "coupon_expired", "coupon expired"),
        WalletError::Unimplemented(_) => (
            StatusCode::NOT_IMPLEMENTED,
            "unimplemented",
            "feature not implemented",
        ),
        WalletError::MfaRequired => (
            StatusCode::FORBIDDEN,
            "mfa_required",
            "mfa required for this transition",
        ),
        WalletError::Pool(_) | WalletError::Db(_) => {
            tracing::error!(error = %err, "wallet upstream failure");
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                "internal",
                INTERNAL_MESSAGE,
            )
        }
    };
    if status != StatusCode::INTERNAL_SERVER_ERROR {
        tracing::info!(error = %err, code, "wallet refusal");
    }

    (
        status,
        Json(json!({
            "error": code,
            "message": message,
        })),
    )
        .into_response()
}

pub async fn service_balance(
    State(state): State<AppStateRef>,
    headers: HeaderMap,
    Path(user_id): Path<Uuid>,
) -> Response {
    if let Err(resp) = require_service_role(&state, &headers).await {
        return resp;
    }
    let Some(client) = &state.wallet else {
        return service_unavailable();
    };
    match client.user_balance(user_id).await {
        Ok(b) => Json(wire::GetBalanceResponse {
            account_id: b.account_id.to_string(),
            credits: b.credits,
            khash: b.khash,
            updated_at: rfc3339(b.updated_at),
        })
        .into_response(),
        Err(e) => wallet_error_response(e),
    }
}

pub async fn service_credit(
    State(state): State<AppStateRef>,
    headers: HeaderMap,
    Json(body): Json<wire::ServiceCreditRequest>,
) -> Response {
    let (account_id, idempotency_key) = match ledger_ids(&body.account_id, &body.idempotency_key) {
        Ok(ids) => ids,
        Err(r) => return r,
    };
    let currency = match currency_of(body.currency, None) {
        Ok(c) => c,
        Err(r) => return r,
    };
    let source_kind = match source_kind_of(body.source_kind, None) {
        Ok(s) => s,
        Err(r) => return r,
    };
    if let Err(r) = require_positive_amount(body.amount) {
        return r;
    }
    if let Err(resp) = require_service_role(&state, &headers).await {
        return resp;
    }
    let Some(client) = &state.wallet else {
        return service_unavailable();
    };
    let req = CreditRequest {
        account_id,
        currency,
        amount: body.amount,
        source_kind,
        reason: body.reason,
        ref_type: body.ref_type,
        ref_id: body.ref_id,
        idempotency_key,
    };
    match client.credit(req).await {
        Ok(ledger_id) => {
            invalidate_account_cache(&state, account_id).await;
            Json(wire::ServiceCreditResponse { ledger_id }).into_response()
        }
        Err(e) => wallet_error_response(e),
    }
}

pub async fn service_debit(
    State(state): State<AppStateRef>,
    headers: HeaderMap,
    Json(body): Json<wire::ServiceCreditRequest>,
) -> Response {
    let (account_id, idempotency_key) = match ledger_ids(&body.account_id, &body.idempotency_key) {
        Ok(ids) => ids,
        Err(r) => return r,
    };
    let currency = match currency_of(body.currency, None) {
        Ok(c) => c,
        Err(r) => return r,
    };
    let source_kind = match source_kind_of(body.source_kind, None) {
        Ok(s) => s,
        Err(r) => return r,
    };
    if let Err(r) = require_positive_amount(body.amount) {
        return r;
    }
    if let Err(resp) = require_service_role(&state, &headers).await {
        return resp;
    }
    let Some(client) = &state.wallet else {
        return service_unavailable();
    };
    let req = DebitRequest {
        account_id,
        currency,
        amount: body.amount,
        source_kind,
        reason: body.reason,
        ref_type: body.ref_type,
        ref_id: body.ref_id,
        idempotency_key,
    };
    match client.debit(req).await {
        Ok(ledger_id) => {
            invalidate_account_cache(&state, account_id).await;
            Json(wire::ServiceCreditResponse { ledger_id }).into_response()
        }
        Err(e) => wallet_error_response(e),
    }
}

pub async fn service_debit_discord(
    State(state): State<AppStateRef>,
    headers: HeaderMap,
    Json(body): Json<wire::ServiceDebitDiscordRequest>,
) -> Response {
    let idempotency_key = match parse_uuid("idempotency_key", &body.idempotency_key) {
        Ok(k) => k,
        Err(r) => return r,
    };
    let currency = match currency_of(body.currency, Some("credits")) {
        Ok(c) => c,
        Err(r) => return r,
    };
    let source_kind = match source_kind_of(body.source_kind, Some("purchase")) {
        Ok(s) => s,
        Err(r) => return r,
    };
    if let Err(r) = require_positive_amount(body.amount) {
        return r;
    }
    if let Err(resp) = require_service_role(&state, &headers).await {
        return resp;
    }
    let Some(client) = &state.wallet else {
        return service_unavailable();
    };

    let user_id = match client.user_for_discord_id(&body.discord_id).await {
        Ok(Some(u)) => u,
        Ok(None) => return discord_not_linked(),
        Err(e) => return wallet_error_response(e),
    };

    // A debit against a wallet that was never provisioned is a no-funds case,
    // not an onboarding trigger.
    let account_id = match client.account_for_user_readonly(user_id).await {
        Ok(Some(a)) => a,
        Ok(None) => {
            return (
                StatusCode::PAYMENT_REQUIRED,
                Json(json!({
                    "error": "insufficient_funds",
                    "message": "No wallet balance for this account",
                })),
            )
                .into_response();
        }
        Err(e) => return wallet_error_response(e),
    };

    let req = DebitRequest {
        account_id,
        currency,
        amount: body.amount,
        source_kind,
        reason: body.reason,
        ref_type: body.ref_type,
        ref_id: body.ref_id,
        idempotency_key,
    };
    match client.debit(req).await {
        Ok(ledger_id) => {
            invalidate_account_cache(&state, account_id).await;
            invalidate_caller_cache(&state, user_id).await;
            Json(wire::ServiceDebitDiscordResponse {
                user_id: user_id.to_string(),
                account_id: account_id.to_string(),
                ledger_id,
            })
            .into_response()
        }
        Err(e) => wallet_error_response(e),
    }
}

pub async fn service_balance_discord(
    State(state): State<AppStateRef>,
    headers: HeaderMap,
    Json(body): Json<wire::ServiceBalanceDiscordRequest>,
) -> Response {
    if let Err(resp) = require_service_role(&state, &headers).await {
        return resp;
    }
    let Some(client) = &state.wallet else {
        return service_unavailable();
    };

    let user_id = match client.user_for_discord_id(&body.discord_id).await {
        Ok(Some(u)) => u,
        Ok(None) => return discord_not_linked(),
        Err(e) => return wallet_error_response(e),
    };

    match client.user_balance(user_id).await {
        Ok(bal) => Json(wire::ServiceBalanceDiscordResponse {
            user_id: user_id.to_string(),
            account_id: bal.account_id.to_string(),
            credits: bal.credits,
            khash: bal.khash,
        })
        .into_response(),
        Err(e) => wallet_error_response(e),
    }
}

pub async fn service_transfer(
    State(state): State<AppStateRef>,
    headers: HeaderMap,
    Json(body): Json<wire::ServiceTransferRequest>,
) -> Response {
    let (from_account, idempotency_key) =
        match ledger_ids(&body.from_account, &body.idempotency_key) {
            Ok(ids) => ids,
            Err(r) => return r,
        };
    let to_account = match parse_uuid("to_account", &body.to_account) {
        Ok(id) => id,
        Err(r) => return r,
    };
    let currency = match currency_of(body.currency, None) {
        Ok(c) => c,
        Err(r) => return r,
    };
    let source_kind = match source_kind_of(body.source_kind, None) {
        Ok(s) => s,
        Err(r) => return r,
    };
    if let Err(r) = require_positive_amount(body.amount) {
        return r;
    }
    if let Err(resp) = require_service_role(&state, &headers).await {
        return resp;
    }
    let Some(client) = &state.wallet else {
        return service_unavailable();
    };
    let req = TransferRequest {
        from_account,
        to_account,
        currency,
        amount: body.amount,
        source_kind,
        reason: body.reason,
        ref_type: body.ref_type,
        ref_id: body.ref_id,
        idempotency_key,
    };
    match client.transfer(req).await {
        Ok(()) => {
            invalidate_account_cache(&state, from_account).await;
            invalidate_account_cache(&state, to_account).await;
            StatusCode::NO_CONTENT.into_response()
        }
        Err(e) => wallet_error_response(e),
    }
}

pub async fn service_redeem_coupon(
    State(state): State<AppStateRef>,
    headers: HeaderMap,
    Json(body): Json<wire::RedeemCouponRequest>,
) -> Response {
    let idempotency_key = match parse_uuid("idempotency_key", &body.idempotency_key) {
        Ok(k) => k,
        Err(r) => return r,
    };
    if let Err(resp) = require_service_role(&state, &headers).await {
        return resp;
    }
    let Some(client) = &state.wallet else {
        return service_unavailable();
    };
    match client.redeem_coupon(body.coupon_id, idempotency_key).await {
        Ok(r) => {
            if let Some(account_id) = coupon_account(&state, body.coupon_id).await {
                invalidate_account_cache(&state, account_id).await;
            }
            match redeem_response(r) {
                Ok(body) => Json(body).into_response(),
                Err(e) => jedi_error_response(e),
            }
        }
        Err(e) => wallet_error_response(e),
    }
}

pub async fn service_revoke_coupon(
    State(state): State<AppStateRef>,
    headers: HeaderMap,
    Json(body): Json<wire::ServiceRevokeCouponRequest>,
) -> Response {
    if let Err(resp) = require_service_role(&state, &headers).await {
        return resp;
    }
    let Some(client) = &state.wallet else {
        return service_unavailable();
    };
    match client.revoke_coupon(body.coupon_id, body.reason).await {
        Ok(revoked) => Json(wire::ServiceRevokeCouponResponse { revoked }).into_response(),
        Err(e) => wallet_error_response(e),
    }
}

pub async fn service_verify_balance(
    State(state): State<AppStateRef>,
    headers: HeaderMap,
    Path(account_id): Path<Uuid>,
) -> Response {
    if let Err(resp) = require_service_role(&state, &headers).await {
        return resp;
    }
    let Some(client) = &state.wallet else {
        return service_unavailable();
    };
    match client.verify_balance(account_id).await {
        Ok(v) => Json(wire::ServiceVerifyBalanceResponse {
            account_id: v.account_id.to_string(),
            stored_credits: v.stored_credits,
            ledger_credits: v.ledger_credits,
            stored_khash: v.stored_khash,
            ledger_khash: v.ledger_khash,
            ok: v.ok,
        })
        .into_response(),
        Err(e) => wallet_error_response(e),
    }
}

/// Resolves (or creates) the account first, for callers that know only the
/// user: the MC daily reward and edge functions.
pub async fn service_credit_user(
    State(state): State<AppStateRef>,
    headers: HeaderMap,
    Json(body): Json<wire::ServiceCreditUserRequest>,
) -> Response {
    let (user_id, idempotency_key) = match ledger_ids(&body.user_id, &body.idempotency_key) {
        Ok(ids) => ids,
        Err(r) => return r,
    };
    let currency = match currency_of(body.currency, None) {
        Ok(c) => c,
        Err(r) => return r,
    };
    let source_kind = match source_kind_of(body.source_kind, None) {
        Ok(s) => s,
        Err(r) => return r,
    };
    if let Err(r) = require_positive_amount(body.amount) {
        return r;
    }
    if let Err(resp) = require_service_role(&state, &headers).await {
        return resp;
    }
    let Some(client) = &state.wallet else {
        return service_unavailable();
    };

    let account_id = match client.service_account_for_user(user_id).await {
        Ok(id) => id,
        Err(e) => return wallet_error_response(e),
    };

    let req = CreditRequest {
        account_id,
        currency,
        amount: body.amount,
        source_kind,
        reason: body.reason,
        ref_type: body.ref_type,
        ref_id: body.ref_id,
        idempotency_key,
    };
    match client.credit(req).await {
        Ok(ledger_id) => {
            invalidate_caller_cache(&state, user_id).await;
            invalidate_account_cache(&state, account_id).await;
            Json(wire::ServiceCreditUserResponse {
                account_id: account_id.to_string(),
                ledger_id,
            })
            .into_response()
        }
        Err(e) => wallet_error_response(e),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use http_body_util::BodyExt;
    use jedi::state::kv::{KvCache, KvCacheConfig};
    use std::sync::atomic::{AtomicUsize, Ordering};

    async fn status_and_code(resp: Response) -> (StatusCode, String) {
        let status = resp.status();
        let bytes = resp.into_body().collect().await.unwrap().to_bytes();
        let v: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        (status, v["error"].as_str().unwrap().to_string())
    }

    #[tokio::test]
    async fn wallet_errors_map_to_axum_kbve_statuses() {
        let table = [
            (WalletError::InsufficientFunds, 402, "insufficient_funds"),
            (WalletError::ReplayMismatch, 409, "replay_mismatch"),
            (WalletError::Overflow, 422, "overflow"),
            (WalletError::NotAuthorized, 403, "not_authorized"),
            (WalletError::NotAuthenticated, 401, "not_authenticated"),
            (WalletError::AccountMissing, 404, "account_missing"),
            (WalletError::NullArgument("x".into()), 422, "null_argument"),
            (
                WalletError::InvalidArgument("x".into()),
                400,
                "invalid_argument",
            ),
            (WalletError::NotFound("x".into()), 404, "not_found"),
            (WalletError::Conflict("x".into()), 409, "conflict"),
            (
                WalletError::CouponNotRedeemable("x".into()),
                403,
                "coupon_not_redeemable",
            ),
            (WalletError::CouponExpired, 403, "coupon_expired"),
            (WalletError::Unimplemented("x".into()), 501, "unimplemented"),
            (WalletError::MfaRequired, 403, "mfa_required"),
            (WalletError::Pool("x".into()), 500, "internal"),
            (
                WalletError::Db(diesel::result::Error::NotFound),
                500,
                "internal",
            ),
        ];
        for (err, status, code) in table {
            let resp = wallet_error_response(err);
            let status_got = resp.status();
            let bytes = resp.into_body().collect().await.unwrap().to_bytes();
            let v: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
            assert_eq!(status_got.as_u16(), status, "{code}");
            assert_eq!(v["error"], code);
            if status == 500 {
                assert_eq!(v["message"], INTERNAL_MESSAGE);
            }
        }
    }

    #[tokio::test]
    async fn a_refusal_never_carries_the_database_text() {
        let owner = "0b9a6f3e-2c1d-4e5f-8a7b-9c0d1e2f3a4b";
        let db_text =
            format!("cancel repair refused: item 7 in unsafe state (state=held, owner={owner})");
        for err in [
            WalletError::Conflict(db_text.clone()),
            WalletError::NotFound(db_text.clone()),
            WalletError::InvalidArgument(db_text.clone()),
            WalletError::NullArgument(db_text.clone()),
            WalletError::CouponNotRedeemable(db_text.clone()),
            WalletError::Unimplemented(db_text.clone()),
        ] {
            let resp = wallet_error_response(err);
            let bytes = resp.into_body().collect().await.unwrap().to_bytes();
            let body = String::from_utf8(bytes.to_vec()).unwrap();
            assert!(!body.contains(owner), "{body}");
            assert!(!body.contains("unsafe state"), "{body}");
        }
    }

    #[tokio::test]
    async fn jedi_errors_map_like_axum_kbve() {
        for (err, status, code) in [
            (JediError::Timeout, 408, "timeout"),
            (JediError::Unauthorized, 401, "unauthorized"),
            (JediError::Forbidden, 403, "forbidden"),
            (JediError::NotFound, 404, "not_found"),
            (JediError::BadRequest("x".into()), 400, "invalid_argument"),
            (
                JediError::Database("relation wallet.ledger".into()),
                500,
                "internal",
            ),
        ] {
            let resp = jedi_error_response(err);
            let got = resp.status();
            let bytes = resp.into_body().collect().await.unwrap().to_bytes();
            let v: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
            assert_eq!(got.as_u16(), status);
            assert_eq!(v["error"], code);
            if status == 500 {
                assert_eq!(v["message"], INTERNAL_MESSAGE);
            }
        }
    }

    #[tokio::test]
    async fn amounts_must_be_positive() {
        assert!(require_positive_amount(1).is_ok());
        for amount in [0, -1, i64::MIN] {
            let (status, code) =
                status_and_code(require_positive_amount(amount).unwrap_err()).await;
            assert_eq!(status, StatusCode::BAD_REQUEST);
            assert_eq!(code, "invalid amount");
        }
    }

    #[tokio::test]
    async fn currency_and_source_kind_are_checked() {
        for text in ["credits", "khash"] {
            let v = currency_kind::value(text).unwrap();
            assert_eq!(currency_of(v, None).unwrap().as_pg(), text);
        }
        let v = source_kind::value("purchase").unwrap();
        assert_eq!(source_kind_of(v, None).unwrap().as_pg(), "purchase");
        assert_eq!(currency_of(0, Some("credits")).unwrap().as_pg(), "credits");
        let (status, code) = status_and_code(currency_of(0, None).unwrap_err()).await;
        assert_eq!(
            (status, code.as_str()),
            (StatusCode::BAD_REQUEST, "invalid_argument")
        );
        for body in [
            json!({"account_id": "a", "currency": "usd", "amount": 1,
                "source_kind": "purchase", "idempotency_key": "k"}),
            json!({"account_id": "a", "currency": "credits", "amount": 1,
                "source_kind": "gift", "idempotency_key": "k"}),
        ] {
            assert!(serde_json::from_value::<wire::ServiceCreditRequest>(body).is_err());
        }
    }

    fn l1_only_cache() -> Arc<KvCache> {
        KvCache::new(
            KvCacheConfig {
                namespace: "kbve:cache".into(),
                l1_capacity: std::num::NonZeroUsize::new(16).unwrap(),
                l1_default_ttl: std::time::Duration::from_secs(60),
                l2_default_ttl: std::time::Duration::from_secs(60),
                l2_enabled: false,
            },
            None,
        )
    }

    async fn cached_balance(cache: &KvCache, user: Uuid, fetches: &Arc<AtomicUsize>) -> i64 {
        let fetches = fetches.clone();
        cache
            .get_or_fetch_json_tagged(
                &format!("caller:{user}:balance"),
                None,
                move || async move {
                    Ok::<_, JediError>(fetches.fetch_add(1, Ordering::SeqCst) as i64)
                },
                move |_: &i64| vec![format!("wallet:caller:{user}")],
            )
            .await
            .unwrap()
    }

    #[tokio::test]
    async fn a_write_purges_the_callers_cached_reads() {
        let user = Uuid::new_v4();
        let state = AppState {
            kv: Some(l1_only_cache()),
            ..AppState::default()
        };
        let cache = state.kv.as_ref().unwrap();
        let fetches = Arc::new(AtomicUsize::new(0));

        assert_eq!(cached_balance(cache, user, &fetches).await, 0);
        assert_eq!(cached_balance(cache, user, &fetches).await, 0);

        invalidate_caller_cache(&state, Uuid::new_v4()).await;
        assert_eq!(cached_balance(cache, user, &fetches).await, 0);

        invalidate_caller_cache(&state, user).await;
        assert_eq!(cached_balance(cache, user, &fetches).await, 1);
    }

    #[tokio::test]
    async fn invalidation_without_a_cache_or_cluster_is_a_no_op() {
        let state = AppState::default();
        invalidate_caller_cache(&state, Uuid::new_v4()).await;
        invalidate_account_cache(&state, Uuid::new_v4()).await;
        assert_eq!(coupon_account(&state, 1).await, None);
    }

    #[test]
    fn every_coupon_enum_value_is_in_the_proto() {
        for k in ["credits", "khash", "grant_items", "wallet_promo"] {
            assert!(reward_kind::value(k).is_some(), "{k}");
        }
        for s in ["unredeemed", "redeemed", "expired", "revoked"] {
            assert!(coupon_status::value(s).is_some(), "{s}");
        }
    }

    #[test]
    fn a_coupon_reads_as_it_always_has() {
        let body = json!({
            "coupon_id": 4, "template_code": "WELCOME_KHASH",
            "template_label": "Claim 1000 KHash", "reward_kind": "khash",
            "status": "unredeemed", "reward_payload": {"amount": 1000},
            "granted_at": "2026-12-03T00:00:00+00:00", "expires_at": null,
            "redeemed_at": null
        });
        let item = wire::ListCouponsItem {
            coupon_id: 4,
            template_code: "WELCOME_KHASH".into(),
            template_label: "Claim 1000 KHash".into(),
            reward_kind: reward_kind::value("khash").unwrap(),
            status: coupon_status::value("unredeemed").unwrap(),
            reward_payload: Some(reward_payload(json!({"amount": 1000})).unwrap()),
            granted_at: "2026-12-03T00:00:00+00:00".into(),
            expires_at: None,
            redeemed_at: None,
        };
        assert_eq!(serde_json::to_value(&item).unwrap(), body);
        let cached: wire::ListCouponsItem = serde_json::from_value(body).unwrap();
        assert_eq!(cached, item);
    }

    #[test]
    fn a_payload_key_the_proto_lacks_is_refused() {
        assert!(reward_payload(json!({"amount": 5, "items": []})).is_err());
        assert!(reward_payload(json!({"amount": "5"})).is_err());
        assert_eq!(reward_payload(json!({})).unwrap().amount, None);
    }
}
