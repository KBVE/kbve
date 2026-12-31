//! Rust mirrors of the `wallet` schema enums and rowtypes.
//!
//! Enum text values match the Postgres ENUM labels exactly so they can be
//! passed as TEXT bind params and cast server-side
//! (`$N::wallet.currency_kind`). Keep these in sync with the SQL schema.

use diesel::deserialize::{self, FromSql};
use diesel::pg::{Pg, PgValue};
use diesel::serialize::{self, IsNull, Output, ToSql};
use diesel::sql_types::Text;
use jiff::Timestamp;
use serde::{Deserialize, Serialize};
use std::io::Write;
use uuid::Uuid;

// ---------------------------------------------------------------------------
// Enums
// ---------------------------------------------------------------------------

macro_rules! pg_text_enum {
    (
        $(#[$enum_meta:meta])*
        $name:ident {
            $( $(#[$var_meta:meta])* $variant:ident => $label:literal ),+ $(,)?
        }
    ) => {
        $(#[$enum_meta])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
        #[serde(rename_all = "snake_case")]
        pub enum $name {
            $( $(#[$var_meta])* $variant ),+
        }

        impl $name {
            /// Postgres ENUM label.
            pub fn as_pg(self) -> &'static str {
                match self {
                    $( $name::$variant => $label ),+
                }
            }

            pub fn from_pg(s: &str) -> Option<Self> {
                match s {
                    $( $label => Some($name::$variant) ),+,
                    _ => None,
                }
            }
        }

        impl ToSql<Text, Pg> for $name {
            fn to_sql<'b>(&'b self, out: &mut Output<'b, '_, Pg>) -> serialize::Result {
                out.write_all(self.as_pg().as_bytes())?;
                Ok(IsNull::No)
            }
        }

        impl FromSql<Text, Pg> for $name {
            fn from_sql(value: PgValue<'_>) -> deserialize::Result<Self> {
                let s = std::str::from_utf8(value.as_bytes())?;
                $name::from_pg(s).ok_or_else(|| {
                    format!("unknown {} value: {s}", stringify!($name)).into()
                })
            }
        }
    };
}

pg_text_enum! {
    /// `wallet.currency_kind`
    CurrencyKind {
        Credits => "credits",
        Khash   => "khash",
    }
}

pg_text_enum! {
    /// `wallet.account_kind`
    AccountKind {
        User     => "user",
        Guild    => "guild",
        Treasury => "treasury",
        Escrow   => "escrow",
        System   => "system",
    }
}

pg_text_enum! {
    /// `wallet.source_kind`
    SourceKind {
        Reward             => "reward",
        Purchase           => "purchase",
        Refund             => "refund",
        Admin              => "admin",
        Coupon             => "coupon",
        MarketBuy          => "market_buy",
        MarketSell         => "market_sell",
        MarketFee          => "market_fee",
        Transfer           => "transfer",
        FirecrackerSession => "firecracker_session",
        Topup              => "topup",
    }
}

pg_text_enum! {
    /// `wallet.reward_kind`
    RewardKind {
        Credits     => "credits",
        Khash       => "khash",
        GrantItems  => "grant_items",
        WalletPromo => "wallet_promo",
    }
}

pg_text_enum! {
    /// `wallet.coupon_status`
    CouponStatus {
        Unredeemed => "unredeemed",
        Redeemed   => "redeemed",
        Expired    => "expired",
        Revoked    => "revoked",
    }
}

pg_text_enum! {
    /// `wallet.listing_status`
    ListingStatus {
        Active    => "active",
        Sold      => "sold",
        Cancelled => "cancelled",
        Expired   => "expired",
    }
}

pg_text_enum! {
    /// `wallet.bid_status`
    BidStatus {
        Active    => "active",
        Outbid    => "outbid",
        Won       => "won",
        Refunded  => "refunded",
        Cancelled => "cancelled",
    }
}

// ---------------------------------------------------------------------------
// Request payloads (input to service ops)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CreditRequest {
    pub account_id: Uuid,
    pub currency: CurrencyKind,
    pub amount: i64,
    pub source_kind: SourceKind,
    pub reason: Option<String>,
    pub ref_type: Option<String>,
    pub ref_id: Option<i64>,
    pub idempotency_key: Uuid,
}

pub type DebitRequest = CreditRequest;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TransferRequest {
    pub from_account: Uuid,
    pub to_account: Uuid,
    pub currency: CurrencyKind,
    pub amount: i64,
    pub source_kind: SourceKind,
    pub reason: Option<String>,
    pub ref_type: Option<String>,
    pub ref_id: Option<i64>,
    pub idempotency_key: Uuid,
}

// ---------------------------------------------------------------------------
// Response rows
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BalanceRow {
    pub account_id: Uuid,
    pub credits: i64,
    pub khash: i64,
    pub updated_at: Timestamp,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CouponSummary {
    pub coupon_id: i64,
    pub template_code: String,
    pub template_label: String,
    pub reward_kind: RewardKind,
    pub reward_payload: serde_json::Value,
    pub status: CouponStatus,
    pub granted_at: Timestamp,
    pub expires_at: Option<Timestamp>,
    pub redeemed_at: Option<Timestamp>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RedeemResult {
    pub success: bool,
    pub reward_kind: RewardKind,
    pub reward_payload: serde_json::Value,
    pub ledger_id: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VerifyBalanceRow {
    pub account_id: Uuid,
    pub stored_credits: i64,
    pub ledger_credits: i64,
    pub stored_khash: i64,
    pub ledger_khash: i64,
    pub ok: bool,
}

// ---------------------------------------------------------------------------
// Marketplace
// ---------------------------------------------------------------------------

/// Public browse row. Wallet account UUIDs other than the seller are
/// redacted by the SQL proxy; the wire shape matches
/// `public.proxy_market_list_active_readonly`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MarketListingRow {
    pub listing_id: i64,
    pub seller_account: Uuid,
    pub item_ref: serde_json::Value,
    pub currency: CurrencyKind,
    pub buy_now_price: Option<i64>,
    pub min_bid: Option<i64>,
    pub current_bid: Option<i64>,
    pub expires_at: Timestamp,
    pub created_at: Timestamp,
}

/// Detail view including up to 50 most recent bids as a JSONB array.
/// Bidder UUIDs + settled_at + ledger ids are redacted by the SQL proxy.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MarketListingDetail {
    pub listing_id: i64,
    pub seller_account: Uuid,
    pub item_ref: serde_json::Value,
    pub currency: CurrencyKind,
    pub buy_now_price: Option<i64>,
    pub min_bid: Option<i64>,
    pub current_bid: Option<i64>,
    pub current_bid_id: Option<i64>,
    pub listing_status: ListingStatus,
    pub expires_at: Timestamp,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
    pub settled_at: Option<Timestamp>,
    pub bids: serde_json::Value,
}

/// Seller-scoped listing row. Authenticated only; can carry
/// current_bid_account + buyer_account since the caller owns the row.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MarketMyListingRow {
    pub listing_id: i64,
    pub item_ref: serde_json::Value,
    pub currency: CurrencyKind,
    pub buy_now_price: Option<i64>,
    pub min_bid: Option<i64>,
    pub current_bid: Option<i64>,
    pub current_bid_account: Option<Uuid>,
    pub buyer_account: Option<Uuid>,
    pub listing_status: ListingStatus,
    pub expires_at: Timestamp,
    pub created_at: Timestamp,
    pub settled_at: Option<Timestamp>,
}

/// Bidder-scoped bid row. Authenticated only.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MarketMyBidRow {
    pub bid_id: i64,
    pub listing_id: i64,
    pub amount: i64,
    pub bid_status: BidStatus,
    pub placed_at: Timestamp,
    pub settled_at: Option<Timestamp>,
    pub escrow_ledger_id: i64,
    pub refund_ledger_id: Option<i64>,
}

/// Write-side payload for `proxy_market_create_listing_with_item`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MarketCreateListingRequest {
    pub src_item_id: Uuid,
    #[serde(default)]
    pub qty: Option<i64>,
    pub buy_now_price: Option<i64>,
    pub min_bid: Option<i64>,
    pub expires_at: Timestamp,
    pub idempotency_key: Uuid,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MarketPlaceBidRequest {
    pub listing_id: i64,
    pub amount: i64,
    pub idempotency_key: Uuid,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MarketBuyNowRequest {
    pub listing_id: i64,
    pub idempotency_key: Uuid,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MarketCancelListingRequest {
    pub listing_id: i64,
    pub reason: Option<String>,
}

// ---------------------------------------------------------------------------
// Store
// ---------------------------------------------------------------------------

/// Public catalog row. Matches `public.proxy_store_catalog_readonly`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StoreProductRow {
    pub product_id: Uuid,
    pub slug: String,
    pub title: String,
    pub description: Option<String>,
    pub price: i64,
    pub currency: CurrencyKind,
    pub fulfillment: String,
    pub asset_ref: serde_json::Value,
    pub variant_count: i64,
    pub created_at: Timestamp,
}

/// A concrete purchasable SKU. Matches a `variants[]` element from
/// `public.proxy_store_product_detail_readonly`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StoreVariantRow {
    pub variant_id: Uuid,
    pub sku: String,
    pub attributes: serde_json::Value,
    pub price: i64,
    pub stock: Option<i64>,
}

/// Product detail: the product plus its active variants.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StoreProductDetail {
    pub product: StoreProductRow,
    pub variants: Vec<StoreVariantRow>,
}

/// Staff write payload — upsert a product by slug.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StoreUpsertProduct {
    pub slug: String,
    pub title: String,
    pub description: Option<String>,
    pub price: i64,
    pub fulfillment: String,
    pub asset_ref: serde_json::Value,
    pub status: String,
}

