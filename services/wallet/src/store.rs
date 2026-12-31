//! The catalog is anon. Purchases debit credits authoritatively and mint an
//! `inventory.item`; the ownership check makes a re-buy idempotent.

use std::sync::Arc;

use axum::{
    Json,
    extract::{Path, Query, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
};
use jedi::entity::error::JediError;
use kbve::wallet::{
    CurrencyKind, StoreAdvanceOrder, StoreBuyPhysical, StoreBuyRequest, StoreTotal,
    StoreUpsertProduct, StoreUpsertVariant, WalletClient, WalletError,
};
use kbve_proto::enum_text::{
    catalog_status, currency_kind, fulfillment, item_state, order_status, purchase_result,
};
use kbve_proto::kbve::wallet::v1 as wire;
use serde_json::json;
use uuid::Uuid;

use crate::auth::{require_service_role, require_staff, resolve_reader, resolve_user};
use crate::ledger::enum_value;
use crate::proto_json::{
    answer, currency, from_json, invalid_argument, named, parse_cursor, parse_uuid,
};
use crate::state::AppState;
use crate::time::rfc3339;
use crate::wallet::{
    invalidate_account_cache, invalidate_caller_cache, jedi_error_response, service_unavailable,
    wallet_error_response,
};

type AppStateRef = Arc<AppState>;

pub const DEFAULT_PAGE_LIMIT: i32 = 50;
pub const MAX_RECEIPT_LIMIT: i32 = 100;
pub const MAX_INVENTORY_LIMIT: i32 = 200;
pub const MAX_STAFF_ORDER_LIMIT: i32 = 200;

pub fn page_limit(raw: Option<i32>, max: i32) -> i32 {
    raw.unwrap_or(DEFAULT_PAGE_LIMIT).clamp(1, max)
}

fn not_found() -> Response {
    (StatusCode::NOT_FOUND, Json(json!({"error": "not_found"}))).into_response()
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

fn blank_slug() -> Response {
    wallet_error_response(WalletError::InvalidArgument("slug is required".into()))
}

/// What the buyer was shown; `None` when the request leaves out either half.
#[allow(clippy::result_large_err)]
fn expected(total: Option<i64>, currency: i32) -> Result<Option<StoreTotal>, Response> {
    let Some(total) = total.filter(|_| currency != 0) else {
        return Ok(None);
    };
    let name = named("expected_currency", currency, currency_kind::name, None)?;
    match CurrencyKind::from_pg(&name) {
        Some(currency) => Ok(Some(StoreTotal { total, currency })),
        None => Err(invalid_argument("expected_currency is unknown".into())),
    }
}

/// 422 and a whole sentence, because a page that predates `expected_total`
/// shows a 422's message as it is, and calls a 409 out of stock.
fn buy_error(err: WalletError) -> Response {
    let WalletError::PriceChanged { unit_price, now } = err else {
        return wallet_error_response(err);
    };
    let currency = match currency(now.currency.as_pg()) {
        Ok(c) => c,
        Err(e) => return jedi_error_response(e),
    };
    tracing::info!(
        unit_price,
        total = now.total,
        "store buy refused at another price"
    );
    (
        StatusCode::UNPROCESSABLE_ENTITY,
        Json(wire::StorePriceChanged {
            error: "price_changed".into(),
            message: "This is not the price you were shown, so nothing was charged. Reload the page to see the price now.".into(),
            unit_price,
            total: now.total,
            currency,
        }),
    )
        .into_response()
}

/// A request's JSON object text; the field's adapter has refused anything else.
fn object(text: &str) -> serde_json::Value {
    serde_json::from_str(text).unwrap_or_else(|_| json!({}))
}

fn message_json<T: serde::Serialize>(v: Option<T>) -> serde_json::Value {
    v.and_then(|v| serde_json::to_value(v).ok())
        .unwrap_or_else(|| json!({}))
}

fn product_wire(p: kbve::wallet::StoreProductRow) -> Result<wire::StoreProduct, JediError> {
    Ok(wire::StoreProduct {
        product_id: p.product_id.to_string(),
        slug: p.slug,
        title: p.title,
        description: p.description,
        price: p.price,
        currency: currency(p.currency.as_pg())?,
        fulfillment: enum_value("fulfillment", p.fulfillment, fulfillment::value)?,
        asset_ref: p.asset_ref.to_string(),
        variant_count: p.variant_count,
        created_at: rfc3339(p.created_at),
    })
}

fn entitlement_wire(r: kbve::wallet::StoreEntitlementRow) -> wire::StoreEntitlement {
    wire::StoreEntitlement {
        item_id: r.item_id.to_string(),
        slug: r.slug,
        product_id: r.product_id.to_string(),
        title: r.title,
        granted_at: rfc3339(r.granted_at),
    }
}

fn order_state(text: String) -> Result<i32, JediError> {
    enum_value("order status", text, order_status::value)
}

fn order_wire(r: kbve::wallet::StoreOrderRow) -> Result<wire::StoreOrder, JediError> {
    Ok(wire::StoreOrder {
        order_id: r.order_id,
        product_id: r.product_id.to_string(),
        variant_id: r.variant_id.map(|u| u.to_string()),
        qty: r.qty,
        product_slug: r.product_slug,
        product_title: r.product_title,
        variant_sku: r.variant_sku,
        unit_price: r.unit_price,
        currency: currency(r.currency.as_pg())?,
        fulfillment: enum_value("fulfillment", r.fulfillment, fulfillment::value)?,
        credits_amount: r.credits_amount,
        status: order_state(r.status)?,
        tracking: Some(from_json("tracking", r.tracking)?),
        created_at: rfc3339(r.created_at),
        updated_at: rfc3339(r.updated_at),
    })
}

fn staff_order_wire(
    r: kbve::wallet::StoreOrderStaffRow,
) -> Result<wire::StoreStaffOrder, JediError> {
    Ok(wire::StoreStaffOrder {
        order_id: r.order_id,
        account_id: r.account_id.to_string(),
        product_id: r.product_id.to_string(),
        variant_id: r.variant_id.map(|u| u.to_string()),
        qty: r.qty,
        credits_amount: r.credits_amount,
        status: order_state(r.status)?,
        shipping_address: Some(from_json("shipping_address", r.shipping_address)?),
        tracking: Some(from_json("tracking", r.tracking)?),
        created_at: rfc3339(r.created_at),
        updated_at: rfc3339(r.updated_at),
    })
}

fn purchase_wire(r: kbve::wallet::StorePurchaseRow) -> Result<wire::StorePurchase, JediError> {
    Ok(wire::StorePurchase {
        purchase_id: r.purchase_id,
        product_id: r.product_id.to_string(),
        slug: r.slug,
        title: r.title,
        item_id: r.item_id.to_string(),
        price: r.price,
        currency: currency(r.currency.as_pg())?,
        result_kind: enum_value("result_kind", r.result_kind, purchase_result::value)?,
        ledger_id: r.ledger_id,
        created_at: rfc3339(r.created_at),
    })
}

fn inventory_wire(r: kbve::wallet::InventoryItemRow) -> Result<wire::InventoryItem, JediError> {
    Ok(wire::InventoryItem {
        item_id: r.item_id.to_string(),
        kind: r.kind,
        r#ref: r.ref_,
        qty: r.qty,
        nbt: (!r.nbt.is_null()).then(|| r.nbt.to_string()),
        state: enum_value("item state", r.state, item_state::value)?,
        created_at: rfc3339(r.created_at),
    })
}

pub async fn list_products(State(state): State<AppStateRef>) -> Response {
    let Some(client) = &state.wallet else {
        return service_unavailable();
    };
    match client.store_catalog().await {
        Ok(rows) => answer(
            rows.into_iter()
                .map(product_wire)
                .collect::<Result<Vec<_>, _>>(),
        ),
        Err(e) => wallet_error_response(e),
    }
}

pub async fn my_entitlements(State(state): State<AppStateRef>, headers: HeaderMap) -> Response {
    let user_id = match resolve_reader(&state, &headers).await {
        Ok(id) => id,
        Err(resp) => return resp,
    };
    let Some(client) = &state.wallet else {
        return service_unavailable();
    };
    match client.store_my_entitlements(user_id).await {
        Ok(rows) => {
            Json(rows.into_iter().map(entitlement_wire).collect::<Vec<_>>()).into_response()
        }
        Err(e) => wallet_error_response(e),
    }
}

pub async fn buy(
    State(state): State<AppStateRef>,
    headers: HeaderMap,
    Path(slug): Path<String>,
    Json(body): Json<wire::StoreBuyRequest>,
) -> Response {
    let idempotency_key = match parse_uuid("idempotency_key", &body.idempotency_key) {
        Ok(k) => k,
        Err(resp) => return resp,
    };
    let expected = match expected(body.expected_total, body.expected_currency) {
        Ok(e) => e,
        Err(resp) => return resp,
    };
    let user_id = match resolve_user(&state, &headers).await {
        Ok(id) => id,
        Err(resp) => return resp,
    };
    if slug.trim().is_empty() {
        return blank_slug();
    }
    let Some(client) = &state.wallet else {
        return service_unavailable();
    };
    let req = StoreBuyRequest {
        slug,
        idempotency_key,
        expected,
    };
    match client.store_buy(user_id, req).await {
        Ok(item_id) => {
            invalidate_caller_cache(&state, user_id).await;
            Json(wire::StoreItem {
                item_id: item_id.to_string(),
            })
            .into_response()
        }
        Err(e) => buy_error(e),
    }
}

/// For the discordsh `/wm store buy` command, which knows only the Discord id.
pub async fn service_buy_discord(
    State(state): State<AppStateRef>,
    headers: HeaderMap,
    Json(body): Json<wire::StoreBuyDiscordRequest>,
) -> Response {
    let idempotency_key = match parse_uuid("idempotency_key", &body.idempotency_key) {
        Ok(k) => k,
        Err(resp) => return resp,
    };
    let expected = match expected(body.expected_total, body.expected_currency) {
        Ok(e) => e,
        Err(resp) => return resp,
    };
    if let Err(resp) = require_service_role(&state, &headers).await {
        return resp;
    }
    if body.slug.trim().is_empty() {
        return blank_slug();
    }
    let Some(client) = &state.wallet else {
        return service_unavailable();
    };

    let user_id = match client.user_for_discord_id(&body.discord_id).await {
        Ok(Some(u)) => u,
        Ok(None) => return discord_not_linked(),
        Err(e) => return wallet_error_response(e),
    };

    let req = StoreBuyRequest {
        slug: body.slug,
        idempotency_key,
        expected,
    };
    match client.store_buy(user_id, req).await {
        Ok(item_id) => {
            invalidate_caller_cache(&state, user_id).await;
            Json(wire::StoreItemDiscord {
                user_id: user_id.to_string(),
                item_id: item_id.to_string(),
            })
            .into_response()
        }
        Err(e) => buy_error(e),
    }
}

pub async fn service_inventory_discord(
    State(state): State<AppStateRef>,
    headers: HeaderMap,
    Json(body): Json<wire::StoreInventoryDiscordRequest>,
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

    match client.store_my_entitlements(user_id).await {
        Ok(rows) => Json(wire::StoreInventoryDiscord {
            user_id: user_id.to_string(),
            items: rows.into_iter().map(entitlement_wire).collect(),
        })
        .into_response(),
        Err(e) => wallet_error_response(e),
    }
}

pub async fn product_detail(
    State(state): State<AppStateRef>,
    Path(slug): Path<String>,
) -> Response {
    let Some(client) = &state.wallet else {
        return service_unavailable();
    };
    match client.store_product_detail(slug).await {
        Ok(Some(d)) => answer(product_detail_wire(d)),
        Ok(None) => not_found(),
        Err(e) => wallet_error_response(e),
    }
}

fn product_detail_wire(
    d: kbve::wallet::StoreProductDetail,
) -> Result<wire::StoreProductDetail, JediError> {
    Ok(wire::StoreProductDetail {
        product: Some(product_wire(d.product)?),
        variants: d
            .variants
            .into_iter()
            .map(|v| wire::StoreVariant {
                variant_id: v.variant_id.to_string(),
                sku: v.sku,
                attributes: v.attributes.to_string(),
                price: v.price,
                stock: v.stock,
            })
            .collect(),
    })
}

pub async fn staff_upsert_product(
    State(state): State<AppStateRef>,
    headers: HeaderMap,
    Json(body): Json<wire::StoreUpsertProductRequest>,
) -> Response {
    let fulfillment = match named(
        "fulfillment",
        body.fulfillment,
        fulfillment::name,
        Some("digital"),
    ) {
        Ok(f) => f,
        Err(resp) => return resp,
    };
    let status = match named("status", body.status, catalog_status::name, Some("active")) {
        Ok(s) => s,
        Err(resp) => return resp,
    };
    if let Err(resp) = require_staff(&state, &headers).await {
        return resp;
    }
    let Some(client) = &state.wallet else {
        return service_unavailable();
    };
    let req = StoreUpsertProduct {
        slug: body.slug,
        title: body.title,
        description: body.description,
        price: body.price,
        fulfillment,
        asset_ref: object(&body.asset_ref),
        status,
    };
    match client.store_upsert_product(req).await {
        Ok(id) => Json(wire::StoreId { id: id.to_string() }).into_response(),
        Err(e) => wallet_error_response(e),
    }
}

pub async fn staff_set_product_status(
    State(state): State<AppStateRef>,
    headers: HeaderMap,
    Path(product_id): Path<Uuid>,
    Json(body): Json<wire::StoreStatusRequest>,
) -> Response {
    let status = match named("status", body.status, catalog_status::name, None) {
        Ok(s) => s,
        Err(resp) => return resp,
    };
    if let Err(resp) = require_staff(&state, &headers).await {
        return resp;
    }
    let Some(client) = &state.wallet else {
        return service_unavailable();
    };
    match client.store_set_product_status(product_id, status).await {
        Ok(()) => StatusCode::NO_CONTENT.into_response(),
        Err(e) => wallet_error_response(e),
    }
}

pub async fn staff_upsert_variant(
    State(state): State<AppStateRef>,
    headers: HeaderMap,
    Path(product_id): Path<Uuid>,
    Json(body): Json<wire::StoreUpsertVariantRequest>,
) -> Response {
    let status = match named("status", body.status, catalog_status::name, Some("active")) {
        Ok(s) => s,
        Err(resp) => return resp,
    };
    if let Err(resp) = require_staff(&state, &headers).await {
        return resp;
    }
    let Some(client) = &state.wallet else {
        return service_unavailable();
    };
    let req = StoreUpsertVariant {
        product_id,
        sku: body.sku,
        attributes: object(&body.attributes),
        price: body.price,
        stock: body.stock,
        status,
    };
    match client.store_upsert_variant(req).await {
        Ok(id) => Json(wire::StoreId { id: id.to_string() }).into_response(),
        Err(e) => wallet_error_response(e),
    }
}

pub async fn staff_set_variant_status(
    State(state): State<AppStateRef>,
    headers: HeaderMap,
    Path(variant_id): Path<Uuid>,
    Json(body): Json<wire::StoreStatusRequest>,
) -> Response {
    let status = match named("status", body.status, catalog_status::name, None) {
        Ok(s) => s,
        Err(resp) => return resp,
    };
    if let Err(resp) = require_staff(&state, &headers).await {
        return resp;
    }
    let Some(client) = &state.wallet else {
        return service_unavailable();
    };
    match client.store_set_variant_status(variant_id, status).await {
        Ok(()) => StatusCode::NO_CONTENT.into_response(),
        Err(e) => wallet_error_response(e),
    }
}

pub async fn buy_physical(
    State(state): State<AppStateRef>,
    headers: HeaderMap,
    Path(variant_id): Path<Uuid>,
    Json(body): Json<wire::StoreBuyPhysicalRequest>,
) -> Response {
    let idempotency_key = match parse_uuid("idempotency_key", &body.idempotency_key) {
        Ok(k) => k,
        Err(resp) => return resp,
    };
    let expected = match expected(body.expected_total, body.expected_currency) {
        Ok(e) => e,
        Err(resp) => return resp,
    };
    let user_id = match resolve_user(&state, &headers).await {
        Ok(id) => id,
        Err(resp) => return resp,
    };
    let Some(client) = &state.wallet else {
        return service_unavailable();
    };
    let req = StoreBuyPhysical {
        variant_id,
        qty: body.qty.unwrap_or(1),
        shipping_address: message_json(body.shipping_address),
        idempotency_key,
        expected,
    };
    match client.store_buy_physical(user_id, req).await {
        Ok(order_id) => {
            invalidate_caller_cache(&state, user_id).await;
            Json(wire::StoreOrderId { order_id }).into_response()
        }
        Err(e) => buy_error(e),
    }
}

pub async fn my_orders(
    State(state): State<AppStateRef>,
    headers: HeaderMap,
    Query(q): Query<wire::StoreReceiptsRequest>,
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
        .store_my_orders(
            user_id,
            page_limit(q.limit, MAX_RECEIPT_LIMIT),
            before,
            q.before_id,
        )
        .await
    {
        Ok(rows) => answer(
            rows.into_iter()
                .map(order_wire)
                .collect::<Result<Vec<_>, _>>(),
        ),
        Err(e) => wallet_error_response(e),
    }
}

/// Digital receipts; `/me/orders` holds only physical/both buys.
pub async fn my_purchases(
    State(state): State<AppStateRef>,
    headers: HeaderMap,
    Query(q): Query<wire::StoreReceiptsRequest>,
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
        .store_my_purchases(
            user_id,
            page_limit(q.limit, MAX_RECEIPT_LIMIT),
            before,
            q.before_id,
        )
        .await
    {
        Ok(rows) => answer(
            rows.into_iter()
                .map(purchase_wire)
                .collect::<Result<Vec<_>, _>>(),
        ),
        Err(e) => wallet_error_response(e),
    }
}

/// The canonical ownership read: every kind, not just store items, and
/// listing escrow alongside held.
pub async fn my_inventory(
    State(state): State<AppStateRef>,
    headers: HeaderMap,
    Query(q): Query<wire::InventoryItemsRequest>,
) -> Response {
    let before = match parse_cursor("before_created_at", q.before_created_at.as_deref()) {
        Ok(t) => t,
        Err(resp) => return resp,
    };
    let before_id = match q.before_id.as_deref() {
        Some(t) => match parse_uuid("before_id", t) {
            Ok(id) => Some(id),
            Err(resp) => return resp,
        },
        None => None,
    };
    let user_id = match resolve_reader(&state, &headers).await {
        Ok(id) => id,
        Err(resp) => return resp,
    };
    let Some(client) = &state.wallet else {
        return service_unavailable();
    };
    match client
        .inventory_my_items(
            user_id,
            page_limit(q.limit, MAX_INVENTORY_LIMIT),
            before,
            before_id,
        )
        .await
    {
        Ok(rows) => answer(
            rows.into_iter()
                .map(inventory_wire)
                .collect::<Result<Vec<_>, _>>(),
        ),
        Err(e) => wallet_error_response(e),
    }
}

pub async fn staff_list_orders(
    State(state): State<AppStateRef>,
    headers: HeaderMap,
    Query(q): Query<wire::StoreStaffOrdersRequest>,
) -> Response {
    let status = match q.status {
        Some(s) => match named("status", s, order_status::name, None) {
            Ok(s) => Some(s),
            Err(resp) => return resp,
        },
        None => None,
    };
    if let Err(resp) = require_staff(&state, &headers).await {
        return resp;
    }
    let Some(client) = &state.wallet else {
        return service_unavailable();
    };
    match client
        .store_list_orders(
            status,
            page_limit(q.limit, MAX_STAFF_ORDER_LIMIT),
            q.before_id,
        )
        .await
    {
        Ok(rows) => answer(
            rows.into_iter()
                .map(staff_order_wire)
                .collect::<Result<Vec<_>, _>>(),
        ),
        Err(e) => wallet_error_response(e),
    }
}

pub async fn staff_advance_order(
    State(state): State<AppStateRef>,
    headers: HeaderMap,
    Path(order_id): Path<i64>,
    Json(body): Json<wire::StoreAdvanceOrderRequest>,
) -> Response {
    let to_status = match named("to_status", body.to_status, order_status::name, None) {
        Ok(s) => s,
        Err(resp) => return resp,
    };
    if let Err(resp) = require_staff(&state, &headers).await {
        return resp;
    }
    let Some(client) = &state.wallet else {
        return service_unavailable();
    };
    let req = StoreAdvanceOrder {
        order_id,
        to_status,
        tracking: message_json(body.tracking),
        note: body.note,
    };
    match client.store_advance_order(req).await {
        Ok(()) => StatusCode::NO_CONTENT.into_response(),
        Err(e) => wallet_error_response(e),
    }
}

pub async fn staff_refund_order(
    State(state): State<AppStateRef>,
    headers: HeaderMap,
    Path(order_id): Path<i64>,
    Json(body): Json<wire::StoreRefundOrderRequest>,
) -> Response {
    if let Err(resp) = require_staff(&state, &headers).await {
        return resp;
    }
    let Some(client) = &state.wallet else {
        return service_unavailable();
    };
    match client.store_refund_order(order_id, body.reason).await {
        Ok(()) => {
            if let Some(account_id) = order_account(client, order_id).await {
                invalidate_account_cache(&state, account_id).await;
            }
            StatusCode::NO_CONTENT.into_response()
        }
        Err(e) => wallet_error_response(e),
    }
}

/// The staff listing is keyset-paged on `order_id < before_id`, so a page of
/// one before `order_id + 1` is the order itself; it reuses a function the
/// service role already executes rather than reading `store.order` directly.
async fn order_account(client: &WalletClient, order_id: i64) -> Option<Uuid> {
    let before_id = order_id.checked_add(1)?;
    match client.store_list_orders(None, 1, Some(before_id)).await {
        Ok(rows) => rows
            .into_iter()
            .find(|r| r.order_id == order_id)
            .map(|r| r.account_id),
        Err(e) => {
            tracing::warn!(error = %e, order_id, "[store] refund account lookup failed");
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn receipt_pages_clamp_to_1_through_100_default_50() {
        assert_eq!(page_limit(None, MAX_RECEIPT_LIMIT), 50);
        assert_eq!(page_limit(Some(0), MAX_RECEIPT_LIMIT), 1);
        assert_eq!(page_limit(Some(-1), MAX_RECEIPT_LIMIT), 1);
        assert_eq!(page_limit(Some(100), MAX_RECEIPT_LIMIT), 100);
        assert_eq!(page_limit(Some(101), MAX_RECEIPT_LIMIT), 100);
    }

    #[test]
    fn inventory_and_staff_pages_clamp_to_1_through_200_default_50() {
        for max in [MAX_INVENTORY_LIMIT, MAX_STAFF_ORDER_LIMIT] {
            assert_eq!(page_limit(None, max), 50);
            assert_eq!(page_limit(Some(0), max), 1);
            assert_eq!(page_limit(Some(200), max), 200);
            assert_eq!(page_limit(Some(201), max), 200);
            assert_eq!(page_limit(Some(i32::MAX), max), 200);
        }
    }

    /// Every value Postgres can hold reads as one the proto names.
    #[test]
    fn every_store_enum_value_is_in_the_proto() {
        for s in ["digital", "physical", "both"] {
            assert!(fulfillment::value(s).is_some(), "{s}");
        }
        for s in ["active", "hidden", "retired"] {
            assert!(catalog_status::value(s).is_some(), "{s}");
        }
        for s in [
            "paid",
            "processing",
            "shipped",
            "delivered",
            "cancelled",
            "refunded",
        ] {
            assert!(order_status::value(s).is_some(), "{s}");
        }
        for s in ["minted", "already_owned"] {
            assert!(purchase_result::value(s).is_some(), "{s}");
        }
        for s in [
            "held",
            "listing_escrow",
            "transit_in",
            "transit_out",
            "consumed",
        ] {
            assert!(item_state::value(s).is_some(), "{s}");
        }
    }

    #[test]
    fn a_request_enum_left_unset_takes_its_default_or_is_refused() {
        assert_eq!(
            named("f", 0, fulfillment::name, Some("digital")).unwrap(),
            "digital"
        );
        assert_eq!(named("s", 3, order_status::name, None).unwrap(), "shipped");
        let resp = named("s", 0, order_status::name, None).unwrap_err();
        assert_eq!(resp.status(), StatusCode::BAD_REQUEST);
    }

    #[test]
    fn an_order_reads_as_it_always_has() {
        let now = jiff::Timestamp::now();
        let row = kbve::wallet::StoreOrderStaffRow {
            order_id: 7,
            account_id: Uuid::nil(),
            product_id: Uuid::nil(),
            variant_id: None,
            qty: 1,
            credits_amount: 50,
            status: "shipped".into(),
            shipping_address: json!({"name": "A", "line1": "1 Road", "city": "C",
                "region": "R", "postal_code": "P", "country": "US"}),
            tracking: json!({"carrier": "UPS", "number": "1Z", "url": null}),
            created_at: now,
            updated_at: now,
        };
        let v = serde_json::to_value(staff_order_wire(row).unwrap()).unwrap();
        assert_eq!(v["status"], "shipped");
        assert_eq!(v["variant_id"], serde_json::Value::Null);
        assert_eq!(
            v["tracking"],
            json!({"carrier": "UPS", "number": "1Z", "url": null})
        );
        assert_eq!(v["shipping_address"]["line2"], serde_json::Value::Null);
        assert_eq!(v["shipping_address"]["country"], "US");
    }

    #[test]
    fn an_order_with_no_tracking_yet_reads_as_empty_tracking() {
        let t: wire::Tracking = from_json("tracking", json!({})).unwrap();
        assert_eq!(t, wire::Tracking::default());
    }

    #[test]
    fn json_objects_round_trip_as_objects() {
        let now = jiff::Timestamp::now();
        let row = kbve::wallet::InventoryItemRow {
            item_id: Uuid::nil(),
            kind: "mc_item".into(),
            ref_: "diamond".into(),
            qty: 3,
            nbt: serde_json::Value::Null,
            state: "listing_escrow".into(),
            created_at: now,
        };
        let v = serde_json::to_value(inventory_wire(row).unwrap()).unwrap();
        assert_eq!(v["ref"], "diamond");
        assert_eq!(v["nbt"], serde_json::Value::Null);
        assert_eq!(v["state"], "listing_escrow");

        let body: wire::StoreUpsertProductRequest =
            serde_json::from_value(json!({"slug": "hat", "title": "Hat", "price": 5})).unwrap();
        assert_eq!(object(&body.asset_ref), json!({}));
        assert_eq!(body.fulfillment, 0);
        let body: wire::StoreUpsertProductRequest = serde_json::from_value(
            json!({"slug": "hat", "title": "Hat", "price": 5, "asset_ref": {"img": "a.png"}}),
        )
        .unwrap();
        assert_eq!(object(&body.asset_ref), json!({"img": "a.png"}));
        assert!(
            serde_json::from_value::<wire::StoreUpsertProductRequest>(
                json!({"slug": "hat", "title": "Hat", "price": 5, "asset_ref": [1]})
            )
            .is_err()
        );
    }
}

#[cfg(test)]
#[path = "store_tests.rs"]
mod buy_tests;
