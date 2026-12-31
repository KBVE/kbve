//! The SQLSTATE behind each RAISE in the wallet, store and inventory functions,
//! found by its format string, since diesel hands back the message but not the code.

/// The matching format with the most literal text wins, so caller text inside
/// a `%` cannot pass the message off as a shorter format's.
pub(super) fn raise_of(msg: &str) -> Option<(&'static str, &'static str)> {
    RAISED
        .iter()
        .filter(|(_, format)| matches_format(format, msg))
        .max_by_key(|(_, format)| format.len() - format.matches('%').count())
        .copied()
}

/// Trigger guards: reaching one is a bug in our own SQL, never a caller's mistake.
pub(super) const BROKEN_INVARIANTS: &[&str] = &[
    "store.order_event is append-only",
    "wallet.contract_event is append-only; % blocked",
    "wallet.audit_log is append-only; % blocked",
    "wallet.ledger is append-only; % blocked",
];

/// `staff._check_actor_permission` raises these with no ERRCODE.
pub(super) const STAFF_REFUSALS: &[&str] = &[
    "Actor % is not a staff member",
    "Actor % lacks required permission 0x%",
];

pub(super) fn is_staff_refusal(msg: &str) -> bool {
    STAFF_REFUSALS.iter().any(|f| matches_format(f, msg))
}

/// `%` stands for zero or more characters: an empty argument renders as nothing.
fn matches_format(format: &str, msg: &str) -> bool {
    let Some((head, rest)) = format.split_once('%') else {
        return format == msg;
    };
    let Some(tail) = msg.strip_prefix(head) else {
        return false;
    };
    tail.char_indices()
        .map(|(i, _)| i)
        .chain(std::iter::once(tail.len()))
        .any(|i| matches_format(rest, &tail[i..]))
}