/// Staff write payload — upsert a variant by sku.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StoreUpsertVariant {
    pub product_id: Uuid,
    pub sku: String,
    pub attributes: serde_json::Value,
    pub price: i64,
    pub stock: Option<i64>,
    pub status: String,
}

/// Caller-scoped order row. Matches `proxy_store_my_orders_readonly`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StoreOrderRow {
    pub order_id: i64,
    pub product_id: Uuid,
    pub variant_id: Option<Uuid>,
    pub qty: i64,
    pub product_slug: String,
    pub product_title: String,
    pub variant_sku: String,
    pub unit_price: i64,
    pub currency: CurrencyKind,
    pub fulfillment: String,
    pub credits_amount: i64,
    pub status: String,
    pub tracking: serde_json::Value,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

/// Staff order row — adds account + shipping address.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StoreOrderStaffRow {
    pub order_id: i64,
    pub account_id: Uuid,
    pub product_id: Uuid,
    pub variant_id: Option<Uuid>,
    pub qty: i64,
    pub credits_amount: i64,
    pub status: String,
    pub shipping_address: serde_json::Value,
    pub tracking: serde_json::Value,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

/// What a buy costs: the total charged, and in what.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct StoreTotal {
    pub total: i64,
    pub currency: CurrencyKind,
}

