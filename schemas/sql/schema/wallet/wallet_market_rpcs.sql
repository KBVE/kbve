-- Marketplace settlement RPCs (wallet.*) and their PostgREST proxies (public.proxy_market_*).
-- Depends on wallet_core.sql, wallet_marketplace.sql and wallet_rpcs.sql.

BEGIN;

CREATE OR REPLACE FUNCTION wallet.marketplace_fee(p_amount bigint)
 RETURNS bigint
 LANGUAGE plpgsql
 IMMUTABLE
 SET search_path TO ''
AS $function$
BEGIN
    IF p_amount IS NULL OR p_amount < 0 THEN
        RAISE EXCEPTION 'marketplace_fee requires non-negative amount, got %', p_amount
            USING ERRCODE = '22023';
    END IF;
    RETURN p_amount / 100;
END;
$function$;

ALTER FUNCTION wallet.marketplace_fee(p_amount bigint) OWNER TO service_role;
REVOKE ALL ON FUNCTION wallet.marketplace_fee(p_amount bigint) FROM PUBLIC;
COMMENT ON FUNCTION wallet.marketplace_fee(p_amount bigint) IS
    'Returns the treasury fee for a settled marketplace amount. Currently 1% (floor). Change here to move the rate.';

CREATE OR REPLACE FUNCTION wallet.assert_user_account(p_account uuid)
 RETURNS void
 LANGUAGE plpgsql
 STABLE SECURITY DEFINER
 SET search_path TO ''
AS $function$
BEGIN
    IF NOT EXISTS (
        SELECT 1 FROM wallet.account
         WHERE id = p_account AND kind = 'user'
    ) THEN
        RAISE EXCEPTION 'account % is not a user account', p_account
            USING ERRCODE = 'P1009';
    END IF;
END;
$function$;

ALTER FUNCTION wallet.assert_user_account(p_account uuid) OWNER TO service_role;
REVOKE ALL ON FUNCTION wallet.assert_user_account(p_account uuid) FROM PUBLIC;
COMMENT ON FUNCTION wallet.assert_user_account(p_account uuid) IS
    'INTERNAL marketplace helper. Raises P1009 if the supplied account is not kind=user.';

CREATE OR REPLACE FUNCTION wallet.service_create_listing(p_seller_account uuid, p_item_ref jsonb, p_currency wallet.currency_kind, p_buy_now_price bigint, p_min_bid bigint, p_expires_at timestamp with time zone, p_idempotency_key uuid)
 RETURNS bigint
 LANGUAGE plpgsql
 SECURITY DEFINER
 SET search_path TO ''
AS $function$
DECLARE
    v_existing_id BIGINT;
    v_listing_id  BIGINT;
    v_currency    wallet.currency_kind := COALESCE(p_currency, 'khash'::wallet.currency_kind);
    v_now         TIMESTAMPTZ := transaction_timestamp();
BEGIN
    IF p_seller_account IS NULL OR p_idempotency_key IS NULL OR p_item_ref IS NULL THEN
        RAISE EXCEPTION 'seller_account, item_ref, idempotency_key are required'
            USING ERRCODE = '22004';
    END IF;

    PERFORM wallet.assert_user_account(p_seller_account);

    -- Service-layer validation. Table CHECKs are belt-and-suspenders;
    -- raising at the RPC layer surfaces clean domain errors before the
    -- INSERT roundtrip.
    IF v_currency <> 'khash'::wallet.currency_kind THEN
        RAISE EXCEPTION 'marketplace v1 only supports khash' USING ERRCODE = 'P1010';
    END IF;
    IF jsonb_typeof(p_item_ref) <> 'object' OR p_item_ref = '{}'::jsonb THEN
        RAISE EXCEPTION 'item_ref must be a non-empty JSON object' USING ERRCODE = '22023';
    END IF;
    -- Required item_ref shape: kind + id. Phase 1 schema also stores
    -- item_ref->>'instance_id' as a generated column for the active-
    -- listing uniqueness index; that's expected, not required.
    IF NOT (
        p_item_ref ? 'kind'
        AND p_item_ref ? 'id'
        AND jsonb_typeof(p_item_ref->'kind') = 'string'
        AND jsonb_typeof(p_item_ref->'id')   IN ('string', 'number')
    ) THEN
        RAISE EXCEPTION 'item_ref requires string kind and string|number id' USING ERRCODE = '22023';
    END IF;
    IF p_buy_now_price IS NULL AND p_min_bid IS NULL THEN
        RAISE EXCEPTION 'listing requires buy_now_price or min_bid' USING ERRCODE = '22023';
    END IF;
    IF p_buy_now_price IS NOT NULL AND p_buy_now_price <= 0 THEN
        RAISE EXCEPTION 'buy_now_price must be positive' USING ERRCODE = '22023';
    END IF;
    IF p_min_bid IS NOT NULL AND p_min_bid <= 0 THEN
        RAISE EXCEPTION 'min_bid must be positive' USING ERRCODE = '22023';
    END IF;
    IF p_buy_now_price IS NOT NULL AND p_min_bid IS NOT NULL
       AND p_min_bid > p_buy_now_price THEN
        RAISE EXCEPTION 'min_bid cannot exceed buy_now_price' USING ERRCODE = '22023';
    END IF;
    IF p_expires_at IS NULL OR p_expires_at <= v_now THEN
        RAISE EXCEPTION 'expires_at must be in the future' USING ERRCODE = '22023';
    END IF;

    -- Replay shortcut.
    SELECT id INTO v_existing_id
      FROM wallet.listing
     WHERE seller_account = p_seller_account
       AND idempotency_key = p_idempotency_key;
    IF v_existing_id IS NOT NULL THEN
        RETURN v_existing_id;
    END IF;

    INSERT INTO wallet.listing (
        seller_account, item_ref, currency,
        buy_now_price, min_bid, expires_at, idempotency_key
    ) VALUES (
        p_seller_account, p_item_ref, v_currency,
        p_buy_now_price, p_min_bid, p_expires_at, p_idempotency_key
    ) RETURNING id INTO v_listing_id;

    INSERT INTO wallet.audit_log (action, target_type, target_id, metadata)
    VALUES (
        'marketplace.listing_create', 'listing', v_listing_id::TEXT,
        jsonb_build_object(
            'seller_account', p_seller_account,
            'buy_now_price', p_buy_now_price,
            'min_bid', p_min_bid,
            'expires_at', p_expires_at
        )
    );

    RETURN v_listing_id;
END;
$function$;

ALTER FUNCTION wallet.service_create_listing(p_seller_account uuid, p_item_ref jsonb, p_currency wallet.currency_kind, p_buy_now_price bigint, p_min_bid bigint, p_expires_at timestamp with time zone, p_idempotency_key uuid) OWNER TO service_role;
REVOKE ALL ON FUNCTION wallet.service_create_listing(p_seller_account uuid, p_item_ref jsonb, p_currency wallet.currency_kind, p_buy_now_price bigint, p_min_bid bigint, p_expires_at timestamp with time zone, p_idempotency_key uuid) FROM PUBLIC;
COMMENT ON FUNCTION wallet.service_create_listing(p_seller_account uuid, p_item_ref jsonb, p_currency wallet.currency_kind, p_buy_now_price bigint, p_min_bid bigint, p_expires_at timestamp with time zone, p_idempotency_key uuid) IS
    'SERVICE marketplace RPC. Creates a listing for kind=user seller. Idempotent on (seller_account, idempotency_key). Validates currency=khash, item_ref shape, price invariants, future expires_at.';

CREATE OR REPLACE FUNCTION wallet.refund_active_bid(p_listing_id bigint, p_next_status wallet.bid_status, p_reason text)
 RETURNS bigint
 LANGUAGE plpgsql
 SECURITY DEFINER
 SET search_path TO ''
AS $function$
DECLARE
    v_bid_id              BIGINT;
    v_bidder              UUID;
    v_amount              BIGINT;
    v_refund_ledger_id    BIGINT;
    v_audit_action        TEXT;
    v_listing_has_pointer BOOLEAN;
    v_now                 TIMESTAMPTZ := transaction_timestamp();
