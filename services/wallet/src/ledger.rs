//! Caller-scoped pages over `wallet.ledger`. The row scope lives in the
//! `WHERE account_id = (… user_id = auth.uid() …)` clause, so no query
//! parameter can widen it to another account.

use std::sync::Arc;

use axum::{
    Json,
    extract::{Query, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
};
use jedi::entity::error::JediError;
use jedi::state::pg::PgCallerReadFut;
use kbve_proto::enum_text::{currency_kind, source_kind};
use kbve_proto::kbve::wallet::v1 as wire;
use serde_json::json;
use uuid::Uuid;

use crate::auth::resolve_reader;
use crate::state::AppState;
use crate::time::{PgTs, rfc3339};

type AppStateRef = Arc<AppState>;

const DEFAULT_LIMIT: i64 = 50;
const MAX_LIMIT: i64 = 100;
const DEFAULT_MARKET_KINDS: &[&str] = &["market_buy", "market_sell", "market_fee"];

pub async fn me_ledger(
    State(state): State<AppStateRef>,
    headers: HeaderMap,
    Query(q): Query<wire::LedgerRequest>,
) -> Response {
    let user_id = match resolve_reader(&state, &headers).await {
        Ok(id) => id,
        Err(resp) => return resp,
    };

    let Some(cluster) = &state.pg else {
        return service_unavailable();
    };

    let params = match LedgerParams::from_query(q) {
        Ok(p) => p,
        Err(resp) => return resp,
    };

    let result = match &state.kv {
        Some(cache) => {
            let key = cache_key(user_id, &params);
            cluster
                .cached_caller_read_tagged(
                    cache,
                    &key,
                    None,
                    user_id,
                    None,
                    move |tx| -> PgCallerReadFut<'_, wire::LedgerPage> {
                        Box::pin(ledger_query(tx, params))
                    },
                    move |_: &wire::LedgerPage| vec![format!("wallet:caller:{user_id}")],
                )
                .await
        }
        None => {
            cluster
                .with_caller_read(
                    user_id,
                    None,
                    move |tx| -> PgCallerReadFut<'_, wire::LedgerPage> {
                        Box::pin(ledger_query(tx, params))
                    },
                )
                .await
        }
    };

    match result {
        Ok(page) => Json(page).into_response(),
        Err(e) => ledger_error_response(e),
    }
}

fn cache_key(user_id: Uuid, p: &LedgerParams) -> String {
    let kinds = p
        .source_kinds
        .as_ref()
        .map(|v| v.join(","))
        .unwrap_or_else(|| "*".to_string());
    let currency = p.currency.as_deref().unwrap_or("*");
    let bca = p
        .before_created_at
        .map(|t| rfc3339(t.0))
        .unwrap_or_else(|| "head".into());
    let bid = p
        .before_id
        .map(|n| n.to_string())
        .unwrap_or_else(|| "0".into());
    format!(
        "caller:{user_id}:ledger:limit={}:bca={bca}:bid={bid}:kinds={kinds}:cur={currency}",
        p.limit
    )
}

#[derive(Debug)]
struct LedgerParams {
    limit: i64,
    before_created_at: Option<PgTs>,
    before_id: Option<i64>,
    source_kinds: Option<Vec<String>>,
    currency: Option<String>,
}

impl LedgerParams {
    #[allow(clippy::result_large_err)]
    fn from_query(q: wire::LedgerRequest) -> Result<Self, Response> {
        let limit = q
            .limit
            .map(|v| v.clamp(1, MAX_LIMIT))
            .unwrap_or(DEFAULT_LIMIT);

        let before_created_at = match q
            .before_created_at
            .as_deref()
            .map(str::parse::<jiff::Timestamp>)
        {
            None => None,
            Some(Ok(t)) => Some(PgTs(t)),
            Some(Err(_)) => {
                return Err(bad_request(
                    "invalid_cursor",
                    "before_created_at must be an RFC 3339 time",
                ));
            }
        };
        match (before_created_at, q.before_id) {
            (Some(_), None) | (None, Some(_)) => {
                return Err(bad_request(
                    "invalid_cursor",
                    "before_created_at and before_id must be supplied together",
                ));
            }
            _ => {}
        }
        if let Some(id) = q.before_id
            && id <= 0
        {
            return Err(bad_request("invalid_cursor", "before_id must be positive"));
        }

        let source_kinds = match q.source_kinds.as_deref().map(|s| s.trim()) {
            Some("") => {
                return Err(bad_request(
                    "invalid_source_kinds",
                    "source_kinds cannot be empty; omit the parameter to use defaults or pass `all` to widen to the full ledger",
                ));
            }
            Some(s) if s.eq_ignore_ascii_case("all") => None,
            Some(s) => Some(split_csv(s)),
            None => Some(DEFAULT_MARKET_KINDS.iter().map(|s| s.to_string()).collect()),
        };

        let currency = match q.currency.as_deref().map(|s| s.trim()) {
            Some("") | None => None,
            Some(c) => {
                let lower = c.to_ascii_lowercase();
                if lower != "credits" && lower != "khash" {
                    return Err(bad_request(
                        "invalid_currency",
                        "currency must be `credits` or `khash`",
                    ));
                }
                Some(lower)
            }
        };

        Ok(Self {
            limit,
            before_created_at,
            before_id: q.before_id,
            source_kinds,
            currency,
        })
    }
}