/// Physical/both purchase payload.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StoreBuyPhysical {
    pub variant_id: Uuid,
    pub qty: i64,
    pub shipping_address: serde_json::Value,
    pub idempotency_key: Uuid,
    /// As shown to the buyer; a new order without it is refused.
    pub expected: Option<StoreTotal>,
}

/// Staff order-advance payload.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StoreAdvanceOrder {
    pub order_id: i64,
    pub to_status: String,
    pub tracking: serde_json::Value,
    pub note: Option<String>,
}

/// Caller-owned product. Matches `public.proxy_store_my_entitlements_readonly`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StoreEntitlementRow {
    pub item_id: Uuid,
    pub slug: String,
    pub product_id: Uuid,
    pub title: Option<String>,
    pub granted_at: Timestamp,
}

/// Caller-scoped digital receipt. Matches `proxy_store_my_purchases_readonly`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StorePurchaseRow {
    pub purchase_id: i64,
    pub product_id: Uuid,
    pub slug: String,
    pub title: String,
    pub item_id: Uuid,
    pub price: i64,
    pub currency: CurrencyKind,
    pub result_kind: String,
    pub ledger_id: Option<i64>,
    pub created_at: Timestamp,
}

/// Caller-owned inventory row. Matches `public.proxy_inventory_list_held`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InventoryItemRow {
    pub item_id: Uuid,
    pub kind: String,
    pub ref_: String,
    pub qty: i64,
    pub nbt: serde_json::Value,
    pub state: String,
    pub created_at: Timestamp,
}