BEGIN
    IF p_next_status NOT IN ('outbid', 'refunded') THEN
        RAISE EXCEPTION 'refund_active_bid requires outbid or refunded'
            USING ERRCODE = '22023';
    END IF;

    -- Self-lock the listing row so direct service_role callers get the
    -- same isolation that the top-level RPCs already have. Re-locking
    -- inside an enclosing transaction is a no-op.
    SELECT current_bid_id IS NOT NULL
      INTO v_listing_has_pointer
      FROM wallet.listing WHERE id = p_listing_id
     FOR UPDATE;

    IF NOT FOUND THEN
        RAISE EXCEPTION 'listing % not found', p_listing_id USING ERRCODE = 'P1001';
    END IF;
    IF NOT v_listing_has_pointer THEN
        RETURN NULL;
    END IF;

    SELECT b.id, b.bidder_account, b.amount
      INTO v_bid_id, v_bidder, v_amount
      FROM wallet.listing l
      JOIN wallet.bid b ON b.id = l.current_bid_id
     WHERE l.id = p_listing_id
       AND b.status = 'active'
       AND b.amount = l.current_bid
       AND b.bidder_account = l.current_bid_account
     FOR UPDATE OF b;

    IF v_bid_id IS NULL THEN
        RAISE EXCEPTION 'listing % current_bid pointer disagrees with active bid; settlement drift',
            p_listing_id USING ERRCODE = 'P1008';
    END IF;

    v_refund_ledger_id := wallet.service_credit(
        v_bidder,
        'khash'::wallet.currency_kind,
        v_amount,
        'market_buy'::wallet.source_kind,
        p_reason,
        'bid',
        v_bid_id,
        extensions.uuid_generate_v5(
            extensions.uuid_ns_url(),
            'marketplace.bid.refund:' || v_bid_id::TEXT
        )
    );

    UPDATE wallet.bid
       SET status = p_next_status,
           settled_at = v_now,
           refund_ledger_id = v_refund_ledger_id
     WHERE id = v_bid_id;

    v_audit_action := CASE p_next_status
        WHEN 'outbid'   THEN 'marketplace.bid_outbid_refund'
        WHEN 'refunded' THEN 'marketplace.bid_cancel_refund'
    END;

    INSERT INTO wallet.audit_log (action, target_type, target_id, metadata, reason)
    VALUES (
        v_audit_action, 'bid', v_bid_id::TEXT,
        jsonb_build_object(
            'listing_id', p_listing_id,
            'bidder_account', v_bidder,
            'amount', v_amount,
            'refund_ledger_id', v_refund_ledger_id,
            'refunded_at', v_now
        ),
        p_reason
    );

    RETURN v_bid_id;
END;
$function$;

ALTER FUNCTION wallet.refund_active_bid(p_listing_id bigint, p_next_status wallet.bid_status, p_reason text) OWNER TO service_role;
REVOKE ALL ON FUNCTION wallet.refund_active_bid(p_listing_id bigint, p_next_status wallet.bid_status, p_reason text) FROM PUBLIC;
COMMENT ON FUNCTION wallet.refund_active_bid(p_listing_id bigint, p_next_status wallet.bid_status, p_reason text) IS
    'INTERNAL marketplace helper. service_role-callable; self-locks the listing. Do not wrap from public proxies.';

CREATE OR REPLACE FUNCTION wallet.distribute_settlement(p_listing_id bigint, p_seller uuid, p_amount bigint, p_winning_bid_id bigint)
 RETURNS TABLE(fee bigint, net bigint, seller_ledger_id bigint, fee_ledger_id bigint)
 LANGUAGE plpgsql
 SECURITY DEFINER
 SET search_path TO ''
AS $function$
DECLARE
    v_fee              BIGINT;
    v_net              BIGINT;
    v_treasury         UUID;
    v_seller_ledger_id BIGINT;
    v_fee_ledger_id    BIGINT := NULL;
    v_listing_row      wallet.listing%ROWTYPE;
BEGIN
    -- Defensive: callers already guard this, but distribute_settlement
    -- is service_role-callable directly. Block bad inputs at the
    -- boundary AND re-verify the listing/bid state inside.
    IF p_amount IS NULL OR p_amount <= 0 THEN
        RAISE EXCEPTION 'settlement amount must be positive' USING ERRCODE = '22023';
    END IF;
    IF p_seller IS NULL OR p_winning_bid_id IS NULL THEN
        RAISE EXCEPTION 'p_seller and p_winning_bid_id are required' USING ERRCODE = '22004';
    END IF;
    PERFORM wallet.assert_user_account(p_seller);

    -- Lock the listing and verify it's still settle-able. A direct
    -- caller cannot mint settlement credits for a cancelled, sold,
    -- expired, or wrong-seller listing.
    SELECT * INTO v_listing_row
      FROM wallet.listing WHERE id = p_listing_id FOR UPDATE;
    IF v_listing_row.id IS NULL THEN
        RAISE EXCEPTION 'listing % not found', p_listing_id USING ERRCODE = 'P1001';
    END IF;
    IF v_listing_row.status <> 'active' THEN
        RAISE EXCEPTION 'listing % not active (status=%); cannot distribute',
            p_listing_id, v_listing_row.status USING ERRCODE = 'P1002';
    END IF;
    IF v_listing_row.currency <> 'khash'::wallet.currency_kind THEN
        RAISE EXCEPTION 'listing % currency % is not khash',
            p_listing_id, v_listing_row.currency USING ERRCODE = 'P1010';
    END IF;
    IF v_listing_row.seller_account <> p_seller THEN
        RAISE EXCEPTION 'seller mismatch for listing %: expected %, got %',
            p_listing_id, v_listing_row.seller_account, p_seller USING ERRCODE = 'P1008';
    END IF;
    IF v_listing_row.current_bid_id IS DISTINCT FROM p_winning_bid_id THEN
        RAISE EXCEPTION 'winning bid % is not current bid % for listing %',
            p_winning_bid_id, v_listing_row.current_bid_id, p_listing_id
            USING ERRCODE = 'P1008';
    END IF;
    IF v_listing_row.current_bid IS DISTINCT FROM p_amount THEN
        RAISE EXCEPTION 'amount % disagrees with listing.current_bid % for listing %',
            p_amount, v_listing_row.current_bid, p_listing_id USING ERRCODE = 'P1008';
    END IF;

    -- Lock + verify the winning bid row directly. service_settle_listing
    -- has already flipped the bid to status='won' before calling us, so
    -- the precondition is 'won', not 'active'. Direct callers that
    -- skip the won-transition cannot reach this code path.
    IF NOT EXISTS (
        SELECT 1 FROM wallet.bid b
         WHERE b.id = p_winning_bid_id
           AND b.listing_id = p_listing_id
           AND b.bidder_account = v_listing_row.current_bid_account
           AND b.amount = p_amount
           AND b.status = 'won'
         FOR UPDATE
    ) THEN
        RAISE EXCEPTION 'winning bid % for listing % not in expected won/matching state',
            p_winning_bid_id, p_listing_id USING ERRCODE = 'P1008';
    END IF;

    v_fee := wallet.marketplace_fee(p_amount);
    v_net := p_amount - v_fee;
    v_treasury := wallet.treasury_account_id();

    -- Deterministic ledger idempotency keys for internal writes —
    -- listing+bid+action identifies the operation uniquely so replay
    -- correlation lines up with the winning bid even if the listing
    -- id is reused in some future schema migration.
    v_seller_ledger_id := wallet.service_credit(
        p_seller,
        'khash'::wallet.currency_kind,
        v_net,
        'market_sell'::wallet.source_kind,
        'marketplace settlement (seller)',
        'listing',
        p_listing_id,
        extensions.uuid_generate_v5(
            extensions.uuid_ns_url(),
            'marketplace.settlement.seller:' ||
            p_listing_id::TEXT || ':' || p_winning_bid_id::TEXT
        )
    );

    IF v_fee > 0 THEN
        v_fee_ledger_id := wallet.service_credit(
            v_treasury,
            'khash'::wallet.currency_kind,
            v_fee,
            'market_fee'::wallet.source_kind,
            'marketplace fee (1%)',
            'listing',
            p_listing_id,
            extensions.uuid_generate_v5(
                extensions.uuid_ns_url(),
                'marketplace.settlement.fee:' ||
                p_listing_id::TEXT || ':' || p_winning_bid_id::TEXT
            )
        );
    END IF;

    fee := v_fee;
    net := v_net;
    seller_ledger_id := v_seller_ledger_id;
    fee_ledger_id := v_fee_ledger_id;
    RETURN NEXT;
