-- migrate:up

-- A withdraw can be cancelled, one past its expiry gives the item back, and a
-- receipt that arrives after that settles nothing (#136 item 11).
CREATE OR REPLACE FUNCTION inventory.service_withdraw_settle(
    p_bridge_request_id BIGINT,
    p_game_tx_hash      TEXT,
    p_raw_secret        TEXT,
    p_hmac_signature    TEXT,
    p_payload_sha256    TEXT,
    p_payload           TEXT
) RETURNS VOID
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = ''
AS $$
DECLARE
    v_req       inventory.bridge_request%ROWTYPE;
    v_existing  BIGINT;
BEGIN
    IF p_bridge_request_id IS NULL
       OR coalesce(length(p_game_tx_hash), 0) = 0
       OR coalesce(length(p_raw_secret), 0) = 0
       OR coalesce(length(p_hmac_signature), 0) = 0
       OR coalesce(length(p_payload_sha256), 0) = 0
       OR coalesce(length(p_payload), 0) = 0 THEN
        RAISE EXCEPTION 'all settle inputs are required' USING ERRCODE = '22004';
    END IF;
    IF p_game_tx_hash !~ '^[0-9a-f]{64}$' THEN
        RAISE EXCEPTION 'game_tx_hash must be 64 lowercase hex chars' USING ERRCODE = '22023';
    END IF;
    IF p_payload_sha256 !~ '^[0-9a-f]{64}$' THEN
        RAISE EXCEPTION 'payload_sha256 must be 64 lowercase hex chars' USING ERRCODE = '22023';
    END IF;
    IF p_hmac_signature !~ '^[0-9a-f]{64}$' THEN
        RAISE EXCEPTION 'hmac_signature must be 64 lowercase hex chars' USING ERRCODE = '22023';
    END IF;

    SELECT * INTO v_req FROM inventory.bridge_request WHERE id = p_bridge_request_id FOR UPDATE;
    IF NOT FOUND THEN
        RAISE EXCEPTION 'bridge_request % not found', p_bridge_request_id USING ERRCODE = 'INV01';
    END IF;
    IF v_req.direction <> 'withdraw' THEN
        RAISE EXCEPTION 'bridge_request % is not a withdraw', p_bridge_request_id USING ERRCODE = 'INV02';
    END IF;

    SELECT bridge_request_id INTO v_existing
      FROM inventory.bridge_receipt
     WHERE game_tx_hash = p_game_tx_hash;
    IF v_existing IS NOT NULL THEN
        IF v_existing <> v_req.id THEN
            RAISE EXCEPTION 'game_tx_hash % already settles bridge_request %, not %',
                p_game_tx_hash, v_existing, v_req.id USING ERRCODE = 'INV03';
        END IF;
        RETURN;  -- idempotent replay
    END IF;

    IF v_req.status IN ('settled', 'failed', 'cancelled') THEN
        RAISE EXCEPTION 'bridge_request % already terminal (status=%)', v_req.id, v_req.status USING ERRCODE = 'INV04';
    END IF;
    IF v_req.expires_at < now() THEN
        RAISE EXCEPTION 'bridge_request % expired at %', v_req.id, v_req.expires_at USING ERRCODE = 'INV05';
    END IF;
    IF p_payload_sha256 <> encode(extensions.digest(convert_to(p_payload, 'UTF8'), 'sha256'), 'hex') THEN
        RAISE EXCEPTION 'payload_sha256 mismatch for bridge_request %', v_req.id USING ERRCODE = 'INV07';
    END IF;
    IF NOT inventory.verify_hmac(v_req.game_id, p_raw_secret, p_payload, p_hmac_signature) THEN
        RAISE EXCEPTION 'hmac verification failed for bridge_request %', v_req.id USING ERRCODE = 'INV06';
    END IF;

    INSERT INTO inventory.bridge_receipt (
        game_tx_hash, bridge_request_id, game_id,
        hmac_signature, payload_sha256
    ) VALUES (
        p_game_tx_hash, v_req.id, v_req.game_id,
        p_hmac_signature, p_payload_sha256
    );

    UPDATE inventory.item
       SET state = 'consumed',
           updated_at = now()
     WHERE id = v_req.item_id
       AND state = 'transit_out';
    IF NOT FOUND THEN
        RAISE EXCEPTION 'item % no longer in transit_out', v_req.item_id USING ERRCODE = 'INV14';
    END IF;

    INSERT INTO inventory.transition (item_id, from_state, to_state, actor, reason, metadata)
    VALUES (v_req.item_id, 'transit_out', 'consumed',
            v_req.game_id || '_bridge',
            'withdraw_settle',
            jsonb_build_object('bridge_request_id', v_req.id,
                               'game_tx_hash', p_game_tx_hash));

    UPDATE inventory.bridge_request
       SET status = 'settled',
           receipt_tx_hash = p_game_tx_hash,
           settled_at = now(),
           completed_at = now()
     WHERE id = v_req.id;
END;
$$;

COMMENT ON FUNCTION inventory.service_withdraw_settle(BIGINT, TEXT, TEXT, TEXT, TEXT, TEXT) IS
    'Commits a withdraw. The bridge hands the item over in the game only after this returns: a cancelled (INV04) or expired (INV05) request has put, or will put, the item back in the inventory.';

CREATE OR REPLACE FUNCTION inventory.withdraw_return(
    p_req    inventory.bridge_request,
    p_reason TEXT
) RETURNS VOID
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = ''
AS $$
DECLARE
    v_item       inventory.item%ROWTYPE;
    v_merge_into UUID;
    v_merge_qty  BIGINT;
BEGIN
    SELECT * INTO v_item FROM inventory.item WHERE id = p_req.item_id FOR UPDATE;
    IF NOT FOUND OR v_item.state <> 'transit_out' THEN
        RAISE EXCEPTION 'item % no longer in transit_out', p_req.item_id USING ERRCODE = 'INV14';
    END IF;

    IF v_item.is_stackable THEN
        SELECT id, qty INTO v_merge_into, v_merge_qty
          FROM inventory.item
         WHERE owner_account = v_item.owner_account
           AND kind = v_item.kind
           AND ref = v_item.ref
           AND state = 'held'
           AND is_stackable
         FOR UPDATE;
    END IF;

    IF v_merge_into IS NOT NULL THEN
        IF v_merge_qty > (inventory.max_stack_qty() - v_item.qty) THEN
            RAISE EXCEPTION 'withdraw return would overflow qty on merge target (existing=%, delta=%)',
                v_merge_qty, v_item.qty USING ERRCODE = 'INV16';
        END IF;
        UPDATE inventory.item
           SET qty        = qty + v_item.qty,
               updated_at = now()
         WHERE id = v_merge_into;
        UPDATE inventory.item
           SET state      = 'consumed',
               updated_at = now()
         WHERE id = v_item.id;
    ELSE
        UPDATE inventory.item
           SET state      = 'held',
               updated_at = now()
         WHERE id = v_item.id;
    END IF;

    INSERT INTO inventory.transition (item_id, from_state, to_state, actor, reason, metadata)
    VALUES (v_item.id, 'transit_out',
            CASE WHEN v_merge_into IS NULL THEN 'held' ELSE 'consumed' END::inventory.item_state,
            p_req.game_id || '_bridge',
            'withdraw_return',
            jsonb_strip_nulls(jsonb_build_object(
                'bridge_request_id', p_req.id,
                'cause',             p_reason,
                'qty',               v_item.qty,
                'merged_into',       v_merge_into,
                'previous_qty',      v_merge_qty)));

    UPDATE inventory.bridge_request
       SET status          = 'cancelled',
           completed_at    = now(),
           terminal_reason = p_reason
     WHERE id = p_req.id;
END;
$$;

ALTER FUNCTION inventory.withdraw_return(inventory.bridge_request, TEXT) OWNER TO service_role;
REVOKE ALL ON FUNCTION inventory.withdraw_return(inventory.bridge_request, TEXT) FROM PUBLIC, anon, authenticated;
GRANT  EXECUTE ON FUNCTION inventory.withdraw_return(inventory.bridge_request, TEXT) TO service_role;
COMMENT ON FUNCTION inventory.withdraw_return(inventory.bridge_request, TEXT) IS
    'Puts a withdraw''s item back with its owner and cancels the request. The caller holds the request row locked and has checked it is an open withdraw.';

CREATE OR REPLACE FUNCTION inventory.service_withdraw_cancel(
    p_account           UUID,
    p_bridge_request_id BIGINT
) RETURNS BOOLEAN
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = ''
AS $$
DECLARE
    v_req inventory.bridge_request%ROWTYPE;
BEGIN
    IF p_account IS NULL OR p_bridge_request_id IS NULL THEN
        RAISE EXCEPTION 'account, bridge_request_id are required' USING ERRCODE = '22004';
    END IF;

    SELECT * INTO v_req
      FROM inventory.bridge_request
     WHERE id = p_bridge_request_id
       AND account = p_account
     FOR UPDATE;
    IF NOT FOUND THEN
        RAISE EXCEPTION 'bridge_request % not found', p_bridge_request_id USING ERRCODE = 'INV01';
    END IF;
    IF v_req.direction <> 'withdraw' THEN
        RAISE EXCEPTION 'bridge_request % is not a withdraw', p_bridge_request_id USING ERRCODE = 'INV02';
    END IF;
    IF v_req.status = 'cancelled' THEN
        RETURN false;
    END IF;
    IF v_req.status <> 'pending' THEN
        RAISE EXCEPTION 'bridge_request % can no longer be cancelled (status=%)', v_req.id, v_req.status USING ERRCODE = 'INV04';
    END IF;

    PERFORM inventory.withdraw_return(v_req, 'cancelled_by_owner');
    RETURN true;
END;
$$;

ALTER FUNCTION inventory.service_withdraw_cancel(UUID, BIGINT) OWNER TO service_role;
REVOKE ALL ON FUNCTION inventory.service_withdraw_cancel(UUID, BIGINT) FROM PUBLIC, anon, authenticated;
GRANT  EXECUTE ON FUNCTION inventory.service_withdraw_cancel(UUID, BIGINT) TO service_role;
COMMENT ON FUNCTION inventory.service_withdraw_cancel(UUID, BIGINT) IS
    'Cancels a pending withdraw of p_account and returns the item. TRUE when this call cancelled it, FALSE when it already was; INV04 once the bridge has taken or settled it.';

CREATE OR REPLACE FUNCTION inventory.service_expire_bridge_requests(
    p_limit INTEGER DEFAULT 100
) RETURNS TABLE (expired INTEGER, skipped INTEGER)
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = ''
AS $$
DECLARE
    v_req inventory.bridge_request%ROWTYPE;
BEGIN
    expired := 0;
    skipped := 0;
    FOR v_req IN
        SELECT * FROM inventory.bridge_request br
         WHERE br.status IN ('pending', 'in_progress')
           AND br.expires_at < now()
         ORDER BY br.expires_at, br.id
         LIMIT LEAST(GREATEST(COALESCE(p_limit, 100), 1), 1000)
         FOR UPDATE SKIP LOCKED
    LOOP
        BEGIN
            IF v_req.direction = 'withdraw' THEN
                PERFORM inventory.withdraw_return(v_req, 'expired');
            ELSE
                UPDATE inventory.bridge_request
                   SET status          = 'cancelled',
                       completed_at    = now(),
                       terminal_reason = 'expired'
                 WHERE id = v_req.id;
            END IF;
            expired := expired + 1;
        EXCEPTION WHEN OTHERS THEN
            skipped := skipped + 1;
            RAISE WARNING 'bridge_request % not expired: % %', v_req.id, SQLSTATE, SQLERRM;
        END;
    END LOOP;
    RETURN NEXT;
END;
$$;

ALTER FUNCTION inventory.service_expire_bridge_requests(INTEGER) OWNER TO service_role;
REVOKE ALL ON FUNCTION inventory.service_expire_bridge_requests(INTEGER) FROM PUBLIC, anon, authenticated;
GRANT  EXECUTE ON FUNCTION inventory.service_expire_bridge_requests(INTEGER) TO service_role;
GRANT  EXECUTE ON FUNCTION inventory.service_expire_bridge_requests(INTEGER) TO postgres;
COMMENT ON FUNCTION inventory.service_expire_bridge_requests(INTEGER) IS
    'Cancels bridge requests past expires_at, oldest first, at most p_limit (clamped 1..1000). A withdraw''s item goes back to its owner. One that raises is logged, counted in skipped and tried again on the next run.';

DO $$
BEGIN
    IF EXISTS (SELECT 1 FROM pg_extension WHERE extname = 'pg_cron') THEN
        PERFORM cron.unschedule(jobid)
          FROM cron.job WHERE jobname = 'inventory-expire-bridge-requests';
        PERFORM cron.schedule(
            'inventory-expire-bridge-requests',
            '*/5 * * * *',
            $cron$SELECT * FROM inventory.service_expire_bridge_requests(100);$cron$
        );
    ELSE
        RAISE NOTICE 'pg_cron not installed; skipping inventory-expire-bridge-requests';
    END IF;
END;
$$;

-- migrate:down

DO $$
BEGIN
    IF EXISTS (SELECT 1 FROM pg_extension WHERE extname = 'pg_cron') THEN
        PERFORM cron.unschedule(jobid)
          FROM cron.job WHERE jobname = 'inventory-expire-bridge-requests';
    END IF;
END;
$$;

DROP FUNCTION IF EXISTS inventory.service_expire_bridge_requests(INTEGER);
DROP FUNCTION IF EXISTS inventory.service_withdraw_cancel(UUID, BIGINT);
DROP FUNCTION IF EXISTS inventory.withdraw_return(inventory.bridge_request, TEXT);

COMMENT ON FUNCTION inventory.service_withdraw_settle(BIGINT, TEXT, TEXT, TEXT, TEXT, TEXT) IS NULL;

CREATE OR REPLACE FUNCTION inventory.service_withdraw_settle(
    p_bridge_request_id BIGINT,
    p_game_tx_hash      TEXT,
    p_raw_secret        TEXT,
    p_hmac_signature    TEXT,
    p_payload_sha256    TEXT,
    p_payload           TEXT
) RETURNS VOID
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = ''
AS $$
DECLARE
    v_req       inventory.bridge_request%ROWTYPE;
    v_existing  BIGINT;
BEGIN
    IF p_bridge_request_id IS NULL
       OR coalesce(length(p_game_tx_hash), 0) = 0
       OR coalesce(length(p_raw_secret), 0) = 0
       OR coalesce(length(p_hmac_signature), 0) = 0
       OR coalesce(length(p_payload_sha256), 0) = 0
       OR coalesce(length(p_payload), 0) = 0 THEN
        RAISE EXCEPTION 'all settle inputs are required' USING ERRCODE = '22004';
    END IF;
    IF p_game_tx_hash !~ '^[0-9a-f]{64}$' THEN
        RAISE EXCEPTION 'game_tx_hash must be 64 lowercase hex chars' USING ERRCODE = '22023';
    END IF;
    IF p_payload_sha256 !~ '^[0-9a-f]{64}$' THEN
        RAISE EXCEPTION 'payload_sha256 must be 64 lowercase hex chars' USING ERRCODE = '22023';
    END IF;
    IF p_hmac_signature !~ '^[0-9a-f]{64}$' THEN
        RAISE EXCEPTION 'hmac_signature must be 64 lowercase hex chars' USING ERRCODE = '22023';
    END IF;

    SELECT * INTO v_req FROM inventory.bridge_request WHERE id = p_bridge_request_id FOR UPDATE;
    IF NOT FOUND THEN
        RAISE EXCEPTION 'bridge_request % not found', p_bridge_request_id USING ERRCODE = 'INV01';
    END IF;
    IF v_req.direction <> 'withdraw' THEN
        RAISE EXCEPTION 'bridge_request % is not a withdraw', p_bridge_request_id USING ERRCODE = 'INV02';
    END IF;

    SELECT bridge_request_id INTO v_existing
      FROM inventory.bridge_receipt
     WHERE game_tx_hash = p_game_tx_hash;
    IF v_existing IS NOT NULL THEN
        IF v_existing <> v_req.id THEN
            RAISE EXCEPTION 'game_tx_hash % already settles bridge_request %, not %',
                p_game_tx_hash, v_existing, v_req.id USING ERRCODE = 'INV03';
        END IF;
        RETURN;  -- idempotent replay
    END IF;

    IF v_req.status IN ('settled', 'failed', 'cancelled') THEN
        RAISE EXCEPTION 'bridge_request % already terminal (status=%)', v_req.id, v_req.status USING ERRCODE = 'INV04';
    END IF;
    IF p_payload_sha256 <> encode(extensions.digest(convert_to(p_payload, 'UTF8'), 'sha256'), 'hex') THEN
        RAISE EXCEPTION 'payload_sha256 mismatch for bridge_request %', v_req.id USING ERRCODE = 'INV07';
    END IF;
    IF NOT inventory.verify_hmac(v_req.game_id, p_raw_secret, p_payload, p_hmac_signature) THEN
        RAISE EXCEPTION 'hmac verification failed for bridge_request %', v_req.id USING ERRCODE = 'INV06';
    END IF;

    INSERT INTO inventory.bridge_receipt (
        game_tx_hash, bridge_request_id, game_id,
        hmac_signature, payload_sha256
    ) VALUES (
        p_game_tx_hash, v_req.id, v_req.game_id,
        p_hmac_signature, p_payload_sha256
    );

    UPDATE inventory.item
       SET state = 'consumed',
           updated_at = now()
     WHERE id = v_req.item_id
       AND state = 'transit_out';
    IF NOT FOUND THEN
        RAISE EXCEPTION 'item % no longer in transit_out', v_req.item_id USING ERRCODE = 'INV14';
    END IF;

    INSERT INTO inventory.transition (item_id, from_state, to_state, actor, reason, metadata)
    VALUES (v_req.item_id, 'transit_out', 'consumed',
            v_req.game_id || '_bridge',
            'withdraw_settle',
            jsonb_build_object('bridge_request_id', v_req.id,
                               'game_tx_hash', p_game_tx_hash));

    UPDATE inventory.bridge_request
       SET status = 'settled',
           receipt_tx_hash = p_game_tx_hash,
           settled_at = now(),
           completed_at = now()
     WHERE id = v_req.id;
END;
$$;