/// Write-side payload for `public.proxy_store_buy`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StoreBuyRequest {
    pub slug: String,
    pub idempotency_key: Uuid,
    /// As shown to the buyer; a new purchase without it is refused.
    pub expected: Option<StoreTotal>,
}

// ---------------------------------------------------------------------------
// Firecracker session billing
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FirecrackerHoldRow {
    pub vm_id: String,
    pub account_id: Uuid,
    pub amount: i64,
    pub watermark: i64,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FirecrackerPlaceHoldRequest {
    pub account_id: Uuid,
    pub vm_id: String,
    pub amount: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FirecrackerSettleRequest {
    pub vm_id: String,
    pub final_amount: i64,
    pub idempotency_key: Uuid,
    pub reason: Option<String>,
}

pg_text_enum! {
    /// `wallet.firecracker_settle` status column.
    FirecrackerSettleStatus {
        Settled            => "settled",
        SettledCapped      => "settled_capped",
        ReleasedZeroCharge => "released_zero_charge",
        AlreadyMissing     => "already_missing",
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FirecrackerSettleResult {
    pub status: FirecrackerSettleStatus,
    pub ledger_id: Option<i64>,
    pub account_id: Option<Uuid>,
    pub reserved_amount: i64,
    pub debited_amount: i64,
    pub released_amount: i64,
}

pg_text_enum! {
    /// `wallet.firecracker_deployment.destroy_reason`
    FirecrackerDestroyReason {
        User         => "user",
        IdleSweep    => "idle_sweep",
        Crash        => "crash",
        PodShutdown  => "pod_shutdown",
        Admin        => "admin",
    }
}

pg_text_enum! {
    /// `wallet.firecracker_deployment.visibility`
    FirecrackerDeploymentVisibility {
        Staff  => "staff",
        Public => "public",
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FirecrackerDeploymentRow {
    pub id: i64,
    pub vm_id: String,
    pub account_id: Uuid,
    pub rootfs: String,
    pub entrypoint: String,
    pub http_port: i32,
    pub visibility: FirecrackerDeploymentVisibility,
    pub vcpu_count: i16,
    pub mem_size_mib: i32,
    pub idle_ttl_secs: i32,
    pub spec: serde_json::Value,
    pub created_at: Timestamp,
    pub destroyed_at: Option<Timestamp>,
    pub destroy_reason: Option<FirecrackerDestroyReason>,
    pub settled_ledger_id: Option<i64>,
    pub credits_spent: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FirecrackerRecordDeploymentRequest {
    pub vm_id: String,
    pub account_id: Uuid,
    pub rootfs: String,
    pub entrypoint: String,
    pub http_port: i32,
    pub visibility: FirecrackerDeploymentVisibility,
    pub vcpu_count: i16,
    pub mem_size_mib: i32,
    pub idle_ttl_secs: i32,
    pub spec: serde_json::Value,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FirecrackerMarkDestroyedRequest {
    pub vm_id: String,
    pub destroy_reason: FirecrackerDestroyReason,
    pub settled_ledger_id: Option<i64>,
    pub credits_spent: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FirecrackerDeploymentStats {
    pub total_deployments: i64,
    pub live_deployments: i64,
    pub total_credits_spent: i64,
    pub earliest_deployment_at: Option<Timestamp>,
    pub latest_deployment_at: Option<Timestamp>,
}