END;
$function$;

ALTER FUNCTION wallet.distribute_settlement(p_listing_id bigint, p_seller uuid, p_amount bigint, p_winning_bid_id bigint) OWNER TO service_role;
REVOKE ALL ON FUNCTION wallet.distribute_settlement(p_listing_id bigint, p_seller uuid, p_amount bigint, p_winning_bid_id bigint) FROM PUBLIC;
COMMENT ON FUNCTION wallet.distribute_settlement(p_listing_id bigint, p_seller uuid, p_amount bigint, p_winning_bid_id bigint) IS
    'INTERNAL marketplace helper. service_role-callable. Self-locks listing + winning bid; requires listing active+khash, bid status=won + matching id/amount/seller. Splits a settled amount into (net, fee) via two service_credit calls. Reached via service_settle_listing. Narrower role posture (wallet_internal-only) tracked as a follow-up.';

CREATE OR REPLACE FUNCTION wallet.service_settle_listing(p_listing_id bigint, p_winning_bid_id bigint, p_reason text DEFAULT NULL::text)
 RETURNS void
 LANGUAGE plpgsql
 SECURITY DEFINER
 SET search_path TO ''
AS $function$
DECLARE
    v_listing_row      wallet.listing%ROWTYPE;
    v_seller           UUID;
    v_bid_id           BIGINT;
    v_bidder           UUID;
    v_amount           BIGINT;
    v_now              TIMESTAMPTZ := transaction_timestamp();
    v_fee              BIGINT;
    v_net              BIGINT;
    v_seller_ledger_id BIGINT;
    v_fee_ledger_id    BIGINT;
    v_buyer_item_id    UUID;
BEGIN
    SELECT * INTO v_listing_row
      FROM wallet.listing WHERE id = p_listing_id FOR UPDATE;
    IF v_listing_row.id IS NULL THEN
        RAISE EXCEPTION 'listing % not found', p_listing_id USING ERRCODE = 'P1001';
    END IF;
    IF v_listing_row.currency <> 'khash'::wallet.currency_kind THEN
        RAISE EXCEPTION 'listing % currency % is not khash; v1 unsupported',
            p_listing_id, v_listing_row.currency USING ERRCODE = 'P1010';
    END IF;
    IF v_listing_row.status <> 'active' THEN
        RAISE EXCEPTION 'listing % not active (status=%); cannot settle',
            p_listing_id, v_listing_row.status USING ERRCODE = 'P1002';
    END IF;
    IF EXISTS (
        SELECT 1 FROM wallet.bid
         WHERE listing_id = p_listing_id AND status = 'won'
    ) THEN
        RAISE EXCEPTION 'listing % already has a winning bid', p_listing_id
            USING ERRCODE = 'P1002';
    END IF;
    v_seller := v_listing_row.seller_account;

    IF v_listing_row.current_bid_id IS NULL THEN
        RAISE EXCEPTION 'no active bid to settle for listing %', p_listing_id
            USING ERRCODE = 'P1009';
    END IF;
    IF p_winning_bid_id IS NOT NULL
       AND p_winning_bid_id <> v_listing_row.current_bid_id THEN
        RAISE EXCEPTION 'winning bid % is not current bid % for listing %',
            p_winning_bid_id, v_listing_row.current_bid_id, p_listing_id
            USING ERRCODE = 'P1008';
    END IF;

    SELECT id, bidder_account, amount
      INTO v_bid_id, v_bidder, v_amount
      FROM wallet.bid
     WHERE id = v_listing_row.current_bid_id
       AND listing_id = p_listing_id
       AND status = 'active'
     FOR UPDATE;

    IF v_bid_id IS NULL THEN
        RAISE EXCEPTION 'no active bid to settle for listing %', p_listing_id
            USING ERRCODE = 'P1009';
    END IF;

    IF v_bidder = v_seller THEN
        RAISE EXCEPTION 'seller cannot settle listing % to self', p_listing_id
            USING ERRCODE = 'P1013';
    END IF;
    PERFORM wallet.assert_user_account(v_bidder);
    IF v_listing_row.current_bid IS DISTINCT FROM v_amount
       OR v_listing_row.current_bid_account IS DISTINCT FROM v_bidder THEN
        RAISE EXCEPTION 'listing % current bid cache mismatch (cache=%/%, bid=%/%)',
            p_listing_id,
            v_listing_row.current_bid, v_listing_row.current_bid_account,
            v_amount, v_bidder
            USING ERRCODE = 'P1002';
    END IF;

    DECLARE
        v_updated_bid_id BIGINT;
    BEGIN
        UPDATE wallet.bid
           SET status = 'won',
               settled_at = v_now
         WHERE id = v_bid_id AND status = 'active'
         RETURNING id INTO v_updated_bid_id;
        IF v_updated_bid_id IS NULL THEN
            RAISE EXCEPTION 'bid % no longer active; concurrent settle suspected', v_bid_id
                USING ERRCODE = 'P1002';
        END IF;
    END;

    SELECT d.fee, d.net, d.seller_ledger_id, d.fee_ledger_id
      INTO v_fee, v_net, v_seller_ledger_id, v_fee_ledger_id
      FROM wallet.distribute_settlement(p_listing_id, v_seller, v_amount, v_bid_id) d;

    IF v_listing_row.item_id IS NOT NULL THEN
        v_buyer_item_id := inventory.service_listing_settle(
            v_seller, v_listing_row.item_id, p_listing_id, v_bidder
        );
    END IF;

    DECLARE
        v_updated_listing_id BIGINT;
    BEGIN
        UPDATE wallet.listing
           SET status = 'sold',
               settled_at = v_now,
               buyer_account = v_bidder,
               current_bid = NULL,
               current_bid_account = NULL,
               current_bid_id = NULL
         WHERE id = p_listing_id
           AND status = 'active'
        RETURNING id INTO v_updated_listing_id;
        IF v_updated_listing_id IS NULL THEN
            RAISE EXCEPTION 'listing % no longer active at final settle update', p_listing_id
                USING ERRCODE = 'P1002';
        END IF;
    END;

    INSERT INTO wallet.audit_log (action, target_type, target_id, metadata, reason)
    VALUES (
        'marketplace.listing_settle', 'listing', p_listing_id::TEXT,
        jsonb_build_object(
            'winning_bid_id',     v_bid_id,
            'buyer_account',      v_bidder,
            'amount',             v_amount,
            'fee',                v_fee,
            'seller_net',         v_net,
            'seller_ledger_id',   v_seller_ledger_id,
            'fee_ledger_id',      v_fee_ledger_id,
            'settlement_reason',  COALESCE(p_reason, 'unspecified'),
            'inventory_item_id',  v_listing_row.item_id,
            'buyer_item_id',      v_buyer_item_id,
            'settled_at',         v_now
        ),
        p_reason
    );
END;
$function$;

ALTER FUNCTION wallet.service_settle_listing(p_listing_id bigint, p_winning_bid_id bigint, p_reason text) OWNER TO service_role;
REVOKE ALL ON FUNCTION wallet.service_settle_listing(p_listing_id bigint, p_winning_bid_id bigint, p_reason text) FROM PUBLIC;
COMMENT ON FUNCTION wallet.service_settle_listing(p_listing_id bigint, p_winning_bid_id bigint, p_reason text) IS
    'INTERNAL marketplace helper. Invoked by place_bid, buy_now, and expire_listings. Self-locks the listing row. Validates listing status=active+currency=khash+no won bid+matching current_bid_id, flips winning bid to won, distributes funds, calls inventory.service_listing_settle to transfer the escrowed item to the buyer (Phase 6.1a; only when listing.item_id IS NOT NULL), then flips listing to sold under a status-guarded update.';