fn split_csv(s: &str) -> Vec<String> {
    s.split(',')
        .map(|p| p.trim().to_string())
        .filter(|p| !p.is_empty())
        .collect()
}

async fn ledger_query(
    tx: &jedi::state::pg::tokio_postgres::Transaction<'_>,
    params: LedgerParams,
) -> Result<wire::LedgerPage, JediError> {
    let sql = "
        SELECT
            id,
            currency::text,
            delta,
            balance_after,
            source_kind::text,
            reason,
            ref_type,
            ref_id,
            created_at
          FROM wallet.ledger
         WHERE account_id = (
                   SELECT id FROM wallet.account
                    WHERE user_id = auth.uid()
                      AND kind = 'user'
               )
           AND ($1::text[] IS NULL OR source_kind::text = ANY ($1::text[]))
           AND ($2::text IS NULL OR currency::text = $2::text)
           AND (
                $3::timestamptz IS NULL
                OR created_at < $3::timestamptz
                OR (created_at = $3::timestamptz AND id < $4::bigint)
               )
         ORDER BY created_at DESC, id DESC
         LIMIT $5::bigint
    ";
    let rows = tx
        .query(
            sql,
            &[
                &params.source_kinds,
                &params.currency,
                &params.before_created_at,
                &params.before_id,
                &params.limit,
            ],
        )
        .await
        .map_err(JediError::from)?;

    let rows = rows
        .iter()
        .map(|r| {
            let created_at: PgTs = r.get(8);
            Ok(wire::LedgerRow {
                ledger_id: r.get(0),
                currency: enum_value("currency", r.get(1), currency_kind::value)?,
                delta: r.get(2),
                balance_after: r.get(3),
                source_kind: enum_value("source_kind", r.get(4), source_kind::value)?,
                reason: r.get(5),
                ref_type: r.get(6),
                ref_id: r.get(7),
                created_at: rfc3339(created_at.0),
            })
        })
        .collect::<Result<Vec<_>, JediError>>()?;

    let next_cursor = if rows.len() as i64 == params.limit {
        rows.last().map(|last| wire::LedgerCursor {
            before_created_at: last.created_at.clone(),
            before_id: last.ledger_id,
        })
    } else {
        None
    };

    Ok(wire::LedgerPage { rows, next_cursor })
}

/// A database enum's text as the proto value; a value the proto lacks is drift, not data.
pub(crate) fn enum_value(
    what: &str,
    text: String,
    value: fn(&str) -> Option<i32>,
) -> Result<i32, JediError> {
    value(&text).ok_or_else(|| {
        JediError::Internal(std::borrow::Cow::Owned(format!(
            "{what} {text:?} is not in kbve.wallet.v1"
        )))
    })
}

fn service_unavailable() -> Response {
    (
        StatusCode::SERVICE_UNAVAILABLE,
        Json(json!({"error": "PgCluster unavailable"})),
    )
        .into_response()
}

fn bad_request(code: &str, message: &str) -> Response {
    (
        StatusCode::BAD_REQUEST,
        Json(json!({ "error": code, "message": message })),
    )
        .into_response()
}

