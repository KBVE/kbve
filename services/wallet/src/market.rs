//! Browse routes are anon and read through `proxy_market_*_readonly`; the
//! rest resolve the caller, and the proxies authorize by seller/bidder
//! ownership under `auth.uid()`.

use std::sync::Arc;

use axum::{
    Json,
    extract::{Path, Query, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
};
use jedi::entity::error::JediError;
use kbve::wallet::{
    MarketBuyNowRequest, MarketCancelListingRequest, MarketCreateListingRequest,
    MarketPlaceBidRequest,
};
use kbve_proto::enum_text::{bid_status, listing_status};
use kbve_proto::kbve::wallet::v1 as wire;
use uuid::Uuid;

use crate::auth::{resolve_reader, resolve_user};
use crate::ledger::enum_value;
use crate::proto_json::{answer, currency, from_json, parse_cursor, parse_time, parse_uuid};
use crate::state::AppState;
use crate::time::rfc3339;
use crate::wallet::{
    invalidate_account_cache, invalidate_caller_cache, service_unavailable, wallet_error_response,
};

type AppStateRef = Arc<AppState>;

const DEFAULT_PAGE_LIMIT: i32 = 25;
const MAX_PAGE_LIMIT: i32 = 100;

pub fn clamp_limit(raw: Option<i32>) -> i32 {
    raw.unwrap_or(DEFAULT_PAGE_LIMIT).clamp(1, MAX_PAGE_LIMIT)
}

fn listing_state(text: &str) -> Result<i32, JediError> {
    enum_value("listing_status", text.into(), listing_status::value)
}

pub async fn list_active(
    State(state): State<AppStateRef>,
    Query(q): Query<wire::MarketListingsRequest>,
) -> Response {
    let before = match parse_cursor("before_created_at", q.before_created_at.as_deref()) {
        Ok(t) => t,
        Err(resp) => return resp,
    };
    let Some(client) = &state.wallet else {
        return service_unavailable();
    };
    match client
        .market_list_active(clamp_limit(q.limit), before, q.before_id)
        .await
    {
        Ok(rows) => answer(
            rows.into_iter()
                .map(|r| {
                    Ok(wire::MarketListing {
                        listing_id: r.listing_id,
                        seller_account: r.seller_account.to_string(),
                        item_ref: Some(from_json("item_ref", r.item_ref)?),
                        currency: currency(r.currency.as_pg())?,
                        buy_now_price: r.buy_now_price,
                        min_bid: r.min_bid,
                        current_bid: r.current_bid,
                        expires_at: rfc3339(r.expires_at),
                        created_at: rfc3339(r.created_at),
                    })
                })
                .collect::<Result<Vec<_>, JediError>>(),
        ),
        Err(e) => wallet_error_response(e),
    }
}

pub async fn listing_detail(
    State(state): State<AppStateRef>,
    Path(listing_id): Path<i64>,
) -> Response {
    let Some(client) = &state.wallet else {
        return service_unavailable();
    };
    match client.market_listing_detail(listing_id).await {
        Ok(d) => answer(listing_detail_wire(d)),
        Err(e) => wallet_error_response(e),
    }
}

fn listing_detail_wire(
    d: kbve::wallet::MarketListingDetail,
) -> Result<wire::MarketListingDetail, JediError> {
    Ok(wire::MarketListingDetail {
        listing_id: d.listing_id,
        seller_account: d.seller_account.to_string(),
        item_ref: Some(from_json("item_ref", d.item_ref)?),
        currency: currency(d.currency.as_pg())?,
        buy_now_price: d.buy_now_price,
        min_bid: d.min_bid,
        current_bid: d.current_bid,
        current_bid_id: d.current_bid_id,
        listing_status: listing_state(d.listing_status.as_pg())?,
        expires_at: rfc3339(d.expires_at),
        created_at: rfc3339(d.created_at),
        updated_at: rfc3339(d.updated_at),
        settled_at: d.settled_at.map(rfc3339),
        bids: from_json("bids", d.bids)?,
    })
}

pub async fn me_listings(
    State(state): State<AppStateRef>,
    headers: HeaderMap,
    Query(q): Query<wire::MarketListingsRequest>,
) -> Response {
    let before = match parse_cursor("before_created_at", q.before_created_at.as_deref()) {
        Ok(t) => t,
        Err(resp) => return resp,
    };
    let user_id = match resolve_reader(&state, &headers).await {
        Ok(id) => id,
        Err(resp) => return resp,
    };
    let Some(client) = &state.wallet else {
        return service_unavailable();
    };
    match client
        .market_my_listings(user_id, clamp_limit(q.limit), before, q.before_id)
        .await
    {
        Ok(rows) => answer(
            rows.into_iter()
                .map(|r| {
                    Ok(wire::MarketMyListing {
                        listing_id: r.listing_id,
                        item_ref: Some(from_json("item_ref", r.item_ref)?),
                        currency: currency(r.currency.as_pg())?,
                        buy_now_price: r.buy_now_price,
                        min_bid: r.min_bid,
                        current_bid: r.current_bid,
                        current_bid_account: r.current_bid_account.map(|u| u.to_string()),
                        buyer_account: r.buyer_account.map(|u| u.to_string()),
                        listing_status: listing_state(r.listing_status.as_pg())?,
                        expires_at: rfc3339(r.expires_at),
                        created_at: rfc3339(r.created_at),
                        settled_at: r.settled_at.map(rfc3339),
                    })
                })
                .collect::<Result<Vec<_>, JediError>>(),
        ),
        Err(e) => wallet_error_response(e),
    }
}

pub async fn me_bids(
    State(state): State<AppStateRef>,
    headers: HeaderMap,
    Query(q): Query<wire::MarketBidsRequest>,
) -> Response {
    let before = match parse_cursor("before_placed_at", q.before_placed_at.as_deref()) {
        Ok(t) => t,
        Err(resp) => return resp,
    };
    let user_id = match resolve_reader(&state, &headers).await {
        Ok(id) => id,
        Err(resp) => return resp,
    };
    let Some(client) = &state.wallet else {
        return service_unavailable();
    };
    match client
        .market_my_bids(user_id, clamp_limit(q.limit), before, q.before_id)
        .await
    {
        Ok(rows) => answer(
            rows.into_iter()
                .map(|r| {
                    Ok(wire::MarketMyBid {
                        bid_id: r.bid_id,
                        listing_id: r.listing_id,
                        amount: r.amount,
                        bid_status: enum_value(
                            "bid_status",
                            r.bid_status.as_pg().into(),
                            bid_status::value,
                        )?,
                        placed_at: rfc3339(r.placed_at),
                        settled_at: r.settled_at.map(rfc3339),
                        escrow_ledger_id: r.escrow_ledger_id,
                        refund_ledger_id: r.refund_ledger_id,
                    })
                })
                .collect::<Result<Vec<_>, JediError>>(),
        ),
        Err(e) => wallet_error_response(e),
    }
}

pub fn reject_non_positive(field: &str) -> Response {
    (
        StatusCode::BAD_REQUEST,
        Json(serde_json::json!({
            "error": "invalid_argument",
            "message": format!("{field} must be a positive integer"),
        })),
    )
        .into_response()
}

/// The SQL guards these too, but a negative price must never reach escrow
/// arithmetic.
#[allow(clippy::result_large_err)]
fn check_listing_amounts(body: &wire::MarketCreateListingRequest) -> Result<(), Response> {
    if let Some(q) = body.qty
        && q <= 0
    {
        return Err(reject_non_positive("qty"));
    }
    for (field, val) in [
        ("buy_now_price", body.buy_now_price),
        ("min_bid", body.min_bid),
    ] {
        if matches!(val, Some(v) if v <= 0) {
            return Err(reject_non_positive(field));
        }
    }
    Ok(())
}

pub async fn create_listing(
    State(state): State<AppStateRef>,
    headers: HeaderMap,
    Json(body): Json<wire::MarketCreateListingRequest>,
) -> Response {
    let src_item_id = match parse_uuid("src_item_id", &body.src_item_id) {
        Ok(v) => v,
        Err(resp) => return resp,
    };
    let expires_at = match parse_time("expires_at", &body.expires_at) {
        Ok(v) => v,
        Err(resp) => return resp,
    };
    let idempotency_key = match parse_uuid("idempotency_key", &body.idempotency_key) {
        Ok(v) => v,
        Err(resp) => return resp,
    };
    let user_id = match resolve_user(&state, &headers).await {
        Ok(id) => id,
        Err(resp) => return resp,
    };
    if let Err(resp) = check_listing_amounts(&body) {
        return resp;
    }
    let Some(client) = &state.wallet else {
        return service_unavailable();
    };
    let req = MarketCreateListingRequest {
        src_item_id,
        qty: body.qty,
        buy_now_price: body.buy_now_price,
        min_bid: body.min_bid,
        expires_at,
        idempotency_key,
    };
    match client.market_create_listing(user_id, req).await {
        Ok(id) => {
            invalidate_caller_cache(&state, user_id).await;
            Json(wire::MarketId { id }).into_response()
        }
        Err(e) => wallet_error_response(e),
    }
}

pub async fn place_bid(
    State(state): State<AppStateRef>,
    headers: HeaderMap,
    Path(listing_id): Path<i64>,
    Json(body): Json<wire::MarketPlaceBidRequest>,
) -> Response {
    let idempotency_key = match parse_uuid("idempotency_key", &body.idempotency_key) {
        Ok(k) => k,
        Err(resp) => return resp,
    };
    let user_id = match resolve_user(&state, &headers).await {
        Ok(id) => id,
        Err(resp) => return resp,
    };
    if body.amount <= 0 {
        return reject_non_positive("amount");
    }
    let Some(client) = &state.wallet else {
        return service_unavailable();
    };
    let req = MarketPlaceBidRequest {
        listing_id,
        amount: body.amount,
        idempotency_key,
    };
    let parties = listing_parties(&state, listing_id).await;
    match client.market_place_bid(user_id, req).await {
        Ok(id) => {
            invalidate_caller_cache(&state, user_id).await;
            if let Some(outbid) = parties.and_then(|p| p.bidder) {
                invalidate_account_cache(&state, outbid).await;
            }
            Json(wire::MarketId { id }).into_response()
        }
        Err(e) => wallet_error_response(e),
    }
}

pub async fn buy_now(
    State(state): State<AppStateRef>,
    headers: HeaderMap,
    Path(listing_id): Path<i64>,
    Json(body): Json<wire::MarketBuyNowRequest>,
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
    let req = MarketBuyNowRequest {
        listing_id,
        idempotency_key,
    };
    let parties = listing_parties(&state, listing_id).await;
    match client.market_buy_now(user_id, req).await {
        Ok(id) => {
            invalidate_caller_cache(&state, user_id).await;
            if let Some(p) = parties {
                invalidate_account_cache(&state, p.seller).await;
                if let Some(refunded) = p.bidder {
                    invalidate_account_cache(&state, refunded).await;
                }
            }
            Json(wire::MarketId { id }).into_response()
        }
        Err(e) => wallet_error_response(e),
    }
}

pub async fn cancel_listing(
    State(state): State<AppStateRef>,
    headers: HeaderMap,
    Path(listing_id): Path<i64>,
    Json(body): Json<wire::MarketCancelListingRequest>,
) -> Response {
    let user_id = match resolve_user(&state, &headers).await {
        Ok(id) => id,
        Err(resp) => return resp,
    };
    let Some(client) = &state.wallet else {
        return service_unavailable();
    };
    let req = MarketCancelListingRequest {
        listing_id,
        reason: body.reason,
    };
    let parties = listing_parties(&state, listing_id).await;
    match client.market_cancel_listing(user_id, req).await {
        Ok(()) => {
            invalidate_caller_cache(&state, user_id).await;
            if let Some(refunded) = parties.and_then(|p| p.bidder) {
                invalidate_account_cache(&state, refunded).await;
            }
            StatusCode::NO_CONTENT.into_response()
        }
        Err(e) => wallet_error_response(e),
    }
}

struct ListingParties {
    seller: Uuid,
    bidder: Option<Uuid>,
}

/// Read before the write: the bidder a write refunds or outbids is the one
/// standing when it starts. From the primary, since a replica can trail the
/// latest bid. A bid landing in between is left to the cache TTL.
async fn listing_parties(state: &AppState, listing_id: i64) -> Option<ListingParties> {
    let cluster = state.pg.as_ref()?;
    let conn = match cluster.write().await {
        Ok(c) => c,
        Err(e) => {
            tracing::warn!(error = %e, listing_id, "[market] listing parties: no connection");
            return None;
        }
    };
    match conn
        .query_opt(
            "SELECT seller_account, current_bid_account FROM wallet.listing WHERE id = $1",
            &[&listing_id],
        )
        .await
    {
        Ok(row) => row.map(|r| ListingParties {
            seller: r.get(0),
            bidder: r.get(1),
        }),
        Err(e) => {
            tracing::warn!(error = %e, listing_id, "[market] listing parties lookup failed");
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_page_size_is_clamped_to_1_through_100_default_25() {
        assert_eq!(clamp_limit(None), 25);
        assert_eq!(clamp_limit(Some(0)), 1);
        assert_eq!(clamp_limit(Some(-3)), 1);
        assert_eq!(clamp_limit(Some(100)), 100);
        assert_eq!(clamp_limit(Some(101)), 100);
        assert_eq!(clamp_limit(Some(i32::MAX)), 100);
    }

    fn listing(
        qty: Option<i64>,
        buy_now: Option<i64>,
        min_bid: Option<i64>,
    ) -> wire::MarketCreateListingRequest {
        wire::MarketCreateListingRequest {
            src_item_id: Uuid::nil().to_string(),
            qty,
            buy_now_price: buy_now,
            min_bid,
            expires_at: rfc3339(jiff::Timestamp::now()),
            idempotency_key: Uuid::nil().to_string(),
        }
    }

    #[test]
    fn listing_amounts_must_be_positive_when_present() {
        assert!(check_listing_amounts(&listing(None, None, None)).is_ok());
        assert!(check_listing_amounts(&listing(Some(1), Some(1), Some(1))).is_ok());
        for body in [
            listing(Some(0), None, None),
            listing(None, Some(0), None),
            listing(None, None, Some(-1)),
        ] {
            assert_eq!(
                check_listing_amounts(&body).unwrap_err().status(),
                StatusCode::BAD_REQUEST
            );
        }
    }

    #[test]
    fn every_market_enum_value_is_in_the_proto() {
        for v in ["active", "sold", "cancelled", "expired"] {
            assert!(listing_status::value(v).is_some(), "{v}");
        }
        for v in ["active", "outbid", "won", "refunded", "cancelled"] {
            assert!(bid_status::value(v).is_some(), "{v}");
        }
    }

    #[test]
    fn an_escrowed_item_ref_reads_as_it_always_has() {
        let db = serde_json::json!({
            "kind": "mc_item", "id": "diamond_sword", "qty": 1,
            "instance_id": "0b7c1a52-7d0e-4a8e-9a54-3f0c1d2e9b11",
            "nbt": {"Enchantments": [{"id": "sharpness", "lvl": 5}]}
        });
        let item: wire::ItemRef = from_json("item_ref", db.clone()).unwrap();
        assert_eq!(serde_json::to_value(&item).unwrap(), db);
    }

    #[test]
    fn a_legacy_item_ref_gains_nulls_and_a_numeric_id_reads_as_text() {
        let item: wire::ItemRef = from_json(
            "item_ref",
            serde_json::json!({"kind": "store_item", "id": 7}),
        )
        .unwrap();
        assert_eq!(
            serde_json::to_value(&item).unwrap(),
            serde_json::json!({"kind": "store_item", "id": "7", "qty": null,
                               "instance_id": null, "nbt": null})
        );
    }

    #[test]
    fn an_item_ref_key_the_proto_lacks_is_refused() {
        let r: Result<wire::ItemRef, _> = from_json(
            "item_ref",
            serde_json::json!({"kind": "mc_item", "id": "x", "colour": "red"}),
        );
        assert!(r.is_err());
    }

    #[test]
    fn a_listing_detail_reads_as_it_always_has() {
        let detail = wire::MarketListingDetail {
            listing_id: 1,
            seller_account: Uuid::nil().to_string(),
            item_ref: Some(
                from_json(
                    "item_ref",
                    serde_json::json!({"kind": "mc_item", "id": "stone"}),
                )
                .unwrap(),
            ),
            currency: currency("khash").unwrap(),
            buy_now_price: Some(10),
            min_bid: None,
            current_bid: None,
            current_bid_id: None,
            listing_status: listing_state("cancelled").unwrap(),
            expires_at: "2026-12-10T00:00:00+00:00".into(),
            created_at: "2026-12-03T00:00:00+00:00".into(),
            updated_at: "2026-12-03T00:00:00+00:00".into(),
            settled_at: None,
            bids: from_json(
                "bids",
                serde_json::json!([{"bid_id": 3, "amount": 9, "status": "outbid",
                                    "placed_at": "2026-12-03T01:02:03.456789+00:00"}]),
            )
            .unwrap(),
        };
        let v = serde_json::to_value(&detail).unwrap();
        assert_eq!(v["currency"], "khash");
        assert_eq!(v["listing_status"], "cancelled");
        assert_eq!(
            v["bids"],
            serde_json::json!([{"bid_id": 3, "amount": 9, "status": "outbid",
                                "placed_at": "2026-12-03T01:02:03.456789+00:00"}])
        );
        assert_eq!(v["min_bid"], serde_json::Value::Null);
    }
}