CREATE OR REPLACE FUNCTION wallet.service_place_bid(p_listing_id bigint, p_bidder_account uuid, p_amount bigint, p_idempotency_key uuid)
 RETURNS bigint
 LANGUAGE plpgsql
 SECURITY DEFINER
 SET search_path TO ''
AS $function$
DECLARE
    v_existing_bid     BIGINT;
    v_listing_row      wallet.listing%ROWTYPE;
    v_now              TIMESTAMPTZ := transaction_timestamp();
    v_escrow_ledger_id BIGINT;
    v_new_bid_id       BIGINT;
BEGIN
    IF p_listing_id IS NULL OR p_bidder_account IS NULL
       OR p_amount IS NULL OR p_idempotency_key IS NULL THEN
        RAISE EXCEPTION 'listing_id, bidder_account, amount, idempotency_key are required'
            USING ERRCODE = '22004';
    END IF;
    IF p_amount <= 0 THEN
        RAISE EXCEPTION 'amount must be positive' USING ERRCODE = '22023';
    END IF;

    PERFORM wallet.assert_user_account(p_bidder_account);

    -- Replay lookup scoped by listing too: the same bidder reusing the
    -- same idempotency_key across different listings would otherwise
    -- return an unrelated old bid id.
    SELECT id INTO v_existing_bid
      FROM wallet.bid
     WHERE bidder_account = p_bidder_account
       AND idempotency_key = p_idempotency_key
       AND listing_id = p_listing_id;
    IF v_existing_bid IS NOT NULL THEN
        RETURN v_existing_bid;
    END IF;

    -- Lock the listing for the lifetime of this transaction.
    SELECT * INTO v_listing_row
      FROM wallet.listing WHERE id = p_listing_id FOR UPDATE;

    IF v_listing_row.id IS NULL THEN
        RAISE EXCEPTION 'listing % not found', p_listing_id USING ERRCODE = 'P1001';
    END IF;
    IF v_listing_row.currency <> 'khash'::wallet.currency_kind THEN
        RAISE EXCEPTION 'listing % currency % is not khash; v1 unsupported',
            p_listing_id, v_listing_row.currency USING ERRCODE = 'P1010';
    END IF;
    IF v_listing_row.status <> 'active' THEN
        RAISE EXCEPTION 'listing % not active (status=%)',
            p_listing_id, v_listing_row.status USING ERRCODE = 'P1002';
    END IF;
    IF v_listing_row.expires_at <= v_now THEN
        RAISE EXCEPTION 'listing % has expired', p_listing_id USING ERRCODE = 'P1003';
    END IF;
    IF v_listing_row.seller_account = p_bidder_account THEN
        RAISE EXCEPTION 'seller cannot bid on own listing' USING ERRCODE = 'P1005';
    END IF;
    IF v_listing_row.min_bid IS NULL THEN
        RAISE EXCEPTION 'listing % is buy-now only', p_listing_id USING ERRCODE = 'P1007';
    END IF;
    IF p_amount < v_listing_row.min_bid THEN
        RAISE EXCEPTION 'amount % below min_bid %', p_amount, v_listing_row.min_bid
            USING ERRCODE = 'P1004';
    END IF;
    IF v_listing_row.current_bid IS NOT NULL AND p_amount <= v_listing_row.current_bid THEN
        RAISE EXCEPTION 'amount % must exceed current_bid %',
            p_amount, v_listing_row.current_bid USING ERRCODE = 'P1004';
    END IF;
    -- Reject bids above buy_now_price; the buyer should use buy_now
    -- instead so they don't overpay. Equality is allowed so this RPC
    -- can still short-circuit to settle below.
    IF v_listing_row.buy_now_price IS NOT NULL
       AND p_amount > v_listing_row.buy_now_price THEN
        RAISE EXCEPTION 'amount % exceeds buy_now_price %; use buy_now instead',
            p_amount, v_listing_row.buy_now_price USING ERRCODE = 'P1006';
    END IF;

    -- Escrow the bidder's funds. Deterministic key derived from the
    -- caller-supplied idempotency_key so a retry of the outer RPC
    -- without first reaching the bid-row replay shortcut still
    -- collides cleanly at the ledger layer.
    v_escrow_ledger_id := wallet.service_debit(
        p_bidder_account,
        'khash'::wallet.currency_kind,
        p_amount,
        'market_buy'::wallet.source_kind,
        'marketplace bid escrow',
        'listing',
        p_listing_id,
        extensions.uuid_generate_v5(
            extensions.uuid_ns_url(),
            'marketplace.bid.escrow:' ||
            p_listing_id::TEXT || ':' ||
            p_bidder_account::TEXT || ':' ||
            p_idempotency_key::TEXT
        )
    );

    -- Refund the prior active bid (if any).
    PERFORM wallet.refund_active_bid(p_listing_id, 'outbid', 'outbid by higher bid');

    -- Insert the new active bid.
    INSERT INTO wallet.bid (
        listing_id, bidder_account, amount, escrow_ledger_id, idempotency_key
    ) VALUES (
        p_listing_id, p_bidder_account, p_amount, v_escrow_ledger_id, p_idempotency_key
    ) RETURNING id INTO v_new_bid_id;

    -- Update the listing with the new live-bid pointers.
    UPDATE wallet.listing
       SET current_bid = p_amount,
           current_bid_account = p_bidder_account,
           current_bid_id = v_new_bid_id
     WHERE id = p_listing_id;

    INSERT INTO wallet.audit_log (action, target_type, target_id, metadata)
    VALUES (
        'marketplace.bid_place', 'bid', v_new_bid_id::TEXT,
        jsonb_build_object(
            'listing_id', p_listing_id,
            'bidder_account', p_bidder_account,
            'amount', p_amount,
            'escrow_ledger_id', v_escrow_ledger_id
        )
    );

    -- Short-circuit if this bid equals buy_now_price (we rejected
    -- amount > buy_now_price above).
    IF v_listing_row.buy_now_price IS NOT NULL AND p_amount >= v_listing_row.buy_now_price THEN
        PERFORM wallet.service_settle_listing(
            p_listing_id, v_new_bid_id, 'bid_reached_buy_now'
        );
    END IF;

    RETURN v_new_bid_id;
END;
$function$;

ALTER FUNCTION wallet.service_place_bid(p_listing_id bigint, p_bidder_account uuid, p_amount bigint, p_idempotency_key uuid) OWNER TO service_role;
REVOKE ALL ON FUNCTION wallet.service_place_bid(p_listing_id bigint, p_bidder_account uuid, p_amount bigint, p_idempotency_key uuid) FROM PUBLIC;
COMMENT ON FUNCTION wallet.service_place_bid(p_listing_id bigint, p_bidder_account uuid, p_amount bigint, p_idempotency_key uuid) IS
    'SERVICE marketplace RPC. Places a bid on behalf of kind=user bidder. Idempotent on (bidder_account, listing_id, idempotency_key). Escrows bidder funds, refunds prior active bid, short-circuits to settle when amount = buy_now_price.';

CREATE OR REPLACE FUNCTION wallet.service_buy_now(p_listing_id bigint, p_buyer_account uuid, p_idempotency_key uuid)
 RETURNS bigint
 LANGUAGE plpgsql
 SECURITY DEFINER
 SET search_path TO ''
AS $function$
DECLARE
    v_existing_bid     BIGINT;
    v_listing_row      wallet.listing%ROWTYPE;
    v_now              TIMESTAMPTZ := transaction_timestamp();
    v_escrow_ledger_id BIGINT;
    v_new_bid_id       BIGINT;