fn ledger_error_response(err: JediError) -> Response {
    let mut body_message = err.to_string();
    let (status, code) = match &err {
        JediError::Timeout => (StatusCode::REQUEST_TIMEOUT, "timeout"),
        JediError::Unauthorized => (StatusCode::UNAUTHORIZED, "unauthorized"),
        JediError::Forbidden => (StatusCode::FORBIDDEN, "forbidden"),
        JediError::NotFound => (StatusCode::NOT_FOUND, "not_found"),
        JediError::BadRequest(_) => (StatusCode::BAD_REQUEST, "invalid_argument"),
        _ => {
            tracing::error!(error = %err, "ledger query failed");
            body_message = crate::wallet::INTERNAL_MESSAGE.to_string();
            (StatusCode::INTERNAL_SERVER_ERROR, "internal")
        }
    };
    (
        status,
        Json(json!({ "error": code, "message": body_message })),
    )
        .into_response()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn query(limit: Option<i64>) -> wire::LedgerRequest {
        wire::LedgerRequest {
            limit,
            before_created_at: None,
            before_id: None,
            source_kinds: None,
            currency: None,
        }
    }

    #[test]
    fn the_page_size_is_clamped_to_1_through_100_default_50() {
        for (raw, want) in [
            (None, 50),
            (Some(0), 1),
            (Some(-5), 1),
            (Some(1), 1),
            (Some(100), 100),
            (Some(101), 100),
            (Some(i64::MAX), 100),
        ] {
            assert_eq!(LedgerParams::from_query(query(raw)).unwrap().limit, want);
        }
    }

    #[test]
    fn source_kinds_default_to_the_market_trio_and_all_widens() {
        let p = LedgerParams::from_query(query(None)).unwrap();
        assert_eq!(
            p.source_kinds.unwrap(),
            ["market_buy", "market_sell", "market_fee"]
        );
        let mut q = query(None);
        q.source_kinds = Some(" ALL ".into());
        assert!(LedgerParams::from_query(q).unwrap().source_kinds.is_none());
        let mut q = query(None);
        q.source_kinds = Some("reward, ,refund".into());
        assert_eq!(
            LedgerParams::from_query(q).unwrap().source_kinds.unwrap(),
            ["reward", "refund"]
        );
    }

    #[test]
    fn malformed_filters_are_400() {
        let mut q = query(None);
        q.source_kinds = Some("  ".into());
        assert_eq!(
            LedgerParams::from_query(q).unwrap_err().status(),
            StatusCode::BAD_REQUEST
        );
        let mut q = query(None);
        q.currency = Some("usd".into());
        assert_eq!(
            LedgerParams::from_query(q).unwrap_err().status(),
            StatusCode::BAD_REQUEST
        );
        let mut q = query(None);
        q.before_id = Some(5);
        assert_eq!(
            LedgerParams::from_query(q).unwrap_err().status(),
            StatusCode::BAD_REQUEST
        );
        let mut q = query(None);
        q.before_id = Some(0);
        q.before_created_at = Some(rfc3339(jiff::Timestamp::now()));
        assert_eq!(
            LedgerParams::from_query(q).unwrap_err().status(),
            StatusCode::BAD_REQUEST
        );
        let mut q = query(None);
        q.currency = Some(" KHash ".into());
        assert_eq!(
            LedgerParams::from_query(q).unwrap().currency.as_deref(),
            Some("khash")
        );
    }

    #[test]
    fn the_cache_key_matches_axum_kbve() {
        let user = Uuid::nil();
        let p = LedgerParams::from_query(query(None)).unwrap();
        assert_eq!(
            cache_key(user, &p),
            "caller:00000000-0000-0000-0000-000000000000:ledger:limit=50:bca=head:bid=0:kinds=market_buy,market_sell,market_fee:cur=*"
        );
    }

    /// Every value of wallet.currency_kind and wallet.source_kind
    /// (schemas/sql/schema/wallet/wallet_core.sql and its ADD VALUE migrations).
    #[test]
    fn every_database_enum_value_is_in_the_proto() {
        for c in ["credits", "khash"] {
            assert!(currency_kind::value(c).is_some(), "{c}");
        }
        for k in [
            "reward",
            "purchase",
            "refund",
            "admin",
            "coupon",
            "market_buy",
            "market_sell",
            "market_fee",
            "transfer",
            "referral",
            "firecracker_session",
            "topup",
        ] {
            assert!(source_kind::value(k).is_some(), "{k}");
        }
        assert!(enum_value("currency", "gold".into(), currency_kind::value).is_err());
    }

    #[test]
    fn a_row_reads_as_it_always_has() {
        let row = wire::LedgerRow {
            ledger_id: 7,
            currency: currency_kind::value("khash").unwrap(),
            delta: -5,
            balance_after: 95,
            source_kind: source_kind::value("market_fee").unwrap(),
            reason: None,
            ref_type: Some("listing".into()),
            ref_id: Some(3),
            created_at: "2026-12-03T00:00:00+00:00".into(),
        };
        assert_eq!(
            serde_json::to_value(&row).unwrap(),
            json!({
                "ledger_id": 7, "currency": "khash", "delta": -5, "balance_after": 95,
                "source_kind": "market_fee", "reason": null, "ref_type": "listing",
                "ref_id": 3, "created_at": "2026-12-03T00:00:00+00:00"
            })
        );
    }
}