/// Mirrors `schemas/sql/schema/{wallet,store}/*.sql` and
/// `inventory/inventory_rpcs.sql`; codes diesel already names as a
/// `DatabaseErrorKind` (23503, 23505, 23514, 40001) are left out.
pub(super) const RAISED: &[(&str, &str)] = &[
    (
        "0A000",
        "grant_items rewards not yet wired (mc.pending_grant pending)",
    ),
    ("0A000", "reward_kind % not implemented"),
    ("0A000", "store.order_event is append-only"),
    ("22001", "note exceeds 2000 characters"),
    ("22001", "reason exceeds 2000 characters"),
    ("22001", "reason exceeds 500 chars"),
    ("22003", "credit would overflow BIGINT balance for %"),
    ("22003", "milestone total overflows"),
    ("22003", "order amount overflow"),
    ("22003", "total plus arbiter_fee overflows"),
    ("22004", "account, bridge_request_id are required"),
    ("22004", "account, idempotency_key are required"),
    ("22004", "account, item_id, idempotency_key are required"),
    ("22004", "account, slug and idempotency_key are required"),
    (
        "22004",
        "account, variant_id and idempotency_key are required",
    ),
    ("22004", "account_id cannot be null"),
    ("22004", "account_id is required"),
    ("22004", "actor_id and idempotency_key are required"),
    ("22004", "actor_id and user_id are required"),
    ("22004", "actor_id is required"),
    (
        "22004",
        "actor_id, counterparty_id and idempotency_key are required",
    ),
    ("22004", "all settle inputs are required"),
    ("22004", "arbiter_id is required"),
    (
        "22004",
        "claim token is required to acknowledge a POD submission",
    ),
    ("22004", "contract_id is required"),
    ("22004", "coupon_id and idempotency_key are required"),
    ("22004", "coupon_id is required"),
    ("22004", "currency is required"),
    (
        "22004",
        "external_order_id is required to route a POD shipment",
    ),
    ("22004", "from and to accounts are required"),
    ("22004", "idempotency_key is required"),
    ("22004", "listing_id and idempotency_key are required"),
    ("22004", "listing_id is required"),
    (
        "22004",
        "listing_id, bidder_account, amount, idempotency_key are required",
    ),
    (
        "22004",
        "listing_id, buyer_account, idempotency_key are required",
    ),
    ("22004", "listing_id, seller_account are required"),
    ("22004", "p_seller and p_winning_bid_id are required"),
    ("22004", "provider and provider_event_id are required"),
    ("22004", "seller, buyer, item_id are required"),
    (
        "22004",
        "seller_account, item_ref, idempotency_key are required",
    ),
    ("22004", "seller_account, src_item_id are required"),
    (
        "22004",
        "seller_account, src_item_id, idempotency_key are required",
    ),
    ("22004", "slug and idempotency_key are required"),
    ("22004", "source_kind is required"),
    ("22004", "src_item_id is required"),
    ("22004", "user_id and contract_id are required"),
    ("22004", "user_id is required"),
    (
        "22004",
        "user_id, stripe_event_id, stripe_session_id and pack_id are required",
    ),
    ("22004", "variant_id and idempotency_key are required"),
    (
        "22023",
        "POD acknowledgement requires provider and external_order_id",
    ),
    (
        "22023",
        "POD provider identity is immutable; update status/metadata only",
    ),
    ("22023", "amount must be positive"),
    ("22023", "amount_cents % does not match pack % price %"),
    ("22023", "amount_cents exceeds maximum"),
    ("22023", "amount_cents must be positive"),
    ("22023", "arbiter_fee must be between 0 and 10%% of total"),
    ("22023", "as_role must be poster or taker"),
    ("22023", "buy_now_price must be positive"),
    ("22023", "buyer cannot equal seller for listing settle"),
    ("22023", "coupon template reward_payload.amount invalid"),
    ("22023", "credit amount must be positive"),
    ("22023", "credits_spent must be >= 0"),
    ("22023", "currency % does not match pack % currency %"),
    ("22023", "currency_fiat must be a 3-letter ISO code"),
    (
        "22023",
        "cursor requires both before_created_at and before_id",
    ),
    (
        "22023",
        "cursor requires both before_created_at and before_product_id",
    ),
    (
        "22023",
        "cursor requires both before_placed_at and before_id",
    ),
    ("22023", "deadline must be in the future"),
    ("22023", "debit amount must be positive"),
    (
        "22023",
        "each milestone needs a string title and a numeric amount",
    ),
    (
        "22023",
        "expires_at exceeds 30-day maximum listing duration",
    ),
    ("22023", "expires_at must be in the future"),
    ("22023", "final_amount must be >= 0"),
    ("22023", "from and to accounts must differ"),
    ("22023", "game_id length must be 1..64"),
    ("22023", "game_ref must be a JSON object"),
    ("22023", "game_tx_hash must be 64 lowercase hex chars"),
    ("22023", "hmac_signature must be 64 lowercase hex chars"),
    ("22023", "hold amount must be positive"),
    ("22023", "illegal order transition % -> %"),
    ("22023", "invalid destroy_reason"),
    ("22023", "invalid entrypoint"),
    ("22023", "invalid http_port"),
    ("22023", "invalid idle_ttl_secs"),
    ("22023", "invalid mem_size_mib"),
    ("22023", "invalid rootfs"),
    ("22023", "invalid vcpu_count"),
    ("22023", "invalid vm_id"),
    ("22023", "item_ref must be a non-empty JSON object"),
    (
        "22023",
        "item_ref requires string kind and string|number id",
    ),
    ("22023", "kind length must be 1..64"),
    ("22023", "listing requires buy_now_price or min_bid"),
    (
        "22023",
        "marketplace_fee requires non-negative amount, got %",
    ),
    ("22023", "milestone amount must be a positive whole number"),
    ("22023", "milestone title must be 1 to 120 characters"),
    ("22023", "milestones must be an array of 1 to 100 entries"),
    ("22023", "min_bid cannot exceed buy_now_price"),
    ("22023", "min_bid must be positive"),
    ("22023", "nbt must be a JSON object"),
    ("22023", "nothing to change"),
    ("22023", "order % not refundable (status=%)"),
    (
        "22023",
        "order % pod_external_order_id is immutable once set",
    ),
    ("22023", "order % pod_provider is immutable once set"),
    ("22023", "p_user_id required"),
    (
        "22023",
        "pagination cursor requires both created_at and id, or neither",
    ),
    ("22023", "payload must be a JSON object under 64KB"),
    ("22023", "payload_sha256 must be 64 lowercase hex chars"),
    ("22023", "pod_ref must be a JSON object under 16KB"),
    ("22023", "pod_ref too large after merge"),
    ("22023", "product % is not a physical product"),
    ("22023", "qty must be positive"),
    ("22023", "qty too large (max 1000)"),
    ("22023", "reason length must be 1..128"),
    ("22023", "reason must be 1 to 2000 characters"),
    ("22023", "ref length must be 1..128"),
    ("22023", "refund_active_bid requires outbid or refunded"),
    ("22023", "role must be poster, taker or arbiter"),
    (
        "22023",
        "settled_ledger_id and credits_spent must be set together",
    ),
    ("22023", "settlement amount must be positive"),
    ("22023", "shipping_address must be a JSON object under 16KB"),
    ("22023", "spec must be a JSON object"),
    ("22023", "store.product.slug is immutable (was %, got %)"),
    (
        "22023",
        "store.product_variant stock mode (finite/unlimited) is immutable",
    ),
    (
        "22023",
        "store.topup_package economics are immutable (create a versioned pack_id)",
    ),
    ("22023", "to_taker must be between 0 and %"),
    ("22023", "tracking must be a JSON object under 16KB"),
    ("22023", "transfer amount must be positive"),
    ("22023", "ttl must be between 1 minute and 24 hours"),
    ("22023", "unknown or inactive topup pack %"),
    (
        "22023",
        "variant % stock mode (finite/unlimited) is immutable; create a new SKU",
    ),
    ("22023", "visibility must be staff or public"),
    ("22023", "vm_id must be 8-128 chars"),
    ("22023", "watermark must be >= 0"),
    ("28000", "Not authenticated"),
    ("28000", "not_authenticated"),
    (
        "40001",
        "idempotency_key % replay mismatch: milestone % settled with to_taker %",
    ),
    ("42501", "cannot revoke a redeemed coupon"),
    ("42501", "coupon expired"),
    ("42501", "coupon is not redeemable (status=%)"),
    ("42501", "coupon template is inactive"),
    (
        "42501",
        "coupon template reward fields are immutable (code/reward_kind/reward_payload)",
    ),
    ("42501", "seller_account does not own listing %"),
    ("42501", "service_role required (jwt_role=%, session=%)"),
    ("42501", "wallet.audit_log is append-only; % blocked"),
    ("42501", "wallet.contract_event is append-only; % blocked"),
    ("42501", "wallet.ledger is append-only; % blocked"),
    (
        "53100",
        "insufficient credits: balance=%, active_holds=%, needed=%",
    ),
    ("53100", "insufficient funds"),
    ("55006", "order % POD claim token is stale or missing"),
    ("55006", "order % already leased for POD fulfillment"),
    ("55006", "order % already submitted to POD provider"),
    (
        "55006",
        "order % twin no longer revocable (state=%, owner_moved=%)",
    ),
    ("INV01", "bridge_request % not found"),
    ("INV02", "bridge_request % is not a deposit"),
    ("INV02", "bridge_request % is not a withdraw"),
    (
        "INV03",
        "game_tx_hash % already settles bridge_request %, not %",
    ),
    ("INV04", "bridge_request % already terminal (status=%)"),
    ("INV04", "bridge_request % settled but item_id missing"),
    ("INV05", "bridge_request % expired at %"),
    ("INV06", "hmac verification failed for bridge_request %"),
    ("INV07", "payload_sha256 mismatch for bridge_request %"),
    (
        "INV08",
        "idempotency_key % replay parameter mismatch on bridge_request %",
    ),
    (
        "INV04",
        "bridge_request % can no longer be cancelled (status=%)",
    ),
    ("INV10", "item % not found"),
    ("INV11", "item % not owned by caller"),
    ("INV11", "item % not owned by seller"),
    ("INV12", "item % not in held state (state=%)"),
    (
        "INV12",
        "split source % invariant violated between lock and update",
    ),
    ("INV13", "item % has qty %, cannot withdraw %"),
    ("INV13", "qty % exceeds source qty %"),
    (
        "INV13",
        "split qty % must be strictly less than source qty %",
    ),
    ("INV14", "item % no longer in transit_out"),
    (
        "INV15",
        "instanced item % must be withdrawn whole (qty=%, requested=%)",
    ),
    ("INV15", "item % is instanced; cannot split"),
    (
        "INV15",
        "item % is instanced; partial listing not supported",
    ),
    (
        "INV16",
        "listing settle would overflow buyer stack qty (kind=%, ref=%, delta=%)",
    ),
    (
        "INV16",
        "listing unlock would overflow qty on merge target (existing=%, delta=%)",
    ),
    (
        "INV16",
        "stack merge would overflow qty on deposit (kind=%, ref=%, delta=%)",
    ),
    (
        "INV16",
        "withdraw return would overflow qty on merge target (existing=%, delta=%)",
    ),
    (
        "INV20",
        "item % not in held state; cannot lock for listing %",
    ),
    ("INV21", "item % not in listing_escrow state; cannot unlock"),
    ("INV22", "item % not in listing_escrow (state=%)"),
    ("INV23", "item % not owned by seller %"),
    ("INV30", "mfa_required for high-value listing"),
    ("INV30", "mfa_required for listing"),
    ("INV30", "mfa_required for withdraw on account %"),
    ("INV30", "mfa_required to change inventory security policy"),
    (
        "P0001",
        "Contract Escrow still holds money; settle every contract first",
    ),
    (
        "P0001",
        "wallet.contract or wallet.arbiter has rows; set app.allow_marketplace_unsafe_down=on to drop them",
    ),
    ("P0002", "firecracker hold not found for vm_id %"),
    ("P0002", "no deployment for vm_id %"),
    ("P1001", "listing % not found"),
    ("P1001", "order % has no POD submission to update"),
    ("P1001", "order % not eligible for POD fulfillment"),
    ("P1001", "order % not eligible for a POD acknowledgement"),
    ("P1001", "order % not eligible for a POD status update"),
    ("P1001", "order % not found"),
    ("P1001", "pod shipment: no matching order for %/%"),
    ("P1001", "store product % not active"),
    ("P1001", "store product % not found"),
    ("P1001", "store product for variant % not active"),
    ("P1001", "store variant % not found"),
    ("P1001", "store variant % not found or not active"),
    (
        "P1002",
        "bid % no longer active; concurrent settle suspected",
    ),
    (
        "P1002",
        "cancel repair refused: item % in unsafe state (state=%, owner=%)",
    ),
    ("P1002", "listing % already has a winning bid"),
    (
        "P1002",
        "listing % current bid cache mismatch (cache=%/%, bid=%/%)",
    ),
    ("P1002", "listing % no longer active at expire update"),
    ("P1002", "listing % no longer active at final cancel update"),
    ("P1002", "listing % no longer active at final settle update"),
    ("P1002", "listing % not active (status=%)"),
    (
        "P1002",
        "listing % not active (status=%); cannot distribute",
    ),
    ("P1002", "listing % not active (status=%); cannot settle"),
    ("P1003", "listing % has expired"),
    ("P1003", "listing % has expired and cannot be cancelled"),
    ("P1004", "amount % below min_bid %"),
    ("P1004", "amount % must exceed current_bid %"),
    ("P1005", "seller cannot bid on own listing"),
    ("P1005", "seller cannot buy own listing"),
    (
        "P1006",
        "amount % exceeds buy_now_price %; use buy_now instead",
    ),
    ("P1007", "listing % is auction-only"),
    ("P1007", "listing % is buy-now only"),
    (
        "P1008",
        "amount % disagrees with listing.current_bid % for listing %",
    ),
    (
        "P1008",
        "listing % current_bid pointer disagrees with active bid; settlement drift",
    ),
    ("P1008", "seller mismatch for listing %: expected %, got %"),
    (
        "P1008",
        "winning bid % for listing % not in expected won/matching state",
    ),
    ("P1008", "winning bid % is not current bid % for listing %"),
    ("P1009", "account % is not a user account"),
    ("P1009", "no active bid to settle for listing %"),
    ("P1010", "listing % currency % is not khash"),
    ("P1010", "listing % currency % is not khash; v1 unsupported"),
    ("P1010", "marketplace v1 only supports khash"),
    (
        "P1011",
        "legacy listing RPC disabled; use proxy_market_create_listing_with_item",
    ),
    (
        "P1012",
        "idempotency_key % replay parameter mismatch on listing % (price/expiry differs)",
    ),
    (
        "P1012",
        "idempotency_key % replay parameter mismatch on listing % (qty differs)",
    ),
    (
        "P1012",
        "idempotency_key % replay parameter mismatch on listing % (src_item_id differs)",
    ),
    (
        "P1012",
        "idempotency_key % replay parameter mismatch on listing % (whole-row replay against split listing)",
    ),
    ("P1013", "seller cannot settle listing % to self"),
    ("P1020", "variant % out of stock"),
    ("P2001", "contract % not found"),
    ("P2001", "milestone % not found"),
    ("P2002", "contract deadline has passed; propose new terms"),
    ("P2002", "contract is %; cannot cancel"),
    ("P2002", "contract is %; cannot dispute"),
    ("P2002", "contract is %; cannot release"),
    ("P2002", "contract is %; cannot submit"),
    ("P2002", "contract is %; nothing to accept"),
    ("P2002", "contract is %; nothing to decline"),
    ("P2002", "contract is %; only a dispute is decided"),
    ("P2002", "contract is %; terms are fixed"),
    ("P2003", "caller cannot decide this dispute"),
    ("P2003", "caller is not a party to this contract"),
    ("P2003", "only the arbiter declines"),
    ("P2003", "only the poster or taker cancels"),
    ("P2003", "only the poster or taker changes terms"),
    ("P2003", "only the poster or taker opens a dispute"),
    ("P2003", "only the poster releases a milestone"),
    ("P2003", "only the taker submits a milestone"),
    ("P2003", "staff cannot grant arbiter to themselves"),
    ("P2003", "staff permission required"),
    (
        "P2004",
        "application % is not the taker's on the poster's gig",
    ),
    ("P2004", "gig % is not the poster's"),
    ("P2004", "milestones sum to %, total is %"),
    (
        "P2004",
        "poster, taker and arbiter must be three different users",
    ),
    ("P2005", "terms_version % is stale; current is %"),
    ("P2006", "user % is not an arbiter"),
    ("P2007", "milestone % is %, not submitted"),
    ("P2007", "milestone % is already settled (%)"),
    ("P2007", "milestone % is not open"),
    ("P2007", "milestone % was decided, not released"),
    ("WLT01", "user % has no wallet account"),
    ("WLT01", "wallet_account_missing"),
    ("WLT01", "wallet_balance_missing"),
    ("WLT02", "wallet_account_duplicate"),
];