BEGIN
    IF p_listing_id IS NULL OR p_buyer_account IS NULL OR p_idempotency_key IS NULL THEN
        RAISE EXCEPTION 'listing_id, buyer_account, idempotency_key are required'
            USING ERRCODE = '22004';
    END IF;

    PERFORM wallet.assert_user_account(p_buyer_account);

    -- Replay lookup scoped by listing too.
    SELECT id INTO v_existing_bid
      FROM wallet.bid
     WHERE bidder_account = p_buyer_account
       AND idempotency_key = p_idempotency_key
       AND listing_id = p_listing_id;
    IF v_existing_bid IS NOT NULL THEN
        RETURN v_existing_bid;
    END IF;

    SELECT * INTO v_listing_row
      FROM wallet.listing WHERE id = p_listing_id FOR UPDATE;

    IF v_listing_row.id IS NULL THEN
        RAISE EXCEPTION 'listing % not found', p_listing_id USING ERRCODE = 'P1001';
    END IF;
    IF v_listing_row.currency <> 'khash'::wallet.currency_kind THEN
        RAISE EXCEPTION 'listing % currency % is not khash; v1 unsupported',
            p_listing_id, v_listing_row.currency USING ERRCODE = 'P1010';
    END IF;
    IF v_listing_row.status <> 'active' THEN
        RAISE EXCEPTION 'listing % not active (status=%)',
            p_listing_id, v_listing_row.status USING ERRCODE = 'P1002';
    END IF;
    IF v_listing_row.expires_at <= v_now THEN
        RAISE EXCEPTION 'listing % has expired', p_listing_id USING ERRCODE = 'P1003';
    END IF;
    IF v_listing_row.seller_account = p_buyer_account THEN
        RAISE EXCEPTION 'seller cannot buy own listing' USING ERRCODE = 'P1005';
    END IF;
    IF v_listing_row.buy_now_price IS NULL THEN
        RAISE EXCEPTION 'listing % is auction-only', p_listing_id USING ERRCODE = 'P1007';
    END IF;

    -- Debit buyer FIRST, then refund the prior active bid. Reordering
    -- (was refund→debit) keeps the audit trail "buyer paid, prior
    -- bidder refunded" in causal order and surfaces a debit failure
    -- before we touch the prior bidder's balance.
    v_escrow_ledger_id := wallet.service_debit(
        p_buyer_account,
        'khash'::wallet.currency_kind,
        v_listing_row.buy_now_price,
        'market_buy'::wallet.source_kind,
        'marketplace buy-now',
        'listing',
        p_listing_id,
        extensions.uuid_generate_v5(
            extensions.uuid_ns_url(),
            'marketplace.buy_now.escrow:' ||
            p_listing_id::TEXT || ':' ||
            p_buyer_account::TEXT || ':' ||
            p_idempotency_key::TEXT
        )
    );

    PERFORM wallet.refund_active_bid(p_listing_id, 'outbid', 'outbid by buy-now');

    INSERT INTO wallet.bid (
        listing_id, bidder_account, amount, escrow_ledger_id, idempotency_key
    ) VALUES (
        p_listing_id, p_buyer_account, v_listing_row.buy_now_price,
        v_escrow_ledger_id, p_idempotency_key
    ) RETURNING id INTO v_new_bid_id;

    -- Set the listing's live-bid pointers so service_settle_listing's
    -- p_winning_bid_id assertion lines up with current_bid_id.
    UPDATE wallet.listing
       SET current_bid = v_listing_row.buy_now_price,
           current_bid_account = p_buyer_account,
           current_bid_id = v_new_bid_id
     WHERE id = p_listing_id;

    INSERT INTO wallet.audit_log (action, target_type, target_id, metadata)
    VALUES (
        'marketplace.buy_now', 'bid', v_new_bid_id::TEXT,
        jsonb_build_object(
            'listing_id', p_listing_id,
            'buyer_account', p_buyer_account,
            'amount', v_listing_row.buy_now_price,
            'escrow_ledger_id', v_escrow_ledger_id
        )
    );

    PERFORM wallet.service_settle_listing(p_listing_id, v_new_bid_id, 'buy_now');

    RETURN v_new_bid_id;
END;
$function$;

ALTER FUNCTION wallet.service_buy_now(p_listing_id bigint, p_buyer_account uuid, p_idempotency_key uuid) OWNER TO service_role;
REVOKE ALL ON FUNCTION wallet.service_buy_now(p_listing_id bigint, p_buyer_account uuid, p_idempotency_key uuid) FROM PUBLIC;
COMMENT ON FUNCTION wallet.service_buy_now(p_listing_id bigint, p_buyer_account uuid, p_idempotency_key uuid) IS
    'SERVICE marketplace RPC. Buy-now purchase for kind=user buyer. Idempotent on (buyer_account, idempotency_key, listing_id). Debits buyer first, then refunds the prior active bid, then settles. Settlement reason = "buy_now".';

CREATE OR REPLACE FUNCTION wallet.service_cancel_listing(p_listing_id bigint, p_seller_account uuid, p_reason text)
 RETURNS void
 LANGUAGE plpgsql
 SECURITY DEFINER
 SET search_path TO ''
AS $function$
DECLARE
    v_listing_row wallet.listing%ROWTYPE;
    v_now         TIMESTAMPTZ := transaction_timestamp();
    v_refund_id   BIGINT;
BEGIN
    IF p_listing_id IS NULL OR p_seller_account IS NULL THEN
        RAISE EXCEPTION 'listing_id, seller_account are required' USING ERRCODE = '22004';
    END IF;

    PERFORM wallet.assert_user_account(p_seller_account);

    SELECT * INTO v_listing_row
      FROM wallet.listing WHERE id = p_listing_id FOR UPDATE;

    IF v_listing_row.id IS NULL THEN
        RAISE EXCEPTION 'listing % not found', p_listing_id USING ERRCODE = 'P1001';
    END IF;
    IF v_listing_row.seller_account <> p_seller_account THEN
        RAISE EXCEPTION 'seller_account does not own listing %', p_listing_id
            USING ERRCODE = '42501';
    END IF;
    IF v_listing_row.status <> 'active' THEN
        IF v_listing_row.status = 'cancelled' THEN
            IF v_listing_row.item_id IS NOT NULL THEN
                DECLARE
                    v_item_state inventory.item_state;
                    v_item_owner UUID;
                BEGIN
                    SELECT state, owner_account
                      INTO v_item_state, v_item_owner
                      FROM inventory.item
                     WHERE id = v_listing_row.item_id;
                    IF v_item_state = 'listing_escrow' THEN
                        PERFORM inventory.service_listing_unlock(
                            p_seller_account, v_listing_row.item_id, p_listing_id,
                            COALESCE(p_reason, 'listing_cancelled_repair')
                        );
                    ELSIF v_item_state = 'held' AND v_item_owner = p_seller_account THEN
                        NULL;
                    ELSE
                        RAISE EXCEPTION
                            'cancel repair refused: item % in unsafe state (state=%, owner=%)',
                            v_listing_row.item_id, v_item_state, v_item_owner
                            USING ERRCODE = 'P1002';
                    END IF;
                END;
            END IF;
            RETURN;
        END IF;
        RAISE EXCEPTION 'listing % not active (status=%)',
            p_listing_id, v_listing_row.status USING ERRCODE = 'P1002';
    END IF;
    IF v_listing_row.expires_at <= v_now THEN
        RAISE EXCEPTION 'listing % has expired and cannot be cancelled', p_listing_id
            USING ERRCODE = 'P1003';
    END IF;

    v_refund_id := wallet.refund_active_bid(
        p_listing_id, 'refunded', COALESCE(p_reason, 'seller cancelled listing')
    );

    IF v_listing_row.item_id IS NOT NULL THEN
        PERFORM inventory.service_listing_unlock(
            p_seller_account, v_listing_row.item_id, p_listing_id,
            COALESCE(p_reason, 'listing_cancelled')
        );
    END IF;

    DECLARE
        v_updated_listing_id BIGINT;
    BEGIN
        UPDATE wallet.listing
           SET status = 'cancelled',
               settled_at = v_now,
               buyer_account = NULL,
               current_bid = NULL,
               current_bid_account = NULL,
               current_bid_id = NULL
         WHERE id = p_listing_id
           AND status = 'active'
        RETURNING id INTO v_updated_listing_id;
        IF v_updated_listing_id IS NULL THEN
            RAISE EXCEPTION 'listing % no longer active at final cancel update', p_listing_id
                USING ERRCODE = 'P1002';
        END IF;
    END;

    INSERT INTO wallet.audit_log (action, target_type, target_id, metadata, reason)
    VALUES (
        'marketplace.listing_cancel', 'listing', p_listing_id::TEXT,
        jsonb_build_object(
            'seller_account',    p_seller_account,
            'refunded_bid_id',   v_refund_id,
            'inventory_item_id', v_listing_row.item_id
        ),
        COALESCE(p_reason, 'seller cancelled listing')
    );
END;
$function$;

ALTER FUNCTION wallet.service_cancel_listing(p_listing_id bigint, p_seller_account uuid, p_reason text) OWNER TO service_role;
REVOKE ALL ON FUNCTION wallet.service_cancel_listing(p_listing_id bigint, p_seller_account uuid, p_reason text) FROM PUBLIC;
COMMENT ON FUNCTION wallet.service_cancel_listing(p_listing_id bigint, p_seller_account uuid, p_reason text) IS
    'SERVICE marketplace RPC. Seller-driven cancel. Refunds the active bid (if any) and flips status to cancelled. Idempotent on already-cancelled — re-cancel attempts an inventory unlock repair when item_id IS NOT NULL. Repair branch inspects the item state explicitly: listing_escrow triggers a real unlock, held+owned-by-seller is a no-op, anything else raises P1002. No blind error-swallowing. Phase 6.1a: calls inventory.service_listing_unlock when listing.item_id IS NOT NULL.';

CREATE OR REPLACE FUNCTION wallet.service_expire_listings(p_limit integer DEFAULT 100)
 RETURNS TABLE(total bigint, settled bigint, expired bigint)
 LANGUAGE plpgsql
 SECURITY DEFINER
 SET search_path TO ''
AS $function$
DECLARE
    v_now             TIMESTAMPTZ := transaction_timestamp();
    v_listing_id      BIGINT;
    v_current_bid_id  BIGINT;
    v_seller          UUID;
    v_item_id         UUID;
    v_total           BIGINT := 0;
    v_settled         BIGINT := 0;
    v_expired         BIGINT := 0;
    v_skipped         BIGINT := 0;
    v_limit           INTEGER := LEAST(GREATEST(COALESCE(p_limit, 100), 1), 1000);
BEGIN
    PERFORM set_config('lock_timeout', '2s', true);
    PERFORM set_config('statement_timeout', '30s', true);

    IF NOT pg_try_advisory_xact_lock(
        hashtextextended('wallet.service_expire_listings', 0)
    ) THEN
        total := 0; settled := 0; expired := 0;
        RETURN NEXT;
        RETURN;
    END IF;

    FOR v_listing_id, v_current_bid_id, v_seller, v_item_id IN
        SELECT id, current_bid_id, seller_account, item_id
          FROM wallet.listing
         WHERE status = 'active'
           AND currency = 'khash'::wallet.currency_kind
           AND expires_at <= v_now
         ORDER BY expires_at, id
         LIMIT v_limit
         FOR UPDATE SKIP LOCKED
    LOOP
        BEGIN
            IF v_current_bid_id IS NOT NULL THEN
                PERFORM wallet.service_settle_listing(
                    v_listing_id, v_current_bid_id, 'expired_with_bid'
                );
                v_settled := v_settled + 1;
            ELSE
                IF v_item_id IS NOT NULL THEN
                    PERFORM inventory.service_listing_unlock(
                        v_seller, v_item_id, v_listing_id, 'listing_expired_no_bids'
                    );
                END IF;

                DECLARE
                    v_updated_listing_id BIGINT;
                BEGIN
                    UPDATE wallet.listing
                       SET status = 'expired',
                           settled_at = v_now,
                           buyer_account = NULL,
                           current_bid = NULL,
                           current_bid_account = NULL,
                           current_bid_id = NULL
                     WHERE id = v_listing_id
                       AND status = 'active'
                    RETURNING id INTO v_updated_listing_id;
                    IF v_updated_listing_id IS NULL THEN
                        RAISE EXCEPTION 'listing % no longer active at expire update', v_listing_id
                            USING ERRCODE = 'P1002';
                    END IF;
                END;

                v_expired := v_expired + 1;
            END IF;
            v_total := v_total + 1;
        EXCEPTION WHEN OTHERS THEN
            v_skipped := v_skipped + 1;
            RAISE WARNING 'expire sweep skipped listing %: % %', v_listing_id, SQLSTATE, SQLERRM;
            INSERT INTO wallet.audit_log (action, target_type, target_id, metadata)
            VALUES (
                'marketplace.expire_skip', 'listing', v_listing_id::TEXT,
                jsonb_build_object(
                    'sqlstate', SQLSTATE,
                    'message', SQLERRM,
                    'current_bid_id', v_current_bid_id,
                    'inventory_item_id', v_item_id,
                    'swept_at', v_now
                )
            );
        END;
    END LOOP;

    IF v_total > 0 OR v_skipped > 0 THEN
        INSERT INTO wallet.audit_log (action, target_type, target_id, metadata)
        VALUES (
            'marketplace.expire_sweep', 'listing', 'batch',
            jsonb_build_object(
                'total', v_total,
                'settled', v_settled,
                'expired', v_expired,
                'skipped', v_skipped,
                'cutoff_at', v_now,
                'swept_at', v_now
            )
        );
    END IF;

    total := v_total;
    settled := v_settled;
    expired := v_expired;
    RETURN NEXT;
END;
$function$;

ALTER FUNCTION wallet.service_expire_listings(p_limit integer) OWNER TO service_role;
REVOKE ALL ON FUNCTION wallet.service_expire_listings(p_limit integer) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION wallet.service_expire_listings(p_limit integer) TO postgres;
COMMENT ON FUNCTION wallet.service_expire_listings(p_limit integer) IS
    'SERVICE marketplace RPC. pg_cron-driven sweep of active KHASH listings past expires_at. Bid-bearing rows settle through service_settle_listing (inventory hand-off included). No-bid rows flip to expired and (Phase 6.1a) call inventory.service_listing_unlock to release the item back to the seller. Each listing runs in its own subtransaction: one that raises is rolled back, logged as marketplace.expire_skip, left active for the next sweep, and not counted in total. Bounded to p_limit (default 100, clamped [1, 1000]) — p_limit caps TRANSACTION SIZE not just perf, because each settled listing touches bids + ledger + balance + inventory.item + audit_log.';

CREATE OR REPLACE FUNCTION private.proxy_market_caller_account()
 RETURNS uuid
 LANGUAGE plpgsql
 STABLE SECURITY DEFINER
 SET search_path TO ''
AS $function$
DECLARE
    v_user_id    UUID := auth.uid();
    v_account_id UUID;
BEGIN
    IF v_user_id IS NULL THEN
        RAISE EXCEPTION 'not_authenticated' USING ERRCODE = '28000';
    END IF;
    SELECT id INTO v_account_id
      FROM wallet.account
     WHERE kind = 'user' AND user_id = v_user_id;
    IF v_account_id IS NULL THEN
        RAISE EXCEPTION 'wallet_account_missing' USING ERRCODE = 'WLT01';
    END IF;
    RETURN v_account_id;
END;
$function$;

ALTER FUNCTION private.proxy_market_caller_account() OWNER TO service_role;
REVOKE ALL ON FUNCTION private.proxy_market_caller_account() FROM PUBLIC;
COMMENT ON FUNCTION private.proxy_market_caller_account() IS
    'INTERNAL marketplace proxy helper. Resolves auth.uid() → wallet.account.id. Raises 28000 on anon, WLT01 on missing wallet account. Lives in the private schema so PostgREST never exposes it.';

CREATE OR REPLACE FUNCTION public.proxy_market_list_active_readonly(p_limit integer DEFAULT 50, p_before_created_at timestamp with time zone DEFAULT NULL::timestamp with time zone, p_before_id bigint DEFAULT NULL::bigint)
 RETURNS TABLE(listing_id bigint, seller_account uuid, item_ref jsonb, currency wallet.currency_kind, buy_now_price bigint, min_bid bigint, current_bid bigint, expires_at timestamp with time zone, created_at timestamp with time zone)
 LANGUAGE plpgsql
 STABLE SECURITY DEFINER ROWS 50
 SET search_path TO ''
AS $function$
DECLARE
    v_limit INTEGER := LEAST(GREATEST(COALESCE(p_limit, 50), 1), 100);
BEGIN
    -- Cursor pair must be all-or-nothing; otherwise the keyset
    -- tie-breaker `id < NULL` silently turns the cursor into a no-op.
    IF (p_before_created_at IS NULL) <> (p_before_id IS NULL) THEN
        RAISE EXCEPTION 'cursor requires both before_created_at and before_id'
            USING ERRCODE = '22023';
    END IF;

    -- current_bid_account redacted from anon output; bidder identity
    -- is exposed only via authenticated my_bids_readonly. seller_account
    -- stays since a marketplace listing's seller is the storefront.
    RETURN QUERY
    SELECT
        l.id, l.seller_account, l.item_ref, l.currency,
        l.buy_now_price, l.min_bid, l.current_bid,
        l.expires_at, l.created_at
      FROM wallet.listing l
     WHERE l.status = 'active'
       -- Hide listings whose deadline has passed but the cron sweep
       -- has not yet flipped status. Keeps browse output consistent
       -- with what users can actually act on.
       AND l.expires_at > statement_timestamp()
       AND (
           p_before_created_at IS NULL
           OR l.created_at < p_before_created_at
           OR (l.created_at = p_before_created_at AND l.id < p_before_id)
       )
     ORDER BY l.created_at DESC, l.id DESC
     LIMIT v_limit;
END;
$function$;

ALTER FUNCTION public.proxy_market_list_active_readonly(p_limit integer, p_before_created_at timestamp with time zone, p_before_id bigint) OWNER TO service_role;
REVOKE ALL ON FUNCTION public.proxy_market_list_active_readonly(p_limit integer, p_before_created_at timestamp with time zone, p_before_id bigint) FROM PUBLIC;
COMMENT ON FUNCTION public.proxy_market_list_active_readonly(p_limit integer, p_before_created_at timestamp with time zone, p_before_id bigint) IS
    'PUBLIC marketplace proxy. Paged active-listing browse, anon-callable. Keyset cursor on (created_at DESC, id DESC), limit clamped [1, 100], default 50. seller_account stays exposed (storefront identity); current_bid_account redacted. Hides deadline-passed-but-not-yet-swept rows via expires_at > now().';

CREATE OR REPLACE FUNCTION public.proxy_market_listing_detail_readonly(p_listing_id bigint)
 RETURNS TABLE(listing_id bigint, seller_account uuid, item_ref jsonb, currency wallet.currency_kind, buy_now_price bigint, min_bid bigint, current_bid bigint, current_bid_id bigint, listing_status wallet.listing_status, expires_at timestamp with time zone, created_at timestamp with time zone, updated_at timestamp with time zone, settled_at timestamp with time zone, bids jsonb)
 LANGUAGE plpgsql
 STABLE SECURITY DEFINER ROWS 1
 SET search_path TO ''
AS $function$
DECLARE
    v_listing wallet.listing%ROWTYPE;
    v_bids    JSONB;
BEGIN
    IF p_listing_id IS NULL THEN
        RAISE EXCEPTION 'listing_id is required' USING ERRCODE = '22004';
    END IF;
    SELECT * INTO v_listing FROM wallet.listing WHERE id = p_listing_id;
    IF v_listing.id IS NULL THEN
        RAISE EXCEPTION 'listing % not found', p_listing_id USING ERRCODE = 'P1001';
    END IF;

    -- Anon-visible bid history: bidder_account intentionally redacted.
    -- settled_at also dropped so refund/cancel timing isn't leaked
    -- for outbid/refunded transitions. Browse UX only needs the bid
    -- amount + placement + current status.
    SELECT COALESCE(jsonb_agg(sub.row ORDER BY sub.placed_at DESC, sub.id DESC), '[]'::jsonb)
      INTO v_bids
      FROM (
          SELECT jsonb_build_object(
              'bid_id', b.id,
              'amount', b.amount,
              'status', b.status,
              'placed_at', b.placed_at
          ) AS row, b.placed_at, b.id
            FROM wallet.bid b
           WHERE b.listing_id = p_listing_id
           ORDER BY b.placed_at DESC, b.id DESC
           LIMIT 50
      ) sub;

    listing_id          := v_listing.id;
    seller_account      := v_listing.seller_account;
    item_ref            := v_listing.item_ref;
    currency            := v_listing.currency;
    buy_now_price       := v_listing.buy_now_price;
    min_bid             := v_listing.min_bid;
    current_bid         := v_listing.current_bid;
    current_bid_id      := v_listing.current_bid_id;
    listing_status      := v_listing.status;
    expires_at          := v_listing.expires_at;
    created_at          := v_listing.created_at;
    updated_at          := v_listing.updated_at;
    settled_at          := v_listing.settled_at;
    bids                := v_bids;
    RETURN NEXT;
END;
$function$;

ALTER FUNCTION public.proxy_market_listing_detail_readonly(p_listing_id bigint) OWNER TO service_role;
REVOKE ALL ON FUNCTION public.proxy_market_listing_detail_readonly(p_listing_id bigint) FROM PUBLIC;
COMMENT ON FUNCTION public.proxy_market_listing_detail_readonly(p_listing_id bigint) IS
    'PUBLIC marketplace proxy. Anon-callable single-listing read + 50 most recent bids. seller_account stays exposed (the listing storefront); current_bid_account, buyer_account, and bidder_account inside bids are redacted to avoid leaking the wallet-account graph. Once a profile schema lands, replace seller_account with a profile handle too. Raises P1001 on missing listing, 22004 on null id.';

CREATE OR REPLACE FUNCTION public.proxy_market_my_listings_readonly(p_limit integer DEFAULT 50, p_before_created_at timestamp with time zone DEFAULT NULL::timestamp with time zone, p_before_id bigint DEFAULT NULL::bigint)
 RETURNS TABLE(listing_id bigint, item_ref jsonb, currency wallet.currency_kind, buy_now_price bigint, min_bid bigint, current_bid bigint, current_bid_account uuid, buyer_account uuid, listing_status wallet.listing_status, expires_at timestamp with time zone, created_at timestamp with time zone, settled_at timestamp with time zone)
 LANGUAGE plpgsql
 STABLE SECURITY DEFINER ROWS 50
 SET search_path TO ''
AS $function$
DECLARE
    v_seller UUID := private.proxy_market_caller_account();
    v_limit  INTEGER := LEAST(GREATEST(COALESCE(p_limit, 50), 1), 100);
BEGIN
    IF (p_before_created_at IS NULL) <> (p_before_id IS NULL) THEN
        RAISE EXCEPTION 'cursor requires both before_created_at and before_id'
            USING ERRCODE = '22023';
    END IF;
    RETURN QUERY
    SELECT
        l.id, l.item_ref, l.currency,
        l.buy_now_price, l.min_bid, l.current_bid, l.current_bid_account,
        l.buyer_account, l.status AS listing_status, l.expires_at, l.created_at, l.settled_at
      FROM wallet.listing l
     WHERE l.seller_account = v_seller
       AND (
           p_before_created_at IS NULL
           OR l.created_at < p_before_created_at
           OR (l.created_at = p_before_created_at AND l.id < p_before_id)
       )
     ORDER BY l.created_at DESC, l.id DESC
     LIMIT v_limit;
END;
$function$;

ALTER FUNCTION public.proxy_market_my_listings_readonly(p_limit integer, p_before_created_at timestamp with time zone, p_before_id bigint) OWNER TO service_role;
REVOKE ALL ON FUNCTION public.proxy_market_my_listings_readonly(p_limit integer, p_before_created_at timestamp with time zone, p_before_id bigint) FROM PUBLIC;
COMMENT ON FUNCTION public.proxy_market_my_listings_readonly(p_limit integer, p_before_created_at timestamp with time zone, p_before_id bigint) IS
    'PUBLIC marketplace proxy. Caller-scoped (auth.uid()) listing history, paged. Raises WLT01 when the caller has no wallet account.';

CREATE OR REPLACE FUNCTION public.proxy_market_my_bids_readonly(p_limit integer DEFAULT 50, p_before_placed_at timestamp with time zone DEFAULT NULL::timestamp with time zone, p_before_id bigint DEFAULT NULL::bigint)
 RETURNS TABLE(bid_id bigint, listing_id bigint, amount bigint, bid_status wallet.bid_status, placed_at timestamp with time zone, settled_at timestamp with time zone, escrow_ledger_id bigint, refund_ledger_id bigint)
 LANGUAGE plpgsql
 STABLE SECURITY DEFINER ROWS 50
 SET search_path TO ''
AS $function$
DECLARE
    v_bidder UUID := private.proxy_market_caller_account();
    v_limit  INTEGER := LEAST(GREATEST(COALESCE(p_limit, 50), 1), 100);
BEGIN
    IF (p_before_placed_at IS NULL) <> (p_before_id IS NULL) THEN
        RAISE EXCEPTION 'cursor requires both before_placed_at and before_id'
            USING ERRCODE = '22023';
    END IF;
    RETURN QUERY
    SELECT
        b.id, b.listing_id, b.amount, b.status AS bid_status, b.placed_at,
        b.settled_at, b.escrow_ledger_id, b.refund_ledger_id
      FROM wallet.bid b
     WHERE b.bidder_account = v_bidder
       AND (
           p_before_placed_at IS NULL
           OR b.placed_at < p_before_placed_at
           OR (b.placed_at = p_before_placed_at AND b.id < p_before_id)
       )
     ORDER BY b.placed_at DESC, b.id DESC
     LIMIT v_limit;
END;
$function$;

ALTER FUNCTION public.proxy_market_my_bids_readonly(p_limit integer, p_before_placed_at timestamp with time zone, p_before_id bigint) OWNER TO service_role;
REVOKE ALL ON FUNCTION public.proxy_market_my_bids_readonly(p_limit integer, p_before_placed_at timestamp with time zone, p_before_id bigint) FROM PUBLIC;
COMMENT ON FUNCTION public.proxy_market_my_bids_readonly(p_limit integer, p_before_placed_at timestamp with time zone, p_before_id bigint) IS
    'PUBLIC marketplace proxy. Caller-scoped (auth.uid()) bid history, paged. Raises WLT01 when the caller has no wallet account.';

CREATE OR REPLACE FUNCTION public.proxy_market_create_listing(p_item_ref jsonb, p_buy_now_price bigint, p_min_bid bigint, p_expires_at timestamp with time zone, p_idempotency_key uuid)
 RETURNS bigint
 LANGUAGE plpgsql
 SECURITY DEFINER
 SET search_path TO ''
AS $function$
BEGIN
    RAISE EXCEPTION 'legacy listing RPC disabled; use proxy_market_create_listing_with_item'
        USING ERRCODE = 'P1011';
END;
$function$;

ALTER FUNCTION public.proxy_market_create_listing(p_item_ref jsonb, p_buy_now_price bigint, p_min_bid bigint, p_expires_at timestamp with time zone, p_idempotency_key uuid) OWNER TO service_role;
REVOKE ALL ON FUNCTION public.proxy_market_create_listing(p_item_ref jsonb, p_buy_now_price bigint, p_min_bid bigint, p_expires_at timestamp with time zone, p_idempotency_key uuid) FROM PUBLIC;
COMMENT ON FUNCTION public.proxy_market_create_listing(p_item_ref jsonb, p_buy_now_price bigint, p_min_bid bigint, p_expires_at timestamp with time zone, p_idempotency_key uuid) IS
    'DEPRECATED. Phase 6.1a stubbed this proxy to raise P1011 so axum/Astro see a clean migration error during the 6.1b cutover. Dropped entirely in Phase 6.1c.';

CREATE OR REPLACE FUNCTION public.proxy_market_place_bid(p_listing_id bigint, p_amount bigint, p_idempotency_key uuid)
 RETURNS bigint
 LANGUAGE plpgsql
 SECURITY DEFINER
 SET search_path TO ''
AS $function$
DECLARE
    v_bidder UUID := private.proxy_market_caller_account();
BEGIN
    IF p_listing_id IS NULL OR p_idempotency_key IS NULL THEN
        RAISE EXCEPTION 'listing_id and idempotency_key are required' USING ERRCODE = '22004';
    END IF;
    IF p_amount IS NULL OR p_amount <= 0 THEN
        RAISE EXCEPTION 'amount must be positive' USING ERRCODE = '22023';
    END IF;
    RETURN wallet.service_place_bid(p_listing_id, v_bidder, p_amount, p_idempotency_key);
END;
$function$;

ALTER FUNCTION public.proxy_market_place_bid(p_listing_id bigint, p_amount bigint, p_idempotency_key uuid) OWNER TO service_role;
REVOKE ALL ON FUNCTION public.proxy_market_place_bid(p_listing_id bigint, p_amount bigint, p_idempotency_key uuid) FROM PUBLIC;
COMMENT ON FUNCTION public.proxy_market_place_bid(p_listing_id bigint, p_amount bigint, p_idempotency_key uuid) IS
    'PUBLIC marketplace proxy. Authenticated place-bid wrapper. Resolves auth.uid() → bidder wallet account, then calls wallet.service_place_bid.';

CREATE OR REPLACE FUNCTION public.proxy_market_buy_now(p_listing_id bigint, p_idempotency_key uuid)
 RETURNS bigint
 LANGUAGE plpgsql
 SECURITY DEFINER
 SET search_path TO ''
AS $function$
DECLARE
    v_buyer UUID := private.proxy_market_caller_account();
BEGIN
    IF p_listing_id IS NULL OR p_idempotency_key IS NULL THEN
        RAISE EXCEPTION 'listing_id and idempotency_key are required' USING ERRCODE = '22004';
    END IF;
    RETURN wallet.service_buy_now(p_listing_id, v_buyer, p_idempotency_key);
END;
$function$;

ALTER FUNCTION public.proxy_market_buy_now(p_listing_id bigint, p_idempotency_key uuid) OWNER TO service_role;
REVOKE ALL ON FUNCTION public.proxy_market_buy_now(p_listing_id bigint, p_idempotency_key uuid) FROM PUBLIC;
COMMENT ON FUNCTION public.proxy_market_buy_now(p_listing_id bigint, p_idempotency_key uuid) IS
    'PUBLIC marketplace proxy. Authenticated buy-now wrapper. Resolves auth.uid() → buyer wallet account, then calls wallet.service_buy_now.';

CREATE OR REPLACE FUNCTION public.proxy_market_cancel_listing(p_listing_id bigint, p_reason text)
 RETURNS void
 LANGUAGE plpgsql
 SECURITY DEFINER
 SET search_path TO ''
AS $function$
DECLARE
    v_seller UUID := private.proxy_market_caller_account();
    v_reason TEXT;
BEGIN
    IF p_listing_id IS NULL THEN
        RAISE EXCEPTION 'listing_id is required' USING ERRCODE = '22004';
    END IF;
    v_reason := NULLIF(btrim(p_reason), '');
    IF v_reason IS NOT NULL AND length(v_reason) > 500 THEN
        RAISE EXCEPTION 'reason exceeds 500 chars' USING ERRCODE = '22001';
    END IF;
    PERFORM wallet.service_cancel_listing(p_listing_id, v_seller, v_reason);
END;
$function$;

ALTER FUNCTION public.proxy_market_cancel_listing(p_listing_id bigint, p_reason text) OWNER TO service_role;
REVOKE ALL ON FUNCTION public.proxy_market_cancel_listing(p_listing_id bigint, p_reason text) FROM PUBLIC;
COMMENT ON FUNCTION public.proxy_market_cancel_listing(p_listing_id bigint, p_reason text) IS
    'PUBLIC marketplace proxy. Authenticated seller-cancel wrapper. Resolves auth.uid() → seller wallet account, then calls wallet.service_cancel_listing.';

COMMIT;
